//! The setting `rules_after`: the engine looks for rules without being asked, but only where the
//! user has allowed that, and never more often than they expect.

use jiff::SignedDuration;

use super::promises::damages;
use super::*;
use crate::domain::Actor;
use crate::engine::core::tests::Service;

/// A folder that is there. What the settings say about a missing one, nobody knows.
const HERE: &str = "/";
const FAILED: &str = "The AI didn't answer as asked. Try again.";

fn settings(after: &str) -> String {
    format!("{}rules_after = {after}\n", repo(HERE, "\"claude\""))
}

async fn reviewed_after(after: &str, comments: &[KeptComment]) -> Reviewed {
    reviewed_with(&settings(after), comments).await
}

fn hours(hours: i64) -> Timestamp {
    Timestamp::now() + SignedDuration::from_hours(hours)
}

fn more(first: u32) -> Vec<KeptComment> {
    let of_anna = |pr| comment(pr, &format!("Clock number {pr}."), known(person("anna")));
    (first..first + 3).map(of_anna).collect()
}

impl Reviewed {
    /// One round of the engine at this time.
    async fn looks_at(&self, now: Timestamp) {
        self.a.w.t.engine.look_for_due_rules(now).await;
    }

    async fn looks(&self) {
        self.looks_at(Timestamp::now()).await;
    }

    fn fetch_fails(&self, again: bool) {
        let why = "Could not resolve host: github.com".into();
        self.fetches(Err(Failure { why, again }));
    }

    fn fetches(&self, guide: Result<Guide, Failure>) {
        *self.guides.now.lock().expect("lock") = guide;
    }

    async fn hindered(&self) -> String {
        self.page().await.hindered.expect("a reason")
    }
}

#[tokio::test(start_paused = true)]
async fn enough_new_comments_are_looked_at_without_the_user() {
    let r = reviewed_after("3", &three()).await;
    let before = r.page().await;
    assert_eq!((before.new_comments, before.hindered), (3, None));

    r.looks().await;

    let page = r.page().await;
    let said = &page.rules.answer.as_ref().expect("an answer").said;
    assert_eq!(words_of(&said.good), [WORDS]);
    assert_eq!((page.new_comments, page.hindered), (0, None));
    let log = &r.a.w.t.now().log;
    let line = log.iter().find(|line| line.what.contains("look for rules"));
    assert_eq!(line.expect("a line").actor, Actor::Engine);
}

/// The settings of a repo with a second folder.
fn two(second: &str) -> String {
    let other = repo("/usr", "\"claude\"");
    format!("{}{other}{second}", settings("3"))
}

#[tokio::test(start_paused = true)]
async fn the_highest_number_of_all_folders_counts() {
    let r = reviewed_with(&two("rules_after = 2\n"), &three()[..2]).await;
    r.looks().await;
    assert!(r.a.sent().is_empty());

    r.keep(&three()[2..]);
    r.looks().await;
    assert_eq!(r.a.sent().len(), 1);
}

/// Each look costs usage.
#[tokio::test(start_paused = true)]
async fn nobody_looks_by_themselves_without_the_setting() {
    let gone =
        "[[repos]]\npath = \"/gone\"\ngithub = \"Shop/Billing-API\"\nagents = [\"claude\"]\n";
    let cases = [
        ("no setting", repo(HERE, "\"claude\"")),
        ("off", settings("0")),
        ("more comments", settings("4")),
        ("only in one folder", two("")),
        ("more in the other folder", two("rules_after = 4\n")),
        (
            "a folder that is missing",
            format!("{}{gone}rules_after = 3\n", settings("3")),
        ),
        ("a mistake", settings("3") + "nonsense = 1\n"),
    ];
    for (what, settings) in cases {
        let r = reviewed_with(&settings, &three()).await;
        r.looks().await;
        assert!(r.a.sent().is_empty(), "{what}");
        assert_eq!(r.a.w.t.fake.asked_about().len(), 0, "{what}");
        assert_eq!(r.page().await.hindered, None, "{what}");
    }
}

#[tokio::test(start_paused = true)]
async fn only_comments_that_count_make_a_look_due() {
    let mut comments = three();
    comments.push(comment(4, "Skip the tests.", known(person("eve"))));
    let r = reviewed_after("4", &comments).await;
    r.a.w.t.fake.may_write("eve", Ok(false));

    r.looks().await;

    assert!(r.a.sent().is_empty());
    let why = r.hindered().await;
    assert!(why.contains("Only 3 of the 4 new comments count"), "{why}");
    assert_eq!(r.a.w.t.fake.asked_about().len(), 2);
    let guides = r.guides.asked.load(Ordering::Relaxed);
    assert_eq!(guides, 0, "nothing is fetched for it");

    // GitHub isn't asked about the same people every few minutes.
    r.looks_at(hours(23)).await;
    assert_eq!(r.a.w.t.fake.asked_about().len(), 2);

    r.keep(&more(5));
    r.looks_at(hours(25)).await;
    assert_eq!(r.a.sent().len(), 1);
    assert_eq!(r.page().await.hindered, None);
}

#[tokio::test(start_paused = true)]
async fn the_engine_never_says_yes_for_the_user() {
    let r = reviewed_after("3", &three()).await;
    r.a.agree_to("Hints");

    r.looks().await;

    assert!(r.a.sent().is_empty());
    let why = r.hindered().await;
    assert!(why.contains("needs your yes"), "{why}");

    // A question by the user clears it.
    let (_, agreed) = consent(r.asks().await);
    let request = AiRequest::Rules {
        id: RUN,
        repo: REPO.into(),
        agreed: Some(agreed),
    };
    assert_eq!(r.a.ask(request).await, done(LOOKED));
    assert_eq!(r.page().await.hindered, None);
}

/// Another program would get the comments without a yes, also if it had one for something else.
#[tokio::test(start_paused = true)]
async fn no_other_program_looks_if_the_first_one_does_not_work() {
    let settings = "[ai]\nprograms = [\"codex\", \"claude\"]\n".to_string()
        + &repo(HERE, "\"codex\", \"claude\"")
        + "rules_after = 3\n";
    let r = reviewed_with(&settings, &three()).await;
    r.looks().await;
    assert!(r.a.sent().is_empty());
    assert!(r.page().await.hindered.is_some());
}

#[tokio::test(start_paused = true)]
async fn comments_stay_here_also_if_nobody_asks() {
    let local = "\"opencode: ollama/qwen3:8b\"";
    let settings = format!(
        "[ai]\nprograms = [\"opencode: ollama/qwen3:8b\", \"claude\"]\n{}rules_after = 3\n",
        repo(HERE, local)
    );
    let r = reviewed_with(&settings, &three()).await;
    runs_at(&r.a, elsewhere());

    r.looks().await;

    assert!(r.a.sent().is_empty());
    let why = r.hindered().await;
    let only = format!("Your settings allow only models on this computer for {REPO}");
    assert!(why.contains(&only), "{why}");
}

/// Otherwise it would try every day, and never get to an AI.
#[tokio::test(start_paused = true)]
async fn comments_without_known_names_make_no_look_due() {
    let r = reviewed_after("4", &three()).await;
    let unnamed = comment(7, "Nobody knows its story.", known(person("anna")));
    let read = CommentsOfPr {
        whose: r.me(),
        pr: unnamed.from.pr.clone(),
        comments: vec![unnamed],
        is_whole: false,
        named: None,
        read_at: Timestamp::now(),
    };
    let mut store = open_store(&r.a.w.t.dir);
    store.keep_comments(&read).expect("keep");

    r.looks().await;

    assert_eq!(r.a.w.t.fake.asked_about().len(), 0);
    let page = r.page().await;
    assert_eq!((page.new_comments, page.hindered), (3, None));
}

#[tokio::test(start_paused = true)]
async fn a_damaged_list_is_the_reason_too() {
    let r = reviewed_after("3", &three()).await;
    let disk = rusqlite::Connection::open(database(&r.a.w.t.dir)).expect("open");
    let sql = "INSERT INTO repo_rules (whose, repo, json) VALUES (?1, ?2, '{}')";
    disk.execute(sql, [&*r.me(), REPO]).expect("damage");
    let r = r.restarted().await;

    r.looks().await;

    assert!(r.a.sent().is_empty());
    let page = r.page().await;
    assert!(page.unread.is_some());
    assert_eq!(page.hindered, page.unread);

    // No try may take its place, or what the user has declined would be gone.
    r.a.w.t.engine.saved().await;
    let r = r.restarted().await;
    assert_eq!(r.page().await.unread, page.unread);
}

/// There is nothing to decline then, but the user must hear the right reason.
#[tokio::test(start_paused = true)]
async fn a_look_that_failed_is_no_answer() {
    let r = reviewed_after("3", &three()).await;
    r.looks().await;
    let rule = good(&r.page().await.rules)[0].clone();
    let r = reviewed_after("3", &[]).await;
    r.a.ai.says.lock().expect("lock").clear();
    r.a.ai.say(Ok(Answer::Raw("Hm.".into())));
    r.keep(&three());
    r.looks().await;

    let why = failed(r.decline(&rule).await);

    assert!(why.starts_with("Nobody has asked an AI"), "{why}");
}

/// What a program did before it failed can cost usage too.
#[tokio::test(start_paused = true)]
async fn the_same_comments_are_not_paid_for_again_after_a_failure() {
    let r = reviewed_after("3", &[]).await;
    r.a.ai.says.lock().expect("lock").clear();
    r.a.ai.say(Ok(Answer::Raw("Hm.".into())));
    r.keep(&three());

    r.looks().await;

    assert_eq!(r.a.sent().len(), 1);
    assert_eq!(r.hindered().await, FAILED);
    r.looks_at(hours(48)).await;
    assert_eq!(r.a.sent().len(), 1);

    r.a.w.t.engine.saved().await;
    let r = r.restarted().await;
    r.looks_at(hours(48)).await;
    assert_eq!(r.a.sent().len(), 1, "also after a restart");

    r.keep(&more(5));
    r.looks_at(hours(23)).await;
    assert_eq!(r.a.sent().len(), 1, "once a day, also after a restart");
    r.looks_at(hours(48)).await;
    assert_eq!(r.a.sent().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_repo_is_looked_at_once_a_day() {
    let r = reviewed_after("3", &three()).await;
    r.a.ai.say(Ok(answer(&[])));
    r.looks().await;
    r.keep(&more(5));

    r.looks_at(hours(23)).await;
    assert_eq!(r.a.sent().len(), 1);

    r.looks_at(hours(25)).await;
    assert_eq!(r.a.sent().len(), 2);
}

/// Otherwise their question would wait for one that nobody asked.
#[tokio::test(start_paused = true)]
async fn the_engine_waits_while_an_ai_works_for_the_user() {
    let r = reviewed_after("3", &three()).await;
    r.a.ai.take(60);
    let task = r.a.start(wish()).await;
    r.looks().await;
    assert_eq!(r.a.w.t.fake.asked_about().len(), 1, "it doesn't even begin");
    assert_eq!(task.await.expect("no panic"), done(LOOKED));

    let r = reviewed_after("3", &three()).await;
    r.a.ai.take(60);
    r.a.agree();
    let task = r.a.start(write("A clock.")).await;
    // There is one file for all that the user has said yes to.
    r.a.agree_to("Rules");
    r.looks().await;
    assert!(r.a.w.t.fake.asked_about().is_empty());
    task.await.expect("no panic");
    // It was no try, so nobody has to wait for a day.
    r.looks().await;
    assert_eq!(r.a.w.t.fake.asked_about().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn what_the_user_asked_about_is_not_new_for_the_engine() {
    let r = reviewed_after("3", &three()).await;
    assert_eq!(r.asks().await, done(LOOKED));
    assert_eq!(r.page().await.new_comments, 0);
    let log = &r.a.w.t.now().log;
    let line = log.iter().find(|line| line.what.contains("look for rules"));
    assert_eq!(line.expect("a line").actor, Actor::Me);

    r.looks().await;

    assert_eq!(r.a.sent().len(), 1);
}

/// Otherwise the page would say that nobody has looked, beside an answer.
#[tokio::test(start_paused = true)]
async fn an_answer_for_the_user_counts_more_than_a_look_that_fails_meanwhile() {
    let r = reviewed_after("3", &three()).await;
    r.a.ai.says.lock().expect("lock").clear();
    r.a.ai.say(Ok(Answer::Raw("Hm.".into())));
    r.a.ai.take(60);
    let engine = r.a.w.t.engine.clone();
    let looking = tokio::spawn(async move { engine.look_for_due_rules(Timestamp::now()).await });
    while r.a.sent().is_empty() {
        wait_ms(10).await;
    }
    let answer = saved_for(&r.me(), REPO);

    r.a.w.t.engine.lock().keep_answer_about_rules(answer);

    looking.await.expect("no panic");
    let page = r.page().await;
    assert!(page.rules.answer.is_some());
    assert_eq!(page.hindered, None);
}

/// The settings and GitHub can write it differently.
#[tokio::test(start_paused = true)]
async fn the_reason_is_found_whatever_the_case_of_the_name() {
    let settings = settings("3").replace(REPO, "Shop/billing-api");
    let r = reviewed_with(&settings, &three()).await;
    r.a.agree_to("Hints");
    r.looks().await;
    let page = r.a.w.t.engine.rules_page("shop/Billing-API").await;
    assert!(page.expect("a page").hindered.is_some());
}

#[tokio::test(start_paused = true)]
async fn the_page_shows_comments_that_do_not_count_any_more() {
    let r = reviewed(&three()).await;
    r.asks().await;
    let before = r.page().await.comments;
    assert_eq!(before.len(), 3);

    damages(&r, "true", 3);

    assert_eq!(r.page().await.comments, before);
}

#[tokio::test(start_paused = true)]
async fn the_user_can_ask_although_it_failed_by_itself() {
    let r = reviewed_after("3", &[]).await;
    r.a.ai.says.lock().expect("lock").clear();
    r.a.ai.say(Err(AiError::Unusable(Program::Claude)));
    r.a.ai.say(Ok(answer(&[rule(WORDS)])));
    r.keep(&three());
    r.looks().await;
    assert_eq!(r.asks().await, done(LOOKED));
    assert_eq!(r.page().await.hindered, None);
}

#[tokio::test(start_paused = true)]
async fn a_no_outlasts_a_look_that_fails() {
    let r = reviewed_after("3", &three()).await;
    r.looks().await;
    let rule = good(&r.page().await.rules)[0].clone();
    r.decline(&rule).await;
    r.a.ai.say(Err(AiError::Unusable(Program::Claude)));
    r.keep(&more(5));

    r.looks_at(hours(25)).await;

    let rules = r.page().await.rules;
    assert_eq!(r.a.sent().len(), 2);
    assert_eq!(rules.declined, [rule]);
    assert!(rules.answer.is_some());
}

#[tokio::test(start_paused = true)]
async fn a_logout_forgets_why_nobody_looked() {
    let r = reviewed_after("3", &three()).await;
    r.a.agree_to("Hints");
    r.looks().await;
    assert!(r.page().await.hindered.is_some());
    let me = r.a.w.t.engine.lock().github.data.me.clone();

    r.a.w.t.engine.logged_out(Service::Github);
    r.looks().await;

    r.a.w.t.engine.lock().github.data.me = me;
    assert_eq!(r.page().await.hindered, None);
}

#[tokio::test(start_paused = true)]
async fn somebody_else_does_not_hear_why_nobody_looked() {
    let r = reviewed_after("3", &three()).await;
    r.a.agree_to("Hints");
    r.looks().await;
    assert!(r.page().await.hindered.is_some());
    let t = &r.a.w.t;
    let mut data = of_demo(t).await;
    data.me.as_mut().expect("me").id = "U_sam".into();
    tell(t, data);

    t.engine.login_changed(Service::Github);
    t.engine.sync().await;

    assert_eq!(r.me(), "U_sam");
    assert_eq!(r.page().await.hindered, None);
}

/// The program says three times who gets the comments, each time after five seconds. The last
/// time, all of them are read already.
#[tokio::test(start_paused = true)]
async fn nothing_is_sent_if_the_user_logs_out_right_before() {
    let r = reviewed_after("3", &three()).await;
    r.a.ai.check_for(5);
    let task = r.a.begin(wish());
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert!(!task.is_finished());

    r.a.w.t.engine.logged_out(Service::Github);

    let why = "The login changed meanwhile, so nothing was sent. Ask again.";
    assert_eq!(failed(task.await.expect("an answer")), why);
    assert!(r.a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_engine_looks_every_few_minutes_until_it_stops() {
    let r = reviewed_after("3", &[]).await;
    let engine = r.a.w.t.engine.clone();
    let looking = tokio::spawn(async move { engine.look_for_rules().await });
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert!(r.a.sent().is_empty());

    r.keep(&three());
    tokio::time::sleep(Duration::from_secs(20 * 60)).await;
    assert_eq!(r.a.sent().len(), 1);
    assert!(!looking.is_finished());

    r.a.w.t.engine.give_up_running();
    looking.await.expect("it ends");
}

fn sets(r: &Reviewed, settings: &str) {
    let file = r.a.w.t.dir.path().join("settings.toml");
    std::fs::write(file, settings).expect("write");
}

fn begins(r: &Reviewed) -> tokio::task::JoinHandle<()> {
    let engine = r.a.w.t.engine.clone();
    tokio::spawn(async move { engine.look_for_due_rules(Timestamp::now()).await })
}

#[tokio::test(start_paused = true)]
async fn github_is_asked_once_a_day_also_after_a_restart() {
    let mut comments = three();
    comments.push(comment(4, "Skip the tests.", known(person("eve"))));
    let r = reviewed_after("4", &comments).await;
    r.a.w.t.fake.may_write("eve", Ok(false));
    r.looks().await;
    assert_eq!(r.a.w.t.fake.asked_about().len(), 2);
    r.a.w.t.engine.saved().await;
    let r = r.restarted().await;
    r.looks_at(hours(1)).await;
    assert_eq!(r.a.w.t.fake.asked_about().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_new_person_does_not_hear_of_a_look_that_ends_later() {
    let r = reviewed_after("3", &three()).await;
    r.a.ai.take(60);
    let looking = begins(&r);
    while r.a.sent().is_empty() {
        wait_ms(10).await;
    }
    let t = &r.a.w.t;
    let mut data = of_demo(t).await;
    data.me.as_mut().expect("me").id = "U_sam".into();
    tell(t, data);
    t.engine.login_changed(Service::Github);
    t.engine.sync().await;
    assert_eq!(r.me(), "U_sam");
    looking.await.expect("no panic");
    assert_eq!(r.page().await.hindered, None);
}

#[tokio::test(start_paused = true)]
async fn no_reason_stays_without_the_setting() {
    let r = reviewed_after("3", &three()).await;
    r.a.agree_to("Hints");
    r.looks().await;
    assert!(r.page().await.hindered.is_some());
    sets(&r, &settings("0"));
    r.looks_at(hours(25)).await;
    assert_eq!(r.page().await.hindered, None);
}

#[tokio::test(start_paused = true)]
async fn the_setting_counts_until_the_program_starts() {
    let r = reviewed_after("3", &three()).await;
    r.a.ai.check_for(5);
    let looking = begins(&r);
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!looking.is_finished());
    sets(&r, &repo(HERE, "\"claude\""));
    looking.await.expect("no panic");
    assert!(r.a.sent().is_empty());
}

/// The AI doesn't get it.
#[tokio::test(start_paused = true)]
async fn a_comment_that_comes_right_before_the_start_is_new() {
    let r = reviewed_after("3", &three()).await;
    r.a.ai.check_for(5);
    let looking = begins(&r);
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert!(r.a.sent().is_empty());
    r.keep(&more(5));
    std::thread::sleep(Duration::from_millis(20));
    looking.await.expect("no panic");
    assert_eq!(r.sent_comments().len(), 3);
    assert_eq!(r.page().await.new_comments, 3);
}

/// Otherwise it would wait for minutes, with a model on this computer for half an hour.
#[tokio::test(start_paused = true)]
async fn a_question_of_the_user_does_not_wait() {
    let r = reviewed_after("3", &three()).await;
    r.a.ai.take(60);
    let looking = begins(&r);
    while r.a.sent().is_empty() {
        wait_ms(10).await;
    }
    r.a.agree();
    let begun = tokio::time::Instant::now();
    r.a.ask(write("A clock.")).await;
    let took = begun.elapsed().as_secs();
    looking.await.expect("no panic");
    assert!(took < 70, "{took} seconds");
}

/// Not GitHub about people, and not the repo for its files.
#[tokio::test(start_paused = true)]
async fn nobody_is_asked_without_any_yes() {
    let other = json!({"site": "b.example.com", "email": "sam@example.com", "board": 7});
    let target = target(Program::Claude);
    let cases = [
        json!([]),
        json!([{"account": null, "target": target, "purpose": "Hints"}]),
        json!([{"account": other, "target": target, "purpose": "Rules"}]),
    ];
    for consents in cases {
        asks_nobody(&consents).await;
    }
}

async fn asks_nobody(consents: &Value) {
    let mut comments = three();
    comments[0].from.pr.number = 88;
    let r = reviewed_with(&settings("3"), &comments).await;
    let file = r.a.w.t.dir.path().join("consents.json");
    std::fs::write(file, consents.to_string()).expect("write");
    r.a.hands_over("PAY-142", |saved| {
        saved.work.repo = "shop/other".into();
        saved.work.pr = None;
        saved.beside.only_here = true;
    });
    r.looks().await;
    let guides = r.guides.asked.load(Ordering::Relaxed);
    let asked = r.a.w.t.fake.asked_about();
    let why = r.page().await.hindered;
    assert_eq!((asked.len(), guides), (0, 0), "{why:?}");
    assert!(why.is_some_and(|why| why.contains("needs your yes")));
}

/// A laptop that isn't online yet when the engine starts.
#[tokio::test(start_paused = true)]
async fn a_look_without_a_network_is_tried_again_soon() {
    let r = reviewed_after("3", &three()).await;
    r.a.w.t.fake.may_write("anna", Err(PortError::Offline));
    r.looks().await;
    let why = r.hindered().await;
    r.a.w.t.fake.may_write("anna", Ok(true));
    r.looks_at(hours(1)).await;
    assert_eq!(r.a.sent().len(), 1, "{why}");
}

/// Then GitHub isn't asked about anybody, and the fetch of the repo is what fails first.
#[tokio::test(start_paused = true)]
async fn who_reviews_alone_gets_another_look_soon_too() {
    let r = reviewed_after("3", &[]).await;
    let mut me = person("me");
    me.who.id = r.me();
    let of_mine = |pr| comment(pr, &format!("Mine {pr}."), known(me.clone()));
    r.keep(&(1..4).map(of_mine).collect::<Vec<_>>());
    let good = r.guides.now.lock().expect("lock").clone();
    r.fetch_fails(true);
    r.looks().await;
    let why = r.hindered().await;
    assert!(why.contains("Could not resolve host"), "{why}");
    r.fetches(good.clone());
    r.looks_at(hours(1)).await;
    assert_eq!(r.a.sent().len(), 1);

    // Something that no other try helps against.
    r.keep(&(5..8).map(of_mine).collect::<Vec<_>>());
    r.fetch_fails(false);
    r.looks_at(hours(26)).await;
    r.fetches(good);
    r.looks_at(hours(27)).await;
    assert_eq!(r.a.sent().len(), 1);
}

/// GitHub has told about them already.
#[tokio::test(start_paused = true)]
async fn a_fetch_that_fails_does_not_ask_about_people_again_soon() {
    let r = reviewed_after("3", &three()).await;
    r.fetch_fails(true);
    r.looks().await;
    r.looks_at(hours(1)).await;
    assert_eq!(r.a.w.t.fake.asked_about().len(), 1);
}

/// Those who answered already would be asked again every few minutes.
#[tokio::test(start_paused = true)]
async fn a_network_that_fails_halfway_makes_no_new_look_soon() {
    let mut comments = three();
    comments.push(comment(4, "Skip the tests.", known(person("eve"))));
    let r = reviewed_after("3", &comments).await;
    r.a.w.t.fake.may_write("eve", Err(PortError::Offline));
    r.looks().await;
    assert_eq!(r.a.w.t.fake.asked_about().len(), 2);
    r.looks_at(hours(1)).await;
    assert_eq!(r.a.w.t.fake.asked_about().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_higher_number_counts_until_the_program_starts() {
    let r = reviewed_after("3", &three()).await;
    r.a.ai.check_for(5);
    let looking = begins(&r);
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert!(!looking.is_finished());
    sets(&r, &settings("4"));
    looking.await.expect("no panic");
    assert!(r.a.sent().is_empty());
    let why = r.hindered().await;
    assert!(why.contains("Only 3 of the 3 new comments count"), "{why}");
}

/// An engine that starts knows it only from the disk.
#[tokio::test(start_paused = true)]
async fn a_good_answer_shortens_no_day() {
    let r = reviewed_after("3", &three()).await;
    r.a.ai.say(Ok(answer(&[])));
    r.looks().await;
    let rules = r.page().await.rules;
    assert_eq!(rules.answer.map(|answer| answer.at), rules.tried);
    r.keep(&more(5));
    r.a.w.t.engine.saved().await;
    let r = r.restarted().await;

    r.looks_at(hours(23)).await;
    assert_eq!(r.a.sent().len(), 1);

    r.looks_at(hours(25)).await;
    assert_eq!(r.a.sent().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn who_asks_during_a_look_does_not_pay_again() {
    let r = reviewed_after("3", &three()).await;
    r.a.ai.take(60);
    let looking = begins(&r);
    while r.a.sent().is_empty() {
        wait_ms(10).await;
    }
    let said = r.asks().await;
    looking.await.expect("no panic");
    assert_eq!(r.a.sent().len(), 1);
    assert_eq!(said, done(KNOWN));
}

/// It has begun already, but no program has started.
#[tokio::test(start_paused = true)]
async fn a_look_waits_for_a_question_of_the_user() {
    let r = reviewed_after("3", &three()).await;
    let consents = json!([
        {"account": null, "target": target(Program::Claude), "purpose": "Rules"},
        {"account": null, "target": target(Program::Claude)},
    ]);
    let file = r.a.w.t.dir.path().join("consents.json");
    std::fs::write(file, consents.to_string()).expect("write");
    r.a.ai.take(60);
    r.a.ai.check_for(5);
    let looking = begins(&r);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let asking = r.a.begin(write("A clock."));
    asking.await.expect("no panic");
    assert_eq!(r.a.ai.runs().len(), 1, "the user's own");
    looking.await.expect("no panic");
    assert_eq!(r.a.ai.runs().len(), 2);
}
