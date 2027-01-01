//! How the login of the agents is renewed before it ends. The same script plays the program that
//! does it, outside of the sandbox.

use std::time::{SystemTime, UNIX_EPOCH};

use rustix::process::{Pid, test_kill_process};

use super::*;
use crate::agent::home::Folders;
use crate::agent::renew::Renewer;
use crate::ai::Program;
use crate::pty::fake::wait_until;

/// A login that ends in so many minutes, or has ended.
fn ending(name: &str, minutes: i64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("now");
    let now = i64::try_from(now.as_millis()).expect("fits");
    let end = format!(r#""expiresAt":{},"accessToken""#, now + minutes * 60_000);
    a_login(name).replacen(r#""accessToken""#, &end, 1)
}

/// What the program gives the service, and what it then has.
const SHOW: &str = "cat \"$CLAUDE_CONFIG_DIR/.credentials.json\" >\"$TMPDIR/seen\"";

impl Stage {
    /// The program does one thing if it is asked about its login, and another as the agent.
    fn asked(renewal: &str, step: &str) -> Self {
        let stage = Self::new();
        stage.plays(renewal, step);
        stage
    }

    fn plays(&self, renewal: &str, step: &str) {
        self.play_only(&format!(
            "if [ \"$1\" = auth ]; then\necho x >>'{}'\n{renewal}\nexit 0\nfi\ncat >/dev/null\n{step}\n{}",
            self.outside("asked").display(),
            good()
        ));
    }

    /// A file that no agent reaches.
    fn outside(&self, name: &str) -> PathBuf {
        self.fake.root.join(name)
    }

    /// How often the program was asked about its login.
    fn asks(&self) -> usize {
        fs::read_to_string(self.outside("asked")).map_or(0, |asked| asked.lines().count())
    }

    /// The access token that the agent had at last.
    fn agent_had(&self, name: &str) -> bool {
        self.note("seen").contains(&a_token(name))
    }
}

#[tokio::test]
async fn a_login_that_ends_soon_is_renewed_before_a_step() {
    if !has_sandbox() {
        return;
    }
    for minutes in [1, -60] {
        let new = ending("renewed", 480);
        let mut stage = Stage::new();
        let (told, folder) = (stage.outside("told"), stage.login_folder());
        stage.plays(
            &format!(
                "{{ echo \"$*\"; pwd; env; ls -A; cat; }} >'{}'\n{}",
                told.display(),
                renew(&new)
            ),
            SHOW,
        );
        for name in ["ANTHROPIC_BASE_URL", "CLAUDE_CODE_OAUTH_TOKEN", "MY_SECRET"] {
            stage.runner.env.push((name.into(), "not for it".into()));
        }
        stage.runner.renewer = Renewer::new(&stage.runner.env);
        write(&stage.login(), &ending("the first login", minutes));
        // With this one it can end before it has looked at the login.
        write(&folder.join(".claude.json"), ACCOUNT);

        let end = stage.run(job()).await;

        assert!(is_done(&end), "{:?}: {}", end.end, end.words);
        assert_eq!(said(&end), None);
        assert_eq!((stage.counts(), stage.asks()), (new, 1));
        assert!(stage.agent_had("renewed"));
        assert!(!stage.note("seen").contains("refresh"));
        let told = fs::read_to_string(told).expect("text");
        let folder = folder.canonicalize().expect("a path");
        let folder = folder.to_str().expect("text");
        assert!(
            told.starts_with(&format!("auth status\n{folder}\n")),
            "{told}"
        );
        assert!(
            told.contains(&format!("\nCLAUDE_CONFIG_DIR={folder}\n")),
            "{told}"
        );
        assert!(!told.contains("not for it"), "{told}");
        // Nor what only cruisectl itself has.
        assert!(!told.contains("CARGO_MANIFEST_DIR="), "{told}");
        assert!(!told.contains(".claude.json"), "{told}");
    }
}

#[tokio::test]
async fn a_login_that_is_good_for_a_while_is_left_alone() {
    if !has_sandbox() {
        return;
    }
    for login in [ending("the first login", 6), a_login("the first login")] {
        let stage = Stage::asked("", "");
        write(&stage.login(), &login);
        assert!(is_done(&stage.run(job()).await));
        assert_eq!((stage.counts(), stage.asks()), (login, 0));
    }
}

/// It doesn't always look at the login.
#[tokio::test]
async fn the_program_is_asked_again_if_it_did_nothing() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::new();
    let new = ending("renewed", 480);
    let third = format!(
        "[ $(wc -l <'{}') -lt 3 ] && exit 1\n{}",
        stage.outside("asked").display(),
        renew(&new)
    );
    stage.plays(&third, SHOW);
    write(&stage.login(), &ending("the first login", 1));
    assert!(is_done(&stage.run(job()).await));
    assert_eq!((stage.counts(), stage.asks()), (new, 3));
    assert!(stage.agent_had("renewed"));
}

/// The program empties a login that the service doesn't renew any more.
#[tokio::test]
async fn a_login_that_has_ended_for_good_asks_the_user_for_a_new_one() {
    let emptied = renew(r#"{"claudeAiOauth":{"accessToken":"","refreshToken":"","expiresAt":0}}"#);
    let gone = "rm \"$CLAUDE_CONFIG_DIR/.credentials.json\"";
    for renewal in [emptied.as_str(), gone] {
        let stage = Stage::asked(renewal, "touch \"$TMPDIR/seen\"");
        write(&stage.login(), &ending("the first login", -1));
        let end = stage.run(job()).await;
        assert!(matches!(end.end, StepEnd::Login(_)), "{:?}", end.end);
        assert!(!stage.fake.temp.join("seen").exists());
        assert!(end.words.contains("can't be renewed"), "{}", end.words);
        assert_eq!(stage.asks(), 1);
        // Another question would not help.
        let end = stage.run(job()).await;
        assert!(matches!(end.end, StepEnd::Login(_)), "{:?}", end.end);
        assert_eq!(stage.asks(), 1);
    }
}

/// Such as in the morning, before the computer has found its network. The program of the agent
/// waits for that, and the login can be renewed by then.
#[tokio::test]
async fn without_a_connection_the_agent_starts_with_the_login_as_it_is() {
    if !has_sandbox() {
        return;
    }
    for minutes in [3, -60] {
        let stage = Stage::asked("exit 1", SHOW);
        write(&stage.login(), &ending("the first login", minutes));
        let end = stage.run(job()).await;
        assert!(is_done(&end), "{:?}: {}", end.end, end.words);
        assert!(stage.agent_had("the first login"));
        assert_eq!(stage.asks(), 3);
        // One that has ended helps nobody, so the next step doesn't wait with its try.
        assert!(is_done(&stage.run(job()).await));
        assert_eq!(stage.asks(), if minutes > 0 { 3 } else { 6 });
    }
}

#[tokio::test]
async fn a_step_that_runs_renews_the_login_only_once_at_a_time() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Stage::new();
    let go = stage.outside("go");
    let slow = format!(
        "[ $(wc -l <'{}') -lt 4 ] && exit 1\nuntil [ -e '{}' ]; do sleep 0.02; done",
        stage.outside("asked").display(),
        go.display()
    );
    stage.plays(&slow, "sleep 0.5");
    stage.runner.pause = Duration::from_millis(20);
    stage.runner.renewer.next_try = Duration::ZERO;
    write(&stage.login(), &ending("the first login", -1));
    assert!(is_done(&stage.run(job()).await));
    assert_eq!(stage.asks(), 4);
    write(&go, "");
    // Its other two tries, and nobody waits behind it.
    wait_until(|| stage.asks() == 6).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(stage.asks(), 6);
}

/// The service takes the second token only once.
#[tokio::test]
async fn steps_that_start_at_once_renew_the_login_once() {
    if !has_sandbox() {
        return;
    }
    let new = ending("renewed", 480);
    let stage = Stage::asked(&format!("sleep 0.2\n{}", renew(&new)), "");
    write(&stage.login(), &ending("the first login", 1));
    let (one, other) = tokio::join!(
        stage.run_for(WORK, job()),
        stage.run_for(OTHER, in_conversation(9))
    );
    assert!(is_done(&one) && is_done(&other));
    assert_eq!((stage.counts(), stage.asks()), (new, 1));
}

#[tokio::test]
async fn a_new_login_of_the_user_needs_no_renewal() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::asked("", SHOW);
    write(&stage.login(), &ending("the first login", -1));
    let sign_in = stage.data.join("agent-homes/claude/sign-in");
    write(&sign_in.join(".claude.json"), ACCOUNT);
    write(&sign_in.join(".credentials.json"), &ending("new", 480));
    assert!(is_done(&stage.run(job()).await));
    assert!(stage.agent_had("new"));
    assert_eq!(stage.asks(), 0);
}

/// An agent that waits until its login has changed, and shows it.
fn until_renewed() -> String {
    format!(
        "touch \"$TMPDIR/here\"
         until grep -qF '{}' \"$CLAUDE_CONFIG_DIR/.credentials.json\"; do sleep 0.02; done
         {SHOW}",
        a_token("renewed")
    )
}

#[tokio::test]
async fn a_login_that_ends_during_a_step_is_renewed_for_it() {
    if !has_sandbox() {
        return;
    }
    let new = ending("renewed", 480);
    let mut stage = Stage::asked(&renew(&new), &until_renewed());
    stage.runner.pause = Duration::from_millis(20);
    write(&stage.login(), &ending("the first login", 6));
    let passing = async {
        wait_until(|| stage.fake.temp.join("here").exists()).await;
        assert_eq!(stage.asks(), 0);
        // As if some minutes had passed.
        write(&stage.login(), &ending("the first login", 3));
    };
    let (end, ()) = tokio::join!(stage.run(job()), passing);
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    assert_eq!(said(&end), None);
    assert_eq!((stage.counts(), stage.asks()), (new, 1));
}

#[tokio::test]
async fn a_step_that_runs_waits_before_it_tries_again() {
    if !has_sandbox() {
        return;
    }
    let new = ending("renewed", 480);
    for next_try in [Duration::from_secs(1000), Duration::from_millis(100)] {
        let stage = Stage::new();
        let fourth = format!(
            "[ $(wc -l <'{}') -lt 4 ] && exit 1\n{}",
            stage.outside("asked").display(),
            renew(&new)
        );
        let is_long = next_try > Duration::from_secs(1);
        let step = if is_long {
            "sleep 0.5".into()
        } else {
            until_renewed()
        };
        stage.plays(&fourth, &step);
        let mut stage = stage;
        stage.runner.pause = Duration::from_millis(20);
        stage.runner.renewer.next_try = next_try;
        write(&stage.login(), &ending("the first login", 3));
        assert!(is_done(&stage.run(job()).await));
        assert_eq!(stage.asks(), if is_long { 3 } else { 4 });
    }
}

/// It would be a flood, and each one ends the login before it.
#[tokio::test]
async fn a_new_login_that_ends_soon_again_is_not_renewed_all_the_time() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Stage::new();
    let asked = stage.outside("asked");
    let another_each_time = format!(
        "printf '%s' '{}' | sed \"s/renewed/renewed$(wc -l <'{}' | tr -d ' ')/g\" >new
         mv new .credentials.json",
        ending("renewed", 2),
        asked.display()
    );
    stage.plays(&another_each_time, "sleep 0.5");
    stage.runner.pause = Duration::from_millis(20);
    write(&stage.login(), &ending("the first login", 1));
    for _ in ["first", "right after it"] {
        assert!(is_done(&stage.run(job()).await));
        assert_eq!(stage.asks(), 1);
    }
}

/// The program can take a minute for it.
#[tokio::test]
async fn nobody_changes_the_login_unseen_while_it_is_renewed() {
    if !has_sandbox() {
        return;
    }
    let swapped = renew(&half("swapped"));
    let back = renew(&half("the first login"));
    let hang = "sleep 1000".to_owned();
    for (is_saved, step) in [
        (false, format!("{swapped}\n{hang}")),
        (false, format!("{swapped}\nsleep 0.3\n{back}\n{hang}")),
        // The newer one is there already, but the program hasn't ended.
        (true, format!("{swapped}\n{hang}")),
    ] {
        let mut stage = Stage::new();
        let (go, asked) = (stage.outside("go"), stage.outside("asked"));
        stage.plays(
            &format!(
                "[ $(wc -l <'{}') -lt 4 ] && exit 1\nuntil [ -e '{}' ]; do sleep 0.02; done",
                asked.display(),
                go.display()
            ),
            &format!("until [ -e \"$TMPDIR/now\" ]; do sleep 0.02; done\n{step}"),
        );
        stage.runner.pause = Duration::from_millis(20);
        stage.runner.renewer.next_try = Duration::ZERO;
        write(&stage.login(), &ending("the first login", 3));
        let swapping = async {
            wait_until(|| stage.asks() == 4).await;
            if is_saved {
                write(&stage.login(), &ending("renewed", 480));
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            write(&stage.fake.temp.join("now"), "");
        };
        let both = async { tokio::join!(stage.run(job()), swapping) };
        let both = tokio::time::timeout(Duration::from_secs(20), both).await;
        let (end, ()) = both.expect("it is stopped");
        assert!(failure(&end).0.contains("changed its login"), "{step}");
        write(&go, "");
        // The renewal has to end before its folder goes.
        drop(
            Folders::new(&stage.data, Program::Claude)
                .lock()
                .expect("a lock"),
        );
    }
}

/// Every moment counts then, since the old one is refused.
#[tokio::test]
async fn the_step_gets_a_renewed_login_at_once() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Stage::new();
    let fourth = format!(
        "[ $(wc -l <'{}') -lt 4 ] && exit 1\n{}",
        stage.outside("asked").display(),
        renew(&ending("renewed", 480))
    );
    stage.plays(&fourth, &until_renewed());
    stage.runner.pause = Duration::from_secs(1000);
    stage.runner.renewer.next_try = Duration::ZERO;
    write(&stage.login(), &ending("the first login", 3));
    let end = tokio::time::timeout(Duration::from_secs(20), stage.run(job())).await;
    assert!(is_done(&end.expect("it gets the new one")));
}

/// It can be refused while somebody renews it.
#[tokio::test]
async fn a_login_that_is_refused_shortly_before_its_end_is_tried_again() {
    if !has_sandbox() {
        return;
    }
    for (minutes, tries_again) in [(3, true), (-60, true), (60, false)] {
        let stage = Stage::new();
        let lines = include_str!("../claude/tests/lines/login_expired.jsonl");
        stage.plays("exit 1", &format!("cat <<'LINES'\n{lines}\nLINES\nexit 1"));
        write(&stage.login(), &ending("the first login", minutes));
        let end = stage.run(job()).await;
        if tries_again {
            let (why, again) = failure(&end);
            assert!(
                why.contains("log in for the agents again") && again,
                "{why}"
            );
        } else {
            assert!(matches!(end.end, StepEnd::Login(_)), "{:?}", end.end);
        }
    }
}

/// The service may have renewed the login already, and then nobody else has the new one.
#[tokio::test]
async fn a_renewal_goes_on_if_the_step_is_stopped() {
    let stage = Stage::new();
    let new = ending("renewed", 480);
    let (begun, go) = (stage.outside("begun"), stage.outside("go"));
    stage.plays(
        &format!(
            "touch '{}'; until [ -e '{}' ]; do sleep 0.02; done\n{}",
            begun.display(),
            go.display(),
            renew(&new)
        ),
        "touch \"$TMPDIR/seen\"",
    );
    write(&stage.login(), &ending("the first login", 1));
    let (stop, place) = (CancellationToken::new(), stage.place());
    let running = stage
        .runner
        .run(&WORK, &place, job(), stop.clone(), &|_, _| {});
    let stopping = async {
        wait_until(|| begun.exists()).await;
        stop.cancel();
    };
    let both = async { tokio::join!(running, stopping) };
    let both = tokio::time::timeout(Duration::from_secs(20), both).await;
    let (end, ()) = both.expect("it doesn't wait for the login");
    assert_eq!(end.end, StepEnd::Stopped);
    // The story of a step that was stopped goes nowhere.
    assert!(!stage.fake.temp.join("seen").exists());
    write(&go, "");
    wait_until(|| stage.counts() == new).await;
}

#[tokio::test]
async fn a_program_that_hangs_is_ended_and_not_asked_again() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Stage::new();
    let beside = stage.outside("beside");
    let hangs = format!("sleep 1000 & echo $! >'{}'; sleep 1000", beside.display());
    stage.plays(&hangs, "");
    stage.runner.renewer.patience = Duration::from_millis(300);
    write(&stage.login(), &ending("the first login", -1));
    let end = tokio::time::timeout(Duration::from_secs(20), stage.run(job())).await;
    assert!(is_done(&end.expect("it goes on")));
    assert_eq!(stage.asks(), 1);
    // What it has started ends with it.
    let beside = fs::read_to_string(beside).expect("a number");
    let beside = Pid::from_raw(beside.trim().parse().expect("a number")).expect("a process");
    wait_until(|| test_kill_process(beside).is_err()).await;
}

/// The program is asked for first: a new login would not help.
#[tokio::test]
async fn without_the_program_its_start_says_what_is_missing() {
    let stage = Stage::new();
    write(&stage.login(), &ending("the first login", -1));
    let end = stage.run(job()).await;
    assert!(!matches!(end.end, StepEnd::Login(_)), "{:?}", end.end);
}

#[tokio::test]
async fn an_agent_in_a_terminal_gets_a_renewed_login_too() {
    let stage = Stage::asked(&renew(&ending("renewed", 480)), "");
    write(&stage.login(), &ending("the first login", 1));
    let opened = stage.open().await.expect("opens");
    assert_eq!(stage.asks(), 1);
    assert!(stage.counts().contains(&a_token("renewed")));
    assert_eq!(opened.login.finish().await, None);
}
