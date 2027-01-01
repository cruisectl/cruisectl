//! An agent that puts its login into what it makes.

use super::*;
use crate::agent::agents::Care;
use crate::agent::had;
use crate::agent::home::{Folders, open as open_home, prepare};
use crate::agent::keeper::Keeper;
use crate::agent::leak::LoginValues;
use crate::agent::steps;
use crate::agent::tests::open_code::{BUILD, KEY, Open, open_job};
use crate::agent::verdict::Verdict;
use crate::ai::Program;
use crate::pty::HomeLock;
use crate::pty::fake::wait_until;

const SAID: &str = "The total now has the discount.";

/// What nobody may see is nowhere in it.
pub(in crate::agent::tests) fn is_refused(end: &AgentEnd, value: &str) {
    let (why, again) = failure(end);
    assert!(why.contains("your login for agents") && !again, "{why}");
    assert_eq!(end.words, "");
    assert!(!why.contains(value));
}

#[tokio::test]
async fn an_answer_with_the_login_is_never_shown() {
    if !has_sandbox() {
        return;
    }
    let value = a_token("the first login");
    let claude = Stage::new();
    claude.play_only(&format!(
        "cat >/dev/null\ncat <<'LINES'\n{}\nLINES",
        GOOD.replace(SAID, &value)
    ));
    is_refused(&claude.run(job()).await, &value);
    // It can also seem to be an error of the program.
    claude.play_only(&format!("cat >/dev/null; echo 'bad: {value}' >&2; exit 1"));
    is_refused(&claude.run(job()).await, &value);

    if !has_bubblewrap() {
        return;
    }
    let open = Open::new();
    let lines = BUILD.replace(SAID, KEY);
    open.play_only(&format!("cat <<'LINES'\n{lines}\nLINES"));
    is_refused(&open.run(open_job()).await, KEY);
}

#[tokio::test]
async fn a_newer_login_is_not_shown_either() {
    if !has_sandbox() {
        return;
    }
    for name in ["the first login", "renewed"] {
        let mut stage = Stage::new();
        stage.runner.pause = Duration::from_millis(20);
        stage.play_only(&format!(
            "cat >/dev/null\ntouch \"$TMPDIR/here\"
            until grep -qF '{}' \"$CLAUDE_CONFIG_DIR/.credentials.json\"; do sleep 0.02; done
            cat <<'LINES'\n{}\nLINES",
            a_token("renewed"),
            GOOD.replace(SAID, &a_token(name))
        ));
        let renewing = async {
            wait_until(|| stage.fake.temp.join("here").exists()).await;
            write(&stage.login(), &a_login("renewed"));
        };
        let (end, ()) = tokio::join!(stage.run(job()), renewing);
        is_refused(&end, &a_token(name));
    }
}

/// The step has ended because of it, and what it said is still not shown.
#[tokio::test]
async fn a_login_that_the_agent_put_there_is_not_shown_either() {
    if !has_sandbox() {
        return;
    }
    for name in ["the first login", "strange"] {
        let stage = Stage::new();
        stage.play_only(&format!(
            "cat >/dev/null\n{}\ncat <<'LINES'\n{}\nLINES",
            renew(&a_login("strange")),
            GOOD.replace(SAID, &a_token(name))
        ));
        is_refused(&stage.run(job()).await, &a_token(name));
    }
}

/// As after a new start of the engine, which has forgotten all of them.
pub(in crate::agent::tests) fn new_runner(stage: &Stage) -> Runner {
    Runner::new(&stage.data, stage.runner.env.clone())
}

fn refresh_token(name: &str) -> String {
    a_token(name).replace("token", "fresh")
}

pub(in crate::agent::tests) fn knows(runner: &Runner, value: &str) -> bool {
    let logins = runner.logins_of(&WORK).expect("can be read");
    logins.are_in(format!("It is {value}!").as_bytes())
}

#[tokio::test]
async fn a_new_engine_still_knows_the_logins_that_a_work_had() {
    if !has_bubblewrap() {
        return;
    }
    let claude = Stage::playing(&renew(&a_login("strange")));
    failure(&claude.run(job()).await);
    let open = Open::playing("");
    assert!(is_done(&open.run(open_job()).await));

    // The user logs in with something else meanwhile.
    for login in [claude.login(), open.login()] {
        write(&login, r#"[{"key":"another-made-up-98765432"}]"#);
    }

    for value in those_of_a_step("strange") {
        assert!(knows(&new_runner(&claude), &value), "{value}");
    }
    assert!(knows(&new_runner(&open.0), KEY));
}

/// The one that the step began with, and both tokens of the one that it put there.
fn those_of_a_step(other: &str) -> [String; 3] {
    [
        a_token("the first login"),
        a_token(other),
        refresh_token(other),
    ]
}

#[tokio::test]
async fn a_new_engine_knows_the_logins_of_a_step_that_was_cut_off() {
    for has_new_login in [false, true] {
        for has_looked in [false, true] {
            let stage = Stage::new();
            let (mut keeper, file, lock) = step(&stage);
            write(&file, &a_login("strange"));
            if has_looked {
                keeper.look().await;
            }
            lock.let_go().expect("unlock");
            drop(keeper);
            if has_new_login {
                write(&stage.login(), &a_login("another"));
            }

            new_runner(&stage).settle_logins(Program::Claude).await;

            for value in those_of_a_step("strange") {
                let case = (has_new_login, has_looked);
                assert!(knows(&new_runner(&stage), &value), "{value}: {case:?}");
            }
        }
    }
}

/// The copy of the step has it, so it may not go before that. And the step still has to stop.
#[tokio::test]
async fn a_login_that_can_not_be_noted_is_noted_later() {
    let stage = Stage::new();
    let (mut keeper, file, lock) = step(&stage);
    write(&file, &a_login("strange"));
    let folders = prepare(&stage.data, Program::Claude).expect("folders");
    let notes = folders.of_work(&WORK).join("had-logins");
    let before = read(&notes);
    fs::remove_file(&notes).expect("remove");
    fs::create_dir(&notes).expect("create");

    assert_eq!(keeper.look().await, Verdict::Changed);
    assert_eq!(Box::new(keeper).finish().await.verdict, Verdict::Changed);
    lock.let_go().expect("unlock");
    new_runner(&stage).settle_logins(Program::Claude).await;
    assert_eq!(stage.copies(), 1);

    fs::remove_dir(&notes).expect("remove");
    write(&notes, &before);
    new_runner(&stage).settle_logins(Program::Claude).await;
    assert_eq!(stage.copies(), 0);
    for value in those_of_a_step("strange") {
        assert!(knows(&new_runner(&stage), &value), "{value}");
    }
}

/// Otherwise nobody would hear of it.
#[tokio::test]
async fn a_newer_login_takes_the_place_of_no_strange_one() {
    for is_newer in [true, false] {
        let stage = Stage::new();
        let (mut keeper, file, _lock) = step(&stage);
        assert_eq!(keeper.look().await, Verdict::Ours);
        // Right after the look.
        write(&file, &a_login("strange"));
        if is_newer {
            write(&stage.login(), &a_login("renewed"));
        }
        keeper.hand_over().await;
        // It has seen that, so the next look finds no better one.
        write(&file, &half("the first login"));
        assert_eq!(keeper.look().await, Verdict::Changed);
        assert!(knows(&new_runner(&stage), &a_token("strange")));
    }
}

/// As if the engine had crashed right after that.
#[tokio::test]
async fn a_newer_login_is_noted_before_the_step_has_it() {
    let stage = Stage::new();
    let (mut keeper, file, _lock) = step(&stage);
    write(&stage.login(), &a_login("renewed"));
    let folders = prepare(&stage.data, Program::Claude).expect("folders");
    let notes = folders.of_work(&WORK).join("had-logins");
    let before = read(&notes);
    fs::remove_file(&notes).expect("remove");
    fs::create_dir(&notes).expect("create");
    let over = CancellationToken::new();
    over.cancel();

    keeper.watch(&over).await;
    assert!(read(&file).contains(&a_token("the first login")));

    fs::remove_dir(&notes).expect("remove");
    write(&notes, &before);
    keeper.watch(&over).await;
    assert!(read(&file).contains(&a_token("renewed")));
    write(&stage.login(), &a_login("another"));
    assert!(knows(&new_runner(&stage), &a_token("renewed")));
    // It is ours, so no other work may show it either.
    assert!(stage.holds(OTHER, &a_token("renewed")));
}

/// A step in its home, and the file with its login.
pub(super) fn step(stage: &Stage) -> (Keeper, PathBuf, HomeLock) {
    let folders = prepare(&stage.data, Program::Claude).expect("folders");
    let (_, copy, _) = open_home(&folders, &WORK, CONVERSATION).expect("a home");
    let file = copy.home().join(".credentials.json");
    let lock = copy.lock();
    (stage.runner.keeper(copy), file, lock)
}

/// As if the engine had crashed right after that.
#[tokio::test]
async fn many_more_values_hide_no_login_of_a_step_that_was_cut_off() {
    let stage = Stage::new();
    let (keeper, file, lock) = step(&stage);
    let more: Vec<_> = (0..25).map(|number| a_token(&number.to_string())).collect();
    let more = format!(r#"{{"tokens":["{}"],"#, more.join(r#"",""#));
    write(&file, &a_login("renewed").replacen('{', &more, 1));
    lock.let_go().expect("unlock");
    drop(keeper);
    write(&stage.login(), &a_login("another"));

    new_runner(&stage).settle_logins(Program::Claude).await;

    for value in those_of_a_step("renewed") {
        assert!(knows(&new_runner(&stage), &value), "{value}");
    }
}

/// Otherwise the user could do nothing: only the start of an agent takes a new login over.
#[tokio::test]
async fn a_work_can_be_searched_without_the_login_of_now() {
    if !has_bubblewrap() {
        return;
    }
    let claude = Stage::playing("");
    assert!(is_done(&claude.run(job()).await));
    let open = Open::playing("");
    assert!(is_done(&open.run(open_job()).await));
    for (stage, login, value) in [
        (&claude, claude.login(), a_token("the first login")),
        (&open.0, open.login(), KEY.into()),
    ] {
        for broken in [Some("not JSON"), Some("{}"), Some(""), None] {
            match broken {
                Some(text) => write(&login, text),
                None => fs::remove_file(&login).expect("remove"),
            }
            assert!(knows(&new_runner(stage), &value), "{broken:?}");
        }
    }
}

/// Nobody may take silence for a no.
#[tokio::test]
async fn a_work_whose_notes_are_gone_can_not_be_searched() {
    if !has_bubblewrap() {
        return;
    }
    let claude = Stage::playing("");
    assert!(is_done(&claude.run(job()).await));
    let open = Open::playing("");
    assert!(is_done(&open.run(open_job()).await));
    for (stage, program) in [(&claude, "claude"), (&open.0, "opencode")] {
        let works = stage.data.join("agent-homes").join(program).join("works");
        let notes = works.join(WORK.0.to_string()).join("had-logins");
        assert!(!read(&notes).contains("made-up"), "{}", read(&notes));
        for broken in [Some("not ours"), Some("12 34"), None] {
            match broken {
                Some(text) => write(&notes, text),
                None => fs::remove_file(&notes).expect("remove"),
            }
            let runner = new_runner(stage);
            let why = runner.logins_of(&WORK).expect_err("nobody knows it");
            assert!(why.contains("drop this work"), "{why}");
            assert!(runner.logins_of(&OTHER).is_ok());
        }
    }
}

fn read(file: &Path) -> String {
    fs::read_to_string(file).expect("read")
}

/// A work can have gone from one program to another. A new program counts without a word here.
#[test]
fn the_logins_of_all_programs_count() {
    let stage = Stage::new();
    for program in Program::ALL {
        let name = program.command();
        let login = format!("agent-homes/{name}/login/.credentials.json");
        let key = format!(r#"{{"key":"{}"}}"#, a_token(name));
        write(&stage.data.join(login), &key);
        assert!(stage.holds(WORK, &a_token(name)), "{name}");
    }
    assert!(!stage.holds(WORK, &a_token("c")));
}

/// Several agents can have worked on a branch, and nobody knows which.
#[test]
fn for_a_branch_the_logins_of_all_works_and_programs_count() {
    let stage = Stage::new();
    let runner = new_runner(&stage);
    let has = |value: &str| {
        let logins = runner.all_logins().expect("they can be read");
        logins.are_in(value.as_bytes())
    };
    let values = ["of one conversation", "of another program", "of now"].map(a_token);
    assert!(!values.iter().any(|value| has(value)));
    let [one, other] = [1, 2].map(|id| Uuid::from_u128(id).to_string());

    noted(&stage.data, "claude", &one, &values[0]);
    noted(&stage.data, "codex", &other, &values[1]);
    let folders = prepare(&stage.data, Program::Claude).expect("folders");
    write(&folders.login.join(".credentials.json"), &a_login("of now"));

    for value in &values {
        assert!(has(value), "{value}");
    }

    // A step has just begun, and its login is in no file yet.
    let begun = a_token("of a step");
    assert!(!has(&begun));
    let mut seen = runner.seen.lock().expect("no panic");
    seen.add(LoginValues::of(&begun));
    drop(seen);
    assert!(has(&begun));
    assert!(!has(&a_token("of nobody")));
}

/// Nobody may take silence for a no.
#[test]
fn logins_that_can_not_be_read_are_an_error_for_every_branch() {
    let stage = Stage::new();
    let runner = new_runner(&stage);
    let id = Uuid::from_u128(1).to_string();
    noted(&stage.data, "claude", &id, &a_token("fine"));
    assert!(runner.all_logins().is_ok());
    let own = stage.data.join("agent-homes/claude/works").join(&id);

    write(&own.join("had-logins"), "broken");
    let why = runner.all_logins().expect_err("nobody can tell");
    assert!(
        why.contains(&*own.join("had-logins").to_string_lossy()),
        "{why}"
    );

    // An agent has worked there, and its note is gone.
    fs::remove_file(own.join("had-logins")).expect("remove");
    assert!(runner.all_logins().is_ok(), "nobody has worked there");
    fs::create_dir(own.join("a-conversation")).expect("create");
    assert!(runner.all_logins().is_err());
}

const FORMER: &str = "former-made-up-0123456789";

/// What agents of Gemini CLI left, from before Antigravity CLI took its place. Gives back their
/// folder and the one of a work in it.
fn former(stage: &Stage) -> (PathBuf, PathBuf) {
    let folders = Folders::named(&stage.data, "gemini");
    let (all, work) = (folders.all.clone(), folders.of_work(&WORK));
    let login = format!(r#"{{"GEMINI_API_KEY":"{FORMER}"}}"#);
    for file in [
        "login/.credentials.json",
        "sign-in/key.json",
        "steps/left/home/.env",
    ] {
        write(&all.join(file), &login);
    }
    write(&all.join("lock"), "");
    write(&work.join(CONVERSATION.to_string()).join("tmp/chat"), "x");
    had::note(&folders, &WORK, &LoginValues::of(FORMER)).expect("note");
    (all, work)
}

/// The files of its work are still there, and can go to GitHub.
#[tokio::test]
async fn the_login_of_a_former_agent_is_still_known() {
    let stage = Stage::new();
    former(&stage);
    let runner = new_runner(&stage);
    let is_known = || {
        let all = runner.all_logins().expect("can be read");
        knows(&runner, FORMER) && all.are_in(FORMER.as_bytes())
    };
    assert!(is_known());

    runner.settle_all_logins().await;

    assert!(is_known());
}

#[tokio::test]
async fn logins_and_conversations_of_a_former_agent_are_deleted() {
    let stage = Stage::new();
    let (all, work) = former(&stage);

    new_runner(&stage).settle_all_logins().await;

    let left = |folder: &Path| {
        let entries = folder.read_dir().expect("a folder").flatten();
        let mut names: Vec<_> = entries.map(|entry| entry.file_name()).collect();
        names.sort();
        names
    };
    assert_eq!(left(&all), ["lock", "works"]);
    assert_eq!(left(&work), ["had-logins"]);
}

/// Its engine has ended, but nothing may go while it still works.
#[tokio::test]
async fn nothing_of_a_former_agent_goes_while_one_runs() {
    let stage = Stage::new();
    let (all, work) = former(&stage);
    let (_, lock) = steps::begin(&Folders::named(&stage.data, "gemini")).expect("a step");
    let runner = new_runner(&stage);

    runner.settle_all_logins().await;
    assert!(work.join(CONVERSATION.to_string()).exists());
    assert!(all.join("login/.credentials.json").exists());

    lock.let_go().expect("unlock");
    runner.settle_all_logins().await;
    assert!(!work.join(CONVERSATION.to_string()).exists());
    assert!(!all.join("login").exists());
}

/// Without the conversation, it would look as if there had been no login.
#[tokio::test]
async fn a_former_agent_whose_login_nobody_knows_stays() {
    let stage = Stage::new();
    let (all, work) = former(&stage);
    fs::remove_file(work.join("had-logins")).expect("remove");
    let runner = new_runner(&stage);

    runner.settle_all_logins().await;

    assert!(work.join(CONVERSATION.to_string()).exists());
    assert!(all.join("login/.credentials.json").exists());
    assert!(runner.logins_of(&WORK).is_err() && runner.all_logins().is_err());
}
