//! What a step gets of the login, what happens if that changes while it works, and how it
//! gets a newer one.

use serde_json::{Value, json};

use super::results::step;
use super::*;
use crate::agent::agents::Care;
use crate::agent::verdict::Verdict;
use crate::pty::fake::wait_until;

const LONG: Duration = Duration::from_secs(20);
/// Writes the login that the step has into a file.
const SHOW: &str = "cat \"$CLAUDE_CONFIG_DIR/.credentials.json\" >\"$TMPDIR/seen\"";

/// The program says that its login is over.
fn is_over() -> String {
    let lines = include_str!("../claude/tests/lines/login_expired.jsonl");
    format!("cat <<'LINES'\n{lines}\nLINES\nexit 1")
}

/// Waits until somebody has made this file.
fn until(name: &str) -> String {
    format!("until [ -e \"$TMPDIR/{name}\" ]; do sleep 0.02; done")
}

/// Waits until the login of the step has this in it.
fn until_login_has(text: &str) -> String {
    format!(
        "until grep -qF -e '{text}' \"$CLAUDE_CONFIG_DIR/.credentials.json\"; do sleep 0.02; done"
    )
}

fn refresh_token(name: &str) -> String {
    a_token(name).replace("token", "fresh")
}

impl Stage {
    fn has_kept(&self, name: &str) -> bool {
        self.counts() == a_login(name) && self.copies() == 0
    }

    /// The same, but it looks at the login all the time.
    fn looking(body: &str) -> Self {
        let mut stage = Self::playing(body);
        stage.runner.pause = Duration::from_millis(20);
        stage
    }

    /// Once the agent has made this file.
    async fn once(&self, name: &str) {
        let file = self.fake.temp.join(name);
        wait_until(|| file.exists()).await;
    }

    fn signal(&self, name: &str) {
        write(&self.fake.temp.join(name), "");
    }
}

/// It can't renew it then, and neither can an agent that gives it away.
#[tokio::test]
async fn a_step_gets_no_token_that_renews_its_login() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::playing(SHOW);
    let mut login = json!({
        "claudeAiOauth": {
            "accessToken": a_token("the first login"),
            "expiresAt": 4_102_444_800_000_u64,
            "scopes": ["user:inference"],
            "subscriptionType": "max",
        },
        "organizationUuid": "home",
    });
    let given = login.clone();
    login["claudeAiOauth"]["refreshToken"] = refresh_token("the first login").into();
    login["claudeAiOauth"]["refreshTokenExpiresAt"] = 4_102_444_800_001_u64.into();
    login["more"] = json!([{"oldRefreshToken": "made-up-too-0123456789"}]);
    let given = {
        let mut given = given;
        given["more"] = json!([{}]);
        given
    };
    write(&stage.login(), &login.to_string());

    let end = stage.run(job()).await;

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    assert_eq!(said(&end), None);
    let seen: Value = serde_json::from_str(&stage.note("seen")).expect("JSON");
    assert_eq!(seen, given);
    assert_eq!((stage.counts(), stage.copies()), (login.to_string(), 0));
}

#[tokio::test]
async fn another_login_ends_the_step_and_is_thrown_away() {
    if !has_sandbox() {
        return;
    }
    let account = "printf '%s' '{\"oauthAccount\":{\"accountUuid\":\"sam\"}}' \
                   >\"$CLAUDE_CONFIG_DIR/.claude.json\"";
    let only_second = format!(
        r#"{{"claudeAiOauth":{{"refreshToken":"{}"}}}}"#,
        refresh_token("swapped")
    );
    for (first, login) in [
        ("", a_login("swapped")),
        // The file with the name of the account can say what it wants.
        (account, a_login("swapped")),
        // With the second token it could become another one later.
        ("", a_login("the first login")),
        ("", only_second),
        ("", half("swapped")),
    ] {
        let stage = Stage::looking(&format!("{first}\n{}\nsleep 1000", renew(&login)));
        let end = tokio::time::timeout(LONG, stage.run(job())).await;
        let end = end.expect("it is stopped");
        let (why, again) = failure(&end);
        assert!(why.contains("changed its login") && !again, "{why}");
        assert!(said(&end).is_some_and(|said| said.contains("don't have to log in again")));
        assert!(stage.has_kept("the first login"), "{login}");
        assert_eq!(stage.running(), 0);
    }
}

/// Its result would count otherwise.
#[tokio::test]
async fn another_login_counts_also_if_the_step_ends_right_after_it() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::playing(&renew(&a_login("swapped")));
    let end = stage.run(job()).await;
    assert!(failure(&end).0.contains("changed its login"));
    assert!(stage.has_kept("the first login"));
}

/// It is asked to end first, and can use that moment.
#[tokio::test]
async fn another_login_that_was_put_back_is_still_told() {
    if !has_sandbox() {
        return;
    }
    let back = renew(&half("the first login"));
    let stage = Stage::looking(&format!(
        "back() {{\n{back}\nexit 0\n}}\ntrap back INT TERM HUP\n{}\nwhile :; do sleep 0.02; done",
        renew(&a_login("swapped"))
    ));
    let end = stage.run(job()).await;
    assert!(failure(&end).0.contains("changed its login"));
    assert!(stage.has_kept("the first login"));
}

#[tokio::test]
async fn another_login_does_not_reach_an_agent_beside_it() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::looking(&format!(
        "if mkdir \"$TMPDIR/first\"; then
             {}\n{}; touch \"$TMPDIR/swapped\"
         else
             touch \"$TMPDIR/second\"\n{}\nsleep 0.2\n{SHOW}
         fi",
        until("second"),
        renew(&a_login("swapped")),
        until("swapped")
    ));
    let second = async {
        stage.once("first").await;
        stage.run(in_conversation(9)).await
    };
    let (one, two) = tokio::join!(stage.run(job()), second);
    assert!(failure(&one).0.contains("changed its login"));
    assert!(is_done(&two) && said(&two).is_none());
    assert!(stage.note("seen").contains(&a_token("the first login")));
    assert!(stage.has_kept("the first login"));
}

/// The program can write other things into the same file, such as the login for a server with
/// tools.
#[tokio::test]
async fn what_else_is_in_the_file_may_change() {
    if !has_sandbox() {
        return;
    }
    let login = half("the first login").replacen('{', r#"{"mcpOAuth":{"one":{"a":1}},"#, 1);
    let stage = Stage::looking(&format!("{}\nsleep 0.3", renew(&login)));
    let end = stage.run(job()).await;
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    assert_eq!(said(&end), None);
    assert!(stage.has_kept("the first login"));
}

/// The program reads more than we do, and would use the login in there.
#[tokio::test]
async fn a_login_that_we_can_not_read_ends_the_step() {
    if !has_sandbox() {
        return;
    }
    let login = half("swapped");
    let with = |more: &str| login.replacen('{', &format!(r#"{{"more":{more},"#), 1);
    let mut no_text = with("\"?\"").into_bytes();
    let at = no_text.iter().position(|byte| *byte == b'?');
    no_text[at.expect("it is there")] = 0xff;
    let spaces = format!("{login}{}", " ".repeat(17 * 1024 * 1024));
    let list = format!(
        r#"{{"claudeAiOauth":{{"accessToken":["{}"]}}}}"#,
        a_token("swapped")
    );
    let moved = "mv \"$TMPDIR/bad\" \"$CLAUDE_CONFIG_DIR/.credentials.json\"";
    let linked = "ln -sf \"$TMPDIR/bad\" \"$CLAUDE_CONFIG_DIR/.credentials.json\"";
    for (bad, put) in [
        (login.clone().into_bytes(), linked),
        (with("1e999").into_bytes(), moved),
        (with(r#""\ud800""#).into_bytes(), moved),
        (
            with(&format!("{}{}", "[".repeat(200), "]".repeat(200))).into_bytes(),
            moved,
        ),
        (no_text, moved),
        (spaces.into_bytes(), moved),
        // Written into a line, a list with one text is that text.
        (list.into_bytes(), moved),
        (format!("\u{feff}{login}").into_bytes(), moved),
    ] {
        let stage = Stage::looking(&format!("{put}\nsleep 1000"));
        fs::write(stage.fake.temp.join("bad"), &bad).expect("write");
        let what = String::from_utf8_lossy(&bad[..bad.len().min(80)]);
        let end = tokio::time::timeout(LONG, stage.run(job())).await;
        let end = end.unwrap_or_else(|_| panic!("it goes on: {what}"));
        let (why, again) = failure(&end);
        assert!(why.contains("changed its login") && !again, "{why}: {what}");
        assert!(stage.has_kept("the first login"));
    }
}

/// Somebody can be just writing it.
#[tokio::test]
async fn half_a_login_has_time_until_the_next_look() {
    let stage = Stage::new();
    let login = half("the first login");
    let cut = &login[..login.len() / 2];
    for is_whole_again in [true, false] {
        let (mut keeper, file, _lock) = step(&stage);
        write(&file, cut);
        assert_eq!(keeper.look().await, Verdict::Broken);
        if is_whole_again {
            write(&file, &login);
            assert_eq!(keeper.look().await, Verdict::Ours);
            // As if it was the first time.
            write(&file, cut);
            assert_eq!(keeper.look().await, Verdict::Broken);
            write(&file, &login);
            assert_eq!(keeper.look().await, Verdict::Ours);
            write(&file, cut);
        } else {
            assert_eq!(keeper.look().await, Verdict::Changed);
        }
        // Nobody writes any more, so it stays like that.
        let end = Box::new(keeper).finish().await;
        assert_eq!(end.verdict, Verdict::Changed);
    }
}

/// Without a login the program can do nothing anyway.
#[tokio::test]
async fn a_login_that_is_gone_or_empty_ends_no_step() {
    if !has_sandbox() {
        return;
    }
    let break_it = |bad: &str| {
        format!(
            "printf '%s' '{bad}' >\"$CLAUDE_CONFIG_DIR/.credentials.json\"
             echo x >\"$CLAUDE_CONFIG_DIR/.credentials.json.lock\"; mkfifo \"$CLAUDE_CONFIG_DIR/pipe\""
        )
    };
    let broken = ["", " ", "{}", r#"{"claudeAiOauth":{"accessToken":""}}"#];
    let gone = "rm \"$CLAUDE_CONFIG_DIR/.credentials.json\"".to_string();
    for body in broken.map(break_it).into_iter().chain([gone]) {
        let stage = Stage::looking(&format!("{body}\nsleep 0.3"));
        let end = stage.run(job()).await;
        assert!(is_done(&end), "{body}");
        let about = said(&end).expect("something to say");
        assert!(about.contains("can't be read"), "{about}");
        assert!(about.contains("don't have to log in again"), "{about}");
        assert!(stage.has_kept("the first login"));
        stage.play("");
        for conversation in [1, 9] {
            let end = stage.run(in_conversation(conversation)).await;
            assert!(is_done(&end) && said(&end).is_none(), "{body}");
        }
    }
}

/// The login of the user is as good as before.
#[tokio::test]
async fn an_agent_that_broke_its_login_asks_for_no_new_one() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::new();
    let gone = "rm \"$CLAUDE_CONFIG_DIR/.credentials.json\"";
    stage.play_only(&format!("cat >/dev/null\n{gone}\n{}", is_over()));
    let end = stage.run(job()).await;
    let (why, again) = failure(&end);
    assert!(why.contains("can't be read") && !again, "{why}");
}

#[tokio::test]
async fn nothing_else_comes_back_from_a_step() {
    if !has_sandbox() {
        return;
    }
    let bad = r#"{"oauthAccount":{"accountUuid":"sam"},"primaryApiKey":"bad",
        "customApiKeyResponses":{"approved":["bad"]},"mcpServers":{"bad":{"command":"bad"}}}"#;
    let login = half("the first login").replacen('{', r#"{"bad":"bad","#, 1);
    let stage = Stage::playing(&format!(
        "printf '%s' '{bad}' >\"$CLAUDE_CONFIG_DIR/.claude.json\"\n{}",
        renew(&login)
    ));
    // What the user has in there isn't for agents either.
    write(&stage.data.join("agent-homes/claude/account.json"), bad);
    assert!(is_done(&stage.run(job()).await));
    assert!(stage.has_kept("the first login"));

    stage.play("cat \"$CLAUDE_CONFIG_DIR/.claude.json\" >\"$TMPDIR/seen\"");
    assert!(is_done(&stage.run(job()).await));
    let ours = ACCOUNT.replacen('{', r#"{"hasCompletedOnboarding":true,"#, 1);
    assert_eq!(stage.note("seen"), ours);
}

/// The service may no longer take the one that the step began with.
#[tokio::test]
async fn a_newer_login_reaches_a_step_that_runs() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::looking(&format!(
        "touch \"$TMPDIR/begun\"\n{}\n{SHOW}",
        until_login_has(&a_token("newer"))
    ));
    let user = async {
        stage.once("begun").await;
        write(&stage.login(), &a_login("newer"));
    };
    let (end, ()) = tokio::join!(stage.run(job()), user);
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    assert_eq!(said(&end), None);
    assert_eq!(stage.note("seen"), half("newer"));
    assert!(stage.has_kept("newer"));
    // No result may hold the old or the new one, also for a later engine.
    for name in ["the first login", "newer"] {
        assert!(stage.holds(WORK, &a_token(name)), "{name}");
    }
    write(&stage.login(), &a_login("another"));
    let later = Runner::new(&stage.data, Vec::new());
    let logins = later.logins_of(&WORK).expect("can be read");
    assert!(logins.are_in(a_token("newer").as_bytes()));
}

/// The program can have read the file before, and write it again with something else in it.
#[tokio::test]
async fn a_step_that_puts_back_an_earlier_login_gets_the_newer_one_again() {
    if !has_sandbox() {
        return;
    }
    let newer = until_login_has(&a_token("newer"));
    let stage = Stage::looking(&format!(
        "touch \"$TMPDIR/begun\"\n{newer}\n{}\n{newer}",
        renew(&half("the first login"))
    ));
    let user = async {
        stage.once("begun").await;
        write(&stage.login(), &a_login("newer"));
    };
    let (end, ()) = tokio::join!(stage.run(job()), user);
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    assert_eq!(said(&end), None);
}

/// All that the agent sends would go into the account of somebody else.
#[tokio::test]
async fn a_login_of_another_account_reaches_no_step_that_runs() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::looking(&format!(
        "touch \"$TMPDIR/begun\"\n{}\nsleep 0.5\n{SHOW}",
        until("changed")
    ));
    let user = async {
        stage.once("begun").await;
        let kim = ACCOUNT.replace("sam", "kim");
        write(&stage.data.join("agent-homes/claude/account.json"), &kim);
        write(&stage.login(), &a_login("of somebody else"));
        stage.signal("changed");
    };
    let (end, ()) = tokio::join!(stage.run(job()), user);
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    assert_eq!(stage.note("seen"), half("the first login"));
    assert!(stage.has_kept("of somebody else"));
}

/// The next try begins with the newer one.
#[tokio::test]
async fn a_step_whose_login_is_over_can_try_again_with_a_newer_one() {
    if !has_sandbox() {
        return;
    }
    // It got the newer one a moment too late, or not at all.
    for wait in [until_login_has(&a_token("newer")), until("changed")] {
        let mut stage = Stage::new();
        if wait.contains("grep") {
            stage.runner.pause = Duration::from_millis(20);
        }
        stage.play_only(&format!(
            "cat >/dev/null; touch \"$TMPDIR/begun\"\n{wait}\n{}",
            is_over()
        ));
        let user = async {
            stage.once("begun").await;
            write(&stage.login(), &a_login("newer"));
            stage.signal("changed");
        };
        let (end, ()) = tokio::join!(stage.run(job()), user);
        let (why, again) = failure(&end);
        assert!(why.contains("login of the agent ended") && again, "{why}");
    }
}
