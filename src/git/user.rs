//! The settings of the user, for calls that need the user's login and for what is in a commit.

use std::ffi::OsString;
use std::path::Path;

use super::call::{Call, Settings};
use super::error::GitError;
use super::files::on_disk;
use super::program::Git;
use super::repo::{RepoSettings, git_folder};
use super::trash::Trashed;
use super::work_folder::{WorkFolder, WorkFolders};
use crate::files::was_never_there;

/// Everything from the user's and the system's files, as Git would see it in
/// the user's own repo: which file counts can depend on where the repo is and
/// on its address.
pub(super) struct UserSettings(Vec<(String, String)>);

impl UserSettings {
    /// `repo` is the Git folder of the user's repo, `store` ours.
    pub async fn read(git: &Git, repo: &Path, store: &Path) -> Result<Self, GitError> {
        // With the store in the place of the shared folder, no setting of the repo itself is
        // in it.
        let call = list(repo).with("GIT_COMMON_DIR", store);
        Ok(Self::among(&git.ask(&call).await?, &["global", "system"]))
    }

    /// Those of the answer to [`list`] that are from such a file.
    fn among(answer: &[u8], scopes: &[&str]) -> Self {
        let mut parts = answer.split(|byte| *byte == 0);
        let mut settings = Vec::new();
        while let (Some(scope), Some(entry)) = (parts.next(), parts.next()) {
            let entry = String::from_utf8_lossy(entry);
            // A name without a value means yes.
            let (name, value) = entry.split_once('\n').unwrap_or((&entry, "true"));
            // Files that are included were read already.
            let includes = name == "include.path" || name.starts_with("includeif.");
            if scopes.iter().any(|known| known.as_bytes() == scope) && !includes {
                settings.push((name.to_string(), value.to_string()));
            }
        }
        Self(settings)
    }

    /// The last one counts, as in Git.
    pub fn get(&self, name: &str) -> Option<&str> {
        let mut settings = self.0.iter().rev();
        let setting = settings.find(|(known, _)| known == name);
        setting.map(|(_, value)| value.as_str())
    }

    /// The call with these settings, and with nobody who could be asked.
    pub fn add_to(&self, mut call: Call, has_own_ssh: bool) -> Call {
        if !has_own_ssh && self.get("core.sshcommand").is_none() {
            call = call.with("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
        }
        call = call.with("GIT_CONFIG_COUNT", self.0.len().to_string());
        for (index, (name, value)) in self.0.iter().enumerate() {
            call = call
                .with(format!("GIT_CONFIG_KEY_{index}"), OsString::from(name))
                .with(format!("GIT_CONFIG_VALUE_{index}"), OsString::from(value));
        }
        call
    }
}

/// Which key and which program sign, with what Git takes without a setting. Those that only
/// matter for checking a signature aren't here.
const SIGNING: [(&str, Option<&str>); 7] = [
    ("user.signingkey", None),
    ("gpg.format", Some("openpgp")),
    ("gpg.program", None),
    ("gpg.openpgp.program", None),
    ("gpg.x509.program", None),
    ("gpg.ssh.program", None),
    ("gpg.ssh.defaultkeycommand", None),
];

/// Whom a commit names. The user can set these for one story, in its work folder.
const WHO: [&str; 6] = [
    "user.name",
    "user.email",
    "author.name",
    "author.email",
    "committer.name",
    "committer.email",
];

impl RepoSettings {
    /// Those of a work folder in the trash. If it has none any more, nothing is set there.
    pub async fn of_trashed(git: &Git, last: &Trashed) -> Result<Self, GitError> {
        let data = last.path.join(".git");
        let config = data.join("config");
        if on_disk(move || Ok(was_never_there(&config))).await? {
            return Ok(Self::default());
        }
        Self::read(git, &data).await
    }
}

impl WorkFolders {
    /// For a folder that isn't in its place yet: whom the last one of the same branch named in
    /// commits, and which key it had. The user has set that for the story, and doesn't see that
    /// its folder is a new one. Without it, others would see the general address.
    ///
    /// Nothing else is taken over, since only these count for our commits.
    pub(super) async fn take_over_names(
        &self,
        last: Option<Trashed>,
        new: &WorkFolder,
    ) -> Result<(), GitError> {
        let git = &self.store.git;
        let before = match &self.apart {
            Some(apart) => {
                let others = Self::new(self.store.clone().with_work_in(&apart.from));
                others.names_of(&new.branch).await?
            }
            None => self.names_in(last).await?,
        };
        let config = new.data().join("config");
        for name in WHO.into_iter().chain(SIGNING.map(|(name, _)| name)) {
            if let Some(value) = before.get(name) {
                // Git knows best how to write a value that it can read again.
                let call = Call::new(Settings::Ours, ["config", "--file"]);
                git.ask(&call.path(&config).path(name).path(value)).await?;
            }
        }
        Ok(())
    }

    /// For a folder apart from these: what the user has set for this branch, which is the only
    /// place where they see it.
    async fn names_of(&self, branch: &str) -> Result<RepoSettings, GitError> {
        if let Some(folder) = self.find(branch).await? {
            return RepoSettings::read(&self.store.git, &folder.data()).await;
        }
        let last = self.all_in("trash").await?.last_of(branch)?;
        self.names_in(last).await
    }

    async fn names_in(&self, last: Option<Trashed>) -> Result<RepoSettings, GitError> {
        match last {
            Some(last) => RepoSettings::of_trashed(&self.store.git, &last).await,
            None => Ok(RepoSettings::default()),
        }
    }
}

/// Reads all settings that Git would use with this Git folder. It runs nothing for that.
fn list(folder: &Path) -> Call {
    let words = ["config", "--list", "--show-scope", "-z"];
    Call::new(Settings::Users, words).with("GIT_DIR", folder)
}

/// What Git itself would use for a commit in the folder of the user's repo.
///
/// Of the settings of the repo itself only names, addresses and the wish for a signature count.
/// They never name a program, and never a key, see [`Self::has_own_key`].
pub(super) struct InRepo {
    general: UserSettings,
    own: UserSettings,
}

impl InRepo {
    /// `repo` is the folder of the user's repo, which can be one of its worktrees. Without it
    /// nobody knows whether it has an address of its own, so that is an error.
    pub async fn read(git: &Git, repo: &Path) -> Result<Self, GitError> {
        let folder = git_folder(repo).await?;
        let answer = git.ask(&list(&folder)).await?;
        let own = UserSettings::among(&answer, &["local", "worktree"]);
        if own.0.is_empty() {
            // If Git can't open the repo, it lists the general settings without a word about it.
            let words = ["rev-parse", "--git-dir"];
            let call = Call::new(Settings::Ours, words).with("GIT_DIR", folder);
            git.ask(&call).await?;
        }
        Ok(Self {
            general: UserSettings::among(&answer, &["global", "system"]),
            own,
        })
    }

    /// Of a setting such as `user.email` or `author.name`.
    pub fn who(&self, name: &str) -> Option<&str> {
        self.own.get(name).or_else(|| self.general.get(name))
    }

    pub fn wants_signature(&self) -> bool {
        let wish = "commit.gpgsign";
        let value = self.own.get(wish).or_else(|| self.general.get(wish));
        let no = ["", "0", "false", "no", "off"];
        !no.iter()
            .any(|no| value.unwrap_or("false").eq_ignore_ascii_case(no))
    }

    /// Whether the repo or the work folder, with the settings `here`, says to sign in another
    /// way than the general settings. The program that it names can't be trusted, and the general
    /// key would tell others who else the user is.
    pub fn has_own_key(&self, here: &RepoSettings) -> bool {
        SIGNING.iter().any(|(name, usual)| {
            let general = self.general.get(name).or(*usual);
            let own = here.get(name).or_else(|| self.own.get(name));
            own.is_some() && own != general
        })
    }

    /// From the general settings alone, which are the user's own files.
    pub fn general(&self) -> &UserSettings {
        &self.general
    }
}
