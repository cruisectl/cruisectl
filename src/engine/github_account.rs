//! The GitHub login of the user. It's connected when it's first needed, and again
//! after a new login or other settings.

// The port would give a default answer for a method that is forgotten here.
#![deny(clippy::missing_trait_methods)]

pub(super) mod issues;

use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard, OnceLock, PoisonError};

use async_trait::async_trait;
use jiff::Timestamp;
use tokio::sync::{Mutex, watch};

use self::issues::LinkIssues;
use super::hosting::hides_key;
use super::settings_file::{Look, SettingsFile, too_slow};
use crate::blocking::NoAnswer;
use crate::config::setup::github_remote;
use crate::config::{Config, GitHubConfig, IssuesConfig, RepoConfig, TokenFrom};
use crate::domain::numbers::PrCommits;
use crate::domain::repo_check::BranchRules;
use crate::domain::{
    Content, Deed, Evidence, Made, Person, Pr, PrId, RepoRoot, Sha, Subject, in_quotes,
};
use crate::github::{Connected, Connecting, Failed, GitHubCloud, Source, Wanted, Watched};
use crate::ports::{
    AboutRepo, Found, GitHub, GitHubActivity, GitHubAsk, GitHubFetched, GitHubHands, MergedPrs,
    PortError, PrTexts, Sent,
};
use crate::secrets::github::{GitHubToken, entry, token_for};
use crate::secrets::{Hidden, Reading, Secret, SecretError, SecretStore, or_variable};
use crate::service::Service;

pub const FOREIGN: &str = "The token in your keyring is for another host.";
const OTHER_SETTINGS: &str = "Your settings name another login to GitHub by now.";

type Env = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;
type Connect = Box<dyn Fn(Wanted) -> Connecting + Send + Sync>;
type Settings = Result<Settled, PortError>;

/// What an account needs from outside.
pub struct GitHubAccess {
    pub settings: SettingsFile,
    /// The profile as an option for the commands in messages, or empty.
    pub flags: String,
    pub store: Arc<dyn SecretStore>,
    pub env: Env,
    pub connect: Connect,
    pub hidden: Hidden,
}

/// What the settings say about GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Settled {
    github: GitHubConfig,
    repos: Vec<String>,
    /// If the stories are issues.
    issues: Option<IssuesConfig>,
}

/// Whether the same login is meant.
fn is_same_login(one: &GitHubConfig, other: &GitHubConfig) -> bool {
    let login = |of: &GitHubConfig| (of.host.clone(), of.user.clone(), of.token);
    login(one) == login(other)
}

/// The repos on this GitHub: what the settings say, or else the remote of the
/// folder. Two folders can have the same one.
pub fn repos_on_github(config: &Config) -> Vec<String> {
    names(&with_names(config.clone()))
}

/// The same settings, but each repo has its name on GitHub if it has one. This goes to the
/// folders.
pub fn with_names(config: Config) -> Config {
    let named = |repo: RepoConfig| RepoConfig {
        github: (repo.github).or_else(|| github_remote(&repo.path, &config.github.host)),
        ..repo
    };
    Config {
        repos: config.repos.into_iter().map(named).collect(),
        ..config
    }
}

/// The repos that have a name, each one once.
pub fn names(config: &Config) -> Vec<String> {
    let mut repos: Vec<String> = Vec::new();
    for name in config.repos.iter().filter_map(|repo| repo.github.as_ref()) {
        if !repos.iter().any(|known| known.eq_ignore_ascii_case(name)) {
            repos.push(name.clone());
        }
    }
    repos
}

/// The environments of this repo for which a yes is enough. If two folders have the
/// same repo, that's only what both of them say. One that is missing counts too, as
/// far as the settings name its repo.
fn quick_environments(config: &Config, repo: &str) -> Vec<String> {
    let folders = config.repos.iter();
    let folders = folders.filter_map(|of| Some((of.github.clone()?, &of.quick_environments)));
    let missing = config.missing_repos.iter();
    let missing = missing.map(|of| (of.github.clone(), &of.quick_environments));
    let lists = folders.chain(missing);
    let lists = lists.filter(|(name, _)| name.eq_ignore_ascii_case(repo));
    let lists = lists.map(|(_, quick)| quick.clone());
    let both = |mut all: Vec<String>, more: Vec<String>| {
        all.retain(|name| more.contains(name));
        all
    };
    lists.reduce(both).unwrap_or_default()
}

/// Where the stories of this repo wait for the team, if the settings say it. Two folders
/// of it can name two places, and then nobody knows which one is meant.
fn review_column(config: &Config, repo: &str) -> Result<Option<String>, PortError> {
    let folders = config.repos.iter();
    let folders = folders.filter_map(|of| Some((of.github.as_ref()?, of.review_column.as_ref()?)));
    let missing = config.missing_repos.iter();
    let missing = missing.filter_map(|of| Some((&of.github, of.review_column.as_ref()?)));
    let mut named = folders
        .chain(missing)
        .filter(|(name, _)| name.eq_ignore_ascii_case(repo))
        .map(|(_, column)| column);
    let first = named.next();
    if let Some(other) = named.find(|other| Some(*other) != first) {
        let first = first.map(|first| in_quotes(first)).unwrap_or_default();
        return Err(PortError::Refused(format!(
            "Your settings name two places as review_column of {repo}: {first} and {}. Keep one.",
            in_quotes(other)
        )));
    }
    Ok(first.cloned())
}

/// With more changed lines, a change of this repo is too big. If two folders have the same
/// repo, the smaller number counts, and 0 only if none has another one.
fn most_lines(config: &Config, repo: &str) -> Option<u32> {
    let folders = config.repos.iter();
    let folders = folders.filter_map(|of| Some((of.github.as_ref()?, of.most_lines?)));
    let missing = config.missing_repos.iter();
    let missing = missing.filter_map(|of| Some((&of.github, of.most_lines?)));
    folders
        .chain(missing)
        .filter(|(name, _)| name.eq_ignore_ascii_case(repo))
        .map(|(_, most)| most)
        .min_by_key(|most| (*most == 0, *most))
}

impl GitHubAccess {
    /// Each repo has its name on GitHub if it has one. Fails if the disk is too slow.
    fn config(&self, look: Look) -> Result<Result<Config, PortError>, NoAnswer> {
        self.settings.read(look, with_names)
    }

    /// Fails if the disk is too slow.
    fn settings_in_time(&self, look: Look) -> Result<Settings, NoAnswer> {
        Ok(self.config(look)?.and_then(|config| {
            let repos = names(&config);
            let issues = config.issues;
            if repos.is_empty() && issues.is_none() {
                let next = "Add a repo that is on GitHub to your settings.";
                return Err(not_connected(next.into()));
            }
            let github = config.github;
            Ok(Settled {
                github,
                repos,
                issues,
            })
        }))
    }

    fn settings(&self, look: Look) -> Settings {
        let settings = self.settings_in_time(look);
        settings.unwrap_or_else(|error| Err(too_slow(error)))
    }
}

fn not_connected(next: String) -> PortError {
    let service = "GitHub";
    PortError::NotConnected { service, next }
}

/// The ways to log in that the settings leave.
pub struct Ways {
    pub wanted: Wanted,
    /// Why the user's own token isn't one of them, although there could be one.
    pub why_not_own: Option<String>,
}

impl Ways {
    /// `stored` is what the keyring said, or `None` if nobody asked it because the
    /// settings want only `gh`.
    pub fn new(
        github: &GitHubConfig,
        stored: Option<Result<Option<Secret>, SecretError>>,
        env: &dyn Fn(&str) -> Option<String>,
        flags: &str,
    ) -> Result<Self, PortError> {
        let found = stored.map(|stored| token_for(&github.host, stored, env));
        let (own, why_not_own) = match found {
            Some(Ok(GitHubToken::Found(token))) => (Some(token), None),
            Some(Ok(GitHubToken::Foreign)) => (None, Some(FOREIGN.into())),
            Some(Ok(GitHubToken::Missing)) | None => (None, None),
            Some(Err(error)) => (None, Some(or_variable(error, Service::Github))),
        };
        if github.token == TokenFrom::Own && own.is_none() {
            let login = format!("Run: cruisectl login github{flags}");
            return Err(not_connected(match why_not_own {
                None => login,
                Some(why) if why == FOREIGN => format!("{why} {login}"),
                // Another token wouldn't help.
                Some(why) => why,
            }));
        }
        let wanted = Wanted {
            host: github.host.clone(),
            user: github.user.clone(),
            from: github.token,
            own,
            hidden: Hidden::default(),
            old: None,
        };
        Ok(Self {
            wanted,
            why_not_own,
        })
    }

    /// What to tell the user after a failed login. The text of the error comes last,
    /// as it can end with a command.
    pub fn explained(why_not_own: Option<String>, error: Failed) -> PortError {
        match (error, why_not_own) {
            // Our own token may be fine, and only nobody could read it.
            (Failed::Login(text), Some(why)) => Failed::Login(format!("{why} {text}")).into(),
            (error, _) => error.into(),
        }
    }
}

/// Always uses the login that counts now.
pub struct GitHubAccount {
    access: Arc<GitHubAccess>,
    login: StdMutex<Arc<Login>>,
}

impl GitHubAccount {
    pub fn new(access: GitHubAccess) -> Self {
        let access = Arc::new(access);
        let login = StdMutex::new(Login::new(&access, access.settings(Look::First)));
        Self { access, login }
    }

    fn login(&self) -> MutexGuard<'_, Arc<Login>> {
        self.login.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whoever edits the settings by hand doesn't have to start anything again,
    /// as long as nobody is connected yet. If the disk is slow, what was read last stays.
    fn login_now(&self) -> Arc<Login> {
        let mut login = self.login();
        if !login.is_in_use()
            && let Ok(settings) = self.access.settings_in_time(Look::Again)
            && settings != login.settings()
        {
            *login = Login::new(&self.access, settings);
        }
        login.clone()
    }
}

/// A connection, and what the next login has to know of it.
struct Link {
    cloud: GitHubCloud,
    connected: Connected,
    issues: LinkIssues,
}

/// One login, from the question to `gh` or the keyring to the end of its use.
struct Login {
    access: Arc<GitHubAccess>,
    settings: StdMutex<Settings>,
    /// The keyring is asked only once somebody needs the token. What it said goes
    /// away with the connection.
    reading: StdMutex<Option<Arc<Reading>>>,
    /// The connection, or why GitHub doesn't take this login.
    link: Mutex<Option<Result<Arc<Link>, PortError>>>,
    /// The try to connect that goes on without those who wait for it. It is over once its
    /// other end is gone.
    trying: StdMutex<Option<watch::Receiver<()>>>,
    /// The connection again, for those who can't wait for the lock.
    made: OnceLock<Arc<Link>>,
    /// The connection before this one. It is there for the user until it's clear
    /// what becomes of it.
    old: StdMutex<Option<Arc<Link>>>,
    /// Whether GitHub took the login once and doesn't any more.
    is_refused: AtomicBool,
    /// Why the last try to connect failed.
    problem: StdMutex<Option<PortError>>,
}

impl Login {
    fn new(access: &Arc<GitHubAccess>, settings: Settings) -> Arc<Self> {
        Self::after(None, access, settings)
    }

    fn after(old: Option<Arc<Link>>, access: &Arc<GitHubAccess>, settings: Settings) -> Arc<Self> {
        Arc::new(Self {
            access: access.clone(),
            settings: StdMutex::new(settings),
            reading: StdMutex::default(),
            link: Mutex::default(),
            trying: StdMutex::default(),
            made: OnceLock::new(),
            old: StdMutex::new(old),
            is_refused: AtomicBool::default(),
            problem: StdMutex::default(),
        })
    }

    fn settings(&self) -> Settings {
        let settings = self.settings.lock();
        settings.unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn reading(&self) -> MutexGuard<'_, Option<Arc<Reading>>> {
        self.reading.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn problem(&self) -> MutexGuard<'_, Option<PortError>> {
        self.problem.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn old(&self) -> MutexGuard<'_, Option<Arc<Link>>> {
        self.old.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// For a caller that can't wait for the connection.
    fn why_not_connected(&self) -> PortError {
        let soon =
            || PortError::NotSent("GitHub isn't connected yet. Try again in a moment.".into());
        let why = self.problem().clone().unwrap_or_else(soon);
        why.in_profile(&self.access.flags)
    }

    /// Whether GitHub answered this login, or is asked just now.
    fn is_in_use(&self) -> bool {
        self.link.try_lock().map_or(true, |link| link.is_some())
    }

    /// The connection, if there is one already.
    fn link(&self) -> Option<Arc<Link>> {
        self.made.get().cloned()
    }

    /// The same, or the one before it as long as nobody knows more.
    fn link_now(&self) -> Option<Arc<Link>> {
        let old = self.old().clone();
        old.or_else(|| self.link())
    }

    /// Whether another try could end better.
    fn has_failed(&self) -> bool {
        let found_nothing = self.reading().as_ref().is_some_and(|x| x.found_nothing());
        let is_refused = |link: &Option<Result<_, _>>| matches!(link, Some(Err(_)));
        self.is_refused.load(Ordering::Relaxed)
            || found_nothing
            || self.link.try_lock().is_ok_and(|link| is_refused(&link))
    }

    /// Takes other settings that don't change the login. Returns whether it could.
    fn goes_on_with(&self, new: &Settings) -> bool {
        let old = self.settings();
        if *new == old {
            return true;
        }
        let (Ok(new), Ok(old), Some(link)) = (new, old, self.link()) else {
            return false;
        };
        // The connection knows whether pull requests are about issues.
        let is_same_source = new.issues.is_some() == old.issues.is_some();
        if !is_same_login(&new.github, &old.github) || !is_same_source {
            return false;
        }
        link.cloud
            .watch(new.repos.clone(), new.github.ai_reviewers.clone());
        let mut settings = self.settings.lock().unwrap_or_else(PoisonError::into_inner);
        *settings = Ok(new.clone());
        true
    }

    async fn read<T>(
        &self,
        read: impl AsyncFnOnce(&GitHubCloud) -> Result<T, PortError>,
    ) -> Result<T, PortError> {
        let result = match self.connected().await {
            Ok(link) => read(&link.cloud).await,
            Err(error) => Err(error),
        };
        self.noted(result)
    }

    /// The client itself never uses a login again that GitHub refused. Only a new
    /// one asks `gh` and the settings who it is now.
    fn noted<T>(&self, result: Result<T, PortError>) -> Result<T, PortError> {
        if let Err(PortError::Login { problem, .. }) = &result
            && problem.is_refused()
        {
            self.is_refused.store(true, Ordering::Relaxed);
        }
        // Whoever shows it doesn't know the profile.
        result.map_err(|error| error.in_profile(&self.access.flags))
    }

    async fn connected(&self) -> Result<Arc<Link>, PortError> {
        let mut known = self.link.lock().await;
        if let Some(known) = &*known {
            return known.clone();
        }
        let link = self.connect().await.map(Arc::new);
        *self.problem() = link.as_ref().err().cloned();
        if let Ok(link) = &link {
            // Nobody else can have set it: whoever connects holds the lock.
            let _ = self.made.set(link.clone());
        }
        // Everything else can be better the next time.
        if matches!(link, Ok(_) | Err(PortError::Login { .. })) {
            *known = Some(link.clone());
        }
        // If it could stay, it is the new one.
        self.old().take();
        link
    }

    /// Whoever waits here can give up before it is connected. The pull requests wait for the
    /// same connection, so it goes on without them. Whoever comes meanwhile waits for the
    /// same try.
    async fn try_to_connect(self: &Arc<Self>) {
        let mut end = {
            let mut trying = self.trying.lock().unwrap_or_else(PoisonError::into_inner);
            let current = trying.take().filter(|end| end.has_changed().is_ok());
            let end = current.unwrap_or_else(|| {
                let (goes_on, end) = watch::channel(());
                let login = self.clone();
                tokio::spawn(async move {
                    let _ = login.connected().await;
                    drop(goes_on);
                });
                end
            });
            trying.insert(end).clone()
        };
        // Nothing is ever sent, so this is the end of the try.
        let _ = end.changed().await;
    }

    async fn connect(&self) -> Result<Link, PortError> {
        let Settled {
            github,
            repos,
            issues,
        } = self.settings()?;
        let stored = match github.token {
            TokenFrom::Gh => None,
            TokenFrom::Any | TokenFrom::Own => Some(self.stored().await),
        };
        let old = self.old().as_ref().map(|old| old.connected.clone());
        let stored = match (stored, &old) {
            // The keyring can't say whether there is another one now.
            (Some(Err(_)), Some(old)) if old.source == Source::Own => {
                Some(Ok(Some(entry(&github.host, &old.client.token()))))
            }
            (stored, _) => stored,
        };
        let ways = Ways::new(&github, stored, &*self.access.env, &self.access.flags)?;
        let Ways {
            wanted,
            why_not_own,
        } = ways;
        let hidden = self.access.hidden.clone();
        let wanted = Wanted {
            hidden,
            old,
            ..wanted
        };
        let connected = (self.access.connect)(wanted).await;
        let connected = connected.map_err(|error| Ways::explained(why_not_own, error))?;
        self.reading().take();
        tracing::info!("connected to GitHub");
        let watched = Watched {
            repos,
            ai_reviewers: github.ai_reviewers,
            teams: connected.abilities.teams,
            notifications: connected.abilities.notifications,
            // Only then a pull request can be about one of them.
            issues: issues.is_some(),
        };
        let cloud = GitHubCloud::new(connected.client.clone(), watched);
        Ok(Link {
            cloud,
            connected,
            issues: LinkIssues::default(),
        })
    }

    /// What the keyring has, which is asked only once.
    async fn stored(&self) -> Result<Option<Secret>, SecretError> {
        let start = || {
            let store = self.access.store.clone();
            Arc::new(Reading::start(store, Service::Github))
        };
        let reading = self.reading().get_or_insert_with(start).clone();
        reading.answer().await
    }
}

impl GitHubAccount {
    /// Read again each time: whoever corrects them wants that to count at once.
    fn newest_settings(&self) -> Result<Config, PortError> {
        let login = self.login().clone();
        let new = self.access.config(Look::Strict).map_err(too_slow)??;
        if !is_same_login(&new.github, &login.settings()?.github) {
            return Err(PortError::Refused(OTHER_SETTINGS.into()));
        }
        Ok(new)
    }
}

#[async_trait]
impl GitHub for GitHubAccount {
    async fn fetch(&self, ask: &GitHubAsk) -> Result<GitHubFetched, PortError> {
        let login = self.login_now();
        login.read(async |cloud| cloud.fetch(ask).await).await
    }

    async fn pr(&self, id: &PrId) -> Result<Option<Pr>, PortError> {
        let login = self.login_now();
        login.read(async |cloud| cloud.pr(id).await).await
    }

    async fn pr_with_evidence(&self, id: &PrId) -> Result<Option<(Pr, Evidence)>, PortError> {
        let login = self.login_now();
        login
            .read(async |cloud| cloud.pr_with_evidence(id).await)
            .await
    }

    async fn look(&self, at: &Subject) -> Result<Content, PortError> {
        let login = self.login_now();
        login.read(async |cloud| cloud.look(at).await).await
    }

    async fn about_repo(&self, repo: &str) -> Result<AboutRepo, PortError> {
        let login = self.login_now();
        login.read(async |cloud| cloud.about_repo(repo).await).await
    }

    async fn repo_root(&self, repo: &str) -> Result<RepoRoot, PortError> {
        let login = self.login_now();
        login.read(async |cloud| cloud.repo_root(repo).await).await
    }

    async fn branch_rules(&self, repo: &str, branch: &str) -> Result<BranchRules, PortError> {
        let login = self.login_now();
        login
            .read(async |cloud| cloud.branch_rules(repo, branch).await)
            .await
    }

    async fn may_write(&self, repo: &str, person: &Person) -> Result<bool, PortError> {
        let login = self.login_now();
        login
            .read(async |cloud| cloud.may_write(repo, person).await)
            .await
    }

    async fn pr_commits(&self, pr: &PrId) -> Result<PrCommits, PortError> {
        let login = self.login_now();
        login.read(async |cloud| cloud.pr_commits(pr).await).await
    }

    async fn pr_texts(&self, pr: &PrId) -> Result<PrTexts, PortError> {
        let login = self.login_now();
        login.read(async |cloud| cloud.pr_texts(pr).await).await
    }

    async fn file_at(&self, pr: &PrId, commit: &Sha, path: &str) -> Result<Vec<u8>, PortError> {
        let login = self.login_now();
        login
            .read(async |cloud| cloud.file_at(pr, commit, path).await)
            .await
    }

    async fn activity(&self, time: Range<Timestamp>) -> Result<GitHubActivity, PortError> {
        let login = self.login_now();
        login
            .read(async |cloud| cloud.activity(time.clone()).await)
            .await
    }

    async fn merged_prs(&self, time: Range<Timestamp>) -> Result<MergedPrs, PortError> {
        let login = self.login_now();
        login
            .read(async |cloud| cloud.merged_prs(time.clone()).await)
            .await
    }

    fn login_changed(&self) {
        let settings = self.access.settings(Look::Changed);
        *self.login() = Login::new(&self.access, settings);
    }

    /// A login that works stays, and a keyring that hasn't answered yet isn't asked
    /// a second time. The user may also have edited the settings.
    fn try_login_again(&self) {
        let settings = self.access.settings_in_time(Look::Again);
        let mut login = self.login();
        let settings = settings.unwrap_or_else(|_| login.settings());
        if login.has_failed() || !login.goes_on_with(&settings) {
            *login = Login::new(&self.access, settings);
        } else if let Some(link) = login.link() {
            if link.cloud.could_gain() {
                *login = Login::after(Some(link), &self.access, settings);
            } else {
                link.cloud.try_login_again();
            }
        }
    }

    fn site(&self) -> Option<String> {
        let settings = self.login().settings().ok()?;
        Some(format!("https://{}", settings.github.host))
    }

    /// The settings are read again each time, unlike the rest of them: whoever takes an
    /// environment out has to count on it. With another login, the same name can be
    /// another repo.
    fn quick_environments(&self, repo: &str) -> Vec<String> {
        let login = self.login().clone();
        let (Ok(Ok(new)), Ok(old)) = (self.access.config(Look::Strict), login.settings()) else {
            return Vec::new();
        };
        if !is_same_login(&new.github, &old.github) {
            return Vec::new();
        }
        quick_environments(&new, repo)
    }

    fn review_column(&self, repo: &str) -> Result<Option<String>, PortError> {
        review_column(&self.newest_settings()?, repo)
    }

    fn most_lines(&self, repo: &str) -> Result<Option<u32>, PortError> {
        Ok(most_lines(&self.newest_settings()?, repo))
    }

    fn hides_key(&self, repo: &str) -> Result<bool, PortError> {
        Ok(hides_key(&self.newest_settings()?, repo))
    }
}

#[async_trait]
impl GitHubHands for GitHubAccount {
    /// To connect can take a minute, and the user would no longer wait for the deed
    /// by then. Nobody can have seen anything to act on before that either.
    async fn make(&self, me: &str, deed: &Deed) -> Result<Made, PortError> {
        let login = self.login_now();
        let Some(link) = login.link_now() else {
            return Err(PortError::NotSent(login.why_not_connected().to_string()));
        };
        login.noted(link.cloud.make(me, deed).await)
    }

    async fn find_out(&self, me: &str, deed: &Deed, sent: &Sent) -> Result<Found, PortError> {
        let login = self.login_now();
        let find = async |cloud: &GitHubCloud| cloud.find_out(me, deed, sent).await;
        login.read(find).await
    }

    async fn now(&self) -> Option<Timestamp> {
        self.login_now().link_now()?.cloud.now().await
    }
}

#[cfg(test)]
#[path = "github_account_tests.rs"]
pub(super) mod tests;
