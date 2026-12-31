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
async fn a_login_that_was_renewed_meanwhile_is_not_shown_either() {
    if !has_sandbox() {
        return;
    }
    for name in ["the first login", "renewed"] {
        let stage = Stage::new();
        stage.people.belongs("renewed", "sam");
        stage.play_only(&format!(
            "cat >/dev/null\n{}\ncat <<'LINES'\n{}\nLINES",
            renew(&a_login("renewed")),
            GOOD.replace(SAID, &a_token(name))
        ));
        is_refused(&stage.run(job()).await, &a_token(name));
        assert!(stage.has_taken("renewed"));
    }
}

/// As after a new start of the engine, which has forgotten all of them.
pub(in crate::agent::tests) fn new_runner(stage: &Stage) -> Runner {
    Runner::new(&stage.data, stage.runner.env.clone())
}

/// The second token never comes back into our file, but the service may still take it.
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
    let claude = Stage::playing(&renew(&a_login("renewed")));
    claude.people.belongs("renewed", "sam");
    assert!(is_done(&claude.run(job()).await));
    let open = Open::playing("");
    assert!(is_done(&open.run(open_job()).await));

    // The user logs in with something else meanwhile.
    for login in [claude.login(), open.login()] {
        write(&login, r#"[{"key":"another-made-up-98765432"}]"#);
    }

    for name in ["the first login", "renewed"] {
        for value in [a_token(name), refresh_token(name)] {
            assert!(knows(&new_runner(&claude), &value), "{value}");
        }
    }
    assert!(knows(&new_runner(&open.0), KEY));
}

/// The step had renewed its login, and then the engine crashed.
#[tokio::test]
async fn a_new_engine_knows_the_logins_of_a_step_that_was_cut_off() {
    for (is_silent, has_new_login) in [(false, false), (true, false), (false, true)] {
        for has_looked in [false, true] {
            let stage = Stage::new();
            stage.people.belongs("renewed", "sam");
            let folders = prepare(&stage.data, Program::Claude).expect("folders");
            let (_, copy, _) = open_home(&folders, &WORK, CONVERSATION).expect("a home");
            write(&copy.home().join(".credentials.json"), &a_login("renewed"));
            let people = Arc::clone(&stage.people) as _;
            let lock = copy.lock();
            let mut keeper = Keeper::new(copy, people, Arc::default(), Duration::ZERO);
            if has_looked {
                keeper.look(false).await;
            }
            lock.let_go().expect("unlock");
            drop(keeper);
            stage.people.is_silent(is_silent);
            if has_new_login {
                write(&stage.login(), &a_login("another"));
            }

            let runner = new_runner(&stage);
            runner.settle_logins(Program::Claude).await;

            for name in ["the first login", "renewed"] {
                for value in [a_token(name), refresh_token(name)] {
                    let case = (is_silent, has_new_login, has_looked);
                    assert!(knows(&new_runner(&stage), &value), "{value}: {case:?}");
                }
            }
        }
    }
}

/// The copy of the step has it, so it may not go before that.
#[tokio::test]
async fn a_renewed_login_that_can_not_be_noted_is_noted_later() {
    let stage = Stage::new();
    stage.people.belongs("renewed", "sam");
    let folders = prepare(&stage.data, Program::Claude).expect("folders");
    let (_, copy, _) = open_home(&folders, &WORK, CONVERSATION).expect("a home");
    write(&copy.home().join(".credentials.json"), &a_login("renewed"));
    let notes = folders.of_work(&WORK).join("had-logins");
    let before = read(&notes);
    fs::remove_file(&notes).expect("remove");
    fs::create_dir(&notes).expect("create");
    let people = Arc::clone(&stage.people) as _;
    let lock = copy.lock();
    let keeper = Keeper::new(copy, people, Arc::default(), Duration::ZERO);

    assert!(Box::new(keeper).finish().await.is_left);
    lock.let_go().expect("unlock");
    new_runner(&stage).settle_logins(Program::Claude).await;
    assert_eq!(
        (stage.counts(), stage.copies()),
        (a_login("the first login"), 1)
    );

    fs::remove_dir(&notes).expect("remove");
    write(&notes, &before);
    new_runner(&stage).settle_logins(Program::Claude).await;
    for value in [a_token("renewed"), refresh_token("renewed")] {
        assert!(knows(&new_runner(&stage), &value), "{value}");
    }
}

/// A step in its home, and the file with its login.
fn step(stage: &Stage) -> (Keeper, PathBuf, HomeLock) {
    let folders = prepare(&stage.data, Program::Claude).expect("folders");
    let (_, copy, _) = open_home(&folders, &WORK, CONVERSATION).expect("a home");
    let file = copy.home().join(".credentials.json");
    let (people, seen) = (Arc::clone(&stage.people), Arc::clone(&stage.runner.seen));
    let lock = copy.lock();
    let keeper = Keeper::new(copy, people, seen, Duration::ZERO);
    (keeper, file, lock)
}

/// A login without its second token.
fn half(name: &str) -> String {
    let token = a_token(name);
    format!(r#"{{"claudeAiOauth":{{"accessToken":"{token}"}}}}"#)
}

/// The agent had it all the same.
#[tokio::test]
async fn a_login_counts_also_if_nobody_asks_whose_it_is() {
    let junk: Vec<_> = (0..20)
        .map(|number| a_login(&format!("junk {number}")))
        .collect();
    for (before, last, verdict) in [
        (junk, a_login("renewed"), Verdict::Restless),
        (
            vec![a_login("strange")],
            a_login("renewed"),
            Verdict::Foreign,
        ),
        (Vec::new(), half("renewed"), Verdict::Broken),
    ] {
        let stage = Stage::new();
        stage.people.belongs("renewed", "sam");
        stage.people.belongs("strange", "mallory");
        let (mut keeper, file, _) = step(&stage);
        for login in before {
            write(&file, &login);
            keeper.look(false).await;
        }
        write(&file, &last);

        assert_eq!(Box::new(keeper).finish().await.verdict, verdict);

        let value = a_token("renewed");
        assert!(knows(&stage.runner, &value), "{verdict:?}");
        assert!(knows(&new_runner(&stage), &value), "{verdict:?}");
        assert!(
            !stage
                .runner
                .logins_of(&OTHER)
                .expect("read")
                .are_in(value.as_bytes())
        );
    }
}

/// Each of them is noted, so the notes would grow without end.
#[tokio::test]
async fn an_agent_can_not_leave_half_logins_all_the_time() {
    let stage = Stage::new();
    let (mut keeper, file, _) = step(&stage);
    for number in 0..25 {
        write(&file, &half(&number.to_string()));
        let verdict = if number < 20 {
            Verdict::Broken
        } else {
            Verdict::Restless
        };
        for _ in 0..2 {
            assert_eq!(keeper.look(false).await, verdict, "{number}");
        }
    }
}

/// It has to stop the step, and the copy has to stay until the login is noted.
#[tokio::test]
async fn a_strange_login_that_can_not_be_noted_is_still_strange() {
    let stage = Stage::new();
    stage.people.belongs("strange", "mallory");
    let (mut keeper, file, lock) = step(&stage);
    write(&file, &a_login("strange"));
    assert_eq!(keeper.look(false).await, Verdict::Foreign);
    write(&file, &a_login("renewed"));
    let folders = prepare(&stage.data, Program::Claude).expect("folders");
    let notes = folders.of_work(&WORK).join("had-logins");
    let before = read(&notes);
    fs::remove_file(&notes).expect("remove");
    fs::create_dir(&notes).expect("create");

    let finished = Box::new(keeper).finish().await;

    assert_eq!(
        (finished.verdict, finished.is_left),
        (Verdict::Foreign, true)
    );
    lock.let_go().expect("unlock");
    fs::remove_dir(&notes).expect("remove");
    write(&notes, &before);
    new_runner(&stage).settle_logins(Program::Claude).await;
    assert!(knows(&new_runner(&stage), &a_token("renewed")));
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

    for value in [a_token("renewed"), refresh_token("renewed")] {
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
