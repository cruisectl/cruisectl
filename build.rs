//! Names the commit that is built in `cruisectl --version`, so that a place in the code
//! that stands in a report about a problem can be found. Only builds for release look for it.

use std::env;
use std::fs::read_to_string;
use std::path::{Path, PathBuf};

/// For builds that have only the code, such as those of Nix.
const VARIABLE: &str = "CRUISECTL_COMMIT";
const SHORT: usize = 8;

fn main() {
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let variable = env::var(VARIABLE).ok();
    let is_release = env::var("PROFILE").is_ok_and(|profile| profile == "release");
    for line in lines(&version, &root, variable.as_deref(), is_release) {
        println!("{line}");
    }
}

/// What Cargo has to know.
pub fn lines(version: &str, root: &Path, variable: Option<&str>, is_release: bool) -> Vec<String> {
    let (commit, files) = commit(root, variable, is_release);
    let commit = commit.map_or_else(String::new, |commit| format!(" ({commit})"));
    let mut lines = vec![
        "cargo::rerun-if-changed=build.rs".into(),
        format!("cargo::rerun-if-env-changed={VARIABLE}"),
        format!("cargo::rustc-env=CRUISECTL_VERSION={version}{commit}"),
    ];
    let files = files.iter();
    lines.extend(files.map(|file| format!("cargo::rerun-if-changed={}", file.display())));
    lines
}

/// The commit in short, and the files that change with it. Only those that are there, since
/// Cargo would build again each time for the others.
pub fn commit(
    root: &Path,
    variable: Option<&str>,
    is_release: bool,
) -> (Option<String>, Vec<PathBuf>) {
    if let Some(commit) = variable.and_then(short) {
        return (Some(commit), vec![]);
    }
    // Whoever works on this would wait after each commit, until all of it is built again
    // only for the new name.
    if !is_release {
        return (None, vec![]);
    }
    let found = of_git(root).or_else(|| of_package(root));
    let (text, mut files) = found.unwrap_or_default();
    files.retain(|file| file.exists());
    (short(&text), files)
}

/// Nothing else gets into the program, whatever stands there.
fn short(commit: &str) -> Option<String> {
    let is_commit =
        (7..=40).contains(&commit.len()) && commit.bytes().all(|byte| byte.is_ascii_hexdigit());
    is_commit.then(|| commit[..commit.len().min(SHORT)].to_lowercase())
}

/// Only if the repo begins in this folder, because a repo around it is somebody else's. Git
/// itself may be missing or refuse the folder of another user, so this reads its files.
fn of_git(root: &Path) -> Option<(String, Vec<PathBuf>)> {
    let mut folder = root.join(".git");
    if let Ok(link) = read_to_string(&folder) {
        folder = root.join(link.strip_prefix("gitdir:")?.trim());
    }
    // A second folder of the same repo has only its own `HEAD`.
    let shared = read_to_string(folder.join("commondir"));
    let shared = shared.map_or_else(|_| folder.clone(), |path| folder.join(path.trim()));
    let head = folder.join("HEAD");
    let text = read_to_string(&head).ok()?;
    // The log gets a line with each commit, also while the branch has no file of its own.
    let mut files = vec![head, folder.join("logs/HEAD")];
    let Some(branch) = text.strip_prefix("ref:").map(str::trim) else {
        return Some((text.trim().into(), files));
    };
    let own = shared.join(branch);
    let packed = shared.join("packed-refs");
    let commit = read_to_string(&own).ok().or_else(|| {
        let all = read_to_string(&packed).ok()?;
        let mut lines = all.lines().filter_map(|line| line.split_once(' '));
        let (commit, _) = lines.find(|(_, name)| *name == branch)?;
        Some(commit.into())
    });
    // Without it, the next commit makes this file new, and first the folders to it.
    let is_there = |path: &&Path| path.exists();
    files.extend(own.ancestors().find(is_there).map(Path::to_path_buf));
    files.push(packed);
    Some((commit.unwrap_or_default().trim().into(), files))
}

/// Cargo writes this into a package, also whether its code differs from the commit.
fn of_package(root: &Path) -> Option<(String, Vec<PathBuf>)> {
    let file = root.join(".cargo_vcs_info.json");
    let text = read_to_string(&file).ok()?;
    let value = |name: &str| {
        let (_, rest) = text.split_once(&format!("\"{name}\""))?;
        let rest = rest.trim_start().strip_prefix(':')?.trim_start();
        rest.split([',', '}', '\n']).next().map(str::trim)
    };
    let commit = value("sha1").filter(|_| value("dirty") != Some("true"));
    let commit = commit.unwrap_or_default().trim_matches('"');
    Some((commit.into(), vec![file]))
}
