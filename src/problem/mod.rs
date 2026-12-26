//! What a user can hand over to report a problem.
//!
//! The report holds only what cruisectl itself chose: words from this code and
//! numbers. A text from outside, such as a name, a path, an address or a message in
//! the log, never gets in. It becomes a number or one of our words, or is left out. So
//! there is nothing to black out, and nothing that could be missed. [`Harmless`] lets
//! the compiler watch over that.

mod data;
mod engine;
mod log;
mod place;
mod programs;
mod settings;
mod system;
mod terminal;
#[cfg(test)]
mod tests;

use std::fmt::{self, Display};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use jiff::Timestamp;

use crate::ai::Version;
use crate::engine::blocking::{NoAnswer, begin};
use crate::paths::{PathError, Paths, Profile};
use place::Place;

/// For everything together. A disk or a program that hangs may be the problem.
const LIMIT: Duration = Duration::from_secs(10);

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
}

/// Something that gives nothing away, however it looks. Never implement this for a
/// type that can hold a text from outside.
trait Harmless: Display {}

/// Only texts of this code live that long.
impl Harmless for &'static str {}
impl Harmless for u16 {}
impl Harmless for u32 {}
impl Harmless for u64 {}
impl Harmless for usize {}
impl Harmless for Version {}
/// One of the texts of the standard library.
impl Harmless for io::ErrorKind {}
impl Harmless for Place {}
impl Harmless for Words {}

/// A text of harmless parts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Words(String);

impl Words {
    fn of(parts: &[&dyn Harmless]) -> Self {
        Self(parts.iter().map(ToString::to_string).collect())
    }

    fn list(all: &[Self]) -> Self {
        let all: Vec<_> = all.iter().map(|words| words.0.as_str()).collect();
        Self(all.join(", "))
    }

    fn yes_or_no(is_so: bool) -> Self {
        if is_so { "yes" } else { "no" }.into()
    }

    /// When something happened, to the minute.
    fn time(at: Timestamp) -> Self {
        Self(at.strftime("%Y-%m-%d %H:%M UTC").to_string())
    }

    fn unread(why: io::ErrorKind) -> Self {
        Self::of(&[&"couldn't be read: ", &why])
    }
}

impl From<&'static str> for Words {
    fn from(text: &'static str) -> Self {
        Self(text.into())
    }
}

impl Display for Words {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The same text in our own list, if it is there.
fn known(text: &str, list: &[&'static str]) -> &'static str {
    let found = list.iter().find(|known| **known == text);
    found.copied().unwrap_or("another one")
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
pub fn report(sources: &Sources) -> String {
    report_within(LIMIT, sources)
}

fn report_within(limit: Duration, sources: &Sources) -> String {
    type Look = fn(&Sources, &Paths) -> Part;
    let of_profile: [(&'static str, Look); 4] = [
        (settings::TITLE, settings::part),
        (engine::TITLE, |_, paths| {
            engine::part(paths, Timestamp::now())
        }),
        (data::TITLE, |_, paths| data::part(paths)),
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
    let head = format!(
        "# Bug report\n\n\
         Names, addresses, paths, tokens and the texts of stories, code and agents are left out.\n\
         {}",
        about_program(&sources.profile)
    );
    head + &parts.collect::<String>()
}

fn about_program(profile: &Profile) -> Part {
    let mut part = Part::new("cruisectl");
    part.say("Version", env!("CARGO_PKG_VERSION"));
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
    part: Result<std::sync::mpsc::Receiver<Part>, NoAnswer>,
}

fn look(
    title: &'static str,
    sources: &Sources,
    part: impl FnOnce(&Sources) -> Part + Send + 'static,
) -> Look {
    let sources = sources.clone();
    let part = begin(move || part(&sources));
    Look { title, part }
}

impl Look {
    fn end(self, end: Instant) -> Part {
        let left = end.saturating_duration_since(Instant::now());
        let why = match self.part.map(|part| part.recv_timeout(left)) {
            Ok(Ok(part)) => return part,
            Ok(Err(RecvTimeoutError::Timeout)) | Err(NoAnswer) => {
                "couldn't be read: there was no answer in time"
            }
            Ok(Err(RecvTimeoutError::Disconnected)) => {
                "couldn't be read: something went wrong in cruisectl"
            }
        };
        Part::only(self.title, why)
    }
}
