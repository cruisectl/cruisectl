//! Whether a change is small, and whether it tidies up at all.
//!
//! Nobody can tell from the files that a program still does the same. So this only refuses
//! what surely isn't tidying up, and never says that the rest is fine: the checks and the
//! review come after it, as for a story.
//!
//! What it doesn't see:
//!
//! - New code next to old tests that changes what they do, such as a helper with the same
//!   name as an imported one.
//! - Helpers of tests in a file with other code, unless it is Rust.
//! - Whether a file can be run as a program.

use crate::domain::proof::lines_changed;
use crate::domain::weakened::{
    FilePair, Judged, changes_old_tests, controls_checks, is_generated, is_manifest,
};

/// How many lines may come and go, as GitHub counts them. A changed one counts twice.
pub const MOST_LINES: u32 = 200;
pub const MOST_FILES: usize = 10;

/// Files that name the dependencies or their versions, besides the manifests.
const DEPENDENCIES: [&str; 20] = [
    "bun.lockb",
    "conanfile.py",
    "conanfile.txt",
    "constraints.txt",
    "directory.packages.props",
    "gemfile",
    "go.sum",
    "go.work.sum",
    "libs.versions.toml",
    "mix.exs",
    "npm-shrinkwrap.json",
    "package-lock.json",
    "package.resolved",
    "package.swift",
    "packages.lock.json",
    "pipfile",
    "pnpm-lock.yaml",
    "podfile",
    "pubspec.yaml",
    "vcpkg.json",
];
const DEPENDENCY_ENDINGS: [&str; 6] = ["csproj", "fsproj", "gemspec", "lock", "lockfile", "vbproj"];
/// Folders with copies of them.
const DEPENDENCY_FOLDERS: [&str; 3] = ["node_modules", "third_party", "vendor"];

/// What an agent made of its topic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TidyChange {
    /// It found nothing worth a change, which is fine.
    Nothing,
    Small,
    TooLarge,
    Refused(Refused),
}

/// The first reason against it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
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
pub enum AfterChange {
    /// The run is over, without a pull request.
    End,
    GoOn,
    AskForLess,
    /// The work is thrown away.
    Drop,
}

impl TidyChange {
    /// `was_asked` says whether the agent was asked for less already.
    pub fn next(&self, was_asked: bool) -> AfterChange {
        match self {
            Self::Nothing => AfterChange::End,
            Self::Small => AfterChange::GoOn,
            Self::TooLarge if !was_asked => AfterChange::AskForLess,
            Self::TooLarge | Self::Refused(_) => AfterChange::Drop,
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
        return TidyChange::Refused(Refused { why, path });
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
        .or_else(|| weaker().map(because(NoTidyUp::WeakerCheck)))
        .or_else(|| control().map(because(NoTidyUp::Settings)))
        .or_else(|| changes_old_tests(files).map(because(NoTidyUp::Test)))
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
        || ending == "txt" && (name.starts_with("requirements") || is_in("requirements"))
        || DEPENDENCY_FOLDERS.into_iter().any(is_in)
}
