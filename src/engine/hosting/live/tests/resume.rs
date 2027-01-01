//! Going on with an agent that has ended, and what one that runs has not saved.

use std::time::Duration;

use tokio::time::timeout;
use uuid::Uuid;

use super::stage::*;
use crate::agent::live::NotOpened;
use crate::domain::{
    Actor, AgentAnswer, AgentRequest, BoardId, How, JiraAccount, OpenWork, Session, SessionState,
};
use crate::engine::hosting::folders::{NotOpen, NotReady};
use crate::engine::works::{Prepared, TestRun};
use crate::git::{Had, Harmless};
use crate::protocol::ActionOutcome;
use crate::store::{Program, SavedSession};

const CAN_NOT: &str = "This session can't go on. Start an agent for its story instead: it finds \
                       the files as they are.";
const BRANCH: &str = "feat/PAY-155";
const BUSY: &str = "Another agent still works on PAY-155 or on the branch feat/PAY-155";

fn failed(answer: AgentAnswer) -> String {
    match answer {
        AgentAnswer::Failed(why) => why,
        other => panic!("{other:?}"),
    }
}

fn started(answer: AgentAnswer) -> Uuid {
    match answer {
        AgentAnswer::Started(session) => session,
        other => panic!("{other:?}"),
    }
}

impl Stage {
    /// An agent that worked, was stopped and is put away. Its folder is still there.
    async fn ended(&self) -> Uuid {
        let id = self.start().await;
        self.fake.job();
        self.engine.terminals().stop(id).expect("runs");
        self.until_put_away(id).await;
        self.fake.now().before = Ok(Some(BRANCH.into()));
        id
    }

    /// The note comes a moment before the end, so it tries until that is over.
    async fn resume(&self, id: Uuid) -> AgentAnswer {
        loop {
            let answer = self.ask(AgentRequest::Resume(id)).await;
            match &answer {
                AgentAnswer::Failed(why) if why.starts_with("Another agent still works") => {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                _ => return answer,
            }
        }
    }

    fn session(&self, id: Uuid) -> Session {
        let now = self.snapshot();
        let found = now.sessions.iter().find(|session| session.id == id);
        found.expect("a session").clone()
    }

    fn saved_agent(&self, agent: &str) -> SavedSession {
        SavedSession {
            id: Uuid::new_v4(),
            account: self.account(),
            program: Program::Agent {
                agent: agent.into(),
                story: crate::domain::fixtures::key(STORY),
                repo: REPO.into(),
            },
            folder: self.fake.folder.clone(),
            conversation: Some(Uuid::new_v4().to_string()),
            state: SessionState::Ended(How::Stopped),
            since: jiff::Timestamp::now(),
            notes: Vec::new(),
            open_push: None,
        }
    }
}

/// What the settings say now counts, not what they said at its first start.
#[tokio::test]
async fn after_a_limit_it_goes_on_by_itself_only_if_the_settings_say_so() {
    let stage = Stage::new().await;
    let before = stage.settings.lock().expect("no panic").clone();
    let mut id = stage.ended().await;
    for (line, expected) in [("continue_after_limit = true\n", true), ("", false)] {
        *stage.settings.lock().expect("no panic") = format!("{line}{before}");

        id = started(stage.resume(id).await);

        assert_eq!(stage.fake.job().continues_after_limit, expected);
        stage.engine.terminals().stop(id).expect("runs");
        stage.until_put_away(id).await;
        stage.fake.now().before = Ok(Some(BRANCH.into()));
    }
}

/// No form comes before that, so the session says it.
#[tokio::test]
async fn an_agent_that_goes_on_says_that_localhost_is_open_by_now() {
    for (shares_localhost, expected) in [(true, 1), (false, 0)] {
        let stage = Stage::new().await;
        stage.fake.share_localhost(shares_localhost);
        let id = stage.ended().await;
        let before = stage.settings.lock().expect("no panic").clone();
        *stage.settings.lock().expect("no panic") = format!("{before}localhost_on_macos = true\n");
        stage.fake.now().network.open_localhost = true;

        let id = started(stage.resume(id).await);

        stage.engine.terminals().stop(id).expect("runs");
        let notes = stage.until_put_away(id).await.notes;
        let told = notes
            .iter()
            .filter(|x| x.starts_with("Others in your network"));
        assert_eq!(told.count(), expected, "{notes:?}");
    }
}

#[tokio::test]
async fn an_agent_goes_on_with_its_conversation_in_the_same_folder() {
    let stage = Stage::new().await;
    let first = stage.start().await;
    let before = stage.fake.job();
    assert!(!stage.session(first).can_resume, "it runs");
    stage.engine.terminals().stop(first).expect("runs");
    stage.until_put_away(first).await;
    stage.fake.now().before = Ok(Some(BRANCH.into()));
    assert!(stage.session(first).can_resume);
    let done = stage.fake.did().len();

    let second = started(stage.resume(first).await);

    let job = stage.fake.job();
    assert_eq!(job.conversation.id, before.conversation.id);
    assert!(job.conversation.is_started);
    assert!(job.brief.is_none(), "it is told nothing new");
    assert_eq!(job.choice, before.choice);
    let did = stage.fake.did();
    let opened = format!("open {REPO} {BRANCH} again");
    assert!(did[done..].contains(&opened), "{did:?}");
    let (old, new) = (stage.session(first), stage.session(second));
    assert_ne!(first, second);
    assert!(!old.can_resume, "only one may go on with it");
    assert_eq!((&new.story, &new.repo), (&old.story, &old.repo));
    assert_eq!((&new.agent, &new.account), (&old.agent, &old.account));
    assert!(!new.state.is_over());
    let now = stage.snapshot();
    let resume = now.log.iter().find(|entry| entry.what == "resume claude");
    assert_eq!(resume.expect("the log says it").actor, Actor::Me);
    assert_eq!(failed(stage.resume(first).await), CAN_NOT);

    // The same is possible again and again.
    stage.engine.terminals().stop(second).expect("runs");
    stage.until_put_away(second).await;
    started(stage.resume(second).await);
    let again = stage.fake.job().conversation;
    assert_eq!(again.id, before.conversation.id);
}

/// The form asks, and nothing asks here.
#[tokio::test]
async fn an_agent_whose_commits_were_taken_out_does_not_go_on_and_the_user_hears_where_to_ask() {
    let stage = Stage::new().await;
    let first = stage.ended().await;
    let (why, instead) = ("It has a commit.".into(), "Merge it.".into());
    stage.fake.now().opens = Err(NotOpen::NeedsFresh { why, instead });
    let done = stage.fake.did().len();

    let why = failed(stage.resume(first).await);

    assert!(why.starts_with("It has a commit. Start an agent"), "{why}");
    let looked = format!("branch of {REPO}");
    let opened = format!("open {REPO} {BRANCH} again");
    assert_eq!(stage.fake.did()[done..], [looked, opened]);
    assert!(stage.session(first).can_resume);
}

#[tokio::test]
async fn an_agent_goes_on_after_the_engine_was_stopped_or_killed() {
    let mut stage = Stage::new().await;
    let first = stage.start().await;
    let conversation = stage.fake.job().conversation.id;
    stage.stop().await;
    stage.fake.now().before = Ok(Some(BRANCH.into()));
    stage.next_engine().await;
    let ended = stage.session(first).state;
    assert_eq!(ended, SessionState::Ended(How::EngineStopped));

    let second = started(stage.resume(first).await);
    assert_eq!(stage.fake.job().conversation.id, conversation);
    stage.stop().await;

    // As after a power cut: the last thing that was saved says that it runs.
    let saved = SavedSession {
        state: SessionState::Running { quiet_since: None },
        ..stage.saved_agent("claude")
    };
    stage.save(std::slice::from_ref(&saved));
    stage.next_engine().await;
    assert_ne!(second, saved.id);
    let ended = stage.session(saved.id).state;
    assert_eq!(ended, SessionState::Ended(How::EngineLost));

    started(stage.resume(saved.id).await);
    let again = stage.fake.job().conversation.id.to_string();
    assert_eq!(Some(again), saved.conversation);
}

/// The board may be empty after the start of the computer, or be about something else.
#[tokio::test]
async fn an_agent_goes_on_whatever_the_board_shows() {
    let stage = Stage::new().await;
    let id = stage.ended().await;
    let account = Some(JiraAccount {
        email: "other@example.com".into(),
        site: "other.example.com".into(),
        board: BoardId::Jira(1),
    });
    let ask = || {
        let screen = (SIZE, crate::terminal::Colors::default());
        let request = AgentRequest::Resume(id);
        stage.engine.agent(account.clone(), request, screen)
    };
    let mut answer = ask().await;
    // Its work is still being put away.
    while matches!(&answer, AgentAnswer::Failed(why) if why.starts_with("Another agent")) {
        answer = ask().await;
    }

    let new = started(answer);
    assert_eq!(stage.session(new).account, stage.account(), "still its own");
}

#[tokio::test]
async fn only_an_ended_conversation_of_claude_can_go_on() {
    let mut stage = Stage::new().await;
    stage.stop().await;
    let claude = |change: fn(&mut SavedSession)| {
        let mut saved = stage.saved_agent("claude");
        change(&mut saved);
        saved
    };
    let saved = [
        stage.saved_agent("opencode"),
        stage.saved_agent("copilot"),
        claude(|saved| saved.conversation = None),
        claude(|saved| saved.program = Program::Shell),
        claude(|saved| saved.conversation = Some("not an ID".into())),
    ];
    stage.save(&saved);
    stage.next_engine().await;
    stage.fake.now().before = Ok(Some(BRANCH.into()));

    for id in saved.iter().map(|saved| saved.id).chain([Uuid::new_v4()]) {
        assert_eq!(failed(stage.resume(id).await), CAN_NOT);
    }
    let running = stage.start().await;
    assert_eq!(failed(stage.resume(running).await), CAN_NOT);

    for id in saved[..3].iter().map(|saved| saved.id) {
        assert!(!stage.session(id).can_resume);
    }
}

#[tokio::test]
async fn an_agent_does_not_go_on_without_its_folder() {
    let stage = Stage::new().await;
    let id = stage.ended().await;
    let done = stage.fake.did().len();
    for (before, why) in [
        (
            Ok(None),
            "Its work folder is gone, so the agent can't go on there. If :saved lists it, \
             put it back from there and try again. Otherwise start an agent for the story.",
        ),
        (Err(failure("The disk is away")), "The disk is away."),
    ] {
        stage.fake.now().before = before;
        assert_eq!(failed(stage.resume(id).await), why);
    }
    assert!(!stage.fake.has_job());
    let did = &stage.fake.did()[done..];
    assert!(did.iter().all(|x| x.starts_with("branch of")), "{did:?}");
    assert!(stage.session(id).can_resume, "it can be tried again");
}

#[tokio::test]
async fn an_agent_goes_on_only_as_the_settings_allow_it_now() {
    let stage = Stage::new().await;
    let id = stage.ended().await;
    let set = |text: &str| *stage.settings.lock().expect("no panic") = text.into();

    for (settings, why) in [
        (
            "[[repos]]\npath = \"~/billing\"\ngithub = \"shop/billing-api\"\nagents = []\n",
            "Your settings don't name claude for shop/billing-api any more, so it can't go on. Add \
             it to \"agents\" of the repo there, or start another agent for the story.",
        ),
        (
            "",
            "Your settings don't name claude for shop/billing-api any more, so it can't go on. Add \
             it to \"agents\" of the repo there, or start another agent for the story.",
        ),
    ] {
        set(settings);
        assert_eq!(failed(stage.resume(id).await), why);
    }
    set(&of_repo(
        "\n[[repos]]\npath = \"~/api\"\ngithub = \"shop/billing-api\"\n",
    ));
    let why = failed(stage.resume(id).await);
    assert!(why.starts_with("Your settings don't allow claude"), "{why}");
    set("[[");
    failed(stage.resume(id).await);
    assert!(!stage.fake.has_job(), "no login was opened");

    set(&of_repo(""));
    started(stage.resume(id).await);
}

#[tokio::test]
async fn an_agent_that_leaves_the_settings_meanwhile_does_not_go_on() {
    let stage = Stage::new().await;
    let id = stage.ended().await;
    let settings = stage.settings.clone();
    stage.fake.now().meanwhile = Some(Box::new(move || {
        *settings.lock().expect("no panic") = String::new();
    }));
    let done = stage.fake.did().len();

    let why = failed(stage.resume(id).await);

    assert_eq!(
        why,
        "Your settings changed meanwhile, so no agent has started. Try again."
    );
    let did = stage.fake.did();
    assert_eq!(did[did.len() - 2..], ["login back", "leave"], "{did:?}");
    assert!(did.len() > done);
    assert!(stage.session(id).can_resume);
}

/// It has read the issue, but the user can have changed their mind since.
#[tokio::test]
async fn an_agent_goes_on_with_an_issue_only_if_its_own_repo_allows_it() {
    let mut stage = Stage::new().await;
    stage.stop().await;
    let mut saved = stage.saved_agent("claude");
    saved.program = Program::Agent {
        agent: "claude".into(),
        story: crate::domain::fixtures::key("shop/web#12"),
        repo: REPO.into(),
    };
    stage.save(std::slice::from_ref(&saved));
    let with_web = |agents: &str| {
        let web = "[[repos]]\npath = \"~/api\"\ngithub = \"shop/web\"";
        format!("{}\n{web}\nagents = {agents}\n", of_repo(""))
    };
    let (strict, both) = (with_web("[\"codex\"]"), with_web("[\"claude\", \"codex\"]"));
    let settings = stage.settings.clone();
    let set = |text: &str| *settings.lock().expect("no panic") = text.into();
    set(&strict);
    stage.next_engine().await;
    stage.fake.now().before = Ok(Some(BRANCH.into()));

    let why = failed(stage.resume(saved.id).await);
    let expected = "This story is an issue of shop/web, and your settings don't allow claude \
        there. Add it to \"agents\" of that repo too.";
    assert_eq!(why, expected);
    assert!(!stage.fake.has_job());

    set(&both);
    let meanwhile = settings.clone();
    stage.fake.now().meanwhile = Some(Box::new(move || {
        *meanwhile.lock().expect("no panic") = strict;
    }));
    let why = failed(stage.resume(saved.id).await);
    let changed = "Your settings changed meanwhile, so no agent has started. Try again.";
    assert_eq!(why, changed);

    set(&both);
    started(stage.resume(saved.id).await);
}

#[tokio::test]
async fn an_agent_does_not_go_on_with_what_is_taken_out_meanwhile() {
    for index in 0..3 {
        let stage = Stage::new().await;
        let line = stage.give_all()[index];
        let id = stage.ended().await;
        stage.take_out_meanwhile(line);

        let why = failed(stage.resume(id).await);

        assert!(
            why.starts_with("Your settings changed meanwhile"),
            "{line}{why}"
        );
        assert!(stage.session(id).can_resume);
    }
}

#[tokio::test]
async fn an_agent_that_can_not_go_on_leaves_nothing_and_can_be_tried_again() {
    let stage = Stage::new().await;
    let id = stage.ended().await;
    let sessions = stage.snapshot().sessions.len();

    stage.fake.now().opens = Err(failure("The disk is full").into());
    assert_eq!(failed(stage.resume(id).await), "The disk is full.");
    stage.fake.now().opens = Ok(());

    stage.fake.now().login_opens = Err(NotOpened::NeedsLogin {
        why: "Log in again.".into(),
        command: "claude".into(),
    });
    let answer = stage.resume(id).await;
    let AgentAnswer::NeedsLogin { why, command, .. } = answer else {
        panic!("{answer:?}");
    };
    assert_eq!((&*why, &*command), ("Log in again.", "claude"));
    assert_eq!(stage.fake.did().last().expect("something"), "leave");
    stage.fake.job();
    stage.fake.now().login_opens = Ok(());

    let program = std::mem::replace(&mut stage.fake.now().program, "/no/such".into());
    failed(stage.resume(id).await);
    let did = stage.fake.did();
    assert_eq!(did[did.len() - 2..], ["login back", "leave"], "{did:?}");
    stage.fake.job();
    stage.fake.now().program = program;

    assert!(stage.session(id).can_resume);
    assert_eq!(stage.snapshot().sessions.len(), sessions);
    started(stage.resume(id).await);
}

/// Also of two windows that ask at the same moment.
#[tokio::test]
async fn only_one_goes_on_with_a_conversation() {
    let stage = Stage::new().await;
    let id = stage.ended().await;
    stage.until_free().await;

    let ask = || stage.ask(AgentRequest::Resume(id));
    let answers = <[AgentAnswer; 2]>::from(tokio::join!(ask(), ask()));

    let begun = answers.iter();
    let begun = begun.filter(|answer| matches!(answer, AgentAnswer::Started(_)));
    assert_eq!(begun.count(), 1, "{answers:?}");
    stage.fake.job();
}

impl Stage {
    /// The last note comes a moment before the end.
    async fn until_free(&self) {
        while self.is_taken() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn is_taken(&self) -> bool {
        let host = self.engine.host().expect("a host");
        let story = crate::domain::fixtures::key(STORY);
        host.claim(REPO, BRANCH, &story).is_err()
    }
}

/// Both would change the same files.
#[tokio::test]
async fn an_agent_does_not_go_on_beside_another_one() {
    let mut stage = Stage::new().await;
    stage.run().await;
    let id = stage.ended().await;
    stage.until_free().await;
    let other = stage.start().await;
    stage.fake.job();
    let why = failed(stage.ask(AgentRequest::Resume(id)).await);
    assert!(why.starts_with(BUSY), "{why}");

    stage.engine.terminals().stop(other).expect("runs");
    stage.until_put_away(other).await;
    stage.until_free().await;
    let outcome = stage.hand_over(BRANCH).await;
    assert!(matches!(outcome, ActionOutcome::Done(_)), "{outcome:?}");
    let why = failed(stage.ask(AgentRequest::Resume(id)).await);
    assert!(why.starts_with(BUSY), "{why}");
    assert!(!stage.fake.has_job());
    stage.stop().await;
}

/// After a start of the engine, it takes a while until it knows its works.
#[tokio::test]
async fn no_agent_starts_beside_a_work_that_is_not_loaded_yet() {
    let mut stage = Stage::new().await;
    stage.run().await;
    let id = stage.ended().await;
    stage.until_free().await;
    let outcome = stage.hand_over(BRANCH).await;
    assert!(matches!(outcome, ActionOutcome::Done(_)), "{outcome:?}");
    stage.stop().await;
    stage.next_engine().await;
    assert!(stage.snapshot().works.is_none(), "nobody has loaded them");

    let resumed = failed(stage.ask(AgentRequest::Resume(id)).await);
    let begun = failed(stage.begin_with(stage.seen().await).await);

    for why in [resumed, begun] {
        assert!(why.starts_with(BUSY), "{why}");
    }
    assert!(!stage.fake.has_job());
}

#[tokio::test]
async fn no_agent_starts_while_nobody_knows_who_else_works_there() {
    let stage = Stage::new().await;
    let id = stage.ended().await;
    stage.until_free().await;
    let seen = stage.seen().await;
    let database = rusqlite::Connection::open(stage.dir.path().join("data.db"));
    let database = database.expect("a database");
    let rename = |from, to| {
        let done = database.execute_batch(&format!("ALTER TABLE {from} RENAME TO {to}"));
        done.expect("rename");
    };
    rename("works", "away");

    let resumed = failed(stage.ask(AgentRequest::Resume(id)).await);
    let begun = failed(stage.begin_with(seen).await);

    for why in [resumed, begun] {
        let text = "The database can't be read, so nobody knows whether another agent works there. \
                    No agent has started.";
        assert!(why.starts_with(text), "{why}");
    }
    assert!(!stage.fake.has_job());
    rename("away", "works");
    started(stage.ask(AgentRequest::Resume(id)).await);
}

/// The names of repos on GitHub are the same in small and big letters.
#[tokio::test]
async fn an_agent_goes_on_after_the_repo_is_written_in_another_way() {
    let stage = Stage::new().await;
    let id = stage.ended().await;
    *stage.settings.lock().expect("no panic") = of_repo("").replace(REPO, "Shop/Billing-API");
    started(stage.resume(id).await);
}

#[tokio::test]
async fn an_agent_goes_on_with_the_model_that_the_settings_name_now() {
    let stage = Stage::new().await;
    let id = stage.ended().await;
    let settings = of_repo("").replace("\"claude\"", "\"claude: opus\"");
    *stage.settings.lock().expect("no panic") = settings;
    started(stage.resume(id).await);
    assert_eq!(stage.fake.job().choice.model.as_deref(), Some("opus"));
}

#[tokio::test]
async fn everybody_sees_that_an_agent_is_about_to_go_on() {
    for minutes in [None, Some(7)] {
        let stage = Stage::new().await;
        let session = stage.ended().await;
        stage.until_free().await;
        let request = match minutes {
            None => AgentRequest::Resume(session),
            Some(minutes) => {
                let settings = of_repo("setup = \"npm ci\"\nsetup_minutes = 7\n");
                *stage.settings.lock().expect("no panic") = settings;
                stage.fake.now().had = Ok(Had::RunsAgain);
                AgentRequest::ResumeAfterSetup { session, minutes }
            }
        };
        stage.fake.now().opens_slowly = true;
        let mut going_on = std::pin::pin!(stage.ask(request));
        let is_early = timeout(Duration::from_millis(100), &mut going_on).await;
        assert!(is_early.is_err(), "it didn't wait");
        assert!(stage.snapshot().is_at_work, "{minutes:?}");

        stage.fake.go_on.notify_one();
        started(going_on.await);
        assert!(!stage.snapshot().is_at_work, "{minutes:?}");
    }
}

/// Otherwise its folder and its login would be left behind.
#[tokio::test]
async fn the_engine_ends_only_after_an_agent_that_goes_on_is_there_or_not() {
    let stage = Stage::new().await;
    let id = stage.ended().await;
    stage.until_free().await;
    stage.fake.now().opens_slowly = true;
    let mut going_on = std::pin::pin!(stage.ask(AgentRequest::Resume(id)));
    let is_early = timeout(Duration::from_millis(100), &mut going_on).await;
    assert!(is_early.is_err(), "it didn't wait");

    let mut stopping = std::pin::pin!(stage.stop());
    let is_early = timeout(Duration::from_millis(300), &mut stopping).await;
    assert!(is_early.is_err(), "it left the agent alone");
    stage.fake.go_on.notify_one();
    let (answer, ()) = tokio::join!(going_on, stopping);

    failed(answer);
    assert_eq!(stage.fake.did().last(), Some(&"leave".into()));
}

/// Its folder is the business of the user.
#[tokio::test]
async fn nobody_looks_for_open_work_of_a_shell() {
    let stage = Stage::new().await;
    let env = vec![
        ("SHELL".into(), "/bin/sh".into()),
        ("PATH".into(), "/usr/bin:/bin".into()),
    ];
    let folder = stage.fake.folder.clone();
    let colors = crate::terminal::Colors::default();
    let shell = stage
        .engine
        .start_shell_with(env, folder, SIZE, colors)
        .await;
    let shell = shell.expect("starts");
    let answer = stage.ask(AgentRequest::OpenWork(shell)).await;
    assert_eq!(failed(answer), "It has ended already.");
    assert_eq!(stage.fake.did(), [""; 0]);
    stage.engine.terminals().stop(shell).expect("it runs");
}

#[tokio::test]
async fn before_a_stop_the_engine_says_what_is_not_saved() {
    let stage = Stage::new().await;
    let id = stage.start().await;
    stage.fake.now().before = Ok(Some(BRANCH.into()));
    let open = OpenWork {
        files: 3,
        commits: 2,
        has_more: true,
        has_repos: true,
    };
    stage.fake.now().open_work = Ok(open);
    let ask = || stage.ask(AgentRequest::OpenWork(id));

    assert_eq!(ask().await, AgentAnswer::OpenWork(open));
    let looked = format!("open work {REPO} {BRANCH}");
    assert!(stage.fake.did().contains(&looked));

    // What nobody could read is not the same as nothing.
    stage.fake.now().open_work = Err(failure("The disk is away"));
    assert_eq!(failed(ask().await), "The disk is away.");
    stage.fake.now().before = Err(failure("The settings are broken"));
    assert_eq!(failed(ask().await), "The settings are broken.");
    stage.fake.now().before = Ok(None);
    assert_eq!(failed(ask().await), "Its work folder is gone.");

    stage.engine.terminals().stop(id).expect("runs");
    stage.until_put_away(id).await;
    assert_eq!(failed(ask().await), "It has ended already.");
}

#[tokio::test(start_paused = true)]
async fn a_look_that_takes_too_long_says_so() {
    let stage = Stage::new().await;
    let id = stage.start().await;
    stage.fake.now().before = Ok(Some(BRANCH.into()));
    stage.fake.now().open_work_hangs = true;
    let answer = stage.ask(AgentRequest::OpenWork(id)).await;
    assert_eq!(failed(answer), "The look took too long.");
}

/// Only the form for a new agent has room for what a setup writes.
#[tokio::test]
async fn an_agent_whose_setup_fails_now_does_not_go_on() {
    let stage = Stage::new().await;
    let id = stage.ended().await;
    // It counts as it is now, and the user has it in the settings.
    *stage.settings.lock().expect("no panic") = of_repo("setup = \"npm ci\"\n");
    let end = crate::agent::TestEnd {
        how: crate::agent::TestStop::TimeUp,
        code: None,
        output: "a secret".into(),
        tests: Vec::new(),
        is_whole: true,
        is_memory_open: false,
        blocked: Vec::new(),
    };
    let run = TestRun {
        command: "npm ci".into(),
        is_setup: true,
        end,
    };
    stage.fake.now().prepared = Some(Ok(Prepared::Failed {
        run,
        left: Some("The setup changed total.rs".into()),
    }));
    stage.fake.now().lost = Some("All changes in a.rs are gone.".into());

    let why = failed(stage.resume(id).await);

    assert_eq!(
        why,
        "All changes in a.rs are gone. The setup failed, so the agent can't go on. Start an agent \
         for the story instead: the form shows what you can do about it. The setup changed total.rs."
    );
    assert!(!stage.fake.has_job());
    stage.fake.now().prepared = Some(Ok(Prepared::Already));
    started(stage.resume(id).await);
}

/// The command runs with what the agent can read, so the user sees it first.
#[tokio::test]
async fn an_agent_does_not_go_on_with_a_setup_that_nobody_was_shown() {
    let stage = Stage::new().await;
    let id = stage.ended().await;
    let before = stage.fake.did().len();
    stage.fake.now().had = Ok(Had::NotAll);

    let why = failed(stage.resume(id).await);

    assert_eq!(
        why,
        "Your settings name a setup or files that its work folder hasn't had yet, so the agent \
         can't go on. Start an agent for the story instead: the form shows what you can do about it."
    );
    let is_look = |what: &String| what.starts_with("branch of");
    assert!(stage.fake.did()[before..].iter().all(is_look));
    stage.fake.now().had = Err(failure("Nobody could look there"));
    assert_eq!(failed(stage.resume(id).await), "Nobody could look there.");
    // The branch is free again.
    stage.fake.now().had = Ok(Had::All);
    started(stage.resume(id).await);
}

/// Nobody sees the files before that, so the copies tell what the user knew.
#[tokio::test]
async fn an_agent_does_not_go_on_with_a_new_secret() {
    let stage = Stage::new().await;
    let id = stage.ended().await;
    stage.fake.now().not_ready = Some(NotReady::MayBeSecret("plain.toml".into()));

    let why = failed(stage.resume(id).await);

    assert_eq!(
        why,
        "The agent can't go on, because this may hold secrets by now: plain.toml. Start an agent \
         for the story instead: the form shows what you can do about it."
    );
    assert!(!stage.fake.has_job());
    let agreed = stage.fake.agreed.lock().expect("no panic").clone();
    assert_eq!(agreed.expect("asked").harmless, Harmless::AsCopied);
    stage.fake.now().not_ready = None;
    started(stage.resume(id).await);
}

#[tokio::test]
async fn the_user_hears_how_long_a_setup_can_take_before_an_agent_goes_on() {
    let stage = Stage::new().await;
    let id = stage.ended().await;
    *stage.settings.lock().expect("no panic") = of_repo("setup = \"npm ci\"\nsetup_minutes = 7\n");
    stage.fake.now().had = Ok(Had::RunsAgain);
    let answer = stage.resume(id).await;
    assert!(
        matches!(answer, AgentAnswer::SetsUp { minutes: 7 }),
        "{answer:?}"
    );
    assert!(!stage.fake.has_job());
    let after = |minutes| {
        let session = id;
        stage.ask(AgentRequest::ResumeAfterSetup { session, minutes })
    };
    // They know another time.
    let answer = after(6).await;
    assert!(
        matches!(answer, AgentAnswer::SetsUp { minutes: 7 }),
        "{answer:?}"
    );
    started(after(7).await);
}
