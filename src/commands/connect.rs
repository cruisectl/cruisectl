//! Connects the accounts of the user. A token is tested before anything is
//! saved.

mod agents;
mod board;
mod first;
mod github;
mod issues;
mod token;

use std::fmt::Display;

use tokio::runtime::Runtime;

use super::background::{Told, runtime, tell_of_login};
use super::{Context, Next, say};
use crate::config::edit::complete;
use crate::config::setup::{
    AboutQuestion, SetupError, SetupStep, StepEnd, Target, Wait, add_repos, ask_account, shorten,
    wait_for,
};
use crate::config::{Config, JiraConfig, TokenFrom, explain};
use crate::domain::{Person, listed};
use crate::engine::github_account::repos_on_github;
use crate::files::is_missing;
use crate::jira::{Client, connect_over};
use crate::ports::{LoginProblem, PortError};
use crate::secrets::jira::{JiraToken, entry};
use crate::secrets::{Secret, SecretError, or_variable, variable};
use crate::service::Service;
use board::{NoBoard, PickedBoard, pick_board};
pub(super) use first::{Offered, offer};
use issues::StoriesIn;
use token::{Source, Token};

/// Too many wrong logins block an account.
const MOST_TRIES: usize = 3;
const INTRO: &str = "This connects your Jira account. To look around first: cruisectl --demo\n\
    You need an API token from https://id.atlassian.com/manage-profile/security/api-tokens\n";

const NO_TOKEN_SAVED: &str = "Your Jira token is not saved.";
const NOT_CONNECTED: &str = "Jira isn't connected";

/// What stands above the steps.
const FIRST_START: &str = "First start";
const SET_UP: &str = "Set up";

/// A token that Jira accepted.
struct Accepted {
    jira: JiraConfig,
    client: Client,
    me: Person,
    token: Token,
}

/// Why the setup doesn't get to a token that works.
enum Stop {
    /// The user wants to go on without Jira.
    Skipped,
    Failed(String),
}

impl From<String> for Stop {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

/// Before anything is saved.
impl From<SetupError> for Stop {
    fn from(error: SetupError) -> Self {
        match error {
            SetupError::Skipped => Self::Skipped,
            error => Self::Failed(format!("{error} Nothing was written.")),
        }
    }
}

/// What the settings of now lack.
struct Now {
    is_new: bool,
    account: Option<JiraConfig>,
    has_repos: bool,
    /// The stories come from GitHub, so nothing is asked for Jira.
    has_issues: bool,
}

impl Now {
    fn read(context: &Context) -> Result<Self, String> {
        let is_new = is_missing(&context.paths.config_file);
        let config = current(context)?;
        Ok(Self {
            is_new,
            account: config.jira,
            has_issues: config.issues.is_some(),
            has_repos: !config.repos.is_empty(),
        })
    }

    fn has_stories(&self) -> bool {
        self.has_issues || self.has_board()
    }

    fn has_board(&self) -> bool {
        self.account
            .as_ref()
            .is_some_and(|jira| jira.board.is_some())
    }

    fn title(&self) -> &'static str {
        if self.is_new { FIRST_START } else { SET_UP }
    }

    /// Those that lead to the board, and all that follow if the repos do.
    fn steps(&self, wants_repos: bool) -> Vec<SetupStep> {
        let steps = [
            (true, SetupStep::Jira),
            (!self.has_board(), SetupStep::Board),
            (wants_repos, SetupStep::Repos),
            (wants_repos, SetupStep::GitHub),
            (wants_repos, SetupStep::Agents),
            (wants_repos, SetupStep::Work),
        ];
        let wanted = steps.into_iter().filter(|(is_wanted, _)| *is_wanted);
        wanted.map(|(_, step)| step).collect()
    }
}

/// Without Jira, or if that is done already.
const REPO_STEPS: [SetupStep; 3] = [SetupStep::Repos, SetupStep::GitHub, SetupStep::Agents];

fn begin(context: &mut Context, step: SetupStep) {
    context.talk(|talk| talk.begin(step));
}

fn end(context: &mut Context, step: SetupStep, end: StepEnd) {
    context.talk(|talk| talk.end(step, end));
}

fn count_of(count: usize, what: &str) -> String {
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {what}{s}")
}

/// Whether the engine will find the token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TokenIs {
    /// In the keyring, or in the variable.
    There,
    /// It was typed, but the keyring didn't take it.
    Lost,
    /// The keyring doesn't say.
    Unread,
    /// There is none, or the user left out this step.
    Skipped,
    /// The stories are issues of GitHub.
    NotNeeded,
}

/// What came out of the questions about the issues of GitHub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IssuesAre {
    /// Nobody has named any, or the stories are in Jira.
    Missing,
    /// The settings name them, but nobody was connected to check the names.
    Unchecked,
    Shown,
}

/// What there is once Jira and the repos were asked for.
struct Reached {
    /// None if the user left it out.
    account: Option<JiraConfig>,
    token: TokenIs,
    /// Whether there were settings before, or some were saved.
    has_settings: bool,
    issues: IssuesAre,
}

impl Reached {
    /// For stories that are issues of GitHub.
    fn without_jira(has_settings: bool) -> Self {
        Self {
            account: None,
            token: TokenIs::NotNeeded,
            has_settings,
            issues: IssuesAre::Missing,
        }
    }

    /// Whether the UI has stories to show.
    fn has_work(&self) -> bool {
        if self.token == TokenIs::NotNeeded {
            return self.issues == IssuesAre::Shown;
        }
        let has_board = |jira: &JiraConfig| jira.board.is_some();
        self.token != TokenIs::Skipped && self.account.as_ref().is_some_and(has_board)
    }

    fn text(&self, flags: &str) -> String {
        if self.token == TokenIs::NotNeeded {
            return match self.issues {
                IssuesAre::Missing => format!(
                    "Your settings don't say yet whose issues to show. To choose them, run: \
                     cruisectl setup{flags}"
                ),
                IssuesAre::Unchecked => format!(
                    "Nobody has checked on GitHub yet whether these names are right. To check \
                     them, run: cruisectl setup{flags}"
                ),
                IssuesAre::Shown => format!("To see your issues, run: cruisectl{flags}"),
            };
        }
        if self.token == TokenIs::Skipped {
            format!("{NOT_CONNECTED} yet. To connect it, run: cruisectl setup{flags}")
        } else if self.has_work() {
            format!("Jira is connected. To see your board, run: cruisectl{flags}")
        } else {
            format!("There is no board yet. To choose your board, run: cruisectl setup{flags}")
        }
    }
}

impl TokenIs {
    /// The end of a setup that did all the rest.
    fn result(self, flags: &str) -> Result<(), String> {
        let variable = variable(Service::Jira);
        match self {
            Self::There | Self::Skipped | Self::NotNeeded => Ok(()),
            Self::Lost => Err(format!(
                "{NO_TOKEN_SAVED} Without a keyring, set {variable}. With one, run: \
                 cruisectl login jira{flags}"
            )),
            Self::Unread => Err(format!(
                "Your Jira token can't be read. Without a keyring, set {variable}. \
                 With one, unlock it and run: cruisectl setup{flags}"
            )),
        }
    }
}

/// Goes on where the last setup stopped: each step is saved as soon as it works.
pub(super) fn set_up(context: &mut Context) -> Result<Next, String> {
    let now = Now::read(context)?;
    if now.has_issues {
        return without_jira(context);
    }
    let runtime = runtime()?;
    let mut found = None;
    if let Some(jira) = now.account.as_ref().filter(|_| now.has_board()) {
        match token::look(context, &runtime, jira) {
            Ok(JiraToken::Stored(_) | JiraToken::Variable(_)) => {
                return add_more(context, jira, TokenIs::There);
            }
            Err(error) => {
                say(context, &or_variable(error, Service::Jira))?;
                return add_more(context, jira, TokenIs::Unread);
            }
            Ok(_) if !context.interactive => {
                github::set_up(context, &with_settings(jira, TokenIs::Skipped))?;
                let flags = &context.flags;
                let next = format!("Run: cruisectl login jira{flags}");
                return Err(format!("{} {next}", token::NONE_YET));
            }
            Ok(none) => found = Some(Ok(none)),
        }
    }
    context.talk(|talk| talk.plan(now.title(), &now.steps(true)));
    let source = if now.account.is_none() && context.interactive {
        match issues::ask_source(context) {
            Ok(source) => Some(source),
            Err(SetupError::Skipped) => None,
            Err(error) => return Err(format!("{error} Nothing was written.")),
        }
    } else {
        Some(StoriesIn::Jira)
    };
    let reached = if source == Some(StoriesIn::GitHub) {
        issues::set_up(context, &now, true)?
    } else {
        let reached = if source.is_some() {
            add_jira(context, &runtime, &now, found, true)?
        } else {
            skip_jira(context, &now, true)?
        };
        set_up_repos(context, &reached)?;
        reached
    };
    end_with_work(context, &reached, !now.has_stories())
}

/// `is_first` is whether there were no stories to show before.
fn end_with_work(context: &mut Context, reached: &Reached, is_first: bool) -> Result<Next, String> {
    if offers_work(context, reached) && wants_work(context, reached)? {
        return Ok(Next::Work { is_first });
    }
    say(context, &reached.text(&context.flags))?;
    Ok(Next::End)
}

/// Lines of text only name the command.
fn offers_work(context: &mut Context, reached: &Reached) -> bool {
    reached.has_work() && context.has_guide()
}

/// What the repos need once they are in the settings. Returns whether GitHub is connected.
fn set_up_repos(context: &mut Context, reached: &Reached) -> Result<bool, String> {
    let on_github = github::set_up(context, reached)?;
    agents::set_up(context, reached)?;
    Ok(on_github.is_some())
}

/// The last step, whether the UI should open.
fn wants_work(context: &mut Context, reached: &Reached) -> Result<bool, String> {
    begin(context, SetupStep::Work);
    let asked = context.talk(|talk| {
        talk.explain(AboutQuestion {
            skip: Some("Not now"),
            ..AboutQuestion::meaning("It begins with the stories of your board.")
        });
        talk.agree("Open your work now?")
    });
    match asked {
        Err(SetupError::Skipped) => Ok(false),
        asked => asked.map_err(|error| {
            let saved = saved_so_far(context, reached.account.as_ref(), reached.token);
            format!("{error} {saved}")
        }),
    }
}

/// The rest of the setup for settings that name the issues of GitHub already.
fn without_jira(context: &mut Context) -> Result<Next, String> {
    let steps: Vec<_> = REPO_STEPS.into_iter().chain([SetupStep::Work]).collect();
    context.talk(|talk| talk.plan(SET_UP, &steps));
    say(context, &no_jira(&context.flags))?;
    let mut reached = Reached::without_jira(true);
    if context.interactive {
        ask_repos(context, None, reached.token)?;
    }
    if !set_up_repos(context, &reached)? {
        return Ok(Next::End);
    }
    reached.issues = IssuesAre::Shown;
    end_with_work(context, &reached, false)
}

/// Both together are a mistake in the settings.
fn no_jira(flags: &str) -> String {
    format!(
        "Your settings take the stories from [issues], not from Jira. To connect Jira \
         instead, remove that table and run: cruisectl setup{flags}"
    )
}

/// There can always be more repos, but nothing has to be asked.
fn add_more(context: &mut Context, jira: &JiraConfig, token: TokenIs) -> Result<Next, String> {
    let reached = with_settings(jira, token);
    let offers_work = token == TokenIs::There && offers_work(context, &reached);
    let last = offers_work.then_some(SetupStep::Work);
    let steps: Vec<_> = REPO_STEPS.into_iter().chain(last).collect();
    context.talk(|talk| talk.plan(SET_UP, &steps));
    let flags = &context.flags;
    let text = "Your settings have a Jira board already. For a new token, run:";
    say(context, &format!("{text} cruisectl login jira{flags}"))?;
    if context.interactive {
        ask_repos(context, Some(jira), token)?;
    }
    set_up_repos(context, &reached)?;
    if offers_work {
        if wants_work(context, &reached)? {
            return Ok(Next::Work { is_first: false });
        }
        say(context, &reached.text(&context.flags))?;
    }
    token.result(&context.flags).map(|()| Next::End)
}

fn with_settings(jira: &JiraConfig, token: TokenIs) -> Reached {
    Reached {
        account: Some(jira.clone()),
        token,
        has_settings: true,
        issues: IssuesAre::Missing,
    }
}

/// The rest of the setup for somebody who left out Jira.
fn skip_jira(context: &mut Context, now: &Now, wants_repos: bool) -> Result<Reached, String> {
    end(context, SetupStep::Jira, StepEnd::skipped());
    end(context, SetupStep::Board, StepEnd::needs("Jira"));
    let (known, token) = (now.account.as_ref(), TokenIs::Skipped);
    let has_saved = wants_repos && ask_repos(context, known, token)?;
    Ok(Reached {
        account: known.cloned(),
        token,
        has_settings: has_saved || !now.is_new,
        issues: IssuesAre::Missing,
    })
}

/// Asks for the token, the account and the board as far as they are missing, tests them,
/// and then asks for repos. `found` is what the keyring said, if it was asked already.
fn add_jira(
    context: &mut Context,
    runtime: &Runtime,
    now: &Now,
    found: Option<Result<JiraToken, SecretError>>,
    wants_repos: bool,
) -> Result<Reached, String> {
    let known = now.account.as_ref();
    if !context.interactive {
        return Err(needs_terminal(context, known.is_some()));
    }
    if now.is_new {
        say(context, INTRO)?;
    }
    begin(context, SetupStep::Jira);
    let accepted = match connect(context, runtime, known, found) {
        Ok(accepted) => accepted,
        Err(Stop::Skipped) => return skip_jira(context, now, wants_repos),
        Err(Stop::Failed(why)) => return Err(why),
    };
    let token = save_account(context, &accepted, known.is_some())?;
    let who = format!("connected as {}", accepted.me.name);
    let reached = match token {
        TokenIs::Lost => StepEnd::Partly(without_token(&who)),
        _ => StepEnd::Done(who),
    };
    end(context, SetupStep::Jira, reached);
    let mut jira = accepted.jira;
    if jira.board.is_none() {
        begin(context, SetupStep::Board);
        let picked = match pick_board(context, runtime, &accepted.client) {
            Ok(picked) => Some(picked),
            Err(NoBoard::Setup(SetupError::Skipped)) => None,
            Err(error) => return Err(without_board(context, error, &jira, token)),
        };
        jira.board = picked.as_ref().map(|board| board.id);
        if jira.board.is_some() {
            save_settings(context, &jira).map_err(|error| {
                let saved = saved_so_far(context, Some(&jira), token);
                format!("{saved} {error}")
            })?;
            say(context, "Saved your board.")?;
        }
        let name = |PickedBoard { project, name, .. }| format!("{project}, {name}");
        let reached = picked
            .map(name)
            .map_or_else(StepEnd::skipped, StepEnd::Done);
        end(context, SetupStep::Board, reached);
    }
    let told = tell_of_login(context, Service::Jira)?;
    if accepted.token.source == Source::Variable && matches!(told, Told::Engine(_)) {
        // It has the environment of its own start.
        let (variable, flags) = (variable(Service::Jira), &context.flags);
        let note = format!(
            "The running engine only has {variable} if it was started with it. \
             If not, run: cruisectl stop{flags}"
        );
        say(context, &note)?;
    }
    name_repos_without_projects(context)?;
    if wants_repos {
        ask_repos(context, Some(&jira), token)?;
    }
    token.result(&context.flags)?;
    Ok(with_settings(&jira, token))
}

/// Saves what was just typed. Without a keyring the setup goes on, as the user can set
/// the variable later.
fn save_account(
    context: &mut Context,
    accepted: &Accepted,
    is_saved: bool,
) -> Result<TokenIs, String> {
    let Token { secret, source } = &accepted.token;
    let is_typed = *source == Source::Typed;
    if is_typed || !is_saved {
        // Also for a saved account: the settings may name another one by now, whose
        // token must stay in the keyring.
        let account = JiraConfig {
            board: None,
            ..accepted.jira.clone()
        };
        save_settings(context, &account).map_err(|error| {
            let token = if is_typed { NO_TOKEN_SAVED } else { "" };
            format!("{token} {error}").trim_start().to_string()
        })?;
    }
    if !is_saved {
        let file = context.paths.config_file.display();
        say(context, &format!("Saved your settings to {file}"))?;
    }
    if !is_typed {
        return Ok(TokenIs::There);
    }
    let entry = entry(&accepted.jira, secret);
    let Err(error) = token::save(context, Service::Jira, &entry) else {
        return Ok(TokenIs::There);
    };
    say(context, &error)?;
    Ok(TokenIs::Lost)
}

fn save_settings(context: &Context, jira: &JiraConfig) -> Result<(), String> {
    // Unreadable ones have their own message below.
    if current(context).is_ok_and(|settings| settings.issues.is_some()) {
        return Err(no_jira(&context.flags));
    }
    let saved = complete(&context.paths.config_file, context.home, jira);
    saved.map_err(|error| then_go_on(&error.to_string(), &context.flags))
}

/// For an error that ends with lines for the settings.
fn then_go_on(error: &str, flags: &str) -> String {
    format!("{error}\n\nThen run: cruisectl setup{flags}")
}

/// `saved` is what the setup has saved so far.
fn to_go_on(error: impl Display, saved: &str, flags: &str) -> String {
    format!("{error} {saved} To go on, run: cruisectl setup{flags}")
}

fn logged_in(name: &str) -> String {
    format!("Logged in as {name}.")
}

/// `who` is such as "connected as Priya".
fn without_token(who: &str) -> String {
    format!("{who}, but the token isn't saved")
}

/// A text of Jira comes last, as it can end with a command.
fn without_board(context: &Context, error: NoBoard, jira: &JiraConfig, token: TokenIs) -> String {
    let (saved, flags) = (saved_so_far(context, Some(jira), token), &context.flags);
    match error {
        NoBoard::Setup(error) => to_go_on(error, &saved, flags),
        NoBoard::Jira(error) => {
            let error = error.in_profile(flags);
            format!("{saved} To go on, run cruisectl setup{flags} again. {error}")
        }
    }
}

/// Says what is saved and what isn't when the setup stops, by the settings of now: they
/// may have been edited meanwhile. There is no `account` if the user left it out.
fn saved_so_far(context: &Context, account: Option<&JiraConfig>, token: TokenIs) -> String {
    let settings = match current(context) {
        Ok(settings) => settings,
        Err(why) => {
            let unclear = "It isn't clear what is saved, as your settings can't be read.";
            return format!("{unclear} {why}");
        }
    };
    let count = settings.repos.len();
    let who = |jira: &JiraConfig| (jira.site.clone(), jira.email.clone());
    if settings.jira.as_ref().map(who) != account.map(who) {
        return "Your settings have changed meanwhile, so look at what they say.".into();
    }
    if settings.issues.is_some() {
        return match count {
            0 => "Your settings name no folder of a repo yet.".into(),
            1 => "Your settings name the folder of 1 repo.".into(),
            count => format!("Your settings name the folders of {count} repos."),
        };
    }
    if token == TokenIs::NotNeeded {
        let missing = "whose issues to show";
        return match count {
            0 => format!("Your settings don't say yet {missing}."),
            1 => format!("1 repo is saved, but not yet {missing}."),
            count => format!("{count} repos are saved, but not yet {missing}."),
        };
    }
    let Some(jira) = settings.jira.filter(|_| token != TokenIs::Skipped) else {
        return match count {
            0 => format!("{NOT_CONNECTED} yet."),
            1 => format!("{NOT_CONNECTED} yet, but 1 repo is saved."),
            count => format!("{NOT_CONNECTED} yet, but {count} repos are saved."),
        };
    };
    if jira.board.is_none() {
        let saved = if token == TokenIs::There {
            "Your Jira account is saved, but not your board."
        } else {
            "Your Jira site and email are saved, but not the token and your board."
        };
        return saved.into();
    }
    let repos = match count {
        0 => " and your board",
        1 => ", your board and 1 repo",
        count => &format!(", your board and {count} repos"),
    };
    let token = match token {
        TokenIs::There | TokenIs::Skipped | TokenIs::NotNeeded => "",
        TokenIs::Lost => " The token isn't.",
        TokenIs::Unread => " The token can't be read.",
    };
    format!("Your Jira account{repos} are saved.{token}")
}

/// Asks for repos, and saves each one at once. Returns whether one was saved.
fn ask_repos(
    context: &mut Context,
    jira: Option<&JiraConfig>,
    token: TokenIs,
) -> Result<bool, String> {
    let settings = current(context)?;
    // Whoever has a repo or issues there may use the login of gh already.
    let uses_github = !repos_on_github(&settings).is_empty() || settings.issues.is_some();
    let is_login_open = !uses_github && context.has_guide();
    let target = Target {
        file: &context.paths.config_file,
        home: context.home,
        started_in: context.started_in.clone(),
        is_login_open,
        has_projects: token != TokenIs::NotNeeded,
    };
    begin(context, SetupStep::Repos);
    let asked = context.talk(|talk| add_repos(&target, &settings, talk));
    // Some may be saved although it was stopped.
    let now = current(context).map_or(0, |now| now.repos.len());
    let added = now.saturating_sub(settings.repos.len());
    if added > 0 {
        tell_of_repos(context)?;
    }
    let error = match asked {
        Ok(has_saved) => {
            let reached = match added {
                0 => StepEnd::LeftOut("none added".into()),
                count => StepEnd::Done(format!("{} added", count_of(count, "repo"))),
            };
            end(context, SetupStep::Repos, reached);
            return Ok(has_saved);
        }
        Err(error) => error,
    };
    let (saved, flags) = (saved_so_far(context, jira, token), &context.flags);
    Err(match error {
        SetupError::Edit(error) => format!("{saved} {}", then_go_on(&error.to_string(), flags)),
        error => to_go_on(error, &saved, flags),
    })
}

/// The setup asks for the projects only when it adds a repo, and not at all if the stories are
/// issues of GitHub at that time.
fn name_repos_without_projects(context: &mut Context) -> Result<(), String> {
    /// More would fill the window.
    const MOST: usize = 3;
    let repos = current(context)?.repos;
    let bare = repos.iter().filter(|repo| repo.jira_projects.is_empty());
    let mut folders: Vec<_> = bare.map(|repo| shorten(&repo.path, context.home)).collect();
    if folders.len() > MOST {
        let more = folders.split_off(MOST).len();
        folders.push(format!("{more} more"));
    }
    if folders.is_empty() {
        return Ok(());
    }
    say(
        context,
        &format!(
            "Your settings name no Jira project for {}, so cruisectl doesn't know \
             which stories belong there. To change that, name the projects in \
             jira_projects below its path, like this: jira_projects = [\"PAY\"]",
            listed(&folders)
        ),
    )
}

/// Once it is connected, the engine reads the repos only after a new login.
fn tell_of_repos(context: &mut Context) -> Result<(), String> {
    if tell_of_login(context, Service::Github)? != Told::Nobody {
        let next = "If cruisectl is open, start it again to open shells in the new repos.";
        say(context, next)?;
    }
    Ok(())
}

/// The settings of now, or the usual ones without a file.
fn current(context: &Context) -> Result<Config, String> {
    if is_missing(&context.paths.config_file) {
        return Ok(Config::default());
    }
    load(context)
}

fn load(context: &Context) -> Result<Config, String> {
    let file = &context.paths.config_file;
    Config::load_at(file, context.home).map_err(|problems| explain(file, &problems, &context.flags))
}

fn needs_terminal(context: &Context, has_account: bool) -> String {
    let missing = if has_account {
        "your Jira board"
    } else {
        "your Jira site, email, token and board"
    };
    let flags = &context.flags;
    format!("Setup has to ask for {missing}. In a terminal, run: cruisectl setup{flags}")
}

/// Logs in with what is known, and asks for the rest. A typing mistake can be
/// corrected.
fn connect(
    context: &mut Context,
    runtime: &Runtime,
    known: Option<&JiraConfig>,
    mut found: Option<Result<JiraToken, SecretError>>,
) -> Result<Accepted, Stop> {
    let mut before = None;
    for tries in 1..=MOST_TRIES {
        let jira = match known {
            Some(jira) => jira.clone(),
            None => context.talk(|talk| ask_account(talk, before.as_ref()))?,
        };
        let found = if tries == 1 {
            let found = match found.take() {
                Some(found) => found,
                None => token::look_or_stop(context, runtime, &jira)?,
            };
            token::choose(context, &jira, found, known.is_some())?
        } else {
            None
        };
        let Token { secret, source } = match found {
            Some(token) => token,
            None => token::insist(context)?,
        };
        let error = match log_in(context, runtime, &jira, &secret)? {
            Ok((client, me)) => {
                say(context, &logged_in(&me.name))?;
                return Ok(Accepted {
                    jira,
                    client,
                    me,
                    token: Token { secret, source },
                });
            }
            Err(error) => error,
        };
        if tries == MOST_TRIES || !may_be_a_mistake(&error, known.is_some()) {
            return Err(nothing_saved(error, &context.flags).into());
        }
        let error = error.in_profile(&context.flags);
        say(context, &format!("{error}\n\nYou can try again here.\n"))?;
        before = Some(jira);
    }
    Err(Stop::Failed(token::NONE.to_string()))
}

/// Whether other answers could help.
fn may_be_a_mistake(error: &PortError, has_account: bool) -> bool {
    match error {
        PortError::Login { problem, .. } => {
            matches!(problem, LoginProblem::Rejected | LoginProblem::MissingScope)
        }
        // Such as a site that doesn't exist.
        PortError::Refused(_) => !has_account,
        _ => false,
    }
}

/// The text comes last, as it can end with a command.
fn nothing_saved(error: PortError, flags: &str) -> String {
    format!("Nothing was saved. {}", error.in_profile(flags))
}

fn log_in(
    context: &mut Context,
    runtime: &Runtime,
    jira: &JiraConfig,
    token: &Secret,
) -> Result<Result<(Client, Person), PortError>, SetupError> {
    let web = context.web;
    let connecting = async { connect_over(web()?, &jira.site, &jira.email, token).await };
    context.talk(|talk| wait_for(talk, runtime, Wait::JiraLogin, connecting))
}

/// Replaces the token of a service, but only by one that works.
pub(super) fn login(
    context: &mut Context,
    service: Service,
    from_pipe: bool,
) -> Result<(), String> {
    match service {
        Service::Jira => login_to_jira(context, from_pipe),
        Service::Github => github::login(context, from_pipe),
    }
}

/// Whether the settings let cruisectl use the login of gh. Unreadable ones don't
/// say that they don't.
pub(super) fn uses_gh(context: &Context) -> bool {
    load(context).map_or(true, |config| config.github.token != TokenFrom::Own)
}

fn login_to_jira(context: &mut Context, from_pipe: bool) -> Result<(), String> {
    let jira = account(context)?;
    let token = token::new(context, Service::Jira, from_pipe)?;
    let runtime = runtime()?;
    let accepted = log_in(context, &runtime, &jira, &token)
        .map_err(|error| format!("{error} Nothing was saved."))?;
    let (_, me) = accepted.map_err(|error| nothing_saved(error, &context.flags))?;
    say(context, &logged_in(&me.name))?;
    token::save(context, Service::Jira, &entry(&jira, &token))?;
    tell_of_login(context, Service::Jira)?;
    if jira.board.is_none() {
        let flags = &context.flags;
        let next = format!("To choose your board, run: cruisectl setup{flags}");
        say(context, &next)?;
    }
    Ok(())
}

fn account(context: &Context) -> Result<JiraConfig, String> {
    let file = &context.paths.config_file;
    let settings = if is_missing(file) {
        Config::default()
    } else {
        load(context)?
    };
    let flags = &context.flags;
    if settings.issues.is_some() {
        return Err(no_jira(flags));
    }
    settings.jira.ok_or_else(|| {
        format!("Your settings have no Jira account yet. To add it, run: cruisectl setup{flags}")
    })
}

#[cfg(test)]
mod tests;
