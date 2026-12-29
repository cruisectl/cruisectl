//! The pictures that an agent has made while it tried an app.
//!
//! They stay on this computer, since one can show data that is only good for tests, and they go
//! with the work. Code of the repo ran where they were made. So a file is kept only if it is
//! what its name says, and only the parts of it that make up the picture.

#[cfg(test)]
pub(super) mod tests;

use std::collections::HashMap;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::{fs, io};

use rustix::fs::{CWD, FileType, Mode, OFlags, fstat, openat};
use serde_json::Value;
use uuid::Uuid;

use crate::domain::work::WorkId;
use crate::engine::create::on_disk;
use crate::files;
use crate::paths::create_private_dir;

/// In the data folder.
const TRIALS: &str = "trials";
/// Of one trial.
const MOST: usize = 20;
/// In bytes, of each.
const LARGEST: usize = 5 * 1024 * 1024;
/// In pixels, of a side and of all. A small file can be a picture that fills the memory of
/// whatever shows it.
const LONGEST_SIDE: u32 = 32_767;
const MOST_PIXELS: u64 = 50_000_000;

const SIGN: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The parts of a picture that show something. Texts and dates in it are left out.
const PARTS: [&[u8]; 7] = [
    b"IHDR", b"PLTE", b"tRNS", b"gAMA", b"sRGB", b"IDAT", b"IEND",
];

/// Where they are kept.
pub struct Pictures {
    root: PathBuf,
}

/// What became of the pictures of one trial.
#[derive(Debug, Default, PartialEq, Eq)]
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
            Ok::<_, io::Error>(keep_all(&from, &folder, step, names))
        });
        let kept = kept
            .await
            .and_then(|kept| kept.map_err(|error| error.to_string()));
        kept.unwrap_or_else(|why| {
            tracing::warn!("the pictures of a trial could not be kept: {why}");
            Kept::default()
        })
    }

    /// For an answer that doesn't count.
    pub(super) async fn discard(&self, work: WorkId, kept: Kept) {
        let folder = self.folder_of(work);
        let dropped = on_disk(move || {
            let mut all = kept.names.values();
            all.try_for_each(|name| files::remove_if_there(&folder.join(name)))
        });
        warn(dropped.await);
    }

    /// Before the work itself goes. Later, nobody would know whose they are.
    pub(super) async fn forget(&self, work: WorkId) {
        let folder = self.folder_of(work);
        warn(on_disk(move || files::remove_folder_if_there(&folder)).await);
    }
}

fn warn(deleted: Result<io::Result<()>, String>) {
    let deleted = deleted.and_then(|deleted| deleted.map_err(|error| error.to_string()));
    if let Err(why) = deleted {
        tracing::warn!("the pictures of a trial could not be deleted: {why}");
    }
}

impl Kept {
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

fn keep_all(from: &Path, folder: &Path, step: Uuid, names: Vec<String>) -> Kept {
    let mut kept = HashMap::new();
    for name in names {
        if kept.len() == MOST {
            break;
        }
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
    Kept { names: kept }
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

/// The same picture without anything else that its file has. `None` if it is no PNG.
fn plain(file: &[u8]) -> Option<Vec<u8>> {
    let mut rest = file.strip_prefix(SIGN)?;
    let mut plain = SIGN.to_vec();
    let mut has_pixels = false;
    loop {
        let (length, more) = rest.split_first_chunk::<4>()?;
        let length = usize::try_from(u32::from_be_bytes(*length)).ok()?;
        let (kind, _) = more.split_first_chunk::<4>()?;
        // Each part ends with a sum of four bytes.
        let (part, next) = rest.split_at_checked(length.checked_add(12)?)?;
        let is_first = plain.len() == SIGN.len();
        if is_first != (kind == b"IHDR") || is_first && !has_good_size(&part[8..]) {
            return None;
        }
        if PARTS.contains(&kind.as_slice()) {
            plain.extend_from_slice(part);
        } else if kind[0].is_ascii_uppercase() {
            // Whoever doesn't know such a part can't show the picture.
            return None;
        }
        has_pixels |= kind == b"IDAT" && length > 0;
        if kind == b"IEND" {
            return has_pixels.then_some(plain);
        }
        rest = next;
    }
}

fn has_good_size(header: &[u8]) -> bool {
    let sides = header.split_first_chunk::<4>().and_then(|(width, rest)| {
        let (height, _) = rest.split_first_chunk::<4>()?;
        Some([*width, *height].map(u32::from_be_bytes))
    });
    // 13 bytes, and the sum.
    header.len() == 17
        && sides.is_some_and(|sides| {
            let [width, height] = sides.map(u64::from);
            sides.iter().all(|side| (1..=LONGEST_SIDE).contains(side))
                && width * height <= MOST_PIXELS
        })
}
