//! How to split a pull request: about the commit that the user sees, only by a program that may
//! see the code, and never paid for twice.

use serde_json::json;

use super::consent::consent;
use super::hints::{
    after_an_upgrade, delete_copy, done, elsewhere, failed, here, moves, on_disk, only_codex_for,
    repo, reviewer_with, runs_at,
};
use super::*;
use crate::domain::{
    ChangeBody, Changes, Content, FileChange, HintGap, KnownSplit, PrId, PrState, ProposedPart,
    ProposedSplit, Sha, SplitChange, StoryKey, Subject,
};
use crate::engine::core::tests::github::{of_demo, tell};
use crate::ports::PortError;
use crate::service::Service;

const RUN: Uuid = Uuid::from_u128(13);
const REPO: &str = "shop/billing-api";
const NUMBER: u32 = 91;
const STORY: &str = "PAY-129";
const FILE: &str = "src/auth/token.rs";
const WHY: &str = "The store can go first.";
const LOOKED: &str = "Claude Code has looked at how to split shop/billing-api#91.";
const KNOWN: &str = "Nothing has changed since Claude Code looked at shop/billing-api#91.";

fn pr() -> PrId {
    PrId {
        repo: REPO.into(),
        number: NUMBER,
    }
}

fn answer() -> Answer {
    let part = |title: &str| json!({"title": title, "words": "It is on its own.", "files": [FILE], "criteria": ["1"]});
    let parts = [part("Keep the token"), part("Use the token")];
    Answer::Checked(json!({"why": WHY, "parts": parts}))
}

/// The repo and the user have allowed Claude, and it has an answer.
async fn splitter() -> Author {
    let a = reviewer_with(&repo("/nowhere", "\"claude\"")).await;
    a.agree_to("Split");
    a.ai.say(Ok(answer()));
    a
}

impl Author {
    fn commit(&self) -> Sha {
        let now = self.w.t.now();
        let shown = now.prs.iter().find(|known| known.id == pr());
        shown.expect("the pull request").head.clone()
    }

    fn split(&self) -> AiRequest {
        AiRequest::Split {
            id: RUN,
            pr: pr(),
            head: self.commit(),
            agreed: None,
            gives_up: None,
        }
    }

    async fn splits(&self) -> StoryAnswer {
        self.ask(self.split()).await
    }

    async fn proposed(&self) -> Option<KnownSplit> {
        let content = self.w.t.engine.look_at(Subject::Split(pr())).await;
        match *content.expect("a split") {
            Content::Split(known) => known.map(|known| *known),
            other => panic!("a split, not {other:?}"),
        }
    }

    fn saved_splits(&self) -> usize {
        let store = open_store(&self.w.t.dir);
        store.said::<ProposedSplit>().expect("splits").items.len()
    }

    async fn files(&self) -> Vec<FileChange> {
        let github = &self.w.t.fake.world.github;
        match github.look(&Subject::Changes(pr())).await {
            Ok(Content::Changes(changes)) => changes.files,
            other => panic!("changes, not {other:?}"),
        }
    }

    fn has_files(&self, files: Vec<FileChange>) {
        self.w.t.fake.tell_changes(Changes {
            head: self.commit(),
            files,
            is_cut: false,
        });
    }

    async fn has_new_commit(&self, files: Vec<FileChange>) {
        let mut data = of_demo(&self.w.t).await;
        let mut prs = data.prs.iter_mut();
        prs.find(|known| known.id == pr()).expect("it").head = Sha("beef".into());
        tell(&self.w.t, data);
        self.w.t.engine.sync().await;
        self.has_files(files);
    }

    fn has_most_lines(&self, most: Result<Option<u32>, PortError>) {
        *self.w.t.fake.most_lines.lock().expect("lock") = most;
    }
}

#[tokio::test(start_paused = true)]
async fn the_user_gets_a_proposal_about_the_commit_that_they_see() {
    let a = splitter().await;
    a.has_most_lines(Ok(Some(120)));
    assert_eq!(a.proposed().await, None);

    assert_eq!(a.splits().await, done(LOOKED));

    let known = a.proposed().await.expect("a split");
    assert_eq!((&known.pr, &known.head), (&pr(), &a.commit()));
    assert_eq!((&*known.by, &*known.said.why), ("Claude Code", WHY));
    let titles: Vec<_> = known.said.parts.iter().map(|part| &part.title).collect();
    assert_eq!(titles, ["Keep the token", "Use the token"]);
    let file = &known.said.files[known.said.parts[0].files[0]];
    assert_eq!(file.path, FILE);
    let [sent] = &a.sent()[..] else {
        panic!("one question")
    };
    assert_eq!(sent["most_lines"], 120);
    assert_eq!(sent["title"], "Token refresh");
    assert!(
        sent["files"].to_string().contains("self.save(&new)"),
        "{sent}"
    );
    let story = a.w.t.engine.details(StoryKey(STORY.into()), None).await;
    let story = story.expect("the story");
    assert_eq!(sent["story"]["title"], story.title);
    assert_eq!(known.said.criteria, story.criteria);
}

/// Otherwise nobody would see a big change as one.
#[tokio::test(start_paused = true)]
async fn without_a_number_in_the_settings_the_usual_one_counts() {
    let a = splitter().await;
    a.has_most_lines(Ok(None));
    assert_eq!(a.splits().await, done(LOOKED));
    assert_eq!(a.sent()[0]["most_lines"], 400);
}

/// The AI would take any other number for what the user wants, and it costs.
#[tokio::test(start_paused = true)]
async fn without_the_settings_nothing_is_sent() {
    let a = splitter().await;
    a.has_most_lines(Err(PortError::Refused("The disk is too slow.".into())));
    let why = "cruisectl couldn't read in your settings how big a pull request may be, so \
               nothing was sent. The disk is too slow.";
    assert_eq!(failed(a.splits().await), why);
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_user_to_whom_the_size_does_not_matter_can_ask_too() {
    let a = splitter().await;
    a.has_most_lines(Ok(Some(0)));
    assert_eq!(a.splits().await, done(LOOKED));
    assert!(a.sent()[0]["most_lines"].is_null());
}

/// The user said yes to one that they have taken away since.
#[tokio::test(start_paused = true)]
async fn a_yes_to_a_program_that_is_not_allowed_any_more_splits_nothing() {
    let a = reviewer_with(&repo("/nowhere", "\"claude\"")).await;
    let request = AiRequest::Split {
        id: RUN,
        pr: pr(),
        head: a.commit(),
        agreed: Some(target(Program::Copilot)),
        gives_up: None,
    };
    let words = "Your settings don't let the program that you said yes to see the code of \
                 shop/billing-api any more, so nothing was sent. Ask again.";
    assert_eq!(failed(a.ask(request).await), words);
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn nothing_is_sent_before_the_yes() {
    let a = reviewer_with(&repo("/nowhere", "\"claude\"")).await;
    a.ai.say(Ok(answer()));

    let (question, agreed) = consent(a.splits().await);

    let begins = format!("May Claude Code propose how to split pull requests of {REPO}?");
    assert!(question.starts_with(&begins), "{question}");
    for part in [
        "its changed lines with those around them",
        "the names of its files",
        "without the comments",
        "doesn't recognize every password",
        "all repos",
        "Each time counts towards your usage.",
    ] {
        assert!(question.contains(part), "{part} in {question}");
    }
    assert!(a.sent().is_empty());
    assert_eq!(a.proposed().await, None);
    let request = AiRequest::Split {
        id: RUN,
        pr: pr(),
        head: a.commit(),
        agreed: Some(agreed),
        gives_up: None,
    };
    assert_eq!(a.ask(request).await, done(LOOKED));
}

#[tokio::test(start_paused = true)]
async fn a_yes_for_something_else_is_none_for_a_split() {
    let a = reviewer_with(&repo("/nowhere", "\"claude\"")).await;
    for purpose in ["Write", "Check", "Improve", "Hints", "Replies"] {
        a.agree_to(purpose);
        consent(a.splits().await);
    }
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn before_a_split_the_user_reads_whether_it_costs_usage() {
    let settings = "[ai]\nprograms = [\"opencode: ollama/qwen3:8b\"]\n".to_string()
        + &repo(
            "/nowhere",
            "\"opencode: ollama/qwen3:8b\", \"claude\", \"opencode\"",
        );
    for (place, is_paid) in [(here(), false), (elsewhere(), true)] {
        let a = reviewer_with(&settings).await;
        runs_at(&a, place);
        let (question, _) = consent(a.splits().await);
        assert_eq!(question.contains("usage"), is_paid, "{question}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_repo_that_allows_no_agent_sends_nothing() {
    let a = reviewer_with(&repo("/nowhere", "")).await;
    a.agree_to("Split");
    let why = failed(a.splits().await);
    let begins = format!("Your settings let no AI program see the code of {REPO}");
    assert!(why.starts_with(&begins), "{why}");
    assert!(a.sent().is_empty());
}

/// The user was told so when they handed over its story.
#[tokio::test(start_paused = true)]
async fn a_change_goes_to_no_ai_service_after_a_promise() {
    let a = splitter().await;
    a.hands_over(STORY, |saved| saved.beside.only_here = true);
    let why = failed(a.splits().await);
    let promised = "When you handed over PAY-129, cruisectl said that its code goes to no AI \
                    service";
    assert!(why.contains(promised), "{why}");
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn new_commits_stop_the_question() {
    let a = splitter().await;
    let request = AiRequest::Split {
        id: RUN,
        pr: pr(),
        head: Sha("beef".into()),
        agreed: None,
        gives_up: None,
    };
    let why = "shop/billing-api#91 has new commits, so nothing was sent. Look at them first, \
               then ask again.";
    assert_eq!(failed(a.ask(request).await), why);
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_story_that_could_not_be_read_is_not_called_missing() {
    let a = splitter().await;
    a.w.t.fake.on_story(failing(PortError::Offline));
    let why = failed(a.splits().await);
    assert!(
        why.starts_with("PAY-129, the story of shop/billing-api#91"),
        "{why}"
    );
    assert!(a.sent().is_empty());
}

/// Nobody knows whether it is its story, so the AI and the user have to hear of it.
#[tokio::test(start_paused = true)]
async fn a_key_that_nobody_knows_is_told_beside_the_proposal() {
    let a = splitter().await;
    a.w.t.engine.change(|state| state.board.stories.clear());
    a.splits().await;
    let known = a.proposed().await.expect("a split");
    let gap = HintGap::PerhapsStories(vec![StoryKey(STORY.into())]);
    assert!(known.said.gaps.contains(&gap), "{:?}", known.said.gaps);
}

#[tokio::test(start_paused = true)]
async fn the_same_commit_is_paid_for_once() {
    let a = splitter().await;
    a.splits().await;
    let first = a.proposed().await;

    assert_eq!(a.splits().await, done(KNOWN));
    let a = a.restarted().await;
    a.has_text("Saves the new token, so a restart keeps it.");
    assert_eq!(a.proposed().await, first);
    assert_eq!(a.splits().await, done(KNOWN));
    assert_eq!(a.sent().len(), 1);

    // Then another split can be right.
    a.has_most_lines(Ok(Some(50)));
    a.ai.say(Ok(answer()));
    assert_eq!(a.splits().await, done(LOOKED));
    assert_eq!(a.sent().len(), 2);
}

/// The AI doesn't get such files, so the question stays the same. The user still has to see them.
#[tokio::test(start_paused = true)]
async fn a_known_proposal_has_the_files_of_the_new_commit() {
    let a = splitter().await;
    let mut files = a.files().await;
    let other = |path: &str, added, body| FileChange {
        path: path.into(),
        added,
        removed: 0,
        body,
        ..files[0].clone()
    };
    let huge = other("src/huge.rs", 2_000, ChangeBody::TooLarge);
    let lock = other("Cargo.lock", 900, files[0].body.clone());
    files.push(huge);
    a.has_files(files.clone());
    a.splits().await;
    let first = a.proposed().await.expect("a split").said;
    let lines = |said: &ProposedSplit| said.files.last().map(|file| file.lines);
    assert_eq!((lines(&first), first.generated.len()), (Some(2_000), 0));

    files.last_mut().expect("the huge file").added = 9_000;
    files.push(lock);
    a.has_new_commit(files).await;

    assert_eq!(a.splits().await, done(KNOWN));
    assert_eq!(a.sent().len(), 1);
    let known = a.proposed().await.expect("a split");
    assert_eq!(known.head, a.commit());
    assert_eq!(known.said.generated, ["Cargo.lock"]);
    assert_eq!(lines(&known.said), Some(9_000));
    assert_eq!(known.said.parts, first.parts);
}

#[tokio::test(start_paused = true)]
async fn if_only_a_program_wrote_the_files_there_is_nothing_to_split() {
    let a = splitter().await;
    let mut files = a.files().await;
    files.truncate(1);
    files[0].path = "Cargo.lock".into();
    a.has_files(files);
    let why = "Only files that a program wrote have changed in this pull request, or an AI may \
               not see the others. There is nothing to split, so nothing was sent.";
    assert_eq!(failed(a.splits().await), why);
    assert!(a.sent().is_empty());
}

/// They are two answers about one pull request.
#[tokio::test(start_paused = true)]
async fn a_proposal_leaves_the_hints_alone() {
    let a = splitter().await;
    a.splits().await;
    assert!(a.proposed().await.is_some());
    let hints = a.w.t.engine.look_at(Subject::Hints(pr())).await;
    assert_eq!(*hints.expect("hints"), Content::Hints(None));
}

#[tokio::test(start_paused = true)]
async fn a_proposal_goes_with_the_closed_pull_request() {
    let at = jiff::Timestamp::now();
    for state in [PrState::Merged(at), PrState::Closed(at)] {
        let a = splitter().await;
        a.splits().await;
        a.w.t.engine.saved().await;
        assert_eq!(a.saved_splits(), 1);
        let mut data = of_demo(&a.w.t).await;
        let mut prs = data.prs.iter_mut();
        prs.find(|known| known.id == pr()).expect("it").state = state;
        tell(&a.w.t, data);
        a.w.t.engine.sync().await;
        assert_eq!(a.proposed().await, None);
        a.w.t.engine.saved().await;
        assert_eq!(a.saved_splits(), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn a_proposal_goes_with_the_login() {
    for service in [Service::Jira, Service::Github] {
        let a = splitter().await;
        a.splits().await;
        a.w.t.engine.saved().await;
        assert_eq!(a.saved_splits(), 1);
        a.w.t.engine.logged_out(service);
        assert_eq!(a.proposed().await, None, "{service:?}");
        a.w.t.engine.saved().await;
        assert_eq!(a.saved_splits(), 0, "{service:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_upgrade_keeps_a_proposal_only_for_the_same_person() {
    for is_same in [true, false] {
        let a = splitter().await;
        a.splits().await;
        a.w.t.engine.saved().await;
        let before = a.proposed().await;
        assert!(before.is_some());
        if !is_same {
            let mut data = of_demo(&a.w.t).await;
            data.me.as_mut().expect("a person").id = "another".into();
            tell(&a.w.t, data);
        }

        let a = after_an_upgrade(a);
        assert_eq!(
            a.proposed().await,
            None,
            "nobody knows yet who is logged in"
        );
        // Else the rows go with the copy, and nothing looks at whose they are.
        delete_copy(&a);
        a.w.t.engine.sync().await;

        assert_eq!(a.proposed().await, before.filter(|_| is_same));
        a.w.t.engine.saved().await;
        assert_eq!(on_disk::<ProposedSplit>(&a).len(), usize::from(is_same));
    }
}

#[tokio::test(start_paused = true)]
async fn a_proposal_that_is_saved_is_not_written_again() {
    let a = splitter().await;
    a.splits().await;
    a.w.t.engine.saved().await;
    let mut store = open_store(&a.w.t.dir);
    let saved = store.said::<ProposedSplit>().expect("splits").items;
    let mut other = saved.into_iter().next().expect("a split");
    store.forget_all_said::<ProposedSplit>().expect("forget");
    other.told.pr.number = 1;

    a.w.t.engine.change(|state| state.keep_said(other.clone()));

    a.w.t.engine.saved().await;
    let saved = store.said::<ProposedSplit>().expect("splits").items;
    assert_eq!(saved, [other]);
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_is_none_leaves_the_older_proposal() {
    let a = splitter().await;
    a.splits().await;
    let first = a.proposed().await;
    a.has_text("Another text");
    a.ai.say(Ok(Answer::Checked(json!({"why": WHY, "parts": [{}]}))));
    let why = "The AI didn't answer as asked, so there is no proposal. Try again.";
    assert_eq!(failed(a.splits().await), why);
    assert_eq!(a.proposed().await, first);
}

/// The user agrees there to what leaves the computer.
#[tokio::test(start_paused = true)]
async fn with_issues_the_question_names_github() {
    let a = reviewer_with(&repo("/nowhere", "\"claude\"")).await;

    let answer = a.ask_for_issues(StoryRequest::Ai(a.split())).await;

    let StoryAnswer::NeedsAiConsent { question, .. } = answer else {
        panic!("a question");
    };
    let gets = "the description and the criteria of its story from GitHub, without the comments.";
    assert!(question.contains(gets), "{question}");
    assert!(!question.contains("Jira"), "{question}");
}

#[tokio::test(start_paused = true)]
async fn the_limits_of_a_story_that_moved_count_for_a_split_too() {
    let a = reviewer_with(&only_codex_for("OPS")).await;
    a.agree_to("Split");
    moves(&a, "PAY-129", "OPS-9");

    let why = failed(a.splits().await);

    assert!(why.contains("stories of OPS"), "{why}");
    assert!(a.sent().is_empty());
}

/// The two parts the other way round.
fn turned(known: &KnownSplit) -> SplitChange {
    let seen = known.said.parts.clone();
    SplitChange {
        pr: pr(),
        head: known.head.clone(),
        parts: seen.iter().rev().cloned().collect(),
        seen,
    }
}

fn change(change: SplitChange) -> AiRequest {
    AiRequest::ChangeSplit(Box::new(change))
}

fn titles(parts: &[ProposedPart]) -> Vec<&str> {
    parts.iter().map(|part| &part.title[..]).collect()
}

/// No AI is asked for that, and asking for the same again brings nothing back.
#[tokio::test(start_paused = true)]
async fn the_parts_of_the_user_stay_beside_those_of_the_ai() {
    let a = splitter().await;
    a.splits().await;
    let before = a.proposed().await.expect("a split");

    let kept = a.ask(change(turned(&before))).await;

    assert_eq!(kept, done("Your parts are kept. Only you see them."));
    assert_eq!(a.splits().await, done(KNOWN));
    let a = a.restarted().await;
    let now = a.proposed().await.expect("a split");
    assert_eq!(titles(&now.said.parts), ["Use the token", "Keep the token"]);
    assert_eq!(now.said.by_ai, Some(before.said.parts.clone()));
    assert_eq!((now.at, now.head.clone()), (before.at, before.head.clone()));
    assert_eq!(a.sent().len(), 1);

    assert_eq!(a.ask(change(turned(&now))).await, kept);
    assert_eq!(a.proposed().await, Some(before));
}

#[tokio::test(start_paused = true)]
async fn parts_that_the_user_has_not_seen_are_not_replaced() {
    let a = splitter().await;
    a.splits().await;
    let before = a.proposed().await.expect("a split");
    let good = turned(&before);
    let of_older = SplitChange {
        head: Sha("0ld".into()),
        ..good.clone()
    };
    let mut of_another = good.clone();
    of_another.pr.number = 1;
    let of_other_parts = SplitChange {
        seen: good.parts.clone(),
        ..good.clone()
    };

    for wish in [of_older, of_another, of_other_parts] {
        let why = failed(a.ask(change(wish)).await);
        assert_eq!(
            why,
            "These parts have changed meanwhile, so nothing was kept. Close this and look at \
             them again."
        );
    }

    let one = SplitChange {
        parts: good.parts[..1].to_vec(),
        ..good
    };
    let why = failed(a.ask(change(one)).await);
    assert_eq!(
        why,
        "This pull request can't be split like that. Nothing was kept."
    );
    assert_eq!(a.proposed().await, Some(before));
}

const STAY: &str = "You have changed the parts of this split, so they stay as they are. If you don't \
                    need them any more, use :split again.";

impl Author {
    /// The answer to the last question doesn't fit any more.
    fn has_another_question(&self) {
        self.has_most_lines(Ok(Some(50)));
        self.ai.say(Ok(answer()));
    }

    fn split_without(&self, parts: &[ProposedPart]) -> AiRequest {
        AiRequest::Split {
            id: RUN,
            pr: pr(),
            head: self.commit(),
            agreed: None,
            gives_up: Some(parts.to_vec()),
        }
    }
}

/// They are nowhere else. The user may not know of them, such as in another window.
#[tokio::test(start_paused = true)]
async fn an_ai_replaces_parts_of_the_user_only_if_they_give_up_exactly_those() {
    let a = splitter().await;
    a.splits().await;
    let before = a.proposed().await.expect("a split");
    a.ask(change(turned(&before))).await;
    let changed = a.proposed().await.expect("a split");
    a.has_another_question();

    assert_eq!(failed(a.splits().await), STAY);
    let others = a.split_without(&before.said.parts);
    assert_eq!(failed(a.ask(others).await), STAY);
    assert_eq!(a.sent().len(), 1, "nobody pays for what would go nowhere");
    assert_eq!(a.proposed().await.as_ref(), Some(&changed));

    let these = a.split_without(&changed.said.parts);
    assert_eq!(a.ask(these).await, done(LOOKED));
    let now = a.proposed().await.expect("a split");
    assert_eq!((now.said.parts, now.said.by_ai), (before.said.parts, None));
}

#[tokio::test(start_paused = true)]
async fn parts_that_the_user_keeps_while_an_ai_looks_stay() {
    let a = splitter().await;
    a.splits().await;
    let before = a.proposed().await.expect("a split");
    a.has_another_question();
    a.ai.take(60);
    let again = a.start(a.split()).await;
    let kept = a.ask(change(turned(&before))).await;
    assert_eq!(kept, done("Your parts are kept. Only you see them."));

    assert_eq!(failed(again.await.expect("no panic")), STAY);

    let now = a.proposed().await.expect("a split");
    assert_eq!(titles(&now.said.parts), ["Use the token", "Keep the token"]);
}
