//! What a reviewer should look at: only for the commit that they see, only by a program that
//! may see the code, and never paid for twice.

use serde_json::{Value, json};

use super::consent::consent;
use super::*;
use crate::ai::Place;
use crate::domain::fixtures::work;
use crate::domain::noticed::StepNoticed;
use crate::domain::samples::account_on_github;
use crate::domain::work::{Phase, WorkView};
use crate::domain::{
    BoardId, ChangeBody, Changes, Content, HintGap, HintPlace, IsThere, JiraAccount, KnownHints,
    Link, PrId, PrIssues, PrState, PutAway, ReviewHints, Sha, StoryDetails, StoryKey, Subject,
};
use crate::engine::core::tests::database;
use crate::engine::core::tests::github::{of_demo, tell};
use crate::engine::linking::{NamedByPr, StoryOfPr};
use crate::engine::state::State;
use crate::ports::{AccountNow, PrTexts};
use crate::service::Service;
use crate::store::left_over::open_next;
use crate::store::{PrLink, Said, SavedSaid, SavedWork, saved_works};

const RUN: Uuid = Uuid::from_u128(11);
const REPO: &str = "shop/billing-api";
/// Of a colleague, who asks the user for a review.
const NUMBER: u32 = 91;
const STORY: &str = "PAY-129";
const FILE: &str = "src/auth/token.rs";
const TEXT: &str = "Saves the new token, so a restart keeps it.";
const SUMMARY: &str = "A new token is saved after each refresh.";

pub(super) fn repo(folder: &str, agents: &str) -> String {
    format!("[[repos]]\npath = \"{folder}\"\ngithub = \"{REPO}\"\nagents = [{agents}]\n")
}

fn pr() -> PrId {
    PrId {
        repo: REPO.into(),
        number: NUMBER,
    }
}

fn issue(key: &str) -> StoryKey {
    StoryKey(key.into())
}

fn answer() -> Answer {
    said(&json!([{"path": FILE, "line": "65", "words": "Nobody hears when it can't be saved."}]))
}

fn said(places: &Value) -> Answer {
    Answer::Checked(json!({"summary": SUMMARY, "criteria": [], "places": places}))
}

pub(super) fn done(text: &str) -> StoryAnswer {
    StoryAnswer::Done(text.into())
}

pub(super) fn failed(answer: StoryAnswer) -> String {
    match answer {
        StoryAnswer::Failed(text) => text,
        other => panic!("a failure, not {other:?}"),
    }
}

type Change = fn(&mut SavedWork);

const LOOKED: &str = "Claude Code has looked at shop/billing-api#91.";
const KNOWN: &str = "Nothing has changed since Claude Code looked at shop/billing-api#91.";

pub(super) async fn reviewer_with(settings: &str) -> Author {
    let a = author_with(settings).await;
    a.has_text(TEXT);
    a
}

/// The repo and the user have allowed Claude.
async fn reviewer() -> Author {
    let a = reviewer_with(&repo("/nowhere", "\"claude\"")).await;
    a.agree_to("Hints");
    a
}

impl Author {
    pub(super) fn agree_to(&self, purpose: &str) {
        let consents = json!([
            {"account": null, "target": target(Program::Claude), "purpose": purpose}
        ]);
        let file = self.w.t.dir.path().join("consents.json");
        std::fs::write(file, consents.to_string()).expect("write");
    }

    pub(super) fn has_text(&self, body: &str) {
        self.w.t.fake.tell_pr_texts(Ok(PrTexts {
            title: "Token refresh".into(),
            body: body.into(),
        }));
    }

    /// The commit that the user sees.
    fn head(&self) -> Sha {
        let now = self.w.t.now();
        let shown = now.prs.iter().find(|known| known.id == pr());
        shown.expect("the pull request").head.clone()
    }

    fn hints(&self) -> AiRequest {
        AiRequest::Hints {
            id: RUN,
            pr: pr(),
            head: self.head(),
            agreed: None,
        }
    }

    async fn asks(&self) -> StoryAnswer {
        self.ask(self.hints()).await
    }

    async fn known(&self) -> Option<KnownHints> {
        let content = self.w.t.engine.look_at(Subject::Hints(pr())).await;
        match *content.expect("hints") {
            Content::Hints(known) => known.map(|known| *known),
            other => panic!("hints, not {other:?}"),
        }
    }

    async fn changes(&self) -> Changes {
        let at = Subject::Changes(pr());
        let content = self.w.t.fake.world.github.look(&at).await;
        match content.expect("changes") {
            Content::Changes(changes) => changes,
            other => panic!("changes, not {other:?}"),
        }
    }

    /// The pull request is another one from now on.
    async fn turns(&self, change: impl FnOnce(&mut crate::domain::Pr)) {
        let mut data = of_demo(&self.w.t).await;
        let mut prs = data.prs.iter_mut();
        change(prs.find(|known| known.id == pr()).expect("it"));
        tell(&self.w.t, data);
        self.w.t.engine.sync().await;
    }

    /// An agent works on this story.
    pub(super) fn hands_over(&self, story: &str, change: impl FnOnce(&mut SavedWork)) {
        let mut saved = saved_works().remove(0);
        saved.work.story = StoryKey(story.into());
        saved.beside.account = None;
        change(&mut saved);
        let mut store = open_store(&self.w.t.dir);
        let nothing = StepNoticed::default();
        store
            .save_work_with(&saved, &[], &[], None, &nothing)
            .expect("save");
    }

    pub(super) fn sent(&self) -> Vec<Value> {
        self.ai.runs().into_iter().map(|(_, data)| data).collect()
    }
}

#[tokio::test(start_paused = true)]
async fn a_reviewer_gets_hints_about_the_commit_that_they_see() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    assert_eq!(a.known().await, None);

    assert_eq!(a.asks().await, done(LOOKED));

    let known = a.known().await.expect("hints");
    assert_eq!((&known.pr, &known.head), (&pr(), &a.head()));
    assert_eq!((&*known.by, &*known.said.summary), ("Claude Code", SUMMARY));
    let [place] = &known.said.places[..] else {
        panic!("one place")
    };
    assert!(matches!(&place.at, HintPlace::Line(path, _) if path == FILE));
    let [sent] = &a.sent()[..] else {
        panic!("one question")
    };
    let sent = sent.to_string();
    for part in ["Token refresh", TEXT, FILE, "self.save(&new)"] {
        assert!(sent.contains(part), "{part} in {sent}");
    }
    let story = a.w.t.engine.details(StoryKey(STORY.into()), None).await;
    let story = story.expect("the story");
    assert!(sent.contains(&story.title), "{sent}");
    assert_eq!(known.said.criteria.len(), story.criteria.len());
    // Its story is known, so nothing else can be it.
    let is_perhaps = |gap: &HintGap| matches!(gap, HintGap::PerhapsStories(_));
    assert!(!known.said.gaps.iter().any(is_perhaps));
}

#[tokio::test(start_paused = true)]
async fn nothing_is_sent_before_the_yes() {
    let a = reviewer_with(&repo("/nowhere", "\"claude\"")).await;
    a.ai.say(Ok(answer()));

    let (question, asked) = consent(a.asks().await);

    let begins = format!("May Claude Code look at pull requests of {REPO} for you?");
    assert!(question.starts_with(&begins), "{question}");
    for part in [
        "its changed lines with those around them",
        "the names of its files",
        "without the comments",
        "all repos",
    ] {
        assert!(question.contains(part), "{part} in {question}");
    }
    assert!(a.sent().is_empty());
    assert_eq!(a.known().await, None);

    let request = AiRequest::Hints {
        id: RUN,
        pr: pr(),
        head: a.head(),
        agreed: Some(asked),
    };
    assert_eq!(a.ask(request).await, done(LOOKED));
    // The next one goes without a question.
    a.has_text("Another text");
    a.ai.say(Ok(answer()));
    assert_eq!(a.asks().await, done(LOOKED));
}

/// A story is something else than code.
#[tokio::test(start_paused = true)]
async fn a_yes_for_stories_is_none_for_code() {
    let a = reviewer_with(&repo("/nowhere", "\"claude\"")).await;
    for purpose in ["Write", "Check", "Improve"] {
        a.agree_to(purpose);
        consent(a.asks().await);
    }
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_repo_that_allows_no_agent_sends_nothing() {
    let claude = repo("/nowhere", "\"claude\"");
    let not_for_stories =
        "[[repos]]\npath = \"/stories\"\njira_projects = [\"PAY\"]\nagents = [\"codex\"]\n";
    for settings in [
        // The settings don't know the repo.
        String::new(),
        repo("/nowhere", ""),
        repo("/nowhere", "\"codex\""),
        repo("/nowhere", "\"claude: opus\""),
        // One of its folders says no.
        claude.clone() + &repo("/elsewhere", ""),
        claude.clone() + &repo("/elsewhere", "\"codex\""),
        // The code may go there, the story may not.
        claude.clone() + not_for_stories,
        format!("[ai]\nprograms = [\"codex\"]\n{claude}"),
    ] {
        let a = reviewer_with(&settings).await;
        a.agree_to("Hints");
        let why = failed(a.asks().await);
        assert!(
            why.contains("so nothing was sent."),
            "{why} with {settings}"
        );
        assert!(a.sent().is_empty(), "{settings}");
    }
}

fn only_here(saved: &mut SavedWork) {
    saved.beside.only_here = true;
    saved.work.pr = None;
}

/// However it is written, and however many others stand before it.
#[tokio::test(start_paused = true)]
async fn each_issue_in_the_texts_of_a_pull_request_counts() {
    let many: String = (1..=150).map(|n| format!("shop/web#{n} ")).collect();
    let ops = |agents: &str| {
        let folder = "path = \"/ops\"\njira_projects = [\"OPS\"]";
        let claude = repo("/nowhere", "\"claude\"");
        format!("{claude}[[repos]]\n{folder}\nagents = [{agents}]\n")
    };
    for text in [
        "As in shop/ops#4",
        "As in `shop/ops#4`",
        "As in **shop/ops**#4",
        "See https://acme.ghe.com/shop/ops/issues/4",
        &format!("{many}shop/ops#4"),
        "As in `OPS\u{2011}1`",
    ] {
        let a = reviewer_with(&ops("\"codex\"")).await;
        a.agree_to("Hints");
        a.has_text(text);
        a.hands_over("shop/ops#4", only_here);

        let why = failed(a.asks().await);

        let is_told = why.contains("When you handed over shop/ops#4")
            || why.contains("may also read stories of OPS");
        assert!(is_told, "{text}: {why}");
        assert!(a.sent().is_empty());
    }
}

/// A yes would change nothing then.
#[tokio::test(start_paused = true)]
async fn nobody_is_asked_for_a_yes_if_a_text_names_a_promise() {
    let a = reviewer_with(&repo("/nowhere", "\"claude\"")).await;
    a.has_text("As in `shop/ops#4`");
    a.hands_over("shop/ops#4", only_here);

    let why = failed(a.asks().await);

    assert!(why.contains("When you handed over shop/ops#4"), "{why}");
}

/// The texts can change while another question is under way.
#[tokio::test(start_paused = true)]
async fn a_text_that_names_a_promise_meanwhile_is_not_sent() {
    let a = reviewer().await;
    a.hands_over("shop/ops#4", only_here);
    a.ai.take(60);
    let other = author_story(&a).await;
    let task = a.begin(a.hints());
    wait_ms(1_000).await;
    a.has_text("As in `shop/ops#4`");

    let why = failed(task.await.expect("no panic"));

    assert!(why.contains("When you handed over shop/ops#4"), "{why}");
    other.await.expect("no panic");
    assert_eq!(a.sent().len(), 1, "only the other question");
}

/// Jira answers the old key too. These settings let nobody else see the stories of `project`.
pub(super) fn only_codex_for(project: &str) -> String {
    let claude = repo("/nowhere", "\"claude\"");
    format!(
        "{claude}[[repos]]\npath = \"/other\"\njira_projects = [\"{project}\"]\nagents = \
         [\"codex\"]\n"
    )
}

/// A move to another project gives it a new key.
pub(super) fn moves(a: &Author, old: &str, now: &str) {
    *a.w.t.fake.new_key.lock().expect("lock") = Some((issue(old), issue(now)));
    *a.w.t.fake.issue.lock().expect("lock") = Some((issue(now), issue(STORY)));
}

#[tokio::test(start_paused = true)]
async fn the_limits_of_both_projects_count_for_a_story_that_moved() {
    for (project, names_it) in [("OPS", "stories of OPS"), ("PAY", "stories of PAY")] {
        let a = reviewer_with(&only_codex_for(project)).await;
        a.agree_to("Hints");
        moves(&a, STORY, "OPS-9");

        let why = failed(a.asks().await);

        assert!(why.contains(names_it), "{why}");
        assert!(a.sent().is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn a_promise_counts_for_the_old_and_the_new_key_of_a_story() {
    // The work has the new key, and the pull request the old one.
    let a = reviewer().await;
    moves(&a, STORY, "OPS-9");
    a.hands_over("OPS-9", only_here);
    let why = failed(a.asks().await);
    assert!(why.contains("When you handed over OPS-9"), "{why}");
    assert!(a.sent().is_empty());

    // The other way round.
    let a = reviewer().await;
    moves(&a, "OLD-1", STORY);
    a.hands_over("OLD-1", only_here);
    let why = failed(a.asks().await);
    assert!(why.contains("When you handed over OLD-1"), "{why}");
    assert!(a.sent().is_empty());
}

/// If a whole project moved, the board has no story of the old one any more.
#[tokio::test(start_paused = true)]
async fn the_new_project_counts_also_if_the_board_lacks_the_old_one() {
    let a = reviewer_with(&only_codex_for("OPS")).await;
    a.agree_to("Hints");
    has_an_empty_board(&a);
    moves(&a, STORY, "OPS-9");
    let why = failed(a.asks().await);
    assert!(why.contains("stories of OPS"), "{why}");
    assert!(a.sent().is_empty());

    let a = reviewer().await;
    has_an_empty_board(&a);
    moves(&a, STORY, "OPS-9");
    a.hands_over("OPS-9", only_here);
    let why = failed(a.asks().await);
    assert!(why.contains("When you handed over OPS-9"), "{why}");
    assert!(a.sent().is_empty());
}

/// Each can be its story, so none of them is left out, and many names don't stop anybody.
#[tokio::test(start_paused = true)]
async fn each_of_many_names_is_followed_if_nobody_knows_the_story() {
    for (moved, is_sent) in [("ABC-1", false), ("ABC-7", false), ("ABC-12", true)] {
        let a = reviewer_with(&only_codex_for("OPS")).await;
        a.agree_to("Hints");
        a.ai.say(Ok(answer()));
        a.turns(|pr| pr.also = (1..=7).map(|n| issue(&format!("ABC-{n}"))).collect())
            .await;
        has_an_empty_board(&a);
        moves(&a, moved, "OPS-9");

        let answer = a.asks().await;

        if is_sent {
            assert_eq!(answer, done(LOOKED));
        } else {
            let why = failed(answer);
            assert!(why.contains("stories of OPS"), "{why}");
        }
        assert_eq!(a.sent().is_empty(), !is_sent);
    }
}

/// The AI gets its texts too.
#[tokio::test(start_paused = true)]
async fn each_issue_in_the_story_of_a_pull_request_counts() {
    let names: [fn(&mut StoryDetails); 2] = [
        |story| story.title = "As in shop/ops#4".into(),
        |story| story.criteria = vec!["Works as in shop/ops#4".into()],
    ];
    for name in names {
        let a = reviewer().await;
        *a.w.t.fake.reworded.lock().expect("lock") = name;
        a.hands_over("shop/ops#4", only_here);

        let why = failed(a.asks().await);

        assert!(why.contains("When you handed over shop/ops#4"), "{why}");
        assert!(a.sent().is_empty());
    }
}

/// It can be in another repo than the pull request.
#[tokio::test(start_paused = true)]
async fn a_number_in_the_story_means_an_issue_beside_it() {
    let a = reviewer().await;
    a.turns(|pr| {
        (pr.branch, pr.title) = ("feat/refresh".into(), "Token refresh".into());
        pr.also.clear();
        pr.issues.named = vec![(issue("shop/web#1"), Link::Closes)];
    })
    .await;
    a.w.t
        .engine
        .change(|state| state.board.stories[0].key = issue("shop/web#1"));
    *a.w.t.fake.issue.lock().expect("lock") = Some((issue("shop/web#1"), issue(STORY)));
    *a.w.t.fake.reworded.lock().expect("lock") = |story| story.title = "As in #4".into();
    a.hands_over("shop/web#4", only_here);

    let why = failed(a.asks().await);

    assert!(why.contains("When you handed over shop/web#4"), "{why}");
    assert!(a.sent().is_empty());
}

/// In code, a number alone is mostly a color.
#[tokio::test(start_paused = true)]
async fn in_a_line_of_code_only_a_whole_name_means_an_issue() {
    let handed = format!("{REPO}#444");
    for (line, is_sent) in [("color: #444;", true), (&*format!("// {handed}"), false)] {
        let a = reviewer().await;
        a.ai.say(Ok(answer()));
        a.hands_over(&handed, only_here);
        let mut changes = a.changes().await;
        let ChangeBody::Rows(hunks) = &mut changes.files[0].body else {
            panic!("lines")
        };
        hunks[0].lines[0].text = line.into();
        a.w.t.fake.tell_changes(changes);

        let answer = a.asks().await;

        if is_sent {
            assert_eq!(answer, done(LOOKED));
            assert!(a.sent()[0].to_string().contains(line));
        } else {
            let why = failed(answer);
            assert!(why.contains("When you handed over"), "{why}");
        }
        assert_eq!(a.sent().is_empty(), !is_sent);
    }
}

/// The settings count for a project also while no story of it is on the board.
#[tokio::test(start_paused = true)]
async fn a_project_that_the_board_lacks_keeps_its_settings() {
    let other = |agents: &str| {
        let folder = "path = \"/stories\"\njira_projects = [\"PAY\"]";
        let claude = repo("/nowhere", "\"claude\"");
        format!("{claude}[[repos]]\n{folder}\nagents = [{agents}]\n")
    };
    let only_local = "Your settings allow only models on this computer for PAY";
    for (agents, begins) in [
        ("\"codex\"", "No AI program that may see the code"),
        (
            "\"opencode: ollama/qwen3:8b\"",
            "No AI program that may see",
        ),
    ] {
        let a = reviewer_with(&other(agents)).await;
        a.agree_to("Hints");
        has_an_empty_board(&a);
        a.ai.say(Ok(answer()));
        let why = failed(a.asks().await);
        assert!(why.starts_with(begins), "{why}");
        assert!(a.sent().is_empty());
    }
    let local = "\"opencode: ollama/qwen3:8b\"";
    let settings = format!("[ai]\nprograms = [{local}]\n")
        + &repo("/nowhere", &format!("{local}, \"claude\""))
        + &format!(
            "[[repos]]\npath = \"/stories\"\njira_projects = [\"PAY\"]\nagents = [{local}]\n"
        );
    let a = reviewer_with(&settings).await;
    has_an_empty_board(&a);
    runs_at(&a, elsewhere());
    let why = failed(a.asks().await);
    assert!(why.contains(only_local), "{why}");
}

#[tokio::test(start_paused = true)]
async fn the_settings_of_each_project_that_the_pull_request_names_count() {
    let settings = repo("/nowhere", "\"claude\"")
        + "[[repos]]\npath = \"/ops\"\njira_projects = [\"OPS\"]\nagents = [\"codex\"]\n";
    let a = reviewer_with(&settings).await;
    a.agree_to("Hints");
    a.turns(|pr| pr.also = vec![StoryKey("OPS-12".into())])
        .await;
    a.ai.say(Ok(answer()));
    let why = failed(a.asks().await);
    assert!(why.contains("may also read stories of OPS"), "{why}");
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_key_that_nobody_knows_is_told_beside_the_answer() {
    let a = reviewer().await;
    // The usual case. It's still one story.
    a.turns(|pr| pr.title = "PAY-129: Token refresh".into())
        .await;
    has_an_empty_board(&a);
    a.ai.say(Ok(answer()));

    assert_eq!(a.asks().await, done(LOOKED));

    let known = a.known().await.expect("hints");
    let gap = HintGap::PerhapsStories(vec![StoryKey(STORY.into())]);
    assert!(known.said.gaps.contains(&gap), "{:?}", known.said.gaps);
    let sent = &a.sent()[0];
    assert_eq!(sent["story"], Value::Null);
    let left_out = sent["left_out"].to_string();
    assert!(left_out.contains(STORY), "{left_out}");
}

/// Such as after an upgrade: GitHub's answer is there, but Jira can't be reached.
#[tokio::test(start_paused = true)]
async fn nothing_is_sent_as_long_as_nobody_knows_the_board() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.turns(|pr| pr.title = "PAY-129: Token refresh".into())
        .await;
    let forgets = || {
        a.w.t.engine.change(State::empty_board);
    };
    forgets();

    let why = failed(a.asks().await);

    let begins = "shop/billing-api#91 names PAY-129, and Jira hasn't said yet what is on your \
                  board";
    assert!(why.starts_with(begins), "{why}");
    assert!(a.sent().is_empty());

    // It names nothing, so the board doesn't matter.
    a.turns(|pr| {
        pr.branch = "token".into();
        pr.title = "Token refresh".into();
        pr.also = Vec::new();
    })
    .await;
    forgets();
    assert_eq!(a.asks().await, done(LOOKED));
}

const NOT_IN_BOTH: &str = "No AI program is both under \"agents\" of each folder of \
                           shop/billing-api and in \"programs\" under [ai], so nothing was sent. \
                           Name one in both, with the same model. Without \"programs\", only \
                           claude, copilot and opencode count, without a model.";

/// What to do is something else in each case.
#[tokio::test(start_paused = true)]
async fn a_refusal_names_what_stops_it() {
    let claude = repo("/nowhere", "\"claude\"");
    let of_pay =
        "[[repos]]\npath = \"/stories\"\njira_projects = [\"PAY\"]\nagents = [\"codex\"]\n";
    for (settings, words) in [
        (
            String::new(),
            "Your settings don't know shop/billing-api, so nothing was sent. Add it under \
             [[repos]], with its \"path\", and name the programs that may see its code under \
             \"agents\".",
        ),
        (
            format!("[ai]\nprograms = []\n{claude}"),
            "Your settings turn off all AI programs, so nothing was sent. Name one in \
             \"programs\" under [ai] first.",
        ),
        (
            claude.clone() + of_pay,
            "No AI program that may see the code of shop/billing-api may also read stories of \
             PAY, which this pull request names, so nothing was sent. Look at \"agents\" of the \
             repos of PAY.",
        ),
        (
            claude.clone() + &repo("/elsewhere", ""),
            "Your settings let no AI program see the code of shop/billing-api, so nothing was \
             sent. Name one under \"agents\" of each folder of this repo.",
        ),
        (repo("/nowhere", "\"codex\""), NOT_IN_BOTH),
        (repo("/nowhere", "\"claude: opus\""), NOT_IN_BOTH),
        (
            claude.clone() + &repo("/elsewhere", "\"codex\""),
            NOT_IN_BOTH,
        ),
    ] {
        let a = reviewer_with(&settings).await;
        a.agree_to("Hints");
        assert_eq!(failed(a.asks().await), words, "{settings}");
        assert!(a.sent().is_empty(), "{settings}");
    }
}

/// The user said yes to one that they have taken away since.
#[tokio::test(start_paused = true)]
async fn a_yes_to_a_program_that_is_not_allowed_any_more_counts_for_nothing() {
    let a = reviewer_with(&repo("/nowhere", "\"claude\"")).await;
    let request = AiRequest::Hints {
        id: RUN,
        pr: pr(),
        head: a.head(),
        agreed: Some(target(Program::Copilot)),
    };
    let why = failed(a.ask(request).await);
    let words = "Your settings don't let the program that you said yes to see the code of \
                 shop/billing-api any more, so nothing was sent. Ask again.";
    assert_eq!(why, words);
}

#[tokio::test(start_paused = true)]
async fn a_mistake_in_the_settings_allows_nobody() {
    let a = reviewer_with("[[repos]]\npath = 1\n").await;
    a.agree_to("Hints");
    let why = failed(a.asks().await);
    assert!(why.starts_with("Your settings have a mistake"), "{why}");
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn code_that_has_to_stay_here_goes_to_no_service() {
    let local = "\"opencode: ollama/qwen3:8b\"";
    let programs = "[ai]\nprograms = [\"opencode: ollama/qwen3:8b\"]\n";
    // It's enough that one folder wants it so.
    let mixed = format!("{local}, \"claude\"");
    let two = repo("/nowhere", &mixed) + &repo("/elsewhere", local);
    for repos in [repo("/nowhere", local), two] {
        let a = reviewer_with(&format!("{programs}{repos}")).await;
        runs_at(&a, elsewhere());
        let why = failed(a.asks().await);
        let only = format!("Your settings allow only models on this computer for {REPO}");
        assert!(why.contains(&only), "{why}");

        runs_at(&a, here());
        consent(a.asks().await);
        assert!(a.sent().is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn before_a_look_the_user_reads_whether_it_costs_usage() {
    let settings = "[ai]\nprograms = [\"opencode: ollama/qwen3:8b\"]\n".to_string()
        + &repo(
            "/nowhere",
            "\"opencode: ollama/qwen3:8b\", \"claude\", \"opencode\"",
        );
    for (place, is_paid) in [(here(), false), (elsewhere(), true)] {
        let a = reviewer_with(&settings).await;
        runs_at(&a, place);
        let (question, _) = consent(a.asks().await);
        assert_eq!(question.contains("usage"), is_paid, "{question}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_same_commit_is_paid_for_once() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    assert_eq!(a.asks().await, done(LOOKED));
    let first = a.known().await;

    assert_eq!(a.asks().await, done(KNOWN));
    let a = a.restarted().await;
    a.has_text(TEXT);
    assert_eq!(a.known().await, first);
    assert_eq!(a.asks().await, done(KNOWN));
    assert_eq!(a.sent().len(), 1);

    // Another text can make another answer.
    a.has_text("Saves nothing any more.");
    a.ai.say(Ok(said(&json!([]))));
    assert_eq!(a.asks().await, done(LOOKED));
    assert_eq!(a.sent().len(), 2);
    assert_eq!(a.known().await.expect("hints").said.places, []);
}

/// Two windows can ask at the same time.
#[tokio::test(start_paused = true)]
async fn whoever_waited_for_the_same_question_pays_nothing() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.ai.take(60);
    let first = a.start(a.hints()).await;
    let second = a.begin(a.hints());

    assert_eq!(first.await.expect("no panic"), done(LOOKED));
    assert_eq!(second.await.expect("no panic"), done(KNOWN));
    assert_eq!(a.sent().len(), 1);
}

/// Such as after a rebase.
#[tokio::test(start_paused = true)]
async fn a_new_commit_with_the_same_lines_keeps_its_hints() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    let new = Sha("beef".into());
    let changes = Changes {
        head: new.clone(),
        ..a.changes().await
    };
    a.w.t.fake.tell_changes(changes);
    a.turns(|pr| pr.head = new.clone()).await;

    assert_eq!(a.asks().await, done(KNOWN));

    assert_eq!(a.known().await.expect("hints").head, new);
    assert_eq!(a.sent().len(), 1);
    let a = a.restarted().await;
    assert_eq!(a.known().await.expect("hints").head, new);
}

#[tokio::test(start_paused = true)]
async fn new_commits_stop_the_question() {
    let a = reviewer().await;
    let changes = Changes {
        head: Sha("beef".into()),
        ..a.changes().await
    };
    let why = "shop/billing-api#91 has new commits, so nothing was sent. Look at them first, \
               then ask again.";

    // They come while another question is under way.
    a.ai.take(60);
    let other = author_story(&a).await;
    let task = a.begin(a.hints());
    wait_ms(1_000).await;
    a.w.t.fake.tell_changes(changes);
    assert_eq!(failed(task.await.expect("no panic")), why);
    other.await.expect("no panic");

    // They were there before.
    assert_eq!(failed(a.asks().await), why);
    assert_eq!(a.sent().len(), 1, "only the other question");
    assert_eq!(a.known().await, None);
}

/// Another question that takes a while.
async fn author_story(a: &Author) -> JoinHandle<StoryAnswer> {
    let consents = json!([
        {"account": null, "target": target(Program::Claude), "purpose": "Hints"},
        {"account": null, "target": target(Program::Claude)},
    ]);
    let file = a.w.t.dir.path().join("consents.json");
    std::fs::write(file, consents.to_string()).expect("write");
    a.start(write(NOTE)).await
}

/// The settings can change while another question is under way.
#[tokio::test(start_paused = true)]
async fn a_repo_that_says_no_meanwhile_sends_nothing() {
    let a = reviewer().await;
    a.ai.take(60);
    let other = author_story(&a).await;
    let task = a.begin(a.hints());
    wait_ms(1_000).await;
    let settings = a.w.t.dir.path().join("settings.toml");
    std::fs::write(settings, repo("/nowhere", "")).expect("write");

    let why = failed(task.await.expect("no panic"));

    assert!(why.starts_with("Your settings let no AI"), "{why}");
    other.await.expect("no panic");
    assert_eq!(a.sent().len(), 1, "only the other question");
}

#[tokio::test(start_paused = true)]
async fn a_story_that_could_not_be_read_is_not_called_missing() {
    let a = reviewer().await;
    a.w.t.fake.on_story(failing(PortError::Offline));

    let why = failed(a.asks().await);

    let begins = "PAY-129, the story of shop/billing-api#91, couldn't be read, so nothing was \
                  sent to an AI: ";
    assert!(why.starts_with(begins), "{why}");
    assert!(a.sent().is_empty());
}

/// Its project is on the board, so the key means a story.
#[tokio::test(start_paused = true)]
async fn a_story_that_the_board_lacks_is_not_called_missing() {
    let a = reviewer().await;
    a.turns(|pr| pr.branch = "lena:PAY-9999-token".into()).await;

    let why = failed(a.asks().await);

    assert!(why.starts_with("PAY-9999, the story of"), "{why}");
    assert!(why.ends_with("link the pull request to another one or to none."));
    assert!(a.sent().is_empty());

    // Only the text of the pull request names it.
    a.turns(|pr| {
        pr.branch = "token".into();
        pr.also = vec![StoryKey("PAY-9999".into())];
    })
    .await;
    let why = failed(a.asks().await);
    assert!(why.starts_with("PAY-9999, the story of"), "{why}");
}

#[tokio::test(start_paused = true)]
async fn a_pull_request_without_a_story_is_looked_at_too() {
    let a = reviewer().await;
    // It looks like a key, but there is no such project.
    let without = |pr: &mut crate::domain::Pr| {
        pr.branch = "utf-8".into();
        pr.title = "Read UTF-8".into();
    };
    a.turns(without).await;
    a.ai.say(Ok(answer()));
    assert_eq!(a.asks().await, done(LOOKED));
    assert_eq!(a.sent()[0]["story"], Value::Null);
}

fn links(a: &Author, story: Option<&str>) {
    let link = crate::domain::Deed::Link {
        pr: pr(),
        story: story.map(|key| StoryKey(key.into())),
    };
    a.w.t.engine.change(|state| {
        let kept = crate::engine::linking::keep_link(state, &link);
        kept.map(drop).expect("linked");
    });
}

/// Whatever its branch says, and whatever is on the board.
#[tokio::test(start_paused = true)]
async fn the_user_says_that_there_is_no_story() {
    let a = reviewer().await;
    a.turns(|pr| pr.branch = "PAY-9999-token".into()).await;
    a.hands_over("PAY-9999", |saved| {
        saved.work.repo = "shop/other".into();
        saved.work.pr = None;
        saved.beside.only_here = true;
    });
    links(&a, None);
    let shown =
        a.w.t
            .now()
            .prs
            .iter()
            .find(|known| known.id == pr())
            .cloned();
    assert_eq!(shown.expect("it").link, Link::Manual);

    a.w.t.engine.change(State::empty_board);
    a.ai.say(Ok(answer()));
    assert_eq!(a.asks().await, done(LOOKED));
    assert_eq!(a.sent()[0]["story"], Value::Null);
    let known = a.known().await.expect("hints");
    let is_perhaps = |gap: &HintGap| matches!(gap, HintGap::PerhapsStories(_));
    assert!(!known.said.gaps.iter().any(is_perhaps));
}

/// Then nobody has to know the board.
#[tokio::test(start_paused = true)]
async fn the_story_that_the_user_linked_is_sent_before_the_board_is_known() {
    let a = reviewer().await;
    links(&a, Some(STORY));
    a.w.t.engine.change(State::empty_board);
    a.ai.say(Ok(answer()));
    assert_eq!(a.asks().await, done(LOOKED));
    assert_ne!(a.sent()[0]["story"], Value::Null);
}

/// The pull request itself doesn't name it.
#[tokio::test(start_paused = true)]
async fn a_promise_counts_for_the_story_that_the_user_linked() {
    let a = reviewer().await;
    a.turns(|pr| {
        pr.branch = "token".into();
        pr.title = "Token refresh".into();
        pr.also = Vec::new();
    })
    .await;
    a.hands_over(STORY, |saved| {
        saved.work.repo = "shop/other".into();
        saved.work.pr = None;
        saved.beside.only_here = true;
    });
    a.ai.say(Ok(answer()));
    links(&a, Some(STORY));
    let why = failed(a.asks().await);
    assert!(why.contains("When you handed over PAY-129"), "{why}");
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn texts_that_could_not_be_read_stop_the_question() {
    let a = reviewer().await;
    a.w.t.fake.tell_pr_texts(Err(PortError::Offline));
    failed(a.asks().await);
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn nobody_pays_for_changes_without_a_line() {
    let a = reviewer().await;
    let changes = Changes {
        files: Vec::new(),
        ..a.changes().await
    };
    a.w.t.fake.tell_changes(changes);
    let why = "This pull request has no changed line that an AI may see, so nothing was sent. \
               Look at it yourself.";
    assert_eq!(failed(a.asks().await), why);
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn hints_go_with_the_closed_pull_request() {
    // The list keeps those of the last days.
    let at = jiff::Timestamp::now();
    for state in [PrState::Merged(at), PrState::Closed(at)] {
        let a = reviewer().await;
        a.ai.say(Ok(answer()));
        a.asks().await;
        a.turns(|_| {}).await;
        assert!(a.known().await.is_some(), "it is still open");
        let request = a.hints();

        a.turns(|pr| pr.state = state).await;

        assert_eq!(a.known().await, None);
        let why = "shop/billing-api#91 isn't among the open pull requests. Look at it on GitHub.";
        assert_eq!(failed(a.ask(request).await), why);
        assert_eq!(a.sent().len(), 1);
        a.w.t.engine.saved().await;
        assert_eq!(
            open_store(&a.w.t.dir)
                .said::<ReviewHints>()
                .expect("hints")
                .items,
            []
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_answer_leaves_the_older_hints() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    let first = a.known().await;
    a.has_text("Another text");

    a.ai.say(Err(AiError::TooSlow(Program::Claude)));
    failed(a.asks().await);
    a.ai.say(Ok(Answer::Checked(json!({"verdict": "approve"}))));
    let why = "The AI didn't answer as asked, so there are no hints. Try again.";
    assert_eq!(failed(a.asks().await), why);

    assert_eq!(a.known().await, first);
}

#[tokio::test(start_paused = true)]
async fn a_stopped_look_says_and_keeps_nothing() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.ai.take(60);
    let task = a.start(a.hints()).await;

    assert_eq!(a.ask(AiRequest::Stop { id: RUN }).await, done(""));

    assert_eq!(failed(task.await.expect("no panic")), "You stopped the AI.");
    assert_eq!(a.known().await, None);
    let log = a.w.t.now().log.clone();
    assert_eq!(log[0].result, "stopped");
}

#[tokio::test(start_paused = true)]
async fn the_log_names_the_program_and_no_text() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    let log = a.w.t.now().log.clone();
    assert_eq!(log[0].what, "look at a pull request with Claude Code");
    let target = log[0].target.as_deref();
    assert_eq!(
        (target, &*log[0].result),
        (Some("shop/billing-api#91"), "ok")
    );
    let text = format!("{log:?}").to_lowercase();
    for word in ["token refresh", "restart", "refresh."] {
        assert!(!text.contains(word), "the log has {word}");
    }
}

/// They have words of both.
#[tokio::test(start_paused = true)]
async fn hints_go_with_the_login() {
    for service in [Service::Jira, Service::Github] {
        let a = reviewer().await;
        a.ai.say(Ok(answer()));
        a.asks().await;
        a.w.t.engine.saved().await;

        a.w.t.engine.logged_out(service);

        assert_eq!(a.known().await, None);
        a.w.t.engine.saved().await;
        assert_eq!(
            open_store(&a.w.t.dir)
                .said::<ReviewHints>()
                .expect("hints")
                .items,
            []
        );
    }
}

const SAID_FOR_ANOTHER: &str = "The login changed meanwhile, so what the AI said is gone. Once \
                                you are logged in, ask again.";

#[tokio::test(start_paused = true)]
async fn what_an_ai_says_after_a_logout_is_gone() {
    for service in [Service::Jira, Service::Github] {
        let a = reviewer().await;
        a.ai.say(Ok(answer()));
        a.ai.take(60);
        let task = a.start(a.hints()).await;

        a.w.t.engine.logged_out(service);

        let why = failed(task.await.expect("no panic"));
        assert_eq!(why, SAID_FOR_ANOTHER);
        assert_eq!(a.known().await, None);
    }
}

/// Nobody told the engine about a new login, but it found other settings.
#[tokio::test(start_paused = true)]
async fn what_an_ai_says_about_the_story_of_another_account_is_gone() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.ai.take(60);
    let task = a.start(a.hints()).await;
    let engine = &a.w.t.engine;
    engine.change(|state| state.change_account(Some(another_account()), false));
    let why = failed(task.await.expect("no panic"));
    assert_eq!(why, SAID_FOR_ANOTHER);
    assert_eq!(a.known().await, None);
}

/// `gh` can log in somebody else without a word to cruisectl.
#[tokio::test(start_paused = true)]
async fn what_an_ai_says_is_not_shown_to_another_person_on_github() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.ai.take(60);
    let task = a.start(a.hints()).await;
    let mut data = of_demo(&a.w.t).await;
    data.me.as_mut().expect("a person").id = "another".into();
    tell(&a.w.t, data);
    a.w.t.engine.sync().await;

    let why = failed(task.await.expect("no panic"));

    assert_eq!(why, SAID_FOR_ANOTHER);
    assert_eq!(a.known().await, None);
    a.w.t.engine.saved().await;
    assert_eq!(
        open_store(&a.w.t.dir)
            .said::<ReviewHints>()
            .expect("hints")
            .items,
        []
    );
}

/// While it waited for another question, so nobody has paid yet.
#[tokio::test(start_paused = true)]
async fn another_person_on_github_stops_a_question_that_waits() {
    let a = reviewer().await;
    a.ai.take(60);
    let other = author_story(&a).await;
    let task = a.begin(a.hints());
    wait_ms(1_000).await;
    a.w.t.engine.change(|state| {
        let me = state.github.data.me.as_mut();
        me.expect("a person").id = "another".into();
    });

    let why = failed(task.await.expect("no panic"));

    assert_eq!(
        why,
        "The login changed meanwhile, so nothing was sent. Ask again."
    );
    other.await.expect("no panic");
    assert_eq!(a.sent().len(), 1, "only the other question");
}

/// Nobody could tell later whose hints they are, and they would be paid for in vain.
#[tokio::test(start_paused = true)]
async fn nothing_is_sent_before_github_says_who_is_logged_in() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.w.t.engine.change(|state| state.github.data.me = None);
    let why = failed(a.asks().await);
    let words = "GitHub hasn't said yet who you are, so nothing was sent. Sync, then ask again.";
    assert_eq!(why, words);
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_end_of_the_engine_ends_a_look() {
    let a = reviewer().await;
    a.ai.take(60);
    let task = a.start(a.hints()).await;
    a.w.t.engine.lock().new_stories.end_ai();
    let why = failed(task.await.expect("no panic"));
    assert_eq!(why, "cruisectl ended while the AI was at work.");
    assert_eq!(a.known().await, None);
}

fn another_account() -> JiraAccount {
    JiraAccount {
        site: "other.example".into(),
        email: "x@example.com".into(),
        board: BoardId::Jira(1),
    }
}

/// The same for another account on the same computer.
#[tokio::test(start_paused = true)]
async fn another_account_gets_no_hints_of_the_first() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    let engine = &a.w.t.engine;
    engine.change(|state| state.change_account(Some(another_account()), false));
    assert_eq!(a.known().await, None);
}

#[tokio::test(start_paused = true)]
async fn only_the_newest_hints_are_kept() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    let first =
        a.w.t
            .engine
            .lock()
            .said_about::<ReviewHints>(&pr())
            .cloned()
            .expect("hints");
    let of = |number| PrId { number, ..pr() };
    for number in 1_000..1_100 {
        let mut hints = first.clone();
        hints.told.pr = of(number);
        hints.told.at = jiff::Timestamp::now();
        a.w.t.engine.change(|state| state.keep_said(hints));
        assert_eq!(a.known().await.is_some(), number < 1_099);
    }
    a.w.t.engine.saved().await;
    let saved = open_store(&a.w.t.dir)
        .said::<ReviewHints>()
        .expect("hints")
        .items;
    assert_eq!(saved.len(), 100);
    assert!(saved.iter().all(|hints| hints.told.pr != pr()));
}

#[tokio::test(start_paused = true)]
async fn an_unsure_ai_is_shown_as_unsure() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    let known = a.known().await.expect("hints");
    let criteria = &known.said.criteria;
    assert!(criteria.iter().all(|one| one.is_there == IsThere::Unsure));
}

/// The list of GitHub doesn't have it any more, or the user watches the repo no longer.
#[tokio::test(start_paused = true)]
async fn hints_go_with_a_pull_request_that_is_gone() {
    for (is_watched, knows_prs, is_kept) in [
        (true, true, false),
        (false, true, false),
        // The login may read only a part, so nobody knows what became of it.
        (true, false, true),
    ] {
        let a = reviewer().await;
        a.ai.say(Ok(answer()));
        a.asks().await;
        a.w.t.engine.change(|state| {
            let data = &mut state.github.data;
            data.prs.retain(|known| known.id != pr());
            data.repos.retain(|repo| is_watched || repo.id != REPO);
            for repo in &mut data.repos {
                repo.knows_prs = knows_prs;
            }
            state.drop_old_said();
        });
        assert_eq!(a.known().await.is_some(), is_kept);
    }
}

#[tokio::test(start_paused = true)]
async fn another_person_on_github_gets_no_hints_of_the_first() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    let mut data = of_demo(&a.w.t).await;
    data.me.as_mut().expect("a person").id = "another".into();
    tell(&a.w.t, data);
    a.w.t.engine.sync().await;
    assert_eq!(a.known().await, None);
    a.w.t.engine.saved().await;
    assert_eq!(
        open_store(&a.w.t.dir)
            .said::<ReviewHints>()
            .expect("hints")
            .items,
        []
    );
}

pub(super) fn on_disk<T: Said>(upgraded: &Author) -> Vec<SavedSaid<T>> {
    let store = open_next(&database(&upgraded.w.t.dir));
    store.said().expect("what an AI said").items
}

/// Which an upgrade has made of the database.
pub(super) fn delete_copy(upgraded: &Author) {
    let files = std::fs::read_dir(upgraded.w.t.dir.path()).expect("files");
    let mut files = files.map(|file| file.expect("a file").path());
    let copy = files.find(|path| path.to_string_lossy().contains(".before-v"));
    std::fs::remove_file(copy.expect("a copy")).expect("remove");
}

/// The next version forgets what GitHub told, also who was logged in.
pub(super) fn after_an_upgrade(a: Author) -> Author {
    a.w.t.engine.give_up_running();
    let store = open_next(&database(&a.w.t.dir));
    let engine = Engine::new(a.w.t.fake.ports(), store, true);
    let t = Setup { engine, ..a.w.t };
    Author {
        w: Writer { t, ..a.w },
        ..a
    }
}

#[tokio::test(start_paused = true)]
async fn an_upgrade_keeps_the_hints_for_the_same_person() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    a.w.t.engine.saved().await;
    let before = a.known().await;
    assert!(before.is_some());

    let a = after_an_upgrade(a);

    assert_eq!(a.known().await, None, "nobody knows yet who is logged in");
    a.w.t.engine.sync().await;
    assert_eq!(a.known().await, before);
    a.w.t.engine.saved().await;
    assert_eq!(on_disk::<ReviewHints>(&a).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn after_an_upgrade_another_person_gets_no_hints_of_the_first() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    a.w.t.engine.saved().await;
    let mut data = of_demo(&a.w.t).await;
    data.me.as_mut().expect("a person").id = "another".into();
    tell(&a.w.t, data);

    let a = after_an_upgrade(a);
    a.w.t.engine.sync().await;

    assert_eq!(a.known().await, None);
    a.w.t.engine.saved().await;
    assert_eq!(on_disk::<ReviewHints>(&a), []);
}

/// Then nothing but the hints themselves tells whose they are.
#[tokio::test(start_paused = true)]
async fn hints_of_another_person_go_from_the_disk_also_without_a_copy() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    a.w.t.engine.saved().await;
    let mut data = of_demo(&a.w.t).await;
    data.me.as_mut().expect("a person").id = "another".into();
    tell(&a.w.t, data);

    let a = after_an_upgrade(a);
    delete_copy(&a);
    a.w.t.engine.sync().await;

    a.w.t.engine.saved().await;
    assert_eq!(on_disk::<ReviewHints>(&a), []);
}

/// Then all that GitHub told goes from the disk, and the hints are among it.
#[tokio::test(start_paused = true)]
async fn hints_stay_on_the_disk_when_a_copy_of_somebody_else_goes() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    a.w.t.engine.saved().await;
    let mut store = open_store(&a.w.t.dir);
    let mut hints = store.said::<ReviewHints>().expect("hints").items.remove(0);
    hints.whose = Some("another".into());
    store.save_said(&hints).expect("save");
    drop(store);
    let mut data = of_demo(&a.w.t).await;
    data.me.as_mut().expect("a person").id = "another".into();
    tell(&a.w.t, data);

    let a = after_an_upgrade(a);
    a.w.t.engine.sync().await;
    a.w.t.engine.saved().await;

    assert!(a.known().await.is_some());
    assert_eq!(on_disk::<ReviewHints>(&a), [hints]);
}

/// The engine ended before the old rows were gone, so the disk still has them.
#[tokio::test(start_paused = true)]
async fn a_logout_that_was_cut_off_loads_no_hints() {
    for mark in [crate::store::mark, crate::store::mark_github] {
        let a = reviewer().await;
        a.ai.say(Ok(answer()));
        a.asks().await;
        a.w.t.engine.saved().await;
        let store = open_store(&a.w.t.dir);
        assert_eq!(store.said::<ReviewHints>().expect("hints").items.len(), 1);
        mark(store.path()).expect("mark");
        drop(store);

        let a = a.restarted().await;

        assert_eq!(a.known().await, None);
        a.w.t.engine.saved().await;
        assert_eq!(
            open_store(&a.w.t.dir)
                .said::<ReviewHints>()
                .expect("hints")
                .items,
            []
        );
    }
}

/// The settings need no name for it.
#[tokio::test(start_paused = true)]
async fn a_folder_is_known_by_its_remote() {
    let a = reviewer().await;
    let folder = a.w.t.dir.path().join("billing");
    std::fs::create_dir_all(folder.join(".git")).expect("create");
    let config = "[remote \"origin\"]\n\turl = git@github.com:Shop/Billing-API.git\n";
    std::fs::write(folder.join(".git/config"), config).expect("write");
    let settings = |agents: &str| {
        let repo = format!(
            "[[repos]]\npath = \"{}\"\nagents = [{agents}]\n",
            folder.display()
        );
        let both = repo + &self::repo("/nowhere", "\"claude\"");
        std::fs::write(a.w.t.dir.path().join("settings.toml"), both).expect("write");
    };
    settings("");
    let why = failed(a.asks().await);
    assert!(why.starts_with("Your settings let no AI"), "{why}");
    settings("\"claude\"");
    a.ai.say(Ok(answer()));
    assert_eq!(a.asks().await, done(LOOKED));
}

#[tokio::test(start_paused = true)]
async fn whoever_has_to_say_yes_does_not_wait() {
    let a = reviewer_with(&repo("/nowhere", "\"claude\"")).await;
    a.agree();
    a.ai.take(60);
    let other = a.start(write(NOTE)).await;
    let start = tokio::time::Instant::now();
    consent(a.asks().await);
    assert!(start.elapsed() < Duration::from_secs(1));
    other.await.expect("no panic");
}

/// Its ID is free again, whatever became of it.
#[tokio::test(start_paused = true)]
async fn after_a_look_there_is_nothing_to_stop() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    failed(a.ask(AiRequest::Stop { id: RUN }).await);
}

/// Such as one of another sprint.
#[tokio::test(start_paused = true)]
async fn a_story_beside_the_board_is_read_too() {
    let a = reviewer().await;
    a.w.t.engine.change(|state| {
        let stories = &mut state.board.stories;
        stories.retain(|story| story.key.0 != STORY);
    });
    a.ai.say(Ok(answer()));
    assert_eq!(a.asks().await, done(LOOKED));
    assert_ne!(a.sent()[0]["story"], Value::Null);
}

/// Its only hint, put away or brought back.
async fn put_away(a: &Author, is_away: bool) -> PutAway {
    let known = a.known().await.expect("hints");
    PutAway {
        pr: pr(),
        head: known.head,
        place: known.said.places[0].clone(),
        is_away,
    }
}

async fn are_away(a: &Author) -> Vec<bool> {
    let known = a.known().await.expect("hints");
    known.said.places.iter().map(|one| one.is_away).collect()
}

fn turn(wish: PutAway) -> AiRequest {
    AiRequest::PutAway(Box::new(wish))
}

#[tokio::test(start_paused = true)]
async fn a_hint_that_was_put_away_stays_away_until_the_user_wants_it_back() {
    let two = json!([
        {"path": FILE, "line": "65", "words": "Nobody hears when it can't be saved."},
        {"path": "", "line": "", "words": "The title promises more."},
    ]);
    let a = reviewer().await;
    a.ai.say(Ok(said(&two)));
    a.asks().await;
    let before = a.known().await.expect("hints");

    assert_eq!(a.ask(turn(put_away(&a, true).await)).await, done(""));

    assert_eq!(are_away(&a).await, [true, false]);
    // The same question again costs nothing and brings nothing back.
    assert_eq!(a.asks().await, done(KNOWN));
    assert_eq!(are_away(&a).await, [true, false]);
    let a = a.restarted().await;
    assert_eq!(are_away(&a).await, [true, false]);

    // Another window still shows it as it was.
    let place = before.said.places[0].clone();
    let old = PutAway {
        place,
        ..put_away(&a, false).await
    };
    assert_eq!(a.ask(turn(old)).await, done(""));

    assert_eq!(a.known().await, Some(before));
    assert_eq!(a.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn hints_that_have_changed_meanwhile_are_not_put_away() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    let wish = put_away(&a, true).await;
    let mut other_words = wish.clone();
    other_words.place.words = "Something else.".into();
    let mut other_place = wish.clone();
    other_place.place.at = HintPlace::Texts;
    let of_older = PutAway {
        head: Sha("0ld".into()),
        ..wish.clone()
    };
    let mut of_another = wish;
    of_another.pr.number = 1;

    for wish in [other_words, other_place, of_older, of_another] {
        let why = failed(a.ask(turn(wish)).await);
        assert_eq!(
            why,
            "These hints have changed meanwhile. Look at them again."
        );
    }

    assert_eq!(are_away(&a).await, [false]);
}

/// Putting one away doesn't make the others older.
#[tokio::test(start_paused = true)]
async fn hints_stay_as_old_as_they_are() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    let first = {
        let state = a.w.t.engine.lock();
        state.said_about::<ReviewHints>(&pr()).cloned()
    };
    let first = first.expect("hints");
    let keep = |number: u32| {
        let mut hints = first.clone();
        hints.told.pr.number = number;
        a.w.t.engine.change(|state| state.keep_said(hints));
    };
    for number in (1..=100).filter(|number| *number != NUMBER) {
        keep(number);
    }

    assert_eq!(a.ask(turn(put_away(&a, true).await)).await, done(""));
    keep(101);

    assert_eq!(a.known().await, None);
}

/// Issues are named in other ways than stories of Jira, and what a pull request closes too.
#[tokio::test(start_paused = true)]
async fn the_issues_of_a_pull_request_are_among_what_it_names() {
    let a = reviewer().await;
    let named = async |issues: &[(&str, Link)]| {
        let named = issues.iter().map(|(key, link)| (issue(key), *link));
        a.turns(|pr| {
            (pr.branch, pr.title) = ("feat/refresh".into(), "Token refresh".into());
            pr.also.clear();
            pr.issues = PrIssues {
                named: named.collect(),
                knows_closed: true,
            };
        })
        .await;
        let mut state = a.w.t.engine.lock();
        state.board.stories[0].key = issue("shop/pay#1");
        let NamedByPr { story, keys } = state.named_by_pr(&pr()).expect("it is open");
        (story, keys.into_iter().map(|key| key.0).collect::<Vec<_>>())
    };
    let keys = |keys: &[&str]| keys.iter().map(ToString::to_string).collect::<Vec<_>>();

    let both = [("shop/web#7", Link::Guess), ("shop/pay#1", Link::Closes)];
    let known = StoryOfPr::Known(issue("shop/pay#1"));
    let expected = (known.clone(), keys(&["shop/web#7", "shop/pay#1"]));
    assert_eq!(named(&both).await, expected);
    // What cruisectl promised for the issue is saved with the name that the board has.
    let expected = (known, keys(&["Shop/Pay#1", "shop/pay#1"]));
    assert_eq!(named(&[("Shop/Pay#1", Link::Title)]).await, expected);

    let closed_long_ago = StoryOfPr::Elsewhere(issue("Shop/Pay#9"));
    let expected = (closed_long_ago, keys(&["Shop/Pay#9"]));
    assert_eq!(named(&[("Shop/Pay#9", Link::Closes)]).await, expected);

    // Such a number can be a pull request, a year or nothing at all.
    for guess in [Link::Number, Link::Guess] {
        let expected = (StoryOfPr::Unsure, keys(&["shop/pay#2024"]));
        assert_eq!(named(&[("shop/pay#2024", guess)]).await, expected);
    }
    assert_eq!(named(&[]).await, (StoryOfPr::None, Vec::new()));
}

/// Nothing on GitHub names the story, if the settings say so.
#[tokio::test(start_paused = true)]
async fn a_pull_request_of_a_work_belongs_to_its_story() {
    let a = reviewer().await;
    a.turns(|pr| {
        (pr.branch, pr.title) = ("feat/refresh".into(), "Token refresh".into());
        pr.also.clear();
    })
    .await;
    let mut state = a.w.t.engine.lock();
    let account = state.whose.account.clone();
    let told = |state: &mut State, account: Option<JiraAccount>| {
        state.works = Some(vec![WorkView {
            pr: Some(pr()),
            account,
            ..work(STORY, Phase::Clean, 1)
        }]);
        let NamedByPr { story, keys } = state.named_by_pr(&pr()).expect("it is open");
        let mut prs = state.linked_prs(&state.shown_stories()).into_iter();
        let shown = prs.find(|shown| shown.id == pr()).expect("it is shown");
        (story, keys, shown.link, shown.story)
    };

    let key = issue(STORY);
    let known = StoryOfPr::Known(key.clone());
    let own = (known, vec![key.clone()], Link::Own, Some(key.clone()));
    assert_eq!(told(&mut state, account.clone()), own);
    // Another board or login of the same site has the same stories.
    let on = |board: u64, email: &str| JiraAccount {
        site: "shop.atlassian.net".into(),
        email: email.into(),
        board: BoardId::Jira(board),
    };
    state.whose.account = Some(on(1, "alex@example.com"));
    for its in [on(2, "alex@example.com"), on(1, "kim@example.com")] {
        assert_eq!(told(&mut state, Some(its)), own);
    }
    // The same key means another story there.
    let elsewhere = JiraAccount {
        site: "other.atlassian.net".into(),
        ..on(1, "alex@example.com")
    };
    let none = (StoryOfPr::None, Vec::new(), Link::None, None);
    assert_eq!(told(&mut state, Some(elsewhere.clone())), none);
    state.whose.account.clone_from(&account);
    assert_eq!(told(&mut state, Some(elsewhere)), none);

    state.board.stories.retain(|story| story.key != key);
    let gone = StoryOfPr::Elsewhere(key.clone());
    let own = (gone, vec![key], Link::None, None);
    assert_eq!(told(&mut state, account), own);
}

/// It's from the time in which the stories came from there, and may count again one day.
#[tokio::test(start_paused = true)]
async fn on_a_board_of_issues_a_link_to_a_story_of_jira_does_not_count() {
    let a = reviewer().await;
    let (by_hand, closed) = (issue(STORY), issue("shop/pay#1"));
    a.turns(|pr| {
        (pr.branch, pr.title) = ("feat/refresh".into(), "Token refresh".into());
        pr.also.clear();
        pr.issues = PrIssues {
            named: vec![(closed.clone(), Link::Closes)],
            knows_closed: true,
        };
    })
    .await;
    let mut state = a.w.t.engine.lock();
    state.board.stories[0].key = closed.clone();
    state.links.load([PrLink {
        pr: pr(),
        story: Some(by_hand.clone()),
    }]);
    let shown = |state: &State| {
        let named = state.named_by_pr(&pr()).expect("it is open");
        let stories = state.shown_stories();
        let mut prs = state.linked_prs(&stories).into_iter();
        let shown = prs.find(|shown| shown.id == pr()).expect("it is shown");
        (named.story, named.keys, shown.link, shown.story)
    };

    let expected = (
        StoryOfPr::Known(by_hand.clone()),
        vec![closed.clone(), by_hand.clone()],
        Link::Manual,
        Some(by_hand),
    );
    assert_eq!(shown(&state), expected);

    state.note_service(&AccountNow::Known(account_on_github()));
    let expected = (
        StoryOfPr::Known(closed.clone()),
        vec![closed.clone()],
        Link::Closes,
        Some(closed.clone()),
    );
    assert_eq!(shown(&state), expected);

    // The closed one has left the board since.
    state.board.stories[0].key = issue("shop/pay#2");
    let expected = (
        StoryOfPr::Elsewhere(closed.clone()),
        vec![closed],
        Link::None,
        None,
    );
    assert_eq!(shown(&state), expected);
}

/// The order in the database is another one.
#[tokio::test(start_paused = true)]
async fn after_a_restart_the_oldest_hints_still_go_first() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    let first =
        a.w.t
            .engine
            .lock()
            .said_about::<ReviewHints>(&pr())
            .cloned()
            .expect("hints");
    let keep = |engine: &Engine, number: u32| {
        let mut hints = first.clone();
        hints.told.pr.number = number;
        hints.told.at = first.told.at + Duration::from_secs(number.into());
        engine.change(|state| state.keep_said(hints));
    };
    for number in (1..=100).filter(|number| *number != NUMBER) {
        keep(&a.w.t.engine, number);
    }
    a.w.t.engine.saved().await;
    // No sync, since GitHub doesn't know most of them.
    let engine = Engine::new(a.w.t.fake.ports(), open_store(&a.w.t.dir), true);
    let is_there = || engine.lock().said_about::<ReviewHints>(&pr()).is_some();
    assert!(is_there());

    keep(&engine, 101);

    assert!(!is_there());
}

#[tokio::test(start_paused = true)]
async fn what_is_saved_is_not_written_again() {
    let a = reviewer().await;
    a.ai.say(Ok(answer()));
    a.asks().await;
    a.w.t.engine.saved().await;
    let mut store = open_store(&a.w.t.dir);
    let mut other = store.said::<ReviewHints>().expect("hints").items.remove(0);
    store.forget_all_said::<ReviewHints>().expect("forget");
    other.told.pr.number = 1;

    a.w.t.engine.change(|state| state.keep_said(other.clone()));

    a.w.t.engine.saved().await;
    assert_eq!(store.said::<ReviewHints>().expect("hints").items, [other]);
}

/// Another way to reach the same story, so the settings alone say nothing against it.
#[tokio::test(start_paused = true)]
async fn a_story_that_was_promised_to_no_ai_service_goes_to_none() {
    let settings = "[ai]\nprograms = [\"claude\", \"opencode: ollama/qwen3:8b\"]\n".to_string()
        + &repo("/nowhere", "\"claude\", \"opencode: ollama/qwen3:8b\"");
    let other_repo = "shop/other";
    let branch = "PAY-129-token-refresh";
    let (story, other_story) = (STORY, "PAY-1");
    let ways = [
        (story, other_repo, "x", None),
        (other_story, "Shop/billing-api", branch, None),
        (other_story, other_repo, "x", Some(pr())),
    ];
    for (key, repo, branch, pr) in ways {
        let a = reviewer_with(&settings).await;
        a.agree_to("Hints");
        runs_at(&a, elsewhere());
        a.hands_over(key, |saved| {
            saved.work.repo = repo.into();
            saved.work.branch = branch.into();
            saved.work.pr = pr;
            saved.beside.only_here = true;
        });

        let why = failed(a.asks().await);

        let promise = format!(
            "When you handed over {key}, cruisectl said that its code goes to no AI service, so \
             nothing was sent."
        );
        assert!(why.contains(&promise), "{why}");
        assert!(a.sent().is_empty());
        // A model on this computer still may.
        runs_at(&a, here());
        let (_, asked) = consent(a.asks().await);
        assert_eq!(asked.program, "opencode");
    }
}

#[tokio::test(start_paused = true)]
async fn a_promise_about_something_else_stops_nobody() {
    let elsewhere = |saved: &mut SavedWork| {
        saved.work.repo = "shop/other".into();
        saved.work.branch = "x".into();
        saved.work.pr = None;
    };
    let changes: [(&str, Change); 4] = [
        // It is about the same story, but nobody promised anything.
        (STORY, |saved| saved.beside.only_here = false),
        ("PAY-1", |_| {}),
        // The same branch in another repo, and another branch in the same one.
        ("PAY-1", |saved| {
            saved.work.branch = "PAY-129-token-refresh".into();
        }),
        ("PAY-1", |saved| saved.work.repo = REPO.into()),
    ];
    for (key, change) in changes {
        let a = reviewer().await;
        a.hands_over(key, |saved| {
            elsewhere(saved);
            saved.beside.only_here = true;
            change(saved);
        });
        a.ai.say(Ok(answer()));
        assert_eq!(a.asks().await, done(LOOKED));
    }
    // Another site has a story with the same key.
    let a = reviewer().await;
    a.hands_over(STORY, |saved| {
        elsewhere(saved);
        saved.beside.only_here = true;
        saved.beside.account = Some(another_account());
    });
    a.ai.say(Ok(answer()));
    assert_eq!(a.asks().await, done(LOOKED));
}

/// Between two sprints it can be empty.
fn has_an_empty_board(a: &Author) {
    a.w.t.engine.change(|state| state.board.stories.clear());
}

#[tokio::test(start_paused = true)]
async fn a_promise_counts_also_for_a_story_that_the_board_lacks() {
    let elsewhere = |saved: &mut SavedWork| {
        saved.work.repo = "shop/other".into();
        saved.work.branch = "x".into();
        saved.work.pr = None;
        saved.beside.only_here = true;
    };
    let named_by_text = |pr: &mut crate::domain::Pr| {
        pr.branch = "token".into();
        pr.title = "Token refresh".into();
        pr.also = vec![StoryKey("PAY-129".into())];
    };
    for is_in_text in [false, true] {
        let a = reviewer().await;
        a.hands_over(STORY, elsewhere);
        if is_in_text {
            a.turns(named_by_text).await;
        }
        has_an_empty_board(&a);
        a.ai.say(Ok(answer()));

        let why = failed(a.asks().await);

        assert!(why.contains("When you handed over PAY-129"), "{why}");
        assert!(a.sent().is_empty());
    }
}

/// The settings don't know its repo, but cruisectl knows what it promised.
#[tokio::test(start_paused = true)]
async fn a_promise_counts_also_for_an_issue_that_is_only_mentioned() {
    for is_promised in [false, true] {
        let settings = repo("/nowhere", "\"claude\"")
            + "[[repos]]\npath = \"/app\"\nagents = [\"opencode: ollama/*\"]\n";
        let a = reviewer_with(&settings).await;
        a.agree_to("Hints");
        a.hands_over("rust-lang/rust#123", |saved| {
            saved.work.repo = "shop/other".into();
            saved.work.branch = "x".into();
            saved.work.pr = None;
            saved.beside.only_here = is_promised;
        });
        a.turns(|pr| {
            pr.issues.named = vec![(issue("rust-lang/rust#123"), Link::Guess)];
        })
        .await;
        a.ai.say(Ok(answer()));

        let answer = a.asks().await;

        if is_promised {
            let why = failed(answer);
            let promise = "When you handed over rust-lang/rust#123";
            assert!(why.contains(promise), "{why}");
            assert!(a.sent().is_empty());
        } else {
            assert_eq!(answer, done(LOOKED));
        }
    }
}

/// The settings have to allow the program for it, since the AI gets its text.
#[tokio::test(start_paused = true)]
async fn the_story_of_a_pull_request_counts_also_if_nobody_knows_its_repo() {
    let settings = repo("/nowhere", "\"claude\"")
        + "[[repos]]\npath = \"/app\"\nagents = [\"opencode: ollama/*\"]\n";
    let a = reviewer_with(&settings).await;
    a.agree_to("Hints");
    a.turns(|pr| {
        (pr.branch, pr.title) = ("feat/refresh".into(), "Token refresh".into());
        pr.also.clear();
        pr.issues.named = vec![(issue("shop/pay#1"), Link::Closes)];
    })
    .await;
    a.w.t.engine.change(|state| {
        let mut stories = state.board.stories.iter_mut();
        let story = stories.find(|story| story.key.0 == STORY);
        story.expect("it").key = issue("shop/pay#1");
    });
    *a.w.t.fake.issue.lock().expect("lock") = Some((issue("shop/pay#1"), issue(STORY)));
    a.ai.say(Ok(answer()));

    let why = failed(a.asks().await);

    assert!(why.contains("don't say which repo is shop/pay"), "{why}");
    assert!(a.sent().is_empty());
}

/// Its code can be in there as well.
#[tokio::test(start_paused = true)]
async fn a_promise_counts_for_each_story_that_the_pull_request_names() {
    let a = reviewer().await;
    a.hands_over("OPS-12", |saved| {
        saved.work.repo = "shop/other".into();
        saved.work.pr = None;
        saved.beside.only_here = true;
    });
    a.turns(|pr| pr.also = vec![StoryKey("OPS-12".into())])
        .await;
    a.ai.say(Ok(answer()));
    let why = failed(a.asks().await);
    assert!(why.contains("When you handed over OPS-12"), "{why}");
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_promise_stays_with_another_board_of_the_same_site() {
    let ours = JiraAccount {
        site: "shop.example".into(),
        email: "x@example.com".into(),
        board: BoardId::Jira(1),
    };
    let changes: [fn(&mut JiraAccount); 3] = [
        |account| account.board = BoardId::Jira(2),
        |account| account.site = "Shop.example".into(),
        |account| account.email = "y@example.com".into(),
    ];
    for change in changes {
        let a = reviewer().await;
        a.hands_over(STORY, |saved| {
            let mut theirs = ours.clone();
            change(&mut theirs);
            saved.work.repo = "shop/other".into();
            saved.work.pr = None;
            saved.beside.only_here = true;
            saved.beside.account = Some(theirs);
        });
        let account = Some(ours.clone());
        let engine = &a.w.t.engine;
        engine.lock().whose.account.clone_from(&account);
        let why = engine.new_story(account, StoryRequest::Ai(a.hints())).await;
        let why = failed(why);
        assert!(why.contains("When you handed over PAY-129"), "{why}");
        assert!(a.sent().is_empty());
    }
}

/// Older versions didn't save whose story it is.
#[tokio::test(start_paused = true)]
async fn a_promise_without_an_account_counts_for_everybody() {
    let a = reviewer().await;
    a.hands_over(STORY, |saved| {
        saved.work.repo = "shop/other".into();
        saved.work.pr = None;
        saved.beside.only_here = true;
    });
    let account = Some(another_account());
    let engine = &a.w.t.engine;
    engine.lock().whose.account.clone_from(&account);
    let why = engine.new_story(account, StoryRequest::Ai(a.hints())).await;
    let why = failed(why);
    assert!(why.contains("When you handed over PAY-129"), "{why}");
}

/// Nobody knows what was promised.
#[tokio::test(start_paused = true)]
async fn a_lost_work_counts_as_promised() {
    for sql in [
        "UPDATE works SET id = 'broken', repo = 'shop/other', branch = 'x'",
        "UPDATE works SET id = 'broken', story = 'PAY-1'",
    ] {
        let a = reviewer().await;
        a.hands_over(STORY, |saved| {
            saved.work.repo = REPO.into();
            saved.work.branch = "PAY-129-token-refresh".into();
            saved.work.pr = None;
        });
        let path = open_store(&a.w.t.dir).path().to_path_buf();
        let database = rusqlite::Connection::open(path).expect("open");
        database.execute(sql, []).expect("break it");

        let why = failed(a.asks().await);

        assert!(why.contains("can't be read any more"), "{why}");
        assert!(a.sent().is_empty());
    }
}

pub(super) fn runs_at(a: &Author, place: Place) {
    a.ai.statuses.lock().expect("lock").clear();
    a.ai.is(crate::ai::Status {
        place: Some(place),
        ..ready(Program::OpenCode)
    });
}

pub(super) fn here() -> Place {
    Place::Here {
        model: "qwen3:8b".into(),
    }
}

pub(super) fn elsewhere() -> Place {
    Place::Elsewhere {
        model: "qwen3:8b".into(),
        host: "https://ollama.com:443".into(),
    }
}

/// The user agrees there to what leaves the computer.
#[tokio::test(start_paused = true)]
async fn with_issues_the_question_and_what_is_missing_name_github() {
    let a = reviewer_with(&repo("/nowhere", "\"claude\"")).await;
    a.turns(|pr| pr.title = "PAY-129: Token refresh".into())
        .await;
    let hints = || StoryRequest::Ai(a.hints());

    let StoryAnswer::NeedsAiConsent { question, .. } = a.ask_for_issues(hints()).await else {
        panic!("a question");
    };

    let gets = "the description and the criteria of its story from GitHub, without the comments.";
    assert!(question.contains(gets), "{question}");
    assert!(!question.contains("Jira"), "{question}");

    a.w.t.engine.change(State::empty_board);
    let why = failed(a.ask_for_issues(hints()).await);
    assert!(
        why.contains("and GitHub hasn't said yet what is on your board"),
        "{why}"
    );
}
