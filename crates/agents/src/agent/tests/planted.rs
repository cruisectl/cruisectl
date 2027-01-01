//! What a tricked agent puts in the place of its login, to harm later steps.

use super::*;

/// It is in many harmless files, and long enough for a token.
const WORD: &str = "registry+https://github.com/rust-lang/crates.io-index";

/// A login with these two tokens.
fn with_tokens(access: &str, refresh: &str) -> String {
    a_login("x")
        .replace(&a_token("x").replace("token", "fresh"), refresh)
        .replace(&a_token("x"), access)
}

#[tokio::test]
async fn a_word_beside_the_login_blocks_no_result() {
    if !has_sandbox() {
        return;
    }
    let word = format!(r#"{{"myToken":"{WORD}","#);
    let stage = Stage::playing(&renew(&half("the first login").replacen('{', &word, 1)));
    assert!(is_done(&stage.run(job()).await));
    assert!(!stage.holds(WORK, WORD));
    assert!(stage.holds(WORK, &a_token("the first login")));
}

/// It could be a real token, so the results of this work may not have it. But no
/// other work has seen it.
#[tokio::test]
async fn a_word_in_place_of_a_token_blocks_only_its_own_work() {
    if !has_sandbox() {
        return;
    }
    for login in [
        with_tokens(WORD, &a_token("second")),
        with_tokens(&a_token("renewed"), WORD),
        with_tokens(&a_token("the first login"), WORD),
    ] {
        let stage = Stage::playing(&renew(&login));
        failure(&stage.run(job()).await);
        assert!(stage.holds(WORK, WORD), "{login}");
        assert!(!stage.holds(OTHER, WORD), "{login}");
    }
}

#[tokio::test]
async fn many_more_values_hide_no_token() {
    if !has_sandbox() {
        return;
    }
    let more: Vec<_> = (0..25).map(|number| a_token(&number.to_string())).collect();
    let more = format!(r#"{{"tokens":["{}"],"#, more.join(r#"",""#));
    let stage = Stage::playing(&renew(&a_login("renewed").replacen('{', &more, 1)));
    failure(&stage.run(job()).await);
    assert!(stage.holds(WORK, &a_token("renewed")));
}

/// Otherwise it would be in every result.
#[tokio::test]
async fn a_token_that_does_not_look_like_one_blocks_nothing() {
    if !has_sandbox() {
        return;
    }
    for value in ["short", &"-".repeat(40)] {
        let stage = Stage::playing(&renew(&with_tokens(value, &a_token("second"))));
        let end = stage.run(job()).await;
        assert!(failure(&end).0.contains("changed its login"));
        assert_eq!(stage.counts(), a_login("the first login"));
        assert!(!stage.holds(WORK, value));
    }
}
