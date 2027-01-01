//! The copy of the login that one step gets.
//!
//! Nothing ever comes back from it: an agent can put anything there, such as the login of
//! somebody who would then get all that later agents send. So it can't be renewed in there
//! either, see [`super::renew`]. If another login counts meanwhile, the step gets that one.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::account::{self, Account};
use super::had;
use super::home::{ACCOUNT, Folders, HomeError, LOGIN, take_new_login};
use super::leak::{self, LoginValues};
use super::login::{self, tokens_in};
use super::plain::{self, is_passing};
use super::steps::{HOME, begin, tidy};
use crate::domain::work::WorkId;
use crate::files;
use crate::git::delete_folder;
use crate::pty::HomeLock;

/// The files beside the home of a step. The agent doesn't see them.
const LOCK: &str = "lock";
/// Names the work of the step.
const WORK: &str = "work";

/// The folder of one step. As long as somebody has its lock, nobody else touches it.
#[derive(Clone)]
pub(super) struct StepCopy {
    pub folders: Folders,
    folder: PathBuf,
    lock: HomeLock,
    pub work: WorkId,
    /// Whose login it has to be.
    account: Account,
    /// The login that counted when the step got its last one.
    pub counts: Vec<u8>,
    /// What the step got of each login, one after the other.
    pub given: Vec<String>,
}

impl StepCopy {
    /// Makes a home that has only the login. The values are those that no result may hold.
    pub fn new(folders: &Folders, work: WorkId) -> Result<(Self, LoginValues), HomeError> {
        let _all = folders.lock()?;
        take_new_login(folders)?;
        let account = account::check(folders)?;
        let counts = plain::read(&folders.login.join(LOGIN))?;
        let (login, access, logins) = part_of(&counts)?;
        tidy(folders)?;
        // Before the step has it.
        had::note(folders, &work, &logins)?;
        let (folder, lock) = begin(folders)?;
        let copy = Self {
            folders: folders.clone(),
            folder,
            lock,
            work,
            account,
            counts,
            given: vec![access],
        };
        let named = plain::read(&folders.account)?;
        let named = account::for_a_step(&named).ok_or(HomeError::OtherAccount)?;
        files::create(&copy.folder.join(WORK), work.0.to_string())?;
        files::create(&copy.home().join(ACCOUNT), named)?;
        files::create(&copy.home().join(LOGIN), login)?;
        Ok((copy, logins))
    }

    pub fn home(&self) -> PathBuf {
        self.folder.join(HOME)
    }

    pub fn lock(&self) -> HomeLock {
        self.lock.clone()
    }

    /// The login as the step has it now.
    pub fn now(&self) -> io::Result<Vec<u8>> {
        plain::read(&self.home().join(LOGIN))
    }

    /// Whether another login counts by now.
    pub fn is_outdated(&self) -> bool {
        plain::read(&self.folders.login.join(LOGIN)).is_ok_and(|counts| counts != self.counts)
    }

    /// Gives the step the login that counts now. `None` if that one is of another account: it
    /// would get what the step sends, and nobody has agreed to that for this step. Also `None`
    /// while somebody renews the login: that can take a minute, and nobody would look at the
    /// copy of the step meanwhile.
    pub fn hand_over(mut self) -> Result<Option<(Self, LoginValues)>, HomeError> {
        let Some(_all) = self.folders.try_lock()? else {
            return Ok(None);
        };
        let account = account::check(&self.folders)?;
        if !account.is_same_as(&self.account) {
            return Ok(None);
        }
        let counts = plain::read(&self.folders.login.join(LOGIN))?;
        let (login, access, logins) = part_of(&counts)?;
        had::note(&self.folders, &self.work, &logins)?;
        files::replace(&self.home().join(LOGIN), login)?;
        self.counts = counts;
        self.given.retain(|one| *one != access);
        self.given.push(access);
        Ok(Some((self, logins)))
    }

    /// Nothing of the step may run any more.
    pub fn delete(self) {
        delete(&self.folder);
    }
}

/// What a step gets of this login: the file, its access token, and what no result may hold.
fn part_of(counts: &[u8]) -> Result<(Vec<u8>, String, LoginValues), HomeError> {
    let login = login::for_a_step(counts).ok_or(HomeError::NoLogin)?;
    let access = login::access(&login).ok_or(HomeError::NoLogin)?;
    // One that can't be read could not be found in a result later, and the program can't use
    // it either.
    let logins = leak::in_use_of(&login).map_err(|_| HomeError::NoLogin)?;
    Ok((login, access, logins))
}

/// Notes what was in the login of a step that nobody ended, such as after a crash. The agent
/// can have changed it right before the end, and nobody saw it.
pub(super) fn note_left(folders: &Folders, folder: &Path) -> io::Result<()> {
    // Homes with a key have no such file. What they have was noted before the start.
    let work = match fs::read_to_string(folder.join(WORK)) {
        Err(error) if is_none(&error) => return Ok(()),
        work => work?,
    };
    let last = match plain::read(&folder.join(HOME).join(LOGIN)) {
        Err(error) if is_passing(&error) => return Err(error),
        last => last,
    };
    // Without the name of its work, the step has never begun. And an agent can leave something
    // that nobody can ever read.
    match (Uuid::parse_str(&work), last) {
        (Ok(work), Ok(last)) => had::note(folders, &WorkId(work), &tokens_in(&last)),
        _ => Ok(()),
    }
}

fn is_none(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

pub(super) fn lock_file(folder: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    let options = options.write(true).create(true).truncate(false);
    options.open(folder.join(LOCK))
}

/// What stays is tried again at the next start.
pub(super) fn delete(folder: &Path) {
    let result = match folder.symlink_metadata() {
        Ok(data) if data.is_dir() => delete_folder(folder),
        Ok(_) => fs::remove_file(folder),
        Err(error) => Err(error),
    };
    if let Err(error) = result {
        tracing::warn!("could not delete the home of a step: {}", error.kind());
    }
}

/// Tells one login from another, without holding it.
pub(super) fn digest(login: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    for byte in Sha256::digest(login) {
        let _ = write!(text, "{byte:02x}");
    }
    text
}
