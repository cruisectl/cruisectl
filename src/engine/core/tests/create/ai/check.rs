//! `:ready`: an AI checks a story, but only if nothing else can tell, and never twice.

use serde_json::json;

use super::consent::consent;
use super::*;
use crate::domain::samples::account;
use crate::domain::{Actor, Holds, LogEntry, Readiness, ReadyBy, StoryKey, StoryMark};
use crate::engine::core::tests::login::{Two, other_site};
use crate::engine::core::tests::noted::run_sql;
use crate::ports::{AccountNow, NewComment, NewPost};
use crate::secrets::{Hidden, Secret};

const CHECK: Uuid = Uuid::from_u128(9);
/// It has a text and criteria, so that only an AI can tell.
const WHOLE: &str = "PAY-155";
/// So does this one.
const OTHER: &str = "PAY-142";
/// It has no criteria.
const BARE: &str = "PAY-157";

fn check(key: &str) -> AiRequest {
    AiRequest::Check {
        id: CHECK,
        story: StoryKey(key.into()),
        agreed: None,
    }
}

pub fn answer(readiness: &str, reason: &str, questions: &[&str]) -> Answer {
    Answer::Checked(json!({
        "readiness": readiness, "reason": reason, "parts": [], "questions": questions,
    }))
}

/// The user has agreed that Claude checks stories.
pub async fn checker() -> Author {
    let a = author_with("").await;
    let consents = json!([
        {"account": null, "target": target(Program::Claude), "purpose": "Check"}
    ]);
    let file = a.w.t.dir.path().join("consents.json");
    std::fs::write(file, consents.to_string()).expect("write");
    a
}

pub fn done(answer: StoryAnswer) -> String {
    match answer {
        StoryAnswer::Done(text) => text,
        other => panic!("a result, not {other:?}"),
    }
}

pub fn failed(answer: StoryAnswer) -> String {
    match answer {
        StoryAnswer::Failed(text) => text,
        other => panic!("a failure, not {other:?}"),
    }
}

impl Author {
    async fn say(&self, key: &str, is_ready: bool) -> String {
        done(self.w.ask(self.word(key, is_ready).await).await)
    }

    /// From a window that has just read the story.
    async fn word(&self, key: &str, is_ready: bool) -> StoryRequest {
        let key = StoryKey(key.into());
        let story = self.w.t.engine.details(key.clone(), None).await;
        StoryRequest::SayReady {
            key,
            is_ready,
            seen: story.expect("a story").updated,
        }
    }

    fn mark(&self, key: &str) -> StoryMark {
        *self.w.t.story(key).mark.expect("a mark")
    }

    /// Somebody changes what the story says.
    pub async fn change(&self, key: &str) {
        let comment = NewPost::Comment(NewComment {
            key: StoryKey(key.into()),
            mark: Uuid::new_v4(),
            text: "Only cards for now.".into(),
            people: Vec::new(),
            answers: None,
            audience: None,
        });
        let sent = self.w.t.fake.world.jira.post(&comment).await;
        sent.expect("a comment");
    }
}

#[tokio::test(start_paused = true)]
async fn an_answer_is_told_and_stands_on_the_board() {
    let a = checker().await;
    a.ai.say(Ok(answer(
        "unclear",
        "Nobody says who may pay.",
        &["Who may pay?"],
    )));

    let text = done(a.ask(check(WHOLE)).await);

    assert_eq!(
        text,
        "PAY-155 is unclear, says Claude Code: Nobody says who may pay. :ready ask puts its \
         questions into a comment."
    );
    let mark = a.mark(WHOLE);
    assert_eq!(mark.by, ReadyBy::Agent("Claude Code".into()));
    assert_eq!(mark.answer.questions, ["Who may pay?"]);
    assert_eq!(mark.holds, Holds::Yes);
    let data = &a.ai.runs()[0].1;
    assert!(data["description"].as_str().is_some_and(|x| !x.is_empty()));
}

#[tokio::test(start_paused = true)]
async fn a_login_that_cruisectl_knows_is_hidden_from_who_checks() {
    let a = checker().await;
    let hidden = Hidden::default();
    hidden.add(vec![Secret::new("cards")]);
    a.w.t.engine.hide_in_comments(hidden);
    a.change(WHOLE).await;
    a.ai.say(Ok(answer("ready", "", &[])));

    done(a.ask(check(WHOLE)).await);

    let data = &a.ai.runs()[0].1;
    let comments = data["comments"].to_string();
    assert!(comments.contains("Only (hidden) for now."), "{comments}");
}

#[tokio::test(start_paused = true)]
async fn nobody_pays_twice_for_the_same_text() {
    let a = checker().await;
    a.ai.say(Ok(answer("ready", "", &[])));
    done(a.ask(check(WHOLE)).await);

    let a = a.restarted().await;
    let text = done(a.ask(check(WHOLE)).await);

    assert_eq!(
        text,
        "Nothing has changed since the last check: PAY-155 is ready, says Claude Code."
    );
    assert_eq!(a.ai.runs().len(), 1);
    a.change(WHOLE).await;
    a.ai.say(Ok(answer("ready", "", &[])));
    done(a.ask(check(WHOLE)).await);
    assert_eq!(a.ai.runs().len(), 2, "another text is another check");
}

#[tokio::test(start_paused = true)]
async fn two_windows_at_once_pay_once() {
    let a = checker().await;
    a.ai.take(30);
    a.ai.say(Ok(answer("ready", "", &[])));
    let first = a.start(check(WHOLE)).await;
    let second = AiRequest::Check {
        id: Uuid::from_u128(10),
        story: StoryKey(WHOLE.into()),
        agreed: None,
    };

    let second = a.begin(second);

    done(first.await.expect("no panic"));
    let text = done(second.await.expect("no panic"));
    assert!(text.starts_with("Nothing has changed"), "{text}");
    assert_eq!(a.ai.runs().len(), 1);
}

/// A check can wait for a long time until the one before it is done.
#[tokio::test(start_paused = true)]
async fn an_ai_that_is_forbidden_while_the_check_waits_gets_nothing() {
    let a = checker().await;
    a.ai.take(60);
    a.ai.say(Ok(answer("ready", "", &[])));
    let first = a.start(check(WHOLE)).await;
    let engine = a.w.t.engine.clone();
    let other = AiRequest::Check {
        id: Uuid::from_u128(10),
        story: StoryKey(OTHER.into()),
        agreed: None,
    };
    let second = tokio::spawn(async move { engine.new_story(None, StoryRequest::Ai(other)).await });
    wait_ms(10_000).await;

    let file = a.w.t.dir.path().join("settings.toml");
    std::fs::write(file, "[ai]\nprograms = []").expect("write");

    done(first.await.expect("no panic"));
    failed(second.await.expect("no panic"));
    assert_eq!(a.ai.runs().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn what_our_rules_know_costs_nothing_and_needs_no_yes() {
    let a = author_with("").await;

    let text = done(a.ask(check(BARE)).await);

    assert!(text.starts_with("PAY-157 is unclear: "), "{text}");
    assert!(a.ai.runs().is_empty());
    assert_eq!(a.mark(BARE).by, ReadyBy::Rules);
}

#[tokio::test(start_paused = true)]
async fn a_yes_to_writing_is_no_yes_to_checking() {
    // Writing is allowed.
    let a = author().await;

    let (question, asked) = consent(a.ask(check(WHOLE)).await);

    for part in [
        "check whether stories of PAY are ready",
        "its comments",
        "subtasks",
        "usage",
    ] {
        assert!(question.contains(part), "{question}");
    }
    assert!(a.ai.runs().is_empty());
    a.ai.say(Ok(answer("ready", "", &[])));
    let agreed = AiRequest::Check {
        id: CHECK,
        story: StoryKey(WHOLE.into()),
        agreed: Some(asked),
    };
    done(a.ask(agreed).await);
    // The yes to writing is still there.
    let result = ended(a.ask(write(NOTE)).await);
    assert!(result.is_ok);
}

#[tokio::test(start_paused = true)]
async fn what_can_not_be_read_is_never_ready() {
    let a = checker().await;
    for odd in [
        Ok(answer("yes", "", &[])),
        Ok(answer("unclear", "", &[])),
        Ok(Answer::Checked(json!({"readiness": "ready"}))),
        Ok(Answer::Raw("ready".into())),
    ] {
        a.ai.say(odd);

        let why = failed(a.ask(check(WHOLE)).await);

        assert!(why.contains("isn't checked"), "{why}");
        assert_eq!(a.w.t.story(WHOLE).mark, None);
    }
}

#[tokio::test(start_paused = true)]
async fn a_stopped_check_says_nothing_about_the_story() {
    let a = checker().await;
    a.ai.take(60);
    let checking = a.start(check(WHOLE)).await;
    assert!(a.w.t.now().is_at_work);

    done(a.ask(AiRequest::Stop { id: CHECK }).await);

    let why = failed(checking.await.expect("no panic"));
    assert_eq!(why, "You stopped the AI.");
    assert!(!a.w.t.now().is_at_work);
    assert_eq!(a.w.t.story(WHOLE).mark, None);
}

#[tokio::test(start_paused = true)]
async fn a_story_that_changes_during_its_check_is_not_ready() {
    let a = checker().await;
    a.ai.take(60);
    a.ai.say(Ok(answer("ready", "", &[])));
    let checking = a.start(check(WHOLE)).await;

    a.change(WHOLE).await;

    let text = done(checking.await.expect("no panic"));
    assert!(text.ends_with("Check it again."), "{text}");
    assert_eq!(a.w.t.story(WHOLE).readiness, Readiness::Unknown);
    assert_eq!(a.mark(WHOLE).holds, Holds::Changed);
}

#[tokio::test(start_paused = true)]
async fn the_users_word_counts_more_than_any_other() {
    let a = checker().await;

    let text = a.say(BARE, true).await;

    assert!(
        text.starts_with("PAY-157 counts as ready until its title, description or criteria change"),
        "{text}"
    );
    assert_eq!(a.w.t.story(BARE).readiness, Readiness::Ready);
    let text = done(a.ask(check(BARE)).await);
    assert!(text.ends_with("PAY-157 is ready, as you said."), "{text}");
    assert!(a.ai.runs().is_empty());

    a.say(BARE, false).await;
    assert_eq!(a.w.t.story(BARE).mark, None);
    let text = done(a.ask(check(BARE)).await);
    assert!(text.starts_with("PAY-157 is unclear"), "{text}");
}

#[tokio::test(start_paused = true)]
async fn a_word_during_a_check_beats_its_answer() {
    let a = checker().await;
    a.ai.take(60);
    a.ai.say(Ok(answer("unclear", "Who pays?", &[])));
    let checking = a.start(check(WHOLE)).await;

    a.say(WHOLE, true).await;

    let text = done(checking.await.expect("no panic"));
    assert!(text.starts_with("PAY-155 is ready, as you said."), "{text}");
    assert_eq!(a.mark(WHOLE).by, ReadyBy::Me);
}

/// A comment changes nothing about the user's word.
#[tokio::test(start_paused = true)]
async fn a_word_after_a_new_comment_beats_the_answer_too() {
    let a = checker().await;
    a.ai.take(60);
    a.ai.say(Ok(answer("unclear", "Who pays?", &[])));
    let checking = a.start(check(WHOLE)).await;

    a.change(WHOLE).await;
    a.say(WHOLE, true).await;

    let text = done(checking.await.expect("no panic"));
    assert!(text.ends_with("PAY-155 is ready, as you said."), "{text}");
    assert_eq!(a.mark(WHOLE).by, ReadyBy::Me);
    assert_eq!(a.w.t.story(WHOLE).readiness, Readiness::Ready);
}

#[tokio::test(start_paused = true)]
async fn only_a_word_of_the_user_can_be_taken_back() {
    let a = checker().await;
    a.ai.say(Ok(answer("ready", "", &[])));
    done(a.ask(check(WHOLE)).await);

    let text = a.say(WHOLE, false).await;

    assert!(text.contains("nothing has changed"), "{text}");
    assert_eq!(a.w.t.story(WHOLE).readiness, Readiness::Ready);
}

#[tokio::test(start_paused = true)]
async fn without_jira_nobody_calls_a_story_ready() {
    let a = checker().await;
    let key = StoryKey("PAY-9999".into());
    let said = StoryRequest::SayReady {
        key: key.clone(),
        is_ready: true,
        seen: None,
    };

    failed(a.w.ask(said).await);
    failed(a.ask(check(&key.0)).await);

    assert!(a.ai.runs().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_word_that_is_taken_back_costs_no_second_check() {
    let a = checker().await;
    a.ai.say(Ok(answer("unclear", "Who pays?", &["Who may pay?"])));
    done(a.ask(check(WHOLE)).await);
    let before = a.mark(WHOLE);
    a.say(WHOLE, true).await;

    let text = a.say(WHOLE, false).await;

    assert!(text.contains("PAY-155 is unclear, says Claude"), "{text}");
    assert_eq!(a.mark(WHOLE), before);
    let text = done(a.ask(check(WHOLE)).await);
    assert!(text.starts_with("Nothing has changed"), "{text}");
    assert_eq!(a.ai.runs().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn without_the_comments_nobody_claims_a_change_after_the_check() {
    let a = checker().await;
    a.change(WHOLE).await;
    a.ai.take(60);
    a.ai.say(Ok(answer("ready", "", &[])));
    let checking = a.start(check(WHOLE)).await;

    a.w.t.fake.hide_comments();

    let text = done(checking.await.expect("no panic"));
    assert_eq!(text, "PAY-155 is ready, says Claude Code.");
}

/// The board has the time of a move of the user's own soon enough.
#[tokio::test(start_paused = true)]
async fn after_a_move_of_the_user_their_word_needs_no_question() {
    let a = checker().await;
    a.w.t
        .act(super::super::super::move_to(BARE, "In Progress"))
        .await;
    a.w.t.engine.sync().await;
    let word = StoryRequest::SayReady {
        key: StoryKey(BARE.into()),
        is_ready: true,
        seen: a.w.t.story(BARE).updated,
    };

    done(a.w.ask(word).await);
}

/// The board doesn't know of the comment yet, but the engine has just read it.
#[tokio::test(start_paused = true)]
async fn an_old_answer_that_comes_back_does_not_count() {
    for has_synced in [true, false] {
        let a = checker().await;
        a.ai.say(Ok(answer("ready", "", &[])));
        done(a.ask(check(WHOLE)).await);
        a.change(WHOLE).await;
        if has_synced {
            a.w.t.engine.sync().await;
        }
        a.say(WHOLE, true).await;

        let text = a.say(WHOLE, false).await;

        assert!(text.contains("doesn't count as ready any more"), "{text}");
        assert_eq!(a.w.t.story(WHOLE).readiness, Readiness::Unknown);
        assert_eq!(a.mark(WHOLE).holds, Holds::Changed);
        // Not after a new start either.
        let a = a.restarted().await;
        assert_eq!(a.w.t.story(WHOLE).readiness, Readiness::Unknown);
    }
}

/// The user agrees there to what leaves the computer.
#[tokio::test(start_paused = true)]
async fn the_question_before_an_ai_gets_an_issue_names_github() {
    let a = author_with("").await;

    let answer = a.ask_for_issues(StoryRequest::Ai(check(WHOLE))).await;

    let StoryAnswer::NeedsAiConsent { question, .. } = answer else {
        panic!("a question, not {answer:?}");
    };
    let gets = "It gets each story that you check from GitHub: its text,";
    assert!(question.contains(gets), "{question}");
    assert!(!question.contains("Jira"), "{question}");
}

/// Its subtasks and links are of PAY.
#[tokio::test(start_paused = true)]
async fn the_ai_gets_no_titles_of_stories_that_it_may_not_read() {
    let settings = |of_pay: &str| {
        format!(
            "[[repos]]\npath = \"/ops\"\ngithub = \"shop/ops\"\nagents = [\"claude\"]\n\
             [[repos]]\npath = \"/pay\"\njira_projects = [\"PAY\"]\nagents = [\"{of_pay}\"]\n"
        )
    };
    let key = |name: &str| StoryKey(name.into());
    for (of_pay, is_told) in [("claude", true), ("codex", false)] {
        let a = checker().await;
        let file = a.w.t.dir.path().join("settings.toml");
        std::fs::write(file, settings(of_pay)).expect("write");
        *a.w.t.fake.issue.lock().expect("lock") = Some((key("shop/ops#4"), key(OTHER)));
        a.ai.say(Ok(answer("ready", "", &[])));

        done(a.ask(check("shop/ops#4")).await);

        let data = a.ai.runs()[0].1.to_string();
        assert!(data.contains("PAY-143"), "{data}");
        assert_eq!(data.contains("Store failed webhooks"), is_told, "{data}");
        let gap = "the titles of 4 linked stories";
        assert_eq!(data.contains(gap), !is_told, "{data}");
    }
}

/// Jira still finds it by its old key.
#[tokio::test(start_paused = true)]
async fn a_story_that_moved_to_a_project_that_does_not_allow_it_is_not_sent() {
    let settings = |of_ops: &str| {
        format!(
            "[[repos]]\npath = \"/pay\"\njira_projects = [\"PAY\"]\nagents = [\"claude\"]\n\
             [[repos]]\npath = \"/ops\"\njira_projects = [\"OPS\"]\nagents = [\"{of_ops}\"]\n"
        )
    };
    let key = |name: &str| StoryKey(name.into());
    for (of_ops, is_sent) in [("claude", true), ("codex", false)] {
        let a = checker().await;
        let file = a.w.t.dir.path().join("settings.toml");
        std::fs::write(file, settings(of_ops)).expect("write");
        *a.w.t.fake.new_key.lock().expect("lock") = Some((key(BARE), key("OPS-9")));
        *a.w.t.fake.issue.lock().expect("lock") = Some((key("OPS-9"), key(OTHER)));
        a.ai.say(Ok(answer("ready", "", &[])));

        let answer = a.ask(check(BARE)).await;

        assert_eq!(a.ai.runs().len(), usize::from(is_sent), "{answer:?}");
        // By its new key. Something in it can't be read here.
        let line = by_claude("OPS-9", "unclear");
        assert_eq!(check_lines(&a), is_sent.then_some(line).as_slice());
        if !is_sent {
            let StoryAnswer::Failed(why) = answer else {
                panic!("a failure, not {answer:?}")
            };
            assert!(why.contains("the story belongs by now"), "{why}");
        }
    }
}

type Line = (Actor, String, Option<String>, String);

/// Newest first.
pub fn check_lines(a: &Author) -> Vec<Line> {
    let line = |entry: &LogEntry| {
        let entry = entry.clone();
        (entry.actor, entry.what, entry.target, entry.result)
    };
    a.w.t.now().log.iter().map(line).collect()
}

pub fn by_claude(key: &str, result: &str) -> Line {
    let what = "check a story with Claude Code".into();
    (Actor::Me, what, Some(key.into()), result.into())
}

pub fn by_rules(key: &str, result: &str) -> Line {
    let what = "check a story".into();
    (Actor::Me, what, Some(key.into()), result.into())
}

#[tokio::test(start_paused = true)]
async fn a_check_by_ai_is_logged_with_its_program_and_result() {
    for (readiness, reason, questions) in [
        ("ready", "", &[][..]),
        ("unclear", "Nobody says who may pay.", &["Who may pay?"][..]),
        ("too big", "Too many billing flows at once.", &[][..]),
    ] {
        let a = checker().await;
        a.ai.say(Ok(answer(readiness, reason, questions)));

        done(a.ask(check(WHOLE)).await);

        assert_eq!(check_lines(&a), [by_claude(WHOLE, readiness)]);
        // Nobody is logged in here, so there is no site to name.
        assert_eq!(a.w.t.now().log[0].site, None);
    }
}

/// The AI can't tell whether what it didn't get stops the story.
#[tokio::test(start_paused = true)]
async fn the_log_says_unclear_like_the_board_if_the_ai_did_not_get_all() {
    let a = checker().await;
    *a.w.t.fake.reworded.lock().expect("lock") = |story| story.title = "long ".repeat(20_000);
    a.ai.say(Ok(answer("ready", "", &[])));

    let text = done(a.ask(check(WHOLE)).await);

    assert!(text.contains("PAY-155 is unclear"), "{text}");
    assert_eq!(check_lines(&a), [by_claude(WHOLE, "unclear")]);
}

/// The story went to the AI, whatever becomes of the rest.
#[tokio::test(start_paused = true)]
async fn an_answer_is_in_the_log_before_the_story_is_read_again() {
    let a = checker().await;
    a.ai.take(1);
    a.ai.say(Ok(answer("ready", "", &[])));
    let checking = a.start(check(WHOLE)).await;
    let slow = (StoryKey(WHOLE.into()), Duration::from_secs(3600));
    *a.w.t.fake.slow.lock().expect("lock") = Some(slow);

    wait_ms(3000).await;

    assert!(!checking.is_finished(), "it has read the story already");
    assert_eq!(check_lines(&a), [by_claude(WHOLE, "ready")]);
    let a = a.restarted().await;
    assert_eq!(check_lines(&a), [by_claude(WHOLE, "ready")]);
}

/// Whether it still holds is on the board. The log says what the check has found.
#[tokio::test(start_paused = true)]
async fn the_log_says_what_a_check_found_also_if_the_story_changes_meanwhile() {
    let a = checker().await;
    a.ai.take(60);
    a.ai.say(Ok(answer("ready", "", &[])));
    let checking = a.start(check(WHOLE)).await;

    a.change(WHOLE).await;

    let text = done(checking.await.expect("no panic"));
    assert!(text.contains("changed it meanwhile"), "{text}");
    assert_eq!(check_lines(&a), [by_claude(WHOLE, "ready")]);
}

#[tokio::test(start_paused = true)]
async fn a_story_of_another_site_does_not_say_that_the_checked_one_has_changed() {
    let two = Two::new().await;
    let ai = FakeAi::new();
    let file = |name: &str| two.t.dir.path().join(name);
    std::fs::write(file("settings.toml"), "").expect("write");
    let desk = Desk::new(drafts(&two.t.dir), Some(file("settings.toml")))
        .with_ai(ai.clone(), file("consents.json"));
    two.t.engine.keep_drafts(desk).await;

    // The second site has the same story key with different content.
    let other = Fake::new();
    let comment = NewPost::Comment(NewComment {
        key: StoryKey(WHOLE.into()),
        mark: Uuid::new_v4(),
        text: "Different site comment.".into(),
        people: Vec::new(),
        answers: None,
        audience: None,
    });
    other.world.jira.post(&comment).await.expect("a comment");

    ai.take(60);
    ai.say(Ok(answer("ready", "", &[])));
    let engine = two.t.engine.clone();
    let request = StoryRequest::Ai(AiRequest::Check {
        id: CHECK,
        story: StoryKey(WHOLE.into()),
        agreed: Some(target(Program::Claude)),
    });
    let checking = tokio::spawn(async move { engine.new_story(Some(account()), request).await });
    while ai.runs().is_empty() {
        assert!(!checking.is_finished(), "no AI has started");
        wait_ms(10).await;
    }

    two.switch.to(AccountNow::Known(other_site()), &other);
    two.t
        .engine
        .login_changed(crate::engine::core::tests::Service::Jira);

    let text = done(checking.await.expect("no panic"));
    assert_eq!(text, "PAY-155 is ready, says Claude Code.");
    let log = two.t.now().log.clone();
    assert_eq!(log.len(), 1, "{log:?}");
    assert_eq!(log[0].actor, Actor::Me);
    assert_eq!(log[0].what, "check a story with Claude Code");
    assert_eq!(log[0].target.as_deref(), Some(WHOLE));
    assert_eq!(log[0].result, "ready");
    assert_eq!(log[0].site.as_deref(), Some(account().site.as_str()));
}

#[tokio::test(start_paused = true)]
async fn a_failed_or_stopped_check_is_logged_and_a_refused_one_is_not() {
    // Refused before asking the AI: no consent yet.
    let a = author().await;
    consent(a.ask(check(WHOLE)).await);
    assert!(check_lines(&a).is_empty());

    // Refused before asking the AI: moved to a project where this AI is not allowed.
    let a = checker().await;
    let settings = "[[repos]]\npath = \"/pay\"\njira_projects = [\"PAY\"]\nagents = [\"claude\"]\n\
                    [[repos]]\npath = \"/ops\"\njira_projects = [\"OPS\"]\nagents = [\"codex\"]\n";
    let file = a.w.t.dir.path().join("settings.toml");
    std::fs::write(file, settings).expect("write");
    let key = |name: &str| StoryKey(name.into());
    *a.w.t.fake.new_key.lock().expect("lock") = Some((key(BARE), key("OPS-9")));
    *a.w.t.fake.issue.lock().expect("lock") = Some((key("OPS-9"), key(OTHER)));
    failed(a.ask(check(BARE)).await);
    assert!(check_lines(&a).is_empty());

    // AI errors and unusable answers log "failed".
    for outcome in [
        Err(AiError::TooSlow(Program::Claude)),
        Err(AiError::Offline(Program::Claude)),
        Err(AiError::Failed {
            program: Program::Claude,
            code: Some(1),
        }),
        Ok(Answer::Raw("secret raw words".into())),
        Ok(Answer::Checked(json!({"readiness": "ready"}))),
        Ok(answer("yes", "", &[])),
    ] {
        let a = checker().await;
        a.ai.say(outcome);

        failed(a.ask(check(WHOLE)).await);

        assert_eq!(check_lines(&a), [by_claude(WHOLE, "failed")]);
    }

    // A stopped in-flight check logs "stopped".
    let a = checker().await;
    a.ai.take(60);
    let checking = a.start(check(WHOLE)).await;
    done(a.ask(AiRequest::Stop { id: CHECK }).await);
    failed(checking.await.expect("no panic"));
    assert_eq!(check_lines(&a), [by_claude(WHOLE, "stopped")]);
}

#[tokio::test(start_paused = true)]
async fn a_check_decided_by_rules_is_logged_without_an_ai() {
    let a = author_with("").await;

    done(a.ask(check(BARE)).await);

    assert_eq!(check_lines(&a), [by_rules(BARE, "unclear")]);
    let log = format!("{:?}", a.w.t.now().log).to_lowercase();
    assert!(!log.contains("claude"), "{log}");
    assert!(!log.contains("codex"), "{log}");
}

#[tokio::test(start_paused = true)]
async fn the_log_has_a_finding_of_the_rules_once_for_each_text() {
    let a = author_with("").await;
    done(a.ask(check(BARE)).await);
    done(a.ask(check(BARE)).await);
    assert_eq!(check_lines(&a), [by_rules(BARE, "unclear")]);

    let a = a.restarted().await;
    done(a.ask(check(BARE)).await);
    assert_eq!(check_lines(&a).len(), 1);

    *a.w.t.fake.reworded.lock().expect("lock") = |story| story.title.push('!');
    done(a.ask(check(BARE)).await);
    assert_eq!(check_lines(&a).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_reused_check_adds_no_second_log_entry() {
    let a = checker().await;
    a.ai.say(Ok(answer("ready", "", &[])));
    done(a.ask(check(WHOLE)).await);
    assert_eq!(check_lines(&a).len(), 1);

    let a = a.restarted().await;
    done(a.ask(check(WHOLE)).await);
    assert_eq!(check_lines(&a).len(), 1);

    // Calling :ready on a story already called ready by the user adds no check entry either.
    let a = checker().await;
    a.say(BARE, true).await;
    done(a.ask(check(BARE)).await);
    assert!(check_lines(&a).is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_log_of_a_check_has_no_story_text_and_no_ai_answer() {
    let a = checker().await;
    let details =
        a.w.t
            .engine
            .details(StoryKey(WHOLE.into()), None)
            .await
            .expect("a story");
    a.change(WHOLE).await;
    a.ai.say(Ok(answer(
        "unclear",
        "Private reason about invoices.",
        &["Should invoices support refunds?"],
    )));
    done(a.ask(check(WHOLE)).await);

    a.change(OTHER).await;
    a.ai.say(Ok(Answer::Raw("Confidential raw AI reply.".into())));
    failed(a.ask(check(OTHER)).await);

    done(a.ask(check(BARE)).await);

    let bare =
        a.w.t
            .engine
            .details(StoryKey(BARE.into()), None)
            .await
            .expect("a bare story");
    let text = format!("{:?}", a.w.t.now().log).to_lowercase();
    for forbidden in [
        details.title.to_lowercase(),
        bare.title.to_lowercase(),
        "only cards for now".into(),
        "private reason".into(),
        "invoices".into(),
        "refunds".into(),
        "confidential raw".into(),
        "acceptance criteria".into(),
    ] {
        assert!(!text.contains(&forbidden), "{forbidden} in {text}");
    }
}

#[tokio::test(start_paused = true)]
async fn older_log_entries_stay_readable_beside_check_entries() {
    let a = checker().await;
    let legacy = r#"{"at":"2026-01-01T10:00:00Z","actor":{"Agent":"claude"},"what":"move to Done","target":"PAY-1","result":"ok"}"#;
    run_sql(
        &a.w.t,
        &format!("INSERT INTO action_log (entry) VALUES ('{legacy}');"),
    );

    let a = a.restarted().await;
    a.ai.say(Ok(answer("ready", "", &[])));
    done(a.ask(check(WHOLE)).await);
    done(a.ask(check(BARE)).await);

    let a = a.restarted().await;
    assert_eq!(
        check_lines(&a),
        vec![
            by_rules(BARE, "unclear"),
            by_claude(WHOLE, "ready"),
            (
                Actor::Agent("claude".into()),
                "move to Done".into(),
                Some("PAY-1".into()),
                "ok".into(),
            ),
        ]
    );
    assert!(
        a.w.t.now().problems.is_empty(),
        "{:?}",
        a.w.t.now().problems
    );
}
