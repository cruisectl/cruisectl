//! What is left of the agents of programs that cruisectl no longer starts.

use std::fs;
use std::io;
use std::path::Path;

use super::copy::delete;
use super::had;
use super::home::Folders;
use super::steps;

/// What their folders are called.
const FORMER: [&str; 1] = ["gemini"];

/// Their logins may still be in what they made.
pub(super) fn homes(data_dir: &Path) -> impl Iterator<Item = Folders> {
    FORMER
        .into_iter()
        .map(|name| Folders::named(data_dir, name))
}

/// Deletes their logins and conversations, which nobody can use any more. What tells their
/// logins in a work stays. What can't be deleted holds nobody up, and is tried again.
pub(super) fn delete_left(data_dir: &Path) {
    for homes in homes(data_dir).filter(|homes| homes.all.is_dir()) {
        if let Err(error) = delete_in(&homes) {
            tracing::warn!("could not delete a former agent: {}", error.kind());
        }
    }
}

fn delete_in(homes: &Folders) -> io::Result<()> {
    let _all = homes.lock()?;
    if homes.steps.is_dir() {
        steps::tidy(homes)?;
        if homes.steps.read_dir()?.next().is_some() {
            // One still runs, although its engine has ended.
            return Ok(());
        }
    }
    if had::of_all(homes).is_err() {
        // Without the conversations, it would look as if no login had been there. Whoever pushes
        // hears about it.
        return Ok(());
    }
    let works = homes.works();
    for entry in homes.all.read_dir()? {
        let path = entry?.path();
        if path != works && !path.ends_with("lock") {
            delete(&path);
        }
    }
    if !works.is_dir() {
        return Ok(());
    }
    for work in works.read_dir()? {
        let work = work?;
        if !work.file_type()?.is_dir() {
            continue;
        }
        for conversation in fs::read_dir(work.path())? {
            let conversation = conversation?;
            if conversation.file_type()?.is_dir() {
                delete(&conversation.path());
            }
        }
    }
    Ok(())
}
