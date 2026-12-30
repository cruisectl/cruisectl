//! The whole way in the demo, where all but the engine is made up.

use super::*;
use crate::demo;
use crate::domain::rule::RuleWay;
use crate::engine::lifecycle::keep_comments_of_demo;

async fn demo_engine(dir: &TempDir) -> Engine {
    let mut store = open_store(dir);
    keep_comments_of_demo(&mut store).expect("keep");
    let engine = Engine::new(demo::ports(Timestamp::now()), store, true);
    let desk = Desk::new(drafts(dir), None);
    let desk = desk.with_ai(demo::programs(), dir.path().join("consents.json"));
    engine.keep_drafts(desk).await;
    engine.sync().await;
    engine
}

async fn page_of(engine: &Engine, repo: &str) -> RulesPage {
    let page = engine.look_at(Subject::Rules(repo.into())).await;
    match *page.expect("a page") {
        Content::Rules(page) => *page,
        other => panic!("rules, not {other:?}"),
    }
}

async fn ask(engine: &Engine, request: AiRequest) -> StoryAnswer {
    let request = StoryRequest::Ai(request);
    engine.new_story(None, request).await
}

#[tokio::test(start_paused = true)]
async fn the_demo_suggests_rules_after_a_yes() {
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = demo_engine(&dir).await;
    let before = page_of(&engine, REPO).await;
    assert_eq!((before.rules.answer, before.new_comments), (None, 8));
    assert_eq!(before.problems, Vec::<String>::new());
    assert_eq!(before.site.as_deref(), Some("https://github.com"));

    let StoryAnswer::NeedsAiConsent { target, .. } = ask(&engine, wish()).await else {
        panic!("a question first");
    };
    assert_eq!(page_of(&engine, REPO).await.rules.answer, None);
    let agreed = AiRequest::Rules {
        id: RUN,
        repo: REPO.into(),
        agreed: Some(*target),
    };
    assert_eq!(ask(&engine, agreed).await, done(LOOKED));

    let page = page_of(&engine, REPO).await;
    let answer = page.rules.answer.clone().expect("an answer");
    assert!(answer.said.dropped.is_empty(), "{answer:?}");
    let [
        RuleSuggestion::Rule(linter),
        RuleSuggestion::Rule(sentence),
        RuleSuggestion::Removal(removal),
    ] = &answer.said.good[..]
    else {
        panic!("two rules and a line to remove, not {answer:?}");
    };
    assert_eq!(linter.way, RuleWay::Linter);
    assert!(matches!(sentence.way, RuleWay::Sentence { .. }));
    assert!(removal.same_as.is_some());
    let sources = linter.comments.iter().chain(&sentence.comments);
    for from in sources {
        assert!(page.comments.iter().any(|it| it.from == *from), "{from:?}");
    }

    let repo = REPO.to_owned();
    let rule = Box::new(answer.said.good[0].clone());
    let (again, first) = (rule.clone(), rule.clone());
    let decline = AiRequest::DeclineRule {
        repo: repo.clone(),
        rule,
    };
    assert_eq!(ask(&engine, decline).await, done(""));
    let page = page_of(&engine, REPO).await;
    assert_eq!(page.rules.open().count(), 2);
    assert_eq!(page.rules.declined, [*first]);
    let back = AiRequest::TakeBackRule { repo, rule: again };
    assert_eq!(ask(&engine, back).await, done(""));
    assert_eq!(page_of(&engine, REPO).await.rules.open().count(), 3);
}

/// The demo has another repo, about which nobody has said anything.
#[tokio::test(start_paused = true)]
async fn the_other_repo_of_the_demo_has_no_comments() {
    let dir = tempfile::tempdir().expect("temp dir");
    let engine = demo_engine(&dir).await;
    let page = page_of(&engine, "shop/web-shop").await;
    assert_eq!((page.rules.answer, page.new_comments), (None, 0));
}
