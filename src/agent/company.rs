//! What a company says about the programs of agents on this computer. It counts more than
//! our settings, so it can allow what we forbid, or start programs beside the agent.
//!
//! The files are read here, because the programs already do much of what they say when
//! they are only asked about them. So all that isn't known to be harmless stops the
//! agent.

use std::ffi::OsString;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Map, Value};
use tokio::task::spawn_blocking;

use super::agents::{Agent, agent_of};
use super::{Runner, plain};
use crate::ai::{PROFILES, Program};
use crate::clean::clean;

/// Where all of them have their folders, apart from those that have another place on macOS.
pub const PLACE: &str = "/etc";

/// Where the folders are, and on macOS the profiles of a company.
pub(super) fn places(is_macos: bool) -> (PathBuf, Option<PathBuf>) {
    if is_macos {
        ("/Library/Application Support".into(), Some(PROFILES.into()))
    } else {
        (PLACE.into(), None)
    }
}

/// Where one of the programs has its settings of a company, and what of it is harmless.
pub(crate) struct Company {
    pub folder: &'static str,
    /// `None` if we don't know its places there, so no agent starts with it.
    pub on_macos: Option<OnMacos>,
    /// The files with settings.
    pub files: &'static [&'static str],
    /// A folder with more files of settings.
    pub more_files: Option<&'static str>,
    /// Other files that can't allow or start anything.
    pub harmless_files: &'static [&'static str],
    /// Files that keep our agents from working at all.
    pub unfit_files: &'static [&'static str],
    /// The program puts something else in the place of what begins with these.
    pub placeholders: &'static [&'static str],
    /// Why this setting stops an agent, if it does.
    pub stop: fn(&str, &Value) -> Option<Stop>,
}

/// Where a program looks on macOS.
pub(crate) struct OnMacos {
    pub folder: &'static str,
    /// The profile with the same settings as the files.
    pub profile: &'static str,
}

/// A setting that stops an agent, with its whole name.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    /// It can allow or start more than ours do.
    More(String),
    /// Our agents don't work with it.
    Unfit(String),
}

/// What stops a program, with the file it is in.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// Without a setting, it is the whole file.
    More(Option<String>, PathBuf),
    Unfit(Option<String>, PathBuf),
    Unread(PathBuf),
}

impl Runner {
    pub(super) fn company_folder(&self, program: Program) -> PathBuf {
        let company = agent_of(program).map(Agent::company);
        let folder = company.map(|company| match &company.on_macos {
            Some(on_macos) if self.profiles.is_some() => on_macos.folder,
            _ => company.folder,
        });
        self.company.join(folder.unwrap_or_default())
    }

    /// All that an agent may read of what a company has set for this program, or why nobody
    /// knows it. The look at the disk is left to the caller.
    pub(super) fn company_reads(
        &self,
        program: Program,
    ) -> impl FnOnce() -> Result<Vec<PathBuf>, String> + Send + use<> {
        let folder = self.company_folder(program);
        let profiles = self.company_profiles(program);
        move || {
            let mut reads = vec![folder];
            // Without one of them, the agent wouldn't keep to what the company forbids.
            if let Some((place, name)) = profiles? {
                reads.extend(profiles_in(&place, name).map_err(|path| unread(program, &path))?);
            }
            Ok(reads)
        }
    }

    /// Where the profiles are, and the name of those for this program. The error says that
    /// nobody knows it.
    fn company_profiles(
        &self,
        program: Program,
    ) -> Result<Option<(PathBuf, &'static str)>, String> {
        let company = agent_of(program).ok().map(Agent::company);
        let (Some(place), Some(company)) = (&self.profiles, company) else {
            return Ok(None);
        };
        let on_macos = company.on_macos.as_ref().ok_or_else(|| unknown(program))?;
        Ok(Some((place.clone(), on_macos.profile)))
    }

    /// Why no agent may start with what a company has set for this program.
    pub(super) async fn why_company_stops(&self, program: Program) -> Option<String> {
        let company = agent_of(program).ok()?.company();
        let folder = self.company_folder(program);
        let looked = folder.clone();
        let profiles = match self.company_profiles(program) {
            Ok(profiles) => profiles,
            Err(why) => return Some(why),
        };
        let looking = spawn_blocking(move || {
            let of_profiles = || {
                let (place, name) = profiles.as_ref()?;
                look_into_profiles(company, place, name)
            };
            // A link can change, so the words about it belong to the look.
            let found = look(company, &looked).or_else(of_profiles)?;
            Some(words(program, &found))
        });
        looking
            .await
            .unwrap_or_else(|_| Some(unread(program, &folder)))
    }

    /// All that a company has set for this program, or why nobody knows it. It doesn't look
    /// whether an agent may start with that.
    pub(super) async fn settings_of_company(
        &self,
        program: Program,
    ) -> Result<Vec<Map<String, Value>>, String> {
        let Ok(company) = agent_of(program).map(Agent::company) else {
            return Ok(Vec::new());
        };
        let folder = self.company_folder(program);
        let looked = folder.clone();
        let profiles = self.company_profiles(program)?;
        let read = move || {
            let mut paths: Vec<_> = company.files.iter().map(|name| looked.join(name)).collect();
            if let Some((place, name)) = profiles {
                paths.extend(profiles_in(&place, name).map_err(|path| unread(program, &path))?);
            }
            let all = paths.into_iter().filter_map(|path| match text_of(&path) {
                Err(error) if error.kind() == ErrorKind::NotFound => None,
                text => {
                    let text = text.ok().and_then(|text| String::from_utf8(text).ok());
                    let settings = text.and_then(|text| settings(&path, &text));
                    Some(settings.ok_or_else(|| unread(program, &path)))
                }
            });
            all.collect()
        };
        let reading = spawn_blocking(read).await;
        reading.unwrap_or_else(|_| Err(unread(program, &folder)))
    }
}

fn words(program: Program, found: &Found) -> String {
    match found {
        Found::More(setting, path) => more(program, setting.as_deref(), path),
        Found::Unfit(setting, path) => unfit(program, setting.as_deref(), path),
        Found::Unread(path) => unread(program, path),
    }
}

/// The first thing in this folder that stops the program.
pub(crate) fn look(company: &Company, folder: &Path) -> Option<Found> {
    let names = match names(folder) {
        Ok(names) => names,
        // A link that leads nowhere right now, such as to a share, isn't "no settings".
        Err(error) if error.kind() == ErrorKind::NotFound && !folder.is_symlink() => return None,
        Err(_) => return Some(Found::Unread(folder.into())),
    };
    names.into_iter().find_map(|name| {
        let path = folder.join(&name);
        let is_one_of = |files: &[&str]| files.iter().any(|file| name == *file);
        if is_one_of(company.files) {
            look_into(company, &path)
        } else if company.more_files.is_some_and(|folder| name == folder) {
            look_into_all(company, &path)
        } else if is_one_of(company.harmless_files) {
            None
        } else if is_one_of(company.unfit_files) {
            Some(Found::Unfit(None, path))
        } else {
            Some(Found::More(None, path))
        }
    })
}

/// All files in this folder that the program reads.
fn look_into_all(company: &Company, folder: &Path) -> Option<Found> {
    // Our look would follow a link here, but the agent often can't.
    let names = match names(folder) {
        Ok(names) if !folder.is_symlink() => names,
        _ => return Some(Found::Unread(folder.into())),
    };
    let is_read = |name: &OsString| {
        let name = name.as_encoded_bytes();
        name.ends_with(b".json") && !name.starts_with(b".")
    };
    let mut paths = names.into_iter().filter(is_read);
    paths.find_map(|name| look_into(company, &folder.join(name)))
}

fn look_into_profiles(company: &Company, place: &Path, name: &str) -> Option<Found> {
    match profiles_in(place, name) {
        Ok(files) => files.iter().find_map(|file| look_into(company, file)),
        Err(path) => Some(Found::Unread(path)),
    }
}

/// The profiles with this name, for all users and for each one. The error is the path that
/// can't be read.
fn profiles_in(place: &Path, name: &str) -> Result<Vec<PathBuf>, PathBuf> {
    let users = match names(place) {
        Ok(names) => names,
        Err(error) if error.kind() == ErrorKind::NotFound && !place.is_symlink() => {
            return Ok(Vec::new());
        }
        Err(_) => return Err(place.into()),
    };
    let users = users.iter().map(|user| place.join(user));
    let folders = [place.to_path_buf()]
        .into_iter()
        .chain(users.filter(|user| user.is_dir()));
    let mut files = Vec::new();
    for folder in folders {
        let file = folder.join(name);
        match file.symlink_metadata() {
            Ok(_) => files.push(file),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => return Err(file),
        }
    }
    Ok(files)
}

fn names(folder: &Path) -> io::Result<Vec<OsString>> {
    let entries = fs::read_dir(folder)?;
    let names = entries.map(|entry| entry.map(|entry| entry.file_name()));
    let mut names = names.collect::<io::Result<Vec<_>>>()?;
    names.sort_unstable();
    Ok(names)
}

fn look_into(company: &Company, path: &Path) -> Option<Found> {
    let unread = || Some(Found::Unread(path.into()));
    let Some(Ok(text)) = text_of(path).ok().map(String::from_utf8) else {
        return unread();
    };
    let mut placeholders = company.placeholders.iter();
    if let Some(found) = placeholders.find(|placeholder| text.contains(*placeholder)) {
        return Some(Found::More(Some((*found).into()), path.into()));
    }
    let Some(settings) = settings(path, &text) else {
        return unread();
    };
    let mut settings = settings.iter();
    match settings.find_map(|(key, value)| (company.stop)(key, value))? {
        Stop::More(name) => Some(Found::More(Some(name), path.into())),
        Stop::Unfit(name) => Some(Found::Unfit(Some(name), path.into())),
    }
}

/// A profile is given back as JSON.
fn text_of(path: &Path) -> io::Result<Vec<u8>> {
    if path.extension().is_some_and(|kind| kind == "plist") {
        profile(path)
    } else {
        plain::read(path)
    }
}

/// A profile as JSON. macOS keeps them in a format of its own.
fn profile(path: &Path) -> io::Result<Vec<u8>> {
    let mut command = Command::new("/usr/bin/plutil");
    command
        .args(["-convert", "json", "-o", "-", "-"])
        .env_clear();
    command.stdin(plain::open(path)?).stderr(Stdio::null());
    // Without this program, the profile is there all the same.
    let output = command.output().map_err(io::Error::other)?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(ErrorKind::InvalidData.into())
    }
}

fn settings(path: &Path, text: &str) -> Option<Map<String, Value>> {
    if path.extension().is_some_and(|kind| kind == "toml") {
        toml::from_str(text).ok()
    } else {
        // Comments aren't understood here, so a file with them isn't read either.
        serde_json::from_str(text).ok()
    }
}

/// All that helps, since the user often can't change these files.
const ADVICE: &str = "Choose another AI program, or ask whoever manages this computer.";

fn more(program: Program, setting: Option<&str>, path: &Path) -> String {
    let (program, what) = (program.name(), what(setting, path));
    format!(
        "Your company has settings for {program} on this computer, and {what} can allow more than \
         cruisectl does. So no agent starts with it. {ADVICE}"
    )
}

fn unfit(program: Program, setting: Option<&str>, path: &Path) -> String {
    let (program, what) = (program.name(), what(setting, path));
    format!(
        "Your company has settings for {program} on this computer, and agents of cruisectl can't \
         work with {what}. So none starts. {ADVICE}"
    )
}

fn unknown(program: Program) -> String {
    let program = program.name();
    format!(
        "cruisectl can't look yet at what a company has set for {program} on macOS, so no agent \
         starts with it. Choose another AI program."
    )
}

fn unread(program: Program, path: &Path) -> String {
    let why = if path.is_symlink() {
        "is a link, which an agent often can't follow. So no agent starts with it."
    } else {
        "can't be read. Nobody knows what it allows, so no agent starts with it."
    };
    let (program, path) = (program.name(), what(None, path));
    format!("Your company has settings for {program} on this computer, but {path} {why} {ADVICE}")
}

fn what(setting: Option<&str>, path: &Path) -> String {
    let path = clean(&path.display().to_string());
    setting.map_or_else(
        || path.clone(),
        |name| format!("{:?} in {path}", clean(name)),
    )
}
