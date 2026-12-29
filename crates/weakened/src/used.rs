//! The files that control the checks in the base branch, and what they use.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashSet};

use toml::Spanned;
use toml::de::DeTable;

use super::controls::{controls_checks, has_commands, is_like_settings, is_manifest};
use super::difference::visible;
use super::links::Links;
use super::named::{Named, TOO_MANY};
use super::question::MAX_BYTES;
use super::reading::{extension, file_name, folders};
use super::tree::{Format, Node, has, read};
use super::{ControlFileNamer, Text};

const MAX_FILES: usize = 5000;
/// Larger texts aren't read, and those of more than [`MAX_BYTES`] only as they are,
/// not by their parts.
const MAX_TEXT: usize = 1 << 20;
const MAX_ALL_BYTES: usize = 1 << 24;
const NOT_READABLE: &str = "A file that controls the checks is no text or too large to read, so \
    every changed file counts.";
/// Too many of these are no text to ask each time. None of them names a file that the
/// checks use: pictures, fonts, films, archives and keys.
const NAMES_NOTHING: &str = "7z avif bmp bz2 ds_store eot gif gpg gz icns ico jar jpeg jpg mov mp3 mp4 otf \
    pdf png svg tar tgz tiff ttf webm webp woff woff2 xz zip zst";
/// Yarn writes them, and they are often larger than what is read.
const OF_YARN: &str = ".pnp.cjs .pnp.data.json .pnp.loader.mjs";

/// Parts of `package.json` that name the program itself, and not what checks it.
const OF_PACKAGE: &str = "bin browser exports files imports main module name types typings \
    typesVersions";
/// Files with one part for commands. The others are like settings.
const WITH_ONE_PART: &str = "composer.json deno.json deno.jsonc";
/// Python tools that run commands from `pyproject.toml`.
const RUNNERS: &str = "hatch invoke pdm poe pixi rye taskipy tox";

/// What the checks of the base branch use. It comes from [`WantedTexts`], so nobody
/// can take a base that wasn't read for one that uses nothing.
pub struct UsedByChecks {
    /// Folders with a manifest. `""` is the root.
    projects: HashSet<String>,
    named: Named,
    links: Links,
}

/// The texts of the base branch that say what the checks use. Give each path that is
/// [`Self::wanted`] to [`Self::read`], and then take what is [`Self::done`].
///
/// All of it comes from the base branch. Taken from the branch of the change, an
/// agent could hide a script by no longer naming it.
pub struct WantedTexts {
    used: UsedByChecks,
    /// Not given yet.
    missing: BTreeSet<String>,
    size: usize,
}

/// How many texts of the base branch nobody could read. The changed files can't be
/// judged then.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0} files of the base branch that control the checks were not read")]
pub struct NotRead(pub usize);

impl WantedTexts {
    /// `paths` are all files of the base branch, and `links` those of them that are
    /// links, each with the path that it leads to. `command` is what the user set for
    /// the tests.
    pub fn new(paths: Vec<String>, links: &[(String, String)], command: &str) -> Self {
        let folder = |path: &String| match path.rsplit_once('/') {
            Some((folder, _)) => folder.to_string(),
            None => String::new(),
        };
        let manifests = paths.iter().filter(|path| is_manifest(path));
        let mut used = UsedByChecks {
            projects: manifests.map(folder).chain([String::new()]).collect(),
            named: Named::default(),
            links: Links::new(links),
        };
        used.named.add("", command, true);
        let empty = used.links.without_text(&paths);
        let is_wanted = |path: &String| {
            // One that only looks like settings can lead to data on some computer.
            let is_data = || used.links.leads_out(path) && !used.is_named(path);
            used.is_known(path) && !empty.contains(path) && !is_data()
        };
        let wanted = paths.into_iter().filter(is_wanted);
        let mut missing: BTreeSet<_> = wanted.collect();
        if missing.len() > MAX_FILES {
            used.named.give_up(TOO_MANY);
            missing.clear();
        }
        Self {
            used,
            missing,
            size: 0,
        }
    }

    /// The paths of the texts that are still needed.
    pub fn wanted(&self) -> Vec<String> {
        self.missing.iter().cloned().collect()
    }

    /// Takes the text of a file that was wanted. For a link, take the text of the file
    /// that it leads to.
    pub fn read(&mut self, path: &str, text: &Text) {
        let names = self.used.links.names(path);
        let named = &mut self.used.named;
        if !self.missing.remove(path) || named.cut().is_some() {
            return;
        }
        let is_any = |is: fn(&str) -> bool| {
            let names = names.as_ref();
            names.is_none_or(|names| names.iter().any(|name| is(name)))
        };
        let has_commands = is_any(has_commands);
        let text = match text {
            Text::Whole(text) if text.len() <= MAX_TEXT => text,
            // A shell runs a script in any character set, and it could name any file.
            _ => {
                if is_any(can_name) {
                    named.give_up(NOT_READABLE);
                }
                return;
            }
        };
        self.size += text.len();
        if self.size > MAX_ALL_BYTES {
            named.give_up(TOO_MANY);
            return;
        }
        if has(WITH_ONE_PART, file_name(path)) {
            named.add(path, text, false);
        }
        let parts = (text.len() <= MAX_BYTES).then(|| parts(path, text));
        match parts.flatten() {
            Some(parts) => parts
                .iter()
                .for_each(|part| named.add(path, part, has_commands)),
            None => named.add(path, text, has_commands),
        }
    }

    /// An error if a text that was wanted was never given.
    pub fn done(self) -> Result<UsedByChecks, NotRead> {
        match self.missing.len() {
            _ if self.used.cut().is_some() => Ok(self.used),
            0 => Ok(self.used),
            missing => Err(NotRead(missing)),
        }
    }
}

impl UsedByChecks {
    /// By its own name, or by one that a link gives it.
    pub(super) fn controls(&self, path: &str) -> bool {
        self.is_build_script(path) || self.is_known(path)
    }

    /// Cargo runs it before the tests, and it can switch some of them off. What it names is no
    /// part of the checks, so nobody reads its text for that.
    pub(super) fn is_build_script(&self, path: &str) -> bool {
        let is_one = |name: &String| {
            let folder = name.rsplit_once('/').map_or("", |(folder, _)| folder);
            file_name(name) == "build.rs" && self.projects.contains(folder)
        };
        let names = self.links.names(path);
        names.is_some_and(|names| names.iter().any(is_one))
    }

    fn is_known(&self, path: &str) -> bool {
        let names = self.links.names(path);
        names.is_none_or(|names| names.iter().any(|name| self.has(name)))
    }

    fn has(&self, name: &str) -> bool {
        self.is_settings(name) || self.is_named(name)
    }

    /// Whether it looks like settings, next to a manifest.
    fn is_settings(&self, name: &str) -> bool {
        let folder = name.rsplit_once('/').map_or("", |(folder, _)| folder);
        self.projects.contains(folder) && is_like_settings(name)
    }

    /// Not only because it looks like settings.
    fn is_named(&self, name: &str) -> bool {
        controls_checks(name) || self.named.has(name)
    }

    /// Whether a file controls the checks by itself, and not only because something names it.
    pub(super) fn decides(&self, path: &str) -> bool {
        let is_known = |name: &String| {
            self.is_settings(name) || controls_checks(name) || Named::is_too_deep(name)
        };
        let names = self.links.names(path);
        names.is_none_or(|names| names.iter().any(is_known))
    }

    /// What names this file.
    pub(super) fn namer(&self, path: &str) -> Option<ControlFileNamer> {
        let names = self.links.names(path)?;
        let namer = names.iter().find_map(|name| self.named.namer_of(name))?;
        Some(match namer {
            "" => ControlFileNamer::TestCommand,
            path => ControlFileNamer::File(visible(path)),
        })
    }

    /// Why any file could control the checks, if there was too much to read.
    pub(super) fn cut(&self) -> Option<&'static str> {
        self.named.cut()
    }

    pub(super) fn patterns(&self) -> usize {
        self.named.patterns()
    }
}

/// Whether a file that nobody can read may name others that the checks use.
fn can_name(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let is_of_yarn = has(OF_YARN, file_name(&lower)) || folders(&lower).any(|it| it == ".yarn");
    !is_of_yarn && !has(NAMES_NOTHING, extension(&lower))
}

/// The texts in those parts of a file that can name what the checks use. `None`
/// if that is the whole file.
fn parts(path: &str, text: &str) -> Option<Vec<String>> {
    let format = match file_name(path) {
        "composer.json" | "deno.json" | "deno.jsonc" | "package.json" => Format::Json,
        "pyproject.toml" => return Some(tasks(text)),
        "Cargo.toml" => return without_package_lists(text),
        _ if path.contains(".github/workflows/") => Format::Yaml,
        _ => return None,
    };
    let Some(Node::Map(entries)) = read(text, format) else {
        return None;
    };
    let is_used = |key: &str| match file_name(path) {
        "composer.json" => key == "scripts",
        "deno.json" | "deno.jsonc" => key == "tasks",
        "package.json" => !has(OF_PACKAGE, key),
        _ => key != "on",
    };
    let used = entries.iter().filter(|(key, _)| is_used(key));
    Some(texts(
        used.map(|(key, node)| (key.as_str(), node)).collect(),
    ))
}

/// All of a `Cargo.toml` but the lists of what gets published, which can name each file.
fn without_package_lists(text: &str) -> Option<Vec<String>> {
    let table = DeTable::parse(text).ok()?;
    let table = table.get_ref();
    let shared = part(table, "workspace").and_then(|all| part(all, "package"));
    let packages = [part(table, "package"), shared];
    let lists = packages.iter().flatten().flat_map(|package| {
        let lists = ["exclude", "include"].map(|key| package.get(key));
        lists.into_iter().flatten().map(Spanned::span)
    });
    let mut lists: Vec<_> = lists.collect();
    lists.sort_unstable_by_key(|list| Reverse(list.start));
    let mut text = text.to_string();
    for list in lists {
        text.replace_range(list, "");
    }
    // A comment runs nothing, and above such a list it often tells of a file in it.
    let is_comment = |line: &&str| {
        let line = line.trim_start();
        line.starts_with('#') && !line.starts_with("#!")
    };
    let lines: Vec<_> = text.lines().filter(|line| !is_comment(line)).collect();
    Some(vec![lines.join("\n")])
}

fn part<'t, 's>(table: &'t DeTable<'s>, key: &str) -> Option<&'t DeTable<'s>> {
    table.get(key)?.get_ref().as_table()
}

/// The commands in the settings of Python tools that run some.
fn tasks(text: &str) -> Vec<String> {
    let find = |node: Node, name: &str| match node {
        Node::Map(entries) => entries.into_iter().find(|(key, _)| key == name),
        _ => None,
    };
    let tool = read(text, Format::Toml).and_then(|node| find(node, "tool"));
    let Some((_, Node::Map(tools))) = tool else {
        return Vec::new();
    };
    let tools = tools.iter().filter(|(name, _)| has(RUNNERS, name));
    texts(tools.map(|(name, node)| (name.as_str(), node)).collect())
}

/// Each text with its key, as `uses` says that it is a folder.
fn texts<'n>(mut nodes: Vec<(&'n str, &'n Node)>) -> Vec<String> {
    let mut texts = Vec::new();
    while let Some((key, node)) = nodes.pop() {
        match node {
            Node::Text(text) | Node::Plain(text) => texts.push(format!("{key}: {text}")),
            Node::List(list) => nodes.extend(list.iter().map(|node| (key, node))),
            Node::Map(entries) => {
                nodes.extend(entries.iter().map(|(key, node)| (key.as_str(), node)));
            }
        }
    }
    texts
}
