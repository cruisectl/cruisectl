//! What a user can hand over to report a problem.
//!
//! The report holds only what cruisectl itself chose: words from this code and
//! numbers. A text from outside, such as a name, a path, an address or a message in
//! the log, never gets in. It becomes a number or one of our words, or is left out. So
//! there is nothing to black out, and nothing that could be missed. [`Words`] lets
//! the compiler watch over that.

mod build;
mod crash;
mod data;
mod engine;
mod log;
mod place;
mod programs;
mod settings;
mod started;
mod system;
mod terminal;
#[cfg(test)]
mod tests;
mod words;

use std::cell::RefCell;
use std::fmt::{self, Display};
use std::panic::{self, AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use jiff::Timestamp;

use crate::cli::VERSION;
use crate::engine::blocking::{NoAnswer, begin};
use crate::paths::{PathError, Paths, Profile};
pub use crash::Crash;
use place::Place;
pub use started::Started;
use words::{Harmless, Words, known};

/// For everything together. A disk or a program that hangs may be the problem.
const LIMIT: Duration = Duration::from_secs(10);

/// What the user can run after a crash. `flags` is the option of the profile.
pub fn command(flags: &str) -> String {
    format!("cruisectl bug-report{flags}")
}

/// Looks up a variable of the environment.
pub type Variables = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Where the report looks.
#[derive(Clone)]
pub struct Sources {
    pub profile: Profile,
    pub paths: Result<Paths, PathError>,
    pub home: Option<PathBuf>,
    pub variables: Variables,
    /// The files that can say which system this is, the best one first.
    pub system: Vec<PathBuf>,
    /// The file with the version of the kernel.
    pub kernel: PathBuf,
    /// Columns and rows of the terminal.
    pub size: Option<(u16, u16)>,
    /// Gets the programs that the report asks for their versions. Once the report is done,
    /// no other one starts, so each report needs its own.
    pub started: Started,
}

/// A heading with what is known about it.
#[derive(Debug, PartialEq, Eq)]
struct Part {
    title: &'static str,
    lines: Vec<Words>,
}

impl Part {
    fn new(title: &'static str) -> Self {
        let lines = Vec::new();
        Self { title, lines }
    }

    /// With a single line that says why there is nothing else.
    fn only(title: &'static str, why: impl Into<Words>) -> Self {
        let lines = vec![why.into()];
        Self { title, lines }
    }

    fn say(&mut self, what: &'static str, words: impl Into<Words>) {
        self.lines.push(Words::of(&[&what, &": ", &words.into()]));
    }
}

impl Display for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "\n## {}\n", self.title)?;
        self.lines
            .iter()
            .try_for_each(|line| writeln!(f, "- {line}"))
    }
}

/// The report as Markdown. Whatever can't be read is named, and the rest is still there.
/// `None` if its programs were ended from outside, since it lacks what they would have said.
pub fn report(sources: &Sources) -> Option<String> {
    report_within(LIMIT, sources)
}

fn report_within(limit: Duration, sources: &Sources) -> Option<String> {
    type Look = fn(&Sources, &Paths) -> Part;
    let of_profile: [(&'static str, Look); 5] = [
        (settings::TITLE, settings::part),
        (engine::TITLE, |_, paths| {
            engine::part(paths, Timestamp::now())
        }),
        (data::TITLE, |_, paths| data::part(paths)),
        (crash::TITLE, |_, paths| crash::part(paths)),
        (log::TITLE, |_, paths| log::part(paths)),
    ];
    let mut looks = vec![
        look(system::TITLE, sources, system::part),
        look(terminal::TITLE, sources, terminal::part),
        look(programs::TITLE, sources, programs::part),
    ];
    for (title, part) in of_profile {
        looks.push(look(title, sources, move |sources| match &sources.paths {
            Ok(paths) => part(sources, paths),
            Err(_) => Part::only(title, "couldn't be read: there is no home folder"),
        }));
    }
    let end = Instant::now() + limit;
    let parts = looks.into_iter().map(|look| look.end(end).to_string());
    let parts: String = parts.collect();
    // Those of a part that nobody waits for any more.
    if !sources.started.end_all() {
        return None;
    }
    let head = format!(
        "# Bug report\n\n\
         Names, addresses, paths, tokens and the texts of stories, code and agents are left out.\n\
         {}",
        about_program(&sources.profile)
    );
    Some(head + &parts)
}

fn about_program(profile: &Profile) -> Part {
    let mut part = Part::new("cruisectl");
    part.say("Version", VERSION);
    let profile = if *profile == Profile::demo() {
        "the demo"
    } else if *profile == Profile::default() {
        "the usual one"
    } else {
        "one with a name"
    };
    part.say("Profile", profile);
    part
}

/// A part that is on its way, on a thread of its own.
struct Look {
    title: &'static str,
    part: Result<Receiver<Part>, NoAnswer>,
}

fn look(
    title: &'static str,
    sources: &Sources,
    part: impl FnOnce(&Sources) -> Part + Send + 'static,
) -> Look {
    let sources = sources.clone();
    let part = begin(move || {
        // It holds nothing that somebody uses later.
        let part = catch_unwind(AssertUnwindSafe(|| part(&sources)));
        part.unwrap_or_else(|_| crashed(title))
    });
    Look { title, part }
}

impl Look {
    fn end(self, end: Instant) -> Part {
        let left = end.saturating_duration_since(Instant::now());
        match self.part.map(|part| part.recv_timeout(left)) {
            Ok(Ok(part)) => part,
            Ok(Err(_)) | Err(NoAnswer) => {
                Part::only(self.title, "couldn't be read: there was no answer in time")
            }
        }
    }
}

thread_local! {
    /// Where this thread has crashed, if [`hide_crashes`] was called.
    static CRASHED: RefCell<Option<Place>> = const { RefCell::new(None) };
}

/// From now on, no crash writes its message to the terminal: it can quote a text, and
/// whoever copies the report from there would copy it too. The report says where it was.
pub fn hide_crashes() {
    panic::set_hook(Box::new(|crash| {
        let place = crash.location().map(ToString::to_string);
        CRASHED.set(place.and_then(|place| Place::read(&place)));
    }));
}

fn crashed(title: &'static str) -> Part {
    let why = "couldn't be read: something went wrong in cruisectl";
    match CRASHED.take() {
        Some(place) => Part::only(title, Words::of(&[&why, &" at ", &place])),
        None => Part::only(title, why),
    }
}
