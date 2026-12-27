//! Whether a change is small, and whether it tidies up at all.
//!
//! Nobody can tell from the files that a program still does the same. So this only refuses
//! what surely isn't tidying up, and never says that the rest is fine: the checks and the
//! review come after it, as for a story.
//!
//! What it doesn't see:
//!
//! - New code in another file that changes what old tests do, such as a new helper of the
//!   same name, or new code that is only built for tests.
//! - What the body of a new test does to old ones in its file, such as `process.exit(0)`.
//! - A macro around code for tests in a file with other code, such as `ignore! { ... }`.
//! - What belongs to tests in a file with other code: everything but the tests themselves,
//!   unless it is Rust. There it misses `#[cfg_attr(test, ...)]`, `if cfg!(test)` and an item
//!   with a comma behind a block in its head, as in `A<{ 1 }, 2>`.
//! - Examples in documentation other than that of Rust.
//! - Dependencies and files of tests with names that aren't on the lists.
//! - How much of a generated file changed. Only a check that is weaker there is refused.
//! - Whether a file can be run as a program.

use crate::domain::proof::lines_changed;
use crate::domain::weakened::{
    FilePair, Judged, NoteKind, changes_old_tests, controls_checks, is_generated, is_manifest,
};

/// How many lines may come and go, as GitHub counts them. A changed one counts twice.
pub const MOST_LINES: u32 = 200;
pub const MOST_FILES: usize = 10;

/// Files that name the dependencies or their versions, besides the manifests.
const DEPENDENCIES: [&str; 30] = [
    "build.sbt",
    "build.zig.zon",
    "bun.lockb",
    "conanfile.py",
    "conanfile.txt",
    "constraints.txt",
    "directory.build.props",
    "directory.packages.props",
    "flake.nix",
    "gemfile",
    "gems.locked",
    "gems.rb",
    "go.sum",
    "go.work.sum",
    "libs.versions.toml",
    "mix.exs",
    "module.bazel",
    "npm-shrinkwrap.json",
    "package-lock.json",
    "package.resolved",
    "package.swift",
    "packages.config",
    "packages.lock.json",
    "pipfile",
    "pnpm-lock.yaml",
    "podfile",
    "project.clj",
    "pubspec.yaml",
    "rebar.config",
    "vcpkg.json",
];
const DEPENDENCY_ENDINGS: [&str; 8] = [
    "cabal", "csproj", "fsproj", "gemspec", "lock", "lockfile", "sbt", "vbproj",
];
/// Folders with copies of them.
const DEPENDENCY_FOLDERS: [&str; 6] = [
    "node_modules",
    "pods",
    "third-party",
    "third_party",
    "vendor",
    "vendored",
];

/// What an agent made of its topic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TidyChange {
    /// It found nothing worth a change, which is fine.
    Nothing,
    Small,
    TooLarge,
    Refused(RefusedTidyUp),
}

/// The first reason against it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefusedTidyUp {
    pub why: NoTidyUp,
    /// The file. It comes from the agent, so clean it before you show it.
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoTidyUp {
    /// A check finds less than before.
    WeakerCheck,
    /// A test that was there before is another one now, or something that it uses.
    Test,
    Dependency,
    /// Workflows, settings and scripts of the checks, and instructions for an AI.
    Settings,
    /// Nobody can tell what changed.
    Unreadable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterTidyUp {
    /// The run is over, without a pull request.
    End,
    GoOn,
    AskForLess,
    /// The work is thrown away.
    Drop,
}

impl TidyChange {
    /// `was_asked` says whether the agent was asked for less already.
    pub fn next(&self, was_asked: bool) -> AfterTidyUp {
        match self {
            Self::Nothing => AfterTidyUp::End,
            Self::Small => AfterTidyUp::GoOn,
            Self::TooLarge if !was_asked => AfterTidyUp::AskForLess,
            Self::TooLarge | Self::Refused(_) => AfterTidyUp::Drop,
        }
    }
}

/// Judges all changed files of a branch. `judged` is what the same files do to the checks.
///
/// It can take many seconds, so call it where nothing else waits.
pub fn judge(files: &[FilePair], judged: &Judged) -> TidyChange {
    let is_change = |file: &&FilePair| file.was != file.now || file.path_before() != file.path;
    let changed: Vec<&FilePair> = files.iter().filter(is_change).collect();
    if changed.is_empty() {
        return TidyChange::Nothing;
    }
    if let Some((why, path)) = no_tidy_up(files, &changed, judged) {
        let path = path.into();
        return TidyChange::Refused(RefusedTidyUp { why, path });
    }
    let by_hand = changed.into_iter().filter(|file| !is_generated(file));
    let by_hand: Vec<_> = by_hand.collect();
    if by_hand.len() > MOST_FILES {
        return TidyChange::TooLarge;
    }
    let mut lines: u32 = 0;
    for file in by_hand {
        // All of them can be read, so this one only took too long to compare.
        let more = lines_changed(file).unwrap_or(u32::MAX);
        lines = lines.saturating_add(more);
        if lines > MOST_LINES {
            return TidyChange::TooLarge;
        }
    }
    TidyChange::Small
}

/// To ask for less would not help with any of these, so they come before the size.
fn no_tidy_up<'a>(
    files: &'a [FilePair],
    changed: &[&'a FilePair],
    judged: &'a Judged,
) -> Option<(NoTidyUp, &'a str)> {
    let with = |is: fn(&str) -> bool| {
        let mut changed = changed.iter();
        let file = changed.find(|file| is(&file.path) || is(file.path_before()))?;
        Some(file.path.as_str())
    };
    let weaker = || Some(judged.weakened.first()?.path.as_str());
    // What makes a check weaker there is only a note.
    let generated = || {
        let mut changed = changed.iter().filter(|file| is_generated(file));
        let has_note = |file: &&&FilePair| judged.notes.iter().any(|it| it.path == file.path);
        Some(changed.find(has_note)?.path.as_str())
    };
    // A class or a file can have a mark that no test in it shows.
    let tagged = || {
        let mut notes = judged.notes.iter();
        let note = notes.find(|note| note.kind == NoteKind::TestTagged)?;
        Some(note.path.as_str())
    };
    let control = || Some(judged.controls.as_ref()?.files.first()?.path.as_str());
    let unreadable = || {
        let is_unreadable = |file: &&&FilePair| {
            let texts = [&file.was, &file.now];
            texts.into_iter().flatten().any(|text| !text.is_whole())
        };
        Some(changed.iter().find(is_unreadable)?.path.as_str())
    };
    let because = |why| move |path| (why, path);
    with(is_dependency)
        .map(because(NoTidyUp::Dependency))
        .or_else(|| with(controls_checks).map(because(NoTidyUp::Settings)))
        .or_else(|| {
            weaker()
                .or_else(generated)
                .map(because(NoTidyUp::WeakerCheck))
        })
        .or_else(|| control().map(because(NoTidyUp::Settings)))
        .or_else(|| {
            changes_old_tests(files)
                .or_else(tagged)
                .map(because(NoTidyUp::Test))
        })
        .or_else(|| unreadable().map(because(NoTidyUp::Unreadable)))
}

fn is_dependency(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let (folders, name) = lower.rsplit_once('/').unwrap_or(("", &lower));
    let is_in = |folder: &str| folders.split('/').any(|part| part == folder);
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
    is_manifest(path)
        || DEPENDENCIES.contains(&name)
        || DEPENDENCY_ENDINGS.contains(&ending)
        // Of Python. A folder with this name can also hold documents.
        || matches!(ending, "in" | "txt")
            && (name.contains("requirements") || is_in("requirements"))
        || DEPENDENCY_FOLDERS.into_iter().any(is_in)
}
