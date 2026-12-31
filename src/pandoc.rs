//! Makes a presentation with Pandoc, a program that the user has to install.

mod archive;

use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process_group};

use self::archive::Archive;
use crate::blocking::{NoAnswer, begin};
use crate::clean::{clean, cut_to};

const COMMAND: &str = "pandoc";
const CORRECT: &str = "Correct \"demo_template\" in your settings and start again.";
/// Without the parts that would let a text say more than words.
const FROM: &str = "markdown-raw_html-raw_attribute";
/// It takes less than a second, but a disk or a big picture can be slow.
const PATIENCE: Duration = Duration::from_secs(60);
/// How long to wait for what it has to say once its file is there.
const LAST_WORDS: Duration = Duration::from_secs(2);
const NEXT_LOOK: Duration = Duration::from_millis(10);
/// In bytes. The rest is read, but not kept.
const MOST_SAID: usize = 64 * 1024;
/// In characters, of the reason why it failed.
const LONGEST_REASON: usize = 160;
/// Where the program is, and where the user keeps what belongs to it. It gets nothing else,
/// since there can be logins in the rest.
const PASSED: [&str; 3] = ["PATH", "HOME", "XDG_DATA_HOME"];
/// Those before it take the layouts of a template by their place and not by their name, so
/// the look can be wrong without a word.
const NEEDED: [u32; 2] = [2, 17];
/// Those before it forget to list the slides if the template has none.
const LISTS_SLIDES: [u32; 3] = [3, 8, 3];
/// The layouts that our slides use. Pandoc also names those that nobody needs.
const LAYOUTS: [&str; 2] = ["Title and Content", "Two Content"];

/// How to start it.
#[derive(Clone, Debug)]
pub struct Pandoc {
    variables: Vec<(&'static str, OsString)>,
    patience: Duration,
    runs: Runs,
}

/// Those that run now, for all copies of a [`Pandoc`] together.
#[derive(Clone, Debug, Default)]
struct Runs(Arc<Mutex<Running>>);

#[derive(Debug, Default)]
struct Running {
    /// Whether nobody waits for a file any more.
    is_over: bool,
    /// Each one leads a group, and its number belongs to nobody else as long as it is here.
    groups: Vec<Pid>,
}

/// Such as 2.17.1.1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PandocVersion(Vec<u32>);

impl PandocVersion {
    /// From what it says to `--version`. `None` if this isn't what Pandoc says.
    pub fn read(said: &str) -> Option<Self> {
        let mut lines = said.lines();
        let version = lines.find_map(|line| line.trim_end().strip_prefix("pandoc "))?;
        // Behind it can be more, as in `3.6-nightly`.
        let end = version.find(|c: char| !(c.is_ascii_digit() || c == '.'));
        let version = &version[..end.unwrap_or(version.len())];
        let numbers = version.split('.').map(|number| number.parse().ok());
        let numbers: Vec<u32> = numbers.collect::<Option<_>>()?;
        (2..=4).contains(&numbers.len()).then_some(Self(numbers))
    }

    fn is_before(&self, other: &[u32]) -> bool {
        self.0.as_slice() < other
    }
}

impl fmt::Display for PandocVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let numbers: Vec<_> = self.0.iter().map(ToString::to_string).collect();
        f.write_str(&numbers.join("."))
    }
}

/// What it has made.
#[derive(Debug, PartialEq, Eq)]
pub struct PandocFile {
    pub bytes: Vec<u8>,
    /// The layouts that the template should have, but hasn't. Pandoc used its own ones.
    pub missing_layouts: Vec<&'static str>,
}

/// The texts are for the user.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PandocError {
    #[error("PowerPoint needs Pandoc, and it isn't installed")]
    NotInstalled,
    #[error("PowerPoint needs Pandoc 2.17 or newer, not {0}")]
    TooOld(PandocVersion),
    #[error("PowerPoint needs Pandoc 2.17, and yours may be older")]
    NoVersion,
    #[error("Your template {0} isn't there. {CORRECT}")]
    NoTemplate(String),
    #[error("Your template {0} can't be read. {CORRECT}")]
    UnreadTemplate(String),
    #[error("Your template {0} has to be a .pptx or .potx file without a password. {CORRECT}")]
    OtherTemplate(String),
    #[error("Pandoc took too long, so cruisectl stopped it.")]
    TooSlow,
    #[error("Pandoc could not make the file: {0}")]
    Failed(String),
    /// The template can be the reason, and Pandoc wouldn't say so.
    #[error("Pandoc could not make the file with your template {template}: {why}")]
    FailedWith { template: String, why: String },
    #[error("Pandoc ended without a presentation.")]
    NoPresentation,
    /// The slides are in the file, but whoever opens it sees none.
    #[error(
        "Pandoc made an empty presentation, so it wasn't saved. Add a slide to {0}, or install \
         Pandoc 3.8.3 or newer."
    )]
    Empty(String),
}

impl PandocError {
    /// Whether another Pandoc helps, and nothing else. These texts have to fit into the title
    /// of a list.
    pub fn is_about_program(&self) -> bool {
        matches!(self, Self::NotInstalled | Self::TooOld(_) | Self::NoVersion)
    }
}

impl Pandoc {
    /// The one that this system has. `variable` looks up a variable of the environment.
    pub fn of_system(variable: impl Fn(&str) -> Option<OsString>) -> Self {
        let passed = PASSED.into_iter();
        let passed = passed.filter_map(|name| Some((name, variable(name)?)));
        Self {
            variables: passed.collect(),
            patience: PATIENCE,
            runs: Runs::default(),
        }
    }

    /// Ends those that still run and starts no more. Without it, one that hangs would go on
    /// after cruisectl.
    pub fn end(&self) {
        let mut running = self.runs.lock();
        running.is_over = true;
        for group in running.groups.drain(..) {
            let _ = kill_process_group(group, Signal::KILL);
        }
    }

    /// Makes a presentation of slides in Markdown, in the look of the template. Blocks
    /// until it is done.
    pub fn powerpoint(
        &self,
        slides: String,
        template: Option<&Path>,
    ) -> Result<PandocFile, PandocError> {
        let program = self.program().ok_or(PandocError::NotInstalled)?;
        template.map_or(Ok(()), check)?;
        let until = Instant::now() + self.patience;
        let version = self.version(&program, until)?;
        if version.is_before(&NEEDED) {
            return Err(PandocError::TooOld(version));
        }
        let failed = |why: String| match template {
            None => PandocError::Failed(why),
            Some(template) => PandocError::FailedWith {
                template: shown(template),
                why,
            },
        };
        let mut command = self.command(&program);
        command.args([&format!("--from={FROM}"), "--to=pptx", "--output=-"]);
        if let Some(template) = template {
            let mut argument = OsString::from("--reference-doc=");
            argument.push(template);
            command.arg(argument);
        }
        let output = self.runs.run(command, slides, until);
        let output = output.map_err(|fault| match fault {
            Fault::TooSlow => PandocError::TooSlow,
            Fault::Io(error) => failed(error.kind().to_string()),
        })?;
        if !output.is_success {
            return Err(failed(reason(&output.said)));
        }
        let archive = Archive::open(&output.bytes);
        match archive.and_then(|archive| archive.shows_its_slides()) {
            Some(true) => {}
            Some(false) if version.is_before(&LISTS_SLIDES) => {
                let own = || "reference.pptx in Pandoc's folder for your files".into();
                let template =
                    template.map(|template| format!("your template {}", shown(template)));
                return Err(PandocError::Empty(template.unwrap_or_else(own)));
            }
            Some(false) | None => return Err(PandocError::NoPresentation),
        }
        let is_missing = |name: &&str| output.said.contains(&format!("layout named \"{name}\""));
        Ok(PandocFile {
            bytes: output.bytes,
            missing_layouts: LAYOUTS.into_iter().filter(is_missing).collect(),
        })
    }

    /// Looked for each time, since the user can install it while cruisectl runs.
    fn program(&self) -> Option<PathBuf> {
        let (_, folders) = self.variables.iter().find(|(name, _)| *name == "PATH")?;
        let files = std::env::split_paths(folders).map(|folder| folder.join(COMMAND));
        let mut files = files.filter(|file| file.is_absolute());
        files.find(|file| {
            let metadata = file.metadata();
            metadata.is_ok_and(|data| data.is_file() && data.permissions().mode() & 0o111 != 0)
        })
    }

    fn version(&self, program: &Path, until: Instant) -> Result<PandocVersion, PandocError> {
        let mut command = self.command(program);
        command.arg("--version");
        match self.runs.run(command, String::new(), until) {
            Ok(output) => PandocVersion::read(&String::from_utf8_lossy(&output.bytes))
                .ok_or(PandocError::NoVersion),
            Err(Fault::TooSlow) => Err(PandocError::TooSlow),
            Err(Fault::Io(error)) => Err(PandocError::Failed(error.kind().to_string())),
        }
    }

    /// Without its arguments.
    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        command
            .env_clear()
            .envs(self.variables.iter().map(|(name, value)| (name, value)))
            // Without it, some versions can't open a file with an "ü" in its name.
            .env("LC_ALL", "C.UTF-8")
            // Pandoc also looks for files in the folder where it runs.
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // It can start other programs, which have to end with it.
            .process_group(0);
        command
    }
}

impl Runs {
    fn lock(&self) -> MutexGuard<'_, Running> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run(&self, command: Command, input: String, until: Instant) -> Result<Output, Fault> {
        let mut child = self.start(command)?;
        let output = self.talk(&mut child, input, until);
        if output.is_err() {
            self.stop(&mut child);
        }
        output
    }

    /// Nobody can end it in between, so none is missed.
    fn start(&self, mut command: Command) -> io::Result<Child> {
        let mut running = self.lock();
        if running.is_over {
            return Err(ErrorKind::Interrupted.into());
        }
        let child = command.spawn()?;
        running.groups.extend(group_of(&child));
        Ok(child)
    }

    /// Hands over the input and reads the output, all at once: a pipe that is full holds up
    /// whoever writes into it.
    fn talk(&self, child: &mut Child, input: String, until: Instant) -> Result<Output, Fault> {
        let left = || until.saturating_duration_since(Instant::now());
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
        let stderr = child.stderr.take();
        // If it ends before it has read everything, its exit code says why.
        begin(move || stdin.map(|mut stdin| stdin.write_all(input.as_bytes())))?;
        let bytes = begin(move || {
            let mut bytes = Vec::new();
            stdout.map_or(Ok(0), |mut stdout| stdout.read_to_end(&mut bytes))?;
            Ok::<_, io::Error>(bytes)
        })?;
        let said = begin(move || stderr.map(start_of).unwrap_or_default())?;
        let bytes = bytes.recv_timeout(left())??;
        let status = loop {
            if let Some(status) = self.settle(child)? {
                break status;
            }
            if left().is_zero() {
                return Err(Fault::TooSlow);
            }
            thread::sleep(NEXT_LOOK);
        };
        Ok(Output {
            is_success: status.success(),
            bytes,
            // It is only missing if another program still holds this open.
            said: said.recv_timeout(LAST_WORDS).unwrap_or_default(),
        })
    }

    /// How it ended, if it has. After that, its number can belong to another program.
    fn settle(&self, child: &mut Child) -> io::Result<Option<ExitStatus>> {
        let mut running = self.lock();
        let status = child.try_wait()?;
        if status.is_some() {
            running.forget(child);
        }
        Ok(status)
    }

    /// Ends it with everything that it has started.
    fn stop(&self, child: &mut Child) {
        let mut running = self.lock();
        if let Some(group) = running.forget(child) {
            let _ = kill_process_group(group, Signal::KILL);
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Running {
    /// `None` if it wasn't there any more.
    fn forget(&mut self, child: &Child) -> Option<Pid> {
        let group = group_of(child)?;
        let at = self.groups.iter().position(|other| *other == group)?;
        Some(self.groups.swap_remove(at))
    }
}

fn group_of(child: &Child) -> Option<Pid> {
    i32::try_from(child.id()).ok().and_then(Pid::from_raw)
}

struct Output {
    is_success: bool,
    bytes: Vec<u8>,
    said: String,
}

/// Why there is no output.
enum Fault {
    TooSlow,
    Io(io::Error),
}

impl From<io::Error> for Fault {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<NoAnswer> for Fault {
    fn from(_: NoAnswer) -> Self {
        Self::Io(io::Error::other("no thread"))
    }
}

impl From<RecvTimeoutError> for Fault {
    fn from(_: RecvTimeoutError) -> Self {
        Self::TooSlow
    }
}

/// Reads everything, but only keeps the start.
fn start_of(mut errors: impl Read) -> String {
    let mut start = Vec::new();
    let mut part = [0; 4096];
    while let Ok(length @ 1..) = errors.read(&mut part) {
        let free = MOST_SAID - start.len();
        start.extend_from_slice(&part[..length.min(free)]);
    }
    String::from_utf8_lossy(&start).into_owned()
}

/// Pandoc would only name a wrong template in words that nobody understands.
fn check(template: &Path) -> Result<(), PandocError> {
    let is_file = match template.metadata() {
        Ok(data) => data.is_file(),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err(PandocError::NoTemplate(shown(template)));
        }
        Err(_) => return Err(PandocError::UnreadTemplate(shown(template))),
    };
    let other = || Err(PandocError::OtherTemplate(shown(template)));
    let unread = |_| PandocError::UnreadTemplate(shown(template));
    if !is_file {
        return other();
    }
    let mut start = Vec::new();
    let most = u64::try_from(archive::START.len()).unwrap_or(u64::MAX);
    let read = File::open(template).and_then(|file| file.take(most).read_to_end(&mut start));
    read.map_err(unread)?;
    if start != archive::START {
        return other();
    }
    let bytes = fs::read(template).map_err(unread)?;
    match Archive::open(&bytes) {
        Some(archive) if !archive.is_powerpoint() => other(),
        // What we can't read may be fine for Pandoc, and else it says so.
        _ => Ok(()),
    }
}

fn shown(path: &Path) -> String {
    clean(&path.to_string_lossy())
}

/// The first thing that isn't only a warning. What follows is for those who build Pandoc.
fn reason(said: &str) -> String {
    let lines = said.lines().map(clean);
    let mut lines = lines.filter(|line| !(line.is_empty() || line.starts_with('[')));
    lines.next().map_or_else(
        || "it doesn't say why.".into(),
        |line| {
            cut_to(
                line.strip_prefix("pandoc: ").unwrap_or(&line),
                LONGEST_REASON,
            )
        },
    )
}

#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod fake;
#[cfg(test)]
mod tests;
