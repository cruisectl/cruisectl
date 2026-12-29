//! The pictures that an agent has made while it tried an app.
//!
//! They stay on this computer, since one can show data that is only good for tests, and they go
//! with the work. Code of the repo ran where they were made. So a file is kept only if it is
//! what its name says, and only the parts of it that make up the picture.

mod png;
#[cfg(test)]
pub(super) mod tests;

use std::collections::HashMap;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::{fs, io};

use rustix::fs::{CWD, FileType, Mode, OFlags, fstat, openat};
use serde_json::Value;
use uuid::Uuid;

use self::png::plain;
use crate::domain::work::WorkId;
use crate::engine::create::on_disk;
use crate::files;
use crate::paths::create_private_dir;

/// In the data folder.
const TRIALS: &str = "trials";
/// Of one trial. More are not even looked at, or a long answer could keep the disk busy.
const MOST: usize = 20;
/// In bytes, of each.
const LARGEST: usize = 5 * 1024 * 1024;
/// Where they are kept.
#[derive(Clone)]
pub struct Pictures {
    root: PathBuf,
}

/// What became of the pictures of one trial.
///
/// It has no `Debug`, because the names are words of the agent.
#[derive(Default)]
pub(super) struct Kept {
    /// By the names that the agent gave them.
    names: HashMap<String, String>,
}

impl Pictures {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join(TRIALS),
        }
    }

    pub(super) fn folder_of(&self, work: WorkId) -> PathBuf {
        self.root.join(work.0.to_string())
    }

    /// Where this picture is, to be opened by a program of the user. The name comes from a note, so
    /// it is looked at again.
    pub(super) async fn path_of(&self, work: WorkId, name: &str) -> Option<PathBuf> {
        let (folder, name) = (self.folder_of(work), name.to_owned());
        let is_png = |name: &str| Path::new(name).extension().is_some_and(|it| it == "png");
        let look = on_disk(move || {
            let picture = read(&folder, &name).filter(|_| is_png(&name))?;
            // As we have written it. The program could take anything else for something else.
            let is_ours = plain(&picture).is_some_and(|plain| plain == picture);
            is_ours.then(|| folder.join(name))
        });
        look.await.ok()?
    }

    /// Lets an agent see the pictures of the comments in its order: copies in its temporary
    /// folder, so that it can change none of ours. One that isn't there any more is `null` then.
    pub(super) async fn show(&self, work: WorkId, step: Uuid, temp: &Path, order: &mut Value) {
        let comments = order.get_mut("comments").and_then(Value::as_array_mut);
        let mut pictures: Vec<&mut Value> = comments
            .into_iter()
            .flatten()
            .filter_map(|one| one.get_mut("picture"))
            .collect();
        let names = pictures.iter().map(|picture| picture.as_str());
        let names: Vec<String> = names.map(|name| name.unwrap_or_default().into()).collect();
        if names.is_empty() {
            return;
        }
        let from = self.folder_of(work);
        // Nobody who was in this folder before can know the name and put a link there.
        let folder = temp.join(format!("pictures-{step}"));
        let count = names.len();
        let shown = on_disk(move || {
            fs::DirBuilder::new().mode(0o700).create(&folder)?;
            let copy = |name: String| {
                let picture = read(&from, &name)?;
                let copy = folder.join(&name);
                files::replace(&copy, picture).ok()?;
                Some(copy.to_string_lossy().into_owned())
            };
            Ok::<_, io::Error>(names.into_iter().map(copy).collect::<Vec<_>>())
        });
        let shown = shown.await;
        let shown = shown.and_then(|shown| shown.map_err(|error| error.to_string()));
        let shown = shown.unwrap_or_else(|why| {
            tracing::warn!("an agent can't see the pictures of a trial: {why}");
            vec![None; count]
        });
        for (picture, shown) in pictures.iter_mut().zip(shown) {
            **picture = shown.into();
        }
    }

    /// Keeps those that the answer names, from this folder of the agent. No program of the agent
    /// may run any more.
    pub(super) async fn keep(
        &self,
        work: WorkId,
        step: Uuid,
        from: PathBuf,
        answer: &Value,
    ) -> Kept {
        let names = named(answer);
        if names.is_empty() {
            return Kept::default();
        }
        let (root, folder) = (self.root.clone(), self.folder_of(work));
        let kept = on_disk(move || {
            create_private_dir(&root)?;
            create_private_dir(&folder)?;
            Ok::<_, io::Error>(keep_all(&from, folder, step, names))
        });
        let kept = kept
            .await
            .and_then(|kept| kept.map_err(|error| error.to_string()));
        match kept {
            Ok(kept) => kept.taken(),
            Err(why) => {
                tracing::warn!("the pictures of a trial could not be kept: {why}");
                Kept::default()
            }
        }
    }

    /// For an answer that doesn't count.
    pub(super) async fn discard(&self, work: WorkId, kept: Kept) {
        let folder = self.folder_of(work);
        warn(on_disk(move || kept.delete(&folder)).await);
    }

    /// Before the work itself goes. If it fails, the work has to stay: later, nobody would know
    /// whose they are.
    pub(super) async fn forget(&self, work: WorkId) -> Result<(), String> {
        let folder = self.folder_of(work);
        let gone = on_disk(move || files::remove_folder_if_there(&folder)).await?;
        gone.map_err(|error| error.to_string())
    }

    /// To find out whether a file is one of them. It blocks.
    pub fn of(&self, work: WorkId) -> io::Result<KnownPictures> {
        KnownPictures::in_folder(&self.folder_of(work))
    }

    /// Those of all works that nobody has deleted yet, for a branch on which agents of several
    /// can have worked. It blocks. An error comes with the place that can't be read.
    pub fn of_all(&self) -> Result<KnownPictures, (PathBuf, io::Error)> {
        let folders = all_in(&self.root).map_err(|error| (self.root.clone(), error))?;
        let mut all = KnownPictures::default();
        for folder in folders {
            match KnownPictures::in_folder(&folder) {
                Ok(known) => all.0.extend(known.0),
                Err(error) => return Err((folder, error)),
            }
        }
        Ok(all)
    }
}

/// Nothing if there is no such folder.
fn all_in(folder: &Path) -> io::Result<Vec<PathBuf>> {
    match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        entries => entries?.map(|entry| Ok(entry?.path())).collect(),
    }
}

/// The pictures of one work or more, by their size in bytes.
#[derive(Clone, Default)]
pub struct KnownPictures(Vec<(u64, PathBuf)>);

impl KnownPictures {
    fn in_folder(folder: &Path) -> io::Result<Self> {
        let mut all = Vec::new();
        for path in all_in(folder)? {
            // If the engine ends while it writes one, half of it can stay under another name.
            if path.extension().is_some_and(|kind| kind == "png") {
                all.push((fs::symlink_metadata(&path)?.len(), path));
            }
        }
        // An empty one would be the same as each empty text.
        all.retain(|(size, _)| *size > 0);
        Ok(Self(all))
    }

    /// Whether this is what one of them has, byte for byte. One that can't be read any more
    /// counts as the same.
    pub fn have(&self, file: &[u8]) -> bool {
        let of_size = self.0.iter().filter(|(size, _)| *size == file.len() as u64);
        let mut of_size = of_size.map(|(_, path)| path);
        of_size.any(|path| fs::read(path).map_or(true, |picture| picture == file))
    }
}

fn warn(deleted: Result<io::Result<()>, String>) {
    let deleted = deleted.and_then(|deleted| deleted.map_err(|error| error.to_string()));
    if let Err(why) = deleted {
        tracing::warn!("the pictures of a trial could not be deleted: {why}");
    }
}

impl Kept {
    fn delete(&self, folder: &Path) -> io::Result<()> {
        let mut all = self.names.values();
        all.try_for_each(|name| files::remove_if_there(&folder.join(name)))
    }

    /// The answer with the names that they have now, and how many are missing.
    pub fn put_into(&self, mut answer: Value) -> (Value, usize) {
        let mut missing = 0;
        let findings = answer.get_mut("findings").and_then(Value::as_array_mut);
        for finding in findings.into_iter().flatten() {
            let Some(picture) = finding.get_mut("picture") else {
                continue;
            };
            let Some(name) = picture.as_str() else {
                continue;
            };
            let kept = self.names.get(name).cloned();
            missing += usize::from(kept.is_none());
            *picture = kept.into();
        }
        (answer, missing)
    }
}

/// Each name once, in the order of the findings.
fn named(answer: &Value) -> Vec<String> {
    let findings = answer["findings"].as_array().into_iter().flatten();
    let mut names: Vec<String> = Vec::new();
    for name in findings.filter_map(|finding| finding["picture"].as_str()) {
        if !names.iter().any(|known| known == name) {
            names.push(name.into());
        }
    }
    names
}

/// Those that nobody has taken yet. They are deleted if nobody does, such as after a disk was
/// so slow that the answer went on without them.
struct Untaken {
    folder: PathBuf,
    kept: Kept,
}

impl Untaken {
    fn taken(mut self) -> Kept {
        std::mem::take(&mut self.kept)
    }
}

impl Drop for Untaken {
    fn drop(&mut self) {
        warn(Ok(self.kept.delete(&self.folder)));
    }
}

fn keep_all(from: &Path, folder: PathBuf, step: Uuid, names: Vec<String>) -> Untaken {
    let mut kept = HashMap::new();
    for name in names.into_iter().take(MOST) {
        let Some(picture) = read(from, &name).as_deref().and_then(plain) else {
            continue;
        };
        let new = format!("{step}-{}.png", kept.len() + 1);
        match files::replace(&folder.join(&new), picture) {
            Ok(()) => {
                kept.insert(name, new);
            }
            Err(error) => tracing::warn!("a picture of a trial could not be kept: {error}"),
        }
    }
    Untaken {
        folder,
        kept: Kept { names: kept },
    }
}

/// Only a file that lies directly in this folder. Neither may be a link: the app or the agent
/// could have put one there that leads to something of the user.
fn read(folder: &Path, name: &str) -> Option<Vec<u8>> {
    if name.contains('/') {
        return None;
    }
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let folder = openat(CWD, folder, flags | OFlags::DIRECTORY, Mode::empty()).ok()?;
    let file = openat(&folder, name, flags | OFlags::NONBLOCK, Mode::empty()).ok()?;
    let data = fstat(&file).ok()?;
    if FileType::from_raw_mode(data.st_mode) != FileType::RegularFile {
        return None;
    }
    let mut picture = Vec::new();
    let most = u64::try_from(LARGEST).ok()?;
    let mut file = io::Read::take(fs::File::from(file), most + 1);
    io::Read::read_to_end(&mut file, &mut picture).ok()?;
    (picture.len() <= LARGEST).then_some(picture)
}
