//! The settings of the user, for calls that need the user's login and for what is in a commit.

use std::ffi::OsString;
use std::path::Path;

use super::call::{Call, Settings};
use super::error::GitError;
use super::program::Git;
use super::repo::git_folder;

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
        let answer = git.ask(&list(&git_folder(repo).await?)).await?;
        Ok(Self {
            general: UserSettings::among(&answer, &["global", "system"]),
            own: UserSettings::among(&answer, &["local", "worktree"]),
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

    /// Whether the repo says itself how to sign. The program that it names can't be trusted, and
    /// the general key would tell others who else the user is.
    pub fn has_own_key(&self) -> bool {
        let is_key = |name: &str| name == "user.signingkey" || name.starts_with("gpg.");
        self.own.0.iter().any(|(name, _)| is_key(name))
    }

    /// From the general settings alone, which are the user's own files.
    pub fn general(&self) -> &UserSettings {
        &self.general
    }
}
