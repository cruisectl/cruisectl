//! The question whether an agent may see the code of a repo, from the form to the settings.

use std::fs;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tokio::time::{self, sleep};

use super::super::allow::{Yes, within};
use super::stage::*;
use crate::ai::Program;
use crate::ai::local::LocalError;
use crate::ai::tests::fake::wait_until;
use crate::config::edit::Allowed;
use crate::config::{AgentEntry, Config};
use crate::domain::fixtures::key;
use crate::domain::samples::account_on_github;
use crate::domain::{
    AgentAnswer, AgentOffer, AgentRequest, AgentToAllow, AgentYes, BoardId, IssueGap, JiraAccount,
    LostStories, RepoToAllow,
};
use crate::engine::create::DISK_LIMIT;
use crate::engine::hosting::Host;
use crate::paths::{Folders, Paths, Profile};
use crate::ports::AccountNow;
use crate::secrets::Hidden;
use crate::terminal::Colors;

const NONE: &str = "agents = []\n";

/// The entry of a repo in this folder of the home folder.
fn entry(folder: &str, rest: &str) -> String {
    format!("[[repos]]\npath = \"~/{folder}\"\ngithub = \"{REPO}\"\n{rest}\n")
}

fn set(stage: &Stage, text: &str) {
    *stage.settings.lock().expect("no panic") = text.into();
}

/// The settings become this right before a yes is written into them.
fn change_late(stage: &Stage, text: &str) {
    let (settings, text) = (stage.settings.clone(), text.to_string());
    stage.fake.now().meanwhile = Some(Box::new(move || {
        *settings.lock().expect("no panic") = text;
    }));
}

fn settings(stage: &Stage) -> String {
    stage.settings.lock().expect("no panic").clone()
}

async fn with(text: &str) -> Stage {
    let stage = Stage::new().await;
    set(&stage, text);
    stage
}

/// The only question.
fn asked(offer: &AgentOffer) -> &RepoToAllow {
    match &offer.to_allow[..] {
        [only] => only,
        other => panic!("{other:?}"),
    }
}

fn choice<'a>(asked: &'a RepoToAllow, id: &str) -> &'a AgentToAllow {
    let found = asked.agents.iter().find(|agent| agent.id == id);
    found.expect("it is named")
}

/// A yes to an agent that the question names.
fn yes(offer: &AgentOffer, id: &str) -> AgentYes {
    let seen = asked(offer).clone();
    AgentYes {
        story: offer.story.clone(),
        agent: id.into(),
        model: choice(&seen, id).model.clone(),
        seen,
    }
}

async fn say(stage: &Stage, yes: AgentYes) -> AgentAnswer {
    stage.ask(AgentRequest::Allow(Box::new(yes))).await
}

fn failed(answer: AgentAnswer) -> String {
    match answer {
        AgentAnswer::Failed(why) => why,
        other => panic!("{other:?}"),
    }
}

fn asked_again(answer: AgentAnswer) -> AgentOffer {
    match answer {
        AgentAnswer::Changed(offer) => *offer,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn nothing_is_allowed_by_looking() {
    let before = entry("billing", NONE);
    let stage = with(&before).await;
    let offer = stage.look().await;
    let asked = asked(&offer);
    assert_eq!(asked.repo, REPO);
    let folder = stage.dir.path().join("billing").display().to_string();
    assert_eq!(asked.folders, [folder]);
    let claude = choice(asked, "claude");
    assert_eq!((&*claude.name, &claude.why_not), ("Claude Code", &None));
    assert_eq!(settings(&stage), before);
    assert_eq!(offer.repos[0].agents, []);
}

#[tokio::test]
async fn after_the_yes_the_agent_can_start() {
    let stage = with(&entry("billing", "agents = [] # nobody yet\n")).await;
    let yes = yes(&stage.look().await, "claude");
    let offer = match say(&stage, yes).await {
        AgentAnswer::Offer(offer) => *offer,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        settings(&stage),
        entry("billing", "agents = [\"claude\"] # nobody yet\n")
    );
    assert_eq!(offer.to_allow, []);
    assert_eq!(offer.repos[0].agents[0].id, "claude");
    // As after a look, with what others know.
    assert_eq!(offer, stage.look().await);
    assert!(!offer.notes.is_empty());
    assert!(!stage.fake.has_job(), "nothing has started");
    stage.start().await;
    stage.stop().await;
}

#[tokio::test]
async fn all_folders_of_the_repo_allow_it_afterwards() {
    let text = [
        entry("billing", ""),
        entry("api", NONE).replace(REPO, "Shop/Billing-API"),
        entry("gone", NONE),
        entry("folder", NONE).replace(REPO, "shop/other"),
    ];
    let stage = with(&text.concat()).await;
    let offer = stage.look().await;
    let [this, other] = &offer.to_allow[..] else {
        panic!("{:?}", offer.to_allow);
    };
    assert_eq!((&*this.repo, &*other.repo), (REPO, "shop/other"));
    let home = stage.dir.path().display().to_string();
    let folders = [
        format!("{home}/billing"),
        format!("{home}/api"),
        "~/gone".into(),
    ];
    assert_eq!(this.folders, folders);

    let agreed = AgentYes {
        story: key(STORY),
        seen: this.clone(),
        agent: "claude".into(),
        model: None,
    };
    let answer = say(&stage, agreed).await;
    assert!(matches!(answer, AgentAnswer::Offer(_)), "{answer:?}");
    let config = Config::parse(&settings(&stage), Some(stage.dir.path())).expect("fine");
    let there: Vec<_> = config.repos.iter().map(|of| of.agents.len()).collect();
    assert_eq!(there, [1, 1, 0], "not the other repo");
    assert_eq!(config.missing_repos[0].agents.len(), 1);
}

#[tokio::test]
async fn a_repo_with_agents_is_not_asked_about() {
    for folders in [
        [entry("billing", "agents = [\"claude\"]"), String::new()],
        // Even if it can't start in a terminal: the user has decided.
        [entry("billing", "agents = [\"copilot\"]"), String::new()],
        [
            entry("billing", NONE),
            entry("api", "agents = [\"claude\"]"),
        ],
        [
            entry("billing", NONE),
            entry("gone", "agents = [\"claude\"]"),
        ],
    ] {
        let text = folders.concat();
        let stage = with(&text).await;
        assert_eq!(stage.look().await.to_allow, [], "{text}");
    }
}

/// A yes would change nothing there.
#[tokio::test]
async fn a_repo_in_which_nobody_could_start_is_not_asked_about() {
    let no_branch = entry(
        "billing",
        "public_story = true\nbranch = \"{key}..x\"\nagents = []",
    );
    let missing = [
        entry("billing", NONE),
        entry("gone", "jira_projects = [\"PAY\"]\nagents = []"),
    ];
    for text in [no_branch, missing.concat()] {
        let stage = with(&text).await;
        let offer = stage.look().await;
        assert!(offer.repos[0].branch.is_err(), "{text}");
        assert_eq!(offer.to_allow, [], "{text}");
    }
}

#[tokio::test]
async fn a_yes_to_an_older_question_is_asked_again() {
    let first = entry("billing", NONE);
    for now in [
        // Another folder of the repo would get the agent too.
        [&*first, &entry("api", NONE)].concat(),
        // Somebody has decided.
        entry("billing", "agents = [\"opencode: openai/gpt-5\"]"),
        // The folder has another repo by now.
        entry("billing", NONE).replace(REPO, "bank/secret"),
        // Another program would lose the stories.
        entry("billing", "jira_projects = [\"PAY\"]\nagents = []"),
    ] {
        // Before the yes, and in the last moment, when only the one that writes can see it.
        for is_late in [false, true] {
            let stage = with(&first).await;
            let yes = yes(&stage.look().await, "claude");
            if is_late {
                change_late(&stage, &now);
            } else {
                set(&stage, &now);
            }
            let offer = asked_again(say(&stage, yes).await);
            assert_eq!(settings(&stage), now);
            assert_eq!(offer, stage.look().await);
        }
    }
}

/// An offer has to be of the user's account, as anywhere else.
#[tokio::test]
async fn a_yes_on_the_board_of_another_account_changes_nothing() {
    let before = entry("billing", NONE);
    let stage = with(&before).await;
    let yes = yes(&stage.look().await, "claude");
    let other = JiraAccount {
        site: "other.example.com".into(),
        email: "somebody@example.com".into(),
        board: BoardId::Jira(1),
    };
    let screen = (SIZE, Colors::default());
    let request = AgentRequest::Allow(Box::new(yes));
    let why = failed(stage.engine.agent(Some(other), request, screen).await);
    assert!(why.contains("The account changed"), "{why}");
    assert_eq!(settings(&stage), before);
}

/// The settings often leave it out, and then the folder says it.
#[tokio::test]
async fn a_repo_that_only_its_folder_names_can_be_allowed() {
    let stage = with("[[repos]]\npath = \"~/billing\"\n").await;
    let git = stage.dir.path().join("billing/.git");
    let remote = |repo: &str| {
        let text = format!("[remote \"origin\"]\n\turl = https://github.com/{repo}.git\n");
        fs::write(git.join("config"), text).expect("write");
    };
    fs::create_dir(&git).expect("folder");
    fs::write(git.join("HEAD"), "ref: refs/heads/main\n").expect("write");
    remote(REPO);
    let offer = stage.look().await;
    assert_eq!(asked(&offer).repo, REPO);

    remote("bank/secret");
    let before = settings(&stage);
    asked_again(say(&stage, yes(&offer, "claude")).await);
    assert_eq!(settings(&stage), before);

    remote(REPO);
    let answer = say(&stage, yes(&offer, "claude")).await;
    assert!(matches!(answer, AgentAnswer::Offer(_)), "{answer:?}");
    assert!(settings(&stage).contains("agents = [\"claude\"]"));
}

#[tokio::test]
async fn a_program_that_is_not_installed_says_so() {
    let stage = with(&entry("billing", NONE)).await;
    stage.fake.now().installed = Some(vec![Program::Codex]);
    let offer = stage.look().await;
    let agents = &asked(&offer).agents;
    let ids: Vec<_> = agents.iter().map(|agent| &*agent.id).collect();
    // The one that could start is the first one, and none is hidden.
    assert_eq!(ids, ["codex", "claude", "copilot", "opencode", "gemini"]);
    assert_eq!(agents[0].why_not, None);
    let why = agents[1].why_not.as_deref().expect("a reason");
    assert!(why.contains("can't find Claude Code"), "{why}");
    let why = agents[2].why_not.as_deref().expect("a reason");
    assert!(why.contains("can't find GitHub Copilot CLI"), "{why}");
}

/// The other repos don't have to wait for good, and the reason why this one has no agent is
/// still there.
#[tokio::test]
async fn without_a_look_at_the_programs_there_is_a_form_but_no_question() {
    let before = [
        entry("billing", NONE),
        entry("api", "agents = [\"claude\"]").replace(REPO, "shop/api"),
    ];
    let before = before.concat();
    let stage = with(&before).await;
    let yes = yes(&stage.look().await, "claude");
    // Nothing that has to succeed gets less time than usual, so this waits as long as a user.
    stage.fake.now().installed = None;
    let offer = stage.look().await;
    assert_eq!(offer.to_allow, []);
    let why = offer.repos[0].why_not();
    assert!(why.is_some_and(|why| why.contains("allow no agent there")));
    assert_eq!(offer.repos[1].why_not(), None);

    let why = failed(say(&stage, yes).await);
    assert!(why.contains("nothing was changed"), "{why}");
    assert_eq!(settings(&stage), before);
}

#[tokio::test]
async fn where_nobody_is_asked_nobody_looks_for_programs() {
    let stage = with(&entry("billing", "agents = [\"claude\"]")).await;
    stage.look().await;
    let looks = || stage.fake.program_looks.load(Ordering::Relaxed);
    assert_eq!(looks(), 0);
    set(&stage, &entry("billing", NONE));
    stage.look().await;
    assert_eq!(looks(), 1);
}

#[tokio::test]
async fn a_yes_to_an_agent_that_can_not_start_changes_nothing() {
    let before = entry("billing", NONE);
    let stage = with(&before).await;
    let offer = stage.look().await;
    let unknown = AgentYes {
        agent: "cursor".into(),
        ..yes(&offer, "claude")
    };
    let other_model = AgentYes {
        model: Some("opus".into()),
        ..yes(&offer, "claude")
    };
    for yes in [unknown, other_model] {
        failed(say(&stage, yes).await);
        assert_eq!(settings(&stage), before);
    }
}

#[tokio::test]
async fn a_program_with_many_services_is_only_offered_with_a_model_of_the_settings() {
    let repo = entry("billing", NONE);
    let stage = with(&repo).await;
    let offer = stage.look().await;
    let why = choice(asked(&offer), "opencode").why_not.as_deref();
    let why = why.expect("a reason");
    let line = "agents = [\"opencode: anthropic/claude-sonnet-5\"]";
    assert!(why.contains("needs a model"), "{why}");
    assert!(why.contains(line), "{why}");

    let gone = Err(LocalError::Missing("qwen3:8b".into()));
    stage.fake.now().models.insert("qwen3:8b".into(), gone);
    // All models of a service aren't one, and nobody chose a model for another program.
    let programs = "[ai]\nprograms = [\"opencode: ollama/*\", \"claude: opus\", \
                    \"opencode: ollama/qwen3:8b\", \"opencode: openai/gpt-5\", \
                    \"opencode: ollama/qwen3:8b\", \"opencode: lmstudio/x\"]\n";
    set(&stage, &[programs, &*repo].concat());
    let offer = stage.look().await;
    let agents = asked(&offer).agents.iter();
    let able = agents.filter(|agent| agent.why_not.is_none());
    let able: Vec<_> = able.map(|one| (&*one.id, one.model.as_deref())).collect();
    let wanted = [
        ("claude", None),
        ("opencode", Some("ollama/qwen3:8b")),
        ("opencode", Some("openai/gpt-5")),
    ];
    assert_eq!(able, wanted);
    let mut agents = asked(&offer).agents.iter();
    let other = agents.find(|agent| agent.model.as_deref() == Some("lmstudio/x"));
    let why = other.and_then(|agent| agent.why_not.as_deref());
    assert!(why.is_some_and(|why| why.contains("lmstudio")), "{why:?}");

    let agreed = AgentYes {
        model: Some("openai/gpt-5".into()),
        ..yes(&offer, "opencode")
    };
    let answer = say(&stage, agreed).await;
    assert!(matches!(answer, AgentAnswer::Offer(_)), "{answer:?}");
    let now = settings(&stage);
    assert!(
        now.contains("agents = [\"opencode: openai/gpt-5\"]"),
        "{now}"
    );
}

/// Who gets the code has to be on the form before the yes.
#[tokio::test]
async fn the_notes_are_also_about_those_that_could_be_allowed() {
    let programs = "[ai]\nprograms = [\"opencode: ollama/away\"]\n";
    let stage = with(&[programs, &*entry("billing", NONE)].concat()).await;
    let gone = Err(LocalError::Missing("away".into()));
    stage.fake.now().models.insert("away".into(), gone);
    let offer = stage.look().await;
    let about: Vec<_> = offer.notes.iter().map(|note| &*note.agent).collect();
    assert_eq!(about, ["claude", "opencode"], "none about the others");
    let who: Vec<_> = offer
        .notes
        .iter()
        .map(|note| note.receiver.is_some())
        .collect();
    assert_eq!(
        who,
        [true, false],
        "Anthropic, and a model on this computer"
    );
    let local = offer.local("opencode", Some("ollama/away"));
    assert!(local.is_some_and(|note| !note.is_here), "{local:?}");
}

fn lost(program: &str, projects: &[&str]) -> LostStories {
    LostStories {
        program: program.into(),
        projects: projects.iter().map(ToString::to_string).collect(),
    }
}

#[tokio::test]
async fn the_question_says_which_programs_lose_the_stories() {
    let programs = "[ai]\nprograms = [\"claude\", \"copilot\", \"opencode: openai/gpt-5\"]\n";
    let two = [
        programs.into(),
        entry(
            "billing",
            "jira_projects = [\"PAY\", \"SHOP\"]\nagents = []",
        ),
        entry("gone", "jira_projects = [\"pay\", \"OPS\"]\nagents = []"),
        // Copilot can't read those of SHOP anyway.
        entry(
            "api",
            "jira_projects = [\"SHOP\"]\nagents = [\"claude\", \"opencode: openai/gpt-5\"]",
        )
        .replace(REPO, "shop/api"),
    ];
    let stage = with(&two.concat()).await;
    stage.fake.now().installed = Some(vec![Program::Claude, Program::Copilot, Program::OpenCode]);
    let offer = stage.look().await;
    let loses = [
        lost("GitHub Copilot CLI", &["PAY", "OPS"]),
        lost("OpenCode", &["PAY", "SHOP", "OPS"]),
    ];
    assert_eq!(choice(asked(&offer), "claude").loses, loses);

    // Nobody misses a program that isn't there.
    stage.fake.now().installed = Some(vec![Program::Claude, Program::OpenCode]);
    let offer = stage.look().await;
    assert_eq!(choice(asked(&offer), "claude").loses, loses[1..]);

    // Without a project, no story belongs to the repo.
    set(&stage, &entry("billing", NONE));
    let offer = stage.look().await;
    assert_eq!(choice(asked(&offer), "claude").loses, []);
}

/// The user would find out only when they want to write a story.
#[tokio::test]
async fn the_question_says_for_which_stories_no_program_is_left() {
    let repo = entry(
        "billing",
        "jira_projects = [\"PAY\", \"SHOP\"]\nagents = []",
    );
    // For the stories of SHOP, nobody is there today either.
    let other = entry("api", "jira_projects = [\"SHOP\"]\nagents = [\"gemini\"]");
    let other = other.replace(REPO, "shop/api");
    let of = |offer: &AgentOffer, id: &str| choice(asked(offer), id).leaves_none.clone();

    let stage = with(&[&*repo, &*other].concat()).await;
    stage.fake.now().installed = Some(vec![Program::Claude, Program::Codex]);
    let offer = stage.look().await;
    assert_eq!(of(&offer, "claude"), [""; 0], "it can write them itself");
    assert_eq!(of(&offer, "gemini"), ["PAY"]);

    let programs = "[ai]\nprograms = [\"claude: opus\"]\n";
    set(&stage, &[programs, &*repo].concat());
    let offer = stage.look().await;
    assert_eq!(of(&offer, "claude"), [""; 0]);
    assert_eq!(of(&offer, "codex"), ["PAY", "SHOP"]);
}

/// Whoever keeps the stories of a project here for one repo may not think of the other one.
#[tokio::test]
async fn the_question_says_whose_stories_should_stay_on_this_computer() {
    let programs = "[ai]\nprograms = [\"opencode: ollama/qwen3:8b\"]\n";
    let repo = entry(
        "billing",
        "jira_projects = [\"PAY\", \"SHOP\"]\nagents = []",
    );
    let here = entry(
        "api",
        "jira_projects = [\"PAY\"]\nagents = [\"opencode: ollama/qwen3:8b\"]",
    );
    let here = here.replace(REPO, "shop/api");
    let stage = with(&[programs, &*repo, &*here].concat()).await;
    let of = |offer: &AgentOffer, id: &str| choice(asked(offer), id).takes_out.clone();
    let offer = stage.look().await;
    assert_eq!(of(&offer, "claude"), ["PAY"]);
    assert_eq!(of(&offer, "opencode"), [""; 0], "its model runs here too");

    let away = here.replace("ollama/qwen3:8b", "openai/gpt-5");
    set(&stage, &[programs, &*repo, &*away].concat());
    assert_eq!(of(&stage.look().await, "claude"), [""; 0]);
}

/// It writes none today, so nobody loses anything.
#[tokio::test]
async fn a_program_without_the_model_that_it_needs_loses_nothing() {
    let repo = entry("billing", "jira_projects = [\"PAY\"]\nagents = []");
    let stage = with(&repo).await;
    let offer = stage.look().await;
    assert_eq!(choice(asked(&offer), "claude").loses, []);
}

#[tokio::test]
async fn a_program_that_keeps_one_of_its_models_loses_nothing() {
    let programs = "[ai]\nprograms = [\"opencode: openai/gpt-5\", \"opencode: anthropic/x\"]\n";
    let text = [
        programs.into(),
        entry(
            "billing",
            "jira_projects = [\"PAY\", \"SHOP\"]\nagents = []",
        ),
        // For the stories of SHOP, only this model counts today.
        entry(
            "api",
            "jira_projects = [\"SHOP\"]\nagents = [\"opencode: anthropic/x\"]",
        )
        .replace(REPO, "shop/api"),
    ];
    let stage = with(&text.concat()).await;
    let offer = stage.look().await;
    let loses = |model: Option<&str>| {
        let mut agents = asked(&offer).agents.iter();
        let agent = agents.find(|one| one.why_not.is_none() && one.model.as_deref() == model);
        agent.expect("it is named").loses.clone()
    };
    assert_eq!(loses(Some("openai/gpt-5")), [lost("OpenCode", &["SHOP"])]);
    assert_eq!(loses(Some("anthropic/x")), []);
    assert_eq!(loses(None), [lost("OpenCode", &["PAY", "SHOP"])]);
}

/// The settings change once before the engine reads them for the yes, and once more before it
/// writes. In the end, the question is the same again.
#[tokio::test]
async fn only_the_folders_of_the_last_moment_get_the_agent() {
    let one = entry("billing", NONE);
    let both = [&*one, &entry("api", NONE)].concat();
    let other = [&*one, &entry("api", NONE).replace(REPO, "bank/secret")].concat();
    // Another repo would get it, or a folder that the user saw would be left out.
    for (seen, read, last) in [(&one, &both, &other), (&both, &one, &both)] {
        let stage = with(seen).await;
        let yes = yes(&stage.look().await, "claude");
        set(&stage, read);
        change_late(&stage, last);
        let offer = asked_again(say(&stage, yes).await);
        assert_eq!(settings(&stage), **last);
        assert_eq!(offer, stage.look().await);
    }
}

#[tokio::test]
async fn a_refused_yes_says_that_nothing_was_changed_even_without_a_form() {
    for now in [
        entry("billing", "agents = [\"nobody\"]"),
        "[[repos]]\npath = \"~/billing\"\n".into(),
        String::new(),
    ] {
        for is_late in [false, true] {
            let stage = with(&entry("billing", NONE)).await;
            let yes = yes(&stage.look().await, "claude");
            if is_late {
                change_late(&stage, &now);
            } else {
                set(&stage, &now);
            }
            let why = failed(say(&stage, yes).await);
            // A mistake in the last moment is found by the part that writes.
            let is_said = ["nothing was changed", "could not change"];
            let is_said = is_said.iter().any(|x| why.to_lowercase().contains(x));
            assert!(is_said, "{why}");
            assert!(why.len() > 60, "and what is wrong: {why}");
            assert_eq!(settings(&stage), now);
        }
    }
}

/// The agent couldn't start for an issue anyway.
#[tokio::test]
async fn where_no_agent_can_start_a_yes_changes_nothing() {
    let before = entry("billing", NONE);
    let stage = with(&before).await;
    let yes = yes(&stage.look().await, "claude");
    let on_github = AccountNow::Known(account_on_github());
    stage.engine.lock().note_service(&on_github);
    let why = failed(say(&stage, yes).await);
    assert_eq!(why, IssueGap::Agents.why());
    assert_eq!(settings(&stage), before);
}

/// The other tests write in their own way.
#[tokio::test]
async fn on_this_computer_a_yes_goes_into_the_file_of_the_profile() {
    let stage = Stage::without_agents().await;
    let home = stage.dir.path();
    let folders = Folders {
        config: home.join("config"),
        data: home.join("data"),
        runtime: None,
        temp: home.to_path_buf(),
    };
    let paths = Paths::in_folders(&folders, 1000, &Profile::default());
    let repo = home.join("billing");
    let before = format!("[[repos]]\npath = {repo:?}\nagents = []\n");
    fs::create_dir_all(paths.config_file.parent().expect("a folder")).expect("folder");
    fs::write(&paths.config_file, &before).expect("write");
    let host = Host::of_computer(&stage.engine, &paths, Hidden::default());
    let save = host.save_yes.clone().expect("it can save");
    let yes = Yes {
        folders: vec![repo],
        agent: AgentEntry {
            name: "claude".into(),
            model: None,
        },
    };
    let text = || fs::read_to_string(&paths.config_file).expect("read");

    assert_eq!(save(&yes, &|_| false), Ok(Allowed::Changed));
    assert_eq!(text(), before);
    let is_still = |now: &Config| now.repos.len() == 1;
    assert_eq!(save(&yes, &is_still), Ok(Allowed::Now));
    assert_eq!(text(), before.replace("[]", "[\"claude\"]"));
}

#[tokio::test]
async fn settings_that_can_not_be_written_say_so() {
    let before = entry("billing", NONE);
    let stage = with(&before).await;
    let yes = yes(&stage.look().await, "claude");
    stage.fake.now().save_fails = Some(SaveFails::Before);
    // The line to add stays on a line of its own.
    let why = failed(say(&stage, yes).await);
    assert_eq!(why, "The disk is full.\nWrite it yourself.");
    assert_eq!(settings(&stage), before);
}

/// The settings are changed by then, so the user has to hear it.
#[tokio::test]
async fn a_yes_counts_even_if_the_new_form_can_not_be_made() {
    let stage = with(&entry("billing", NONE)).await;
    let yes = yes(&stage.look().await, "claude");
    stage.fake.now().save_fails = Some(SaveFails::After);
    let why = failed(say(&stage, yes).await);
    let start = "Your settings allow Claude Code in shop/billing-api now, but ";
    assert!(why.starts_with(start), "{why}");
}

/// The settings must not change some time after the user has heard that they don't.
#[tokio::test]
async fn a_yes_that_takes_too_long_is_not_written_later() {
    let before = entry("billing", NONE);
    let stage = with(&before).await;
    let agreed = yes(&stage.look().await, "claude");
    let (begin, begun) = tokio::sync::oneshot::channel();
    let (go_on, held) = std::sync::mpsc::channel::<()>();
    stage.fake.now().meanwhile = Some(Box::new(move || {
        begin.send(()).expect("the test waits");
        // Without a limit in the engine, the test has to end too.
        let _ = held.recv_timeout(Duration::from_secs(10));
    }));
    // The disk holds the yes for as long as it takes to give up. Only this clock moves, so it
    // doesn't matter how fast the computer is.
    let too_long = async {
        let begun = time::timeout(Duration::from_secs(10), begun).await;
        begun.expect("in time").expect("the disk begins");
        time::pause();
        time::advance(DISK_LIMIT + Duration::from_millis(1)).await;
    };
    let (answer, ()) = tokio::join!(say(&stage, agreed.clone()), too_long);
    time::resume();
    let why = failed(answer);
    assert!(why.contains("nothing was changed"), "{why}");

    go_on.send(()).expect("the disk waits");
    // It has the settings to itself from before this file until it is done.
    let file = stage.dir.path().join("config.toml");
    wait_until(|| file.exists()).await;
    assert_eq!(settings(&stage), before);

    // It isn't lost for good.
    let answer = say(&stage, agreed).await;
    assert!(matches!(answer, AgentAnswer::Offer(_)), "{answer:?}");
}

#[tokio::test]
async fn a_disk_that_answers_too_late_changes_nothing_any_more() {
    let short = Duration::from_millis(50);
    let (tell, told) = std::sync::mpsc::channel();
    let slow = within(short, move |may_write: &dyn Fn() -> bool| {
        std::thread::sleep(short * 6);
        tell.send(may_write()).expect("the test waits");
        Ok(Allowed::Changed)
    });
    let why = slow.await.expect_err("it took too long");
    assert!(why.contains("nothing was changed"), "{why}");
    sleep(short * 8).await;
    assert_eq!(told.try_recv(), Ok(false));

    // Nobody knows what becomes of one that hangs while it writes.
    let slow = within(short, move |may_write: &dyn Fn() -> bool| {
        assert!(may_write());
        std::thread::sleep(short * 6);
        Ok(Allowed::Now)
    });
    let why = slow.await.expect_err("it took too long");
    assert!(why.contains("may still"), "{why}");
}
