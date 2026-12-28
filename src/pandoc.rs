//! Makes a presentation with Pandoc, a program that the user has to install.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::RecvTimeoutError;
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process_group};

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
/// Each presentation is an archive, and so are the templates.
const ARCHIVE: &[u8] = b"PK\x03\x04";
/// The layouts that our slides use. Pandoc also names those that nobody needs.
const LAYOUTS: [&str; 2] = ["Title and Content", "Two Content"];

/// How to start it.
#[derive(Clone, Debug)]
pub struct Pandoc {
    variables: Vec<(&'static str, OsString)>,
    patience: Duration,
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
    #[error("PowerPoint files need Pandoc, and it isn't installed.")]
    NotInstalled,
    #[error("Your template {0} isn't there. {CORRECT}")]
    NoTemplate(String),
    #[error("Your template {0} can't be read. {CORRECT}")]
    UnreadTemplate(String),
    #[error("Your template {0} is no PowerPoint file. {CORRECT}")]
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
}

impl Pandoc {
    /// The one that this system has. `variable` looks up a variable of the environment.
    pub fn of_system(variable: impl Fn(&str) -> Option<OsString>) -> Self {
        let passed = PASSED.into_iter();
        let passed = passed.filter_map(|name| Some((name, variable(name)?)));
        Self {
            variables: passed.collect(),
            patience: PATIENCE,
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
        let failed = |why: String| match template {
            None => PandocError::Failed(why),
            Some(template) => PandocError::FailedWith {
                template: shown(template),
                why,
            },
        };
        let mut child = self
            .command(&program, template)
            .spawn()
            .map_err(|error| failed(error.kind().to_string()))?;
        let output = match talk(&mut child, slides, Instant::now() + self.patience) {
            Ok(output) => output,
            Err(fault) => {
                stop(&mut child);
                return Err(match fault {
                    Fault::TooSlow => PandocError::TooSlow,
                    Fault::Io(error) => failed(error.kind().to_string()),
                });
            }
        };
        if !output.is_success {
            return Err(failed(reason(&output.said)));
        }
        if !output.bytes.starts_with(ARCHIVE) {
            return Err(PandocError::NoPresentation);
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

    fn command(&self, program: &Path, template: Option<&Path>) -> Command {
        let mut command = Command::new(program);
        command.args([&format!("--from={FROM}"), "--to=pptx", "--output=-"]);
        if let Some(template) = template {
            let mut argument = OsString::from("--reference-doc=");
            argument.push(template);
            command.arg(argument);
        }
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

/// Hands over the slides and reads the file, all at once: a pipe that is full holds up
/// whoever writes into it.
fn talk(child: &mut Child, slides: String, until: Instant) -> Result<Output, Fault> {
    let left = || until.saturating_duration_since(Instant::now());
    let (input, output) = (child.stdin.take(), child.stdout.take());
    let errors = child.stderr.take();
    // If it ends before it has read everything, its exit code says why.
    begin(move || input.map(|mut input| input.write_all(slides.as_bytes())))?;
    let bytes = begin(move || {
        let mut bytes = Vec::new();
        output.map_or(Ok(0), |mut output| output.read_to_end(&mut bytes))?;
        Ok::<_, io::Error>(bytes)
    })?;
    let said = begin(move || errors.map(start_of).unwrap_or_default())?;
    let bytes = bytes.recv_timeout(left())??;
    let status = loop {
        if let Some(status) = child.try_wait()? {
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

/// Ends it with everything that it has started. Its number belongs to nobody else as long
/// as nobody has waited for it.
fn stop(child: &mut Child) {
    let id = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
    if let Some(id) = id {
        let _ = kill_process_group(id, Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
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
    if !is_file {
        return Err(PandocError::OtherTemplate(shown(template)));
    }
    let mut start = Vec::new();
    let most = u64::try_from(ARCHIVE.len()).unwrap_or(u64::MAX);
    let read = File::open(template).and_then(|file| file.take(most).read_to_end(&mut start));
    match read {
        Err(_) => Err(PandocError::UnreadTemplate(shown(template))),
        Ok(_) if start == ARCHIVE => Ok(()),
        Ok(_) => Err(PandocError::OtherTemplate(shown(template))),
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

#[cfg(test)]
#[path = "pandoc_tests.rs"]
pub(crate) mod tests;
