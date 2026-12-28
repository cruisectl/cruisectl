//! All real parts together. Only Jira and the program of the agent are made up.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use uuid::Uuid;

use super::stage::*;
use crate::agent::tests::with_login;
use crate::domain::{AgentAnswer, AgentRequest, OpenWork, SessionState};
use crate::engine::hosting::folders::tests::Site;
use crate::engine::hosting::live::Live;
use crate::engine::sessions::tests::support::Looker;
use crate::git::tests::world::{environment, has_sandbox};

/// Commits a file and leaves another one, once the user has answered.
const AGENT: &str = "#!/bin/sh
grep -q 'Build it with care' \"$TMPDIR/cruisectl-task.md\" || exit 3
echo 'May I?'
read -r answer
echo \"$answer\" >answer.txt
git add answer.txt && git commit --quiet -m 'Answer' || exit 4
echo half >half.txt
";

/// Keeps its conversation where Claude Code does, commits a file and leaves another one.
/// When it goes on, it needs what it left.
const RESUMED: &str = "#!/bin/sh
for id in \"$@\"; do
    test \"$before\" = --session-id && break
    before=$id
done
case \"$*\" in
    *--resume*) test -e half.txt || exit 5; echo 'Where were we?'; read -r answer; exit 0 ;;
esac
mkdir -p \"$CLAUDE_CONFIG_DIR/projects/here\" || exit 6
echo '{}' >\"$CLAUDE_CONFIG_DIR/projects/here/$id.jsonl\"
echo one >one.txt
git add one.txt && git commit --quiet -m 'One' || exit 4
echo half >half.txt
";

/// An engine whose agent is this script. `None` without a sandbox.
async fn with_agent(script: &str) -> Option<(Site, Stage, PathBuf)> {
    with_agent_and(script, "").await
}

/// With more settings for the repo.
async fn with_agent_and(script: &str, more: &str) -> Option<(Site, Stage, PathBuf)> {
    let site = Site::with(&format!("agents = [\"claude\"]\n{more}")).await;
    if !has_sandbox(&site.world.git) {
        return None;
    }
    std::fs::create_dir_all(site.world.path("bin")).expect("folder");
    site.world.script("bin/claude", script);
    let stage = Stage::without_agents().await;
    let text = site.settings.lock().expect("no panic").clone();
    *stage.settings.lock().expect("no panic") = text;
    let word = |part: OsString| part.into_string().expect("text");
    let env = environment(&site.world.root, &[]);
    let env = env.into_iter().map(|(name, value)| match word(name) {
        path if path == "PATH" => {
            let bin = site.world.path("bin").display().to_string();
            (path, format!("{bin}:{}", word(value)))
        }
        name => (name, word(value)),
    });
    let data = site.world.path("works");
    let runner = with_login(&data, env.collect());
    let folders = Arc::new(site.next());
    stage.begin_with_live(Live::new(folders, Arc::new(runner), &data));
    Some((site, stage, data))
}

/// The terminal of this session.
fn look_at(stage: &Stage, session: Uuid) -> Looker {
    let looker = Looker::of(stage.engine.terminals().clone(), session);
    let opened = looker.terminals.open(session, looker.client.clone(), SIZE);
    opened.expect("it runs");
    looker
}

#[tokio::test]
async fn an_agent_goes_on_where_it_was_and_the_user_hears_what_is_open() {
    let Some((_site, stage, _)) = with_agent(RESUMED).await else {
        return;
    };
    let first = stage.start().await;
    let over = stage.until_put_away(first).await;
    assert_eq!(over.state, SessionState::Finished, "{over:?}");
    assert!(over.can_resume);

    let mut answer = stage.ask(AgentRequest::Resume(first)).await;
    // The last note comes a moment before the end.
    while matches!(&answer, AgentAnswer::Failed(why) if why.starts_with("Another agent")) {
        answer = stage.ask(AgentRequest::Resume(first)).await;
    }
    let AgentAnswer::Started(second) = answer else {
        panic!("{answer:?}");
    };
    let mut looker = look_at(&stage, second);
    looker.until("Where were we?").await;

    let open = OpenWork {
        files: 1,
        commits: 1,
        ..OpenWork::default()
    };
    let answer = stage.ask(AgentRequest::OpenWork(second)).await;
    assert_eq!(answer, AgentAnswer::OpenWork(open));

    looker.enter("Go on").await;
    let over = stage.until_put_away(second).await;
    assert_eq!(over.state, SessionState::Finished, "{over:?}");
}

/// From the look at the story to the commits on the branch of the user.
#[tokio::test]
async fn an_agent_works_with_the_user_and_its_commits_get_onto_the_branch() {
    let Some((site, stage, data)) = with_agent(AGENT).await else {
        return;
    };

    let mut yes = stage.seen().await;
    yes.instructions = "Build it with care.".into();
    let branch = yes.branch.clone();
    let session = match stage.begin_with(yes).await {
        AgentAnswer::Started(session) => session,
        other => panic!("{other:?}"),
    };
    let mut looker = look_at(&stage, session);
    looker.until("May I?").await;
    looker.enter("Yes").await;
    let over = stage.until_put_away(session).await;

    assert_eq!(over.state, SessionState::Finished, "{over:?}");
    let on_branch = format!("Its commits are on the branch {branch}.");
    assert!(over.notes.contains(&on_branch), "{:?}", over.notes);
    let folder = site.folder_of(&branch).await;
    let git = |words: &[&str]| site.world.git_in(&folder, words);
    assert_eq!(git(&["show", "HEAD:answer.txt"]), "Yes");
    assert_eq!(git(&["branch", "--show-current"]), branch);
    assert_eq!(git(&["status", "--porcelain"]), "?? half.txt");
    assert!(
        !site.world.has_branch("remote", &branch),
        "nothing is pushed"
    );
    // Neither a copy of the login nor a temporary folder is left.
    let is_empty = |path: &str| {
        let mut all = std::fs::read_dir(data.join(path)).expect("a folder");
        all.next().is_none()
    };
    assert!(is_empty("agent-homes/claude/steps"));
    assert!(is_empty("agent-temp"));
}

/// Needs what the setup has made, and tells how often that was.
const NEEDS_SETUP: &str = "#!/bin/sh
cat .env.test && wc -l <deps/made && read -r answer
";

/// A setup of a large repo takes minutes.
#[tokio::test]
async fn a_second_start_does_not_set_up_again() {
    let more = "setup = \"mkdir -p deps && cat .env.test >>deps/made\"\n\
                copy_files = [\".env.test\"]\n";
    let Some((site, stage, _)) = with_agent_and(NEEDS_SETUP, more).await else {
        return;
    };
    site.main_moves(".gitignore", ".env*\n/deps\n");
    site.world.write("repo/.env.test", "of the user\n");

    for _ in 0..2 {
        let session = stage.start().await;
        let mut looker = look_at(&stage, session);
        looker.until("of the user").await;
        looker.until("1").await;
        looker.enter("Thanks").await;
        let over = stage.until_put_away(session).await;
        assert_eq!(over.state, SessionState::Finished, "{over:?}");
    }
}
