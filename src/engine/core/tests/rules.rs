//! Which comments of reviews the engine keeps.

use jiff::Timestamp;

use super::github::{of_demo, tell};
use super::*;
use crate::domain::rule::KeptComment;
use crate::domain::{
    Answered, Content, OwnAnswer, Pr, PrId, PrState, RemarkId, StoryKey, Subject, Talk, ThreadKind,
    samples,
};
use crate::engine::hosting::Here;
use crate::engine::rules::ReviewComments;
use crate::engine::state::State;
use crate::engine::trouble::Source;
use crate::engine::works::Answers as _;
use crate::ports::GitHubAsk;
use crate::secrets::{Hidden, Secret};
use crate::store::CommentsOfPr;

const WORDS: &str = "Don't read the clock here.";
const ID: &str = "PRRC_1";

fn talk() -> Talk {
    let contents = samples::contents();
    let mut talks = contents.into_iter().filter_map(|content| match content {
        Content::Talk(talk) => Some(talk),
        _ => None,
    });
    let mut talk = talks.next().expect("a talk");
    let mut thread = talk.threads.swap_remove(0);
    thread.kind = ThreadKind::Lines;
    thread.remarks.truncate(1);
    let remark = &mut thread.remarks[0];
    (remark.id, remark.text) = (RemarkId(ID.into()), WORDS.into());
    (remark.edited, remark.answer, remark.is_cut) = (None, None, false);
    remark.at = Timestamp::now();
    Talk {
        threads: vec![thread],
        is_cut: false,
        is_refused: false,
        ..talk
    }
}

/// An engine that knows this pull request, and what people say there.
async fn reading() -> (Setup, PrId) {
    let t = synced_engine().await;
    let pr = t.now().prs[0].id.clone();
    t.fake.tell_talk(Ok(talk()));
    (t, pr)
}

async fn look(t: &Setup, pr: &PrId) {
    let seen = t.engine.look_at(Subject::Talk(pr.clone())).await;
    assert!(matches!(*seen.expect("a talk"), Content::Talk(_)));
}

fn me(t: &Setup) -> String {
    t.engine.lock().github_id().expect("me").to_owned()
}

fn kept(t: &Setup, whose: &str, pr: &PrId) -> Vec<KeptComment> {
    let kept = open_store(&t.dir).kept_comments(whose, &pr.repo);
    let kept = kept.expect("load").items.into_iter();
    kept.map(|(comment, _)| comment).collect()
}

fn words(kept: &[KeptComment]) -> Vec<&str> {
    kept.iter().map(|comment| comment.words.as_str()).collect()
}

/// The user says that the comment isn't right.
fn reject(t: &Setup, pr: &PrId) {
    let rejected = OwnAnswer {
        answer: Answered::Rejected("On purpose".into()),
        at: Timestamp::now(),
        edited: None,
        by_agent: false,
    };
    let remark = RemarkId(ID.into());
    let keep = |state: &mut State| state.keep_answer(pr.clone(), remark, Some(rejected));
    t.engine.change(keep);
}

#[tokio::test(start_paused = true)]
async fn the_comments_that_the_user_reads_are_kept() {
    let (t, pr) = reading().await;
    reject(&t, &pr);

    look(&t, &pr).await;
    t.engine.saved().await;

    let kept = kept(&t, &me(&t), &pr);
    assert_eq!(words(&kept), [WORDS]);
    assert!(kept[0].is_rejected, "the user has said so");
    let author = &t.now().prs[0].author;
    let hands = format!("{:?}", kept[0].hands);
    assert!(
        hands.contains(&author.id),
        "it can speak for its author: {hands}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_known_login_is_not_kept() {
    let (t, pr) = reading().await;
    let login = ["hunter", "2", "hunter"].concat();
    let hidden = Hidden::default();
    hidden.add(vec![Secret::new(&login)]);
    t.engine.hide_in_comments(hidden);
    let mut said = talk();
    said.threads[0].remarks[0].text = format!("Why is {login} here?");
    t.fake.tell_talk(Ok(said));

    look(&t, &pr).await;
    t.engine.saved().await;

    let kept = kept(&t, &me(&t), &pr);
    assert!(words(&kept)[0].starts_with("Why is "));
    assert!(!words(&kept)[0].contains(&login));
}

/// An open page asks every few seconds.
#[tokio::test(start_paused = true)]
async fn the_same_comments_are_saved_once() {
    let (t, pr) = reading().await;
    let login = *t.engine.github_logins().borrow();
    let mut said = talk();
    t.engine.keep_comments(login, &pr, &said);
    assert!(t.engine.lock().store.lacks(Source::SavedComments));
    t.engine.saved().await;

    t.engine.keep_comments(login, &pr, &said);
    assert!(!t.engine.lock().store.lacks(Source::SavedComments));

    said.is_cut = true;
    t.engine.keep_comments(login, &pr, &said);
    assert!(t.engine.lock().store.lacks(Source::SavedComments));
}

#[tokio::test(start_paused = true)]
async fn only_what_was_read_whole_tells_that_a_comment_is_gone() {
    let (t, pr) = reading().await;
    let login = *t.engine.github_logins().borrow();
    let nothing = |is_cut, is_refused| Talk {
        threads: Vec::new(),
        is_cut,
        is_refused,
        ..talk()
    };
    t.engine.keep_comments(login, &pr, &talk());
    for said in [nothing(true, false), nothing(false, true)] {
        t.engine.keep_comments(login, &pr, &said);
        t.engine.saved().await;
        assert_eq!(kept(&t, &me(&t), &pr).len(), 1);
    }

    t.engine.keep_comments(login, &pr, &nothing(false, false));
    t.engine.saved().await;

    assert_eq!(kept(&t, &me(&t), &pr), []);
}

#[tokio::test(start_paused = true)]
async fn a_logout_takes_the_comments_with_it() {
    let (t, pr) = reading().await;
    let me = me(&t);
    look(&t, &pr).await;
    t.engine.saved().await;
    assert_eq!(kept(&t, &me, &pr).len(), 1);
    let login = *t.engine.github_logins().borrow();
    let other = PrId {
        number: 999,
        ..pr.clone()
    };
    // This one still waits for the disk.
    t.engine.lock().comments = ReviewComments::default();
    t.engine.keep_comments(login, &other, &talk());

    t.engine.logged_out(Service::Github);
    // And this answer comes late.
    t.engine.keep_comments(login, &pr, &talk());
    t.engine.saved().await;

    assert_eq!(kept(&t, &me, &pr), []);
}

/// Before the next sync, it isn't known who that is.
#[tokio::test(start_paused = true)]
async fn after_a_logout_nothing_is_kept_until_the_login_is_known() {
    let (t, pr) = reading().await;
    let me = me(&t);
    look(&t, &pr).await;
    t.engine.logged_out(Service::Github);
    let login = *t.engine.github_logins().borrow();

    t.engine.keep_comments(login, &pr, &talk());
    t.engine.saved().await;
    assert_eq!(kept(&t, &me, &pr), []);

    t.engine.sync().await;
    t.engine.keep_comments(login, &pr, &talk());
    t.engine.saved().await;
    assert_eq!(kept(&t, &me, &pr).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_comments_that_somebody_else_has_read_go() {
    let (t, pr) = reading().await;
    let old = me(&t);
    look(&t, &pr).await;
    t.engine.saved().await;
    let mut data = of_demo(&t).await;
    data.me.as_mut().expect("me").id = "U_sam".into();
    tell(&t, data);
    t.engine.login_changed(Service::Github);
    // Nobody has said yet that this is somebody else.
    let login = *t.engine.github_logins().borrow();
    let said = talk();
    t.engine.keep_comments(login, &pr, &said);

    t.engine.sync().await;
    t.engine.saved().await;
    assert_eq!(kept(&t, &old, &pr), []);

    // Back again, before the other one has read anything.
    let known = t.engine.lock().github.data.clone();
    let mut data = known;
    data.me.as_mut().expect("me").id.clone_from(&old);
    tell(&t, data);
    t.engine.login_changed(Service::Github);
    t.engine.sync().await;
    let login = *t.engine.github_logins().borrow();
    t.engine.keep_comments(login, &pr, &said);
    t.engine.saved().await;
    assert_eq!(kept(&t, &old, &pr).len(), 1);
}

/// The disk is slower than the new login.
#[tokio::test(start_paused = true)]
async fn what_waits_for_the_disk_goes_with_its_login() {
    let (t, pr) = reading().await;
    let old = me(&t);
    let mut data = of_demo(&t).await;
    data.me.as_mut().expect("me").id = "U_sam".into();
    tell(&t, data);
    let fetched = t.fake.ports().github.fetch(&GitHubAsk::default()).await;
    let login = *t.engine.github_logins().borrow();
    t.engine.keep_comments(login, &pr, &talk());

    let take = |state: &mut State| state.take_github(&GitHubAsk::default(), fetched, &[]);
    t.engine.change(take);
    t.engine.saved().await;

    assert_eq!(kept(&t, &old, &pr), []);
}

#[tokio::test(start_paused = true)]
async fn nothing_is_kept_once_the_engine_stops() {
    let (t, pr) = reading().await;
    let login = *t.engine.github_logins().borrow();
    t.engine.lock().stop.is_on = true;
    t.engine.keep_comments(login, &pr, &talk());
    assert!(!t.engine.lock().store.lacks(Source::SavedComments));
}

#[tokio::test(start_paused = true)]
async fn comments_that_could_not_be_saved_are_saved_with_the_next_look() {
    let (t, pr) = reading().await;
    let lock = rusqlite::Connection::open(database(&t.dir)).expect("open");
    lock.execute_batch("BEGIN IMMEDIATE").expect("lock");
    look(&t, &pr).await;
    t.engine.saved().await;
    assert!(
        t.now()
            .problems
            .iter()
            .any(|line| line.contains("the comments of reviews"))
    );
    drop(lock);

    look(&t, &pr).await;
    t.engine.saved().await;

    assert_eq!(kept(&t, &me(&t), &pr).len(), 1);
    assert!(
        !t.now()
            .problems
            .iter()
            .any(|line| line.contains("the comments of reviews"))
    );
}

/// An open page asks every few seconds, and a disk can stay full for hours.
#[tokio::test(start_paused = true)]
async fn what_waits_for_the_disk_does_not_grow_with_each_look() {
    let (t, pr) = reading().await;
    let login = *t.engine.github_logins().borrow();
    let other = PrId {
        number: 999,
        ..pr.clone()
    };
    let whole = talk();
    let cut = Talk {
        is_cut: true,
        ..whole.clone()
    };
    // Two windows, each with a page. Nothing is saved before the test waits.
    for _ in 0..3 {
        for (pr, said) in [(&pr, &whole), (&other, &cut)] {
            t.engine.keep_comments(login, pr, said);
        }
    }
    let waiting = || t.engine.lock().comments.waiting().to_vec();
    assert_eq!(waiting().len(), 2);

    let newer = Talk {
        threads: Vec::new(),
        ..whole
    };
    t.engine.keep_comments(login, &pr, &newer);
    let left = waiting();
    assert_eq!(left.len(), 2);
    assert_eq!((&left[1].pr, left[1].comments.len()), (&pr, 0));

    let cut = Talk {
        is_cut: true,
        ..newer
    };
    t.engine.keep_comments(login, &pr, &cut);
    let is_whole = || -> Vec<bool> { waiting().iter().map(|read| read.is_whole).collect() };
    assert_eq!(is_whole(), [false, true, false], "it tells what is gone");
    t.engine.keep_comments(login, &other, &cut);
    assert_eq!(is_whole().len(), 4, "each can have what the other lacks");
}

/// Otherwise each save would repeat all that was ever read.
#[tokio::test(start_paused = true)]
async fn what_is_saved_is_not_saved_again() {
    let (t, pr) = reading().await;
    let me = me(&t);
    look(&t, &pr).await;
    t.engine.saved().await;
    open_store(&t.dir).forget_github().expect("forget");
    let other = PrId {
        number: 999,
        ..pr.clone()
    };

    look(&t, &other).await;
    t.engine.saved().await;

    let kept = kept(&t, &me, &pr);
    let numbers: Vec<u32> = kept.iter().map(|it| it.from.pr.number).collect();
    assert_eq!(numbers, [999]);
}

/// The works read some that the user never opens.
#[tokio::test(start_paused = true)]
async fn the_comments_that_a_work_reads_are_kept() {
    let (t, pr) = reading().await;
    let here = Here::new(&t.engine);
    let login = here.login().expect("a login");
    reject(&t, &pr);
    here.heard(login, &pr, &talk());
    t.engine.saved().await;
    let first = kept(&t, &me(&t), &pr);
    assert_eq!(first.len(), 1);
    assert!(first[0].is_rejected, "GitHub doesn't know it");

    let other = PrId {
        number: 999,
        ..pr.clone()
    };
    t.engine.login_changed(Service::Github);
    here.heard(login, &other, &talk());
    t.engine.saved().await;
    assert_eq!(kept(&t, &me(&t), &pr).len(), 1, "the login is another one");
}

#[tokio::test(start_paused = true)]
async fn old_comments_go_at_the_start() {
    let (t, pr) = reading().await;
    let me = me(&t);
    look(&t, &pr).await;
    t.engine.saved().await;
    let mut old = kept(&t, &me, &pr).remove(0);
    old.at = samples::at(5);
    let read = CommentsOfPr {
        whose: me.clone(),
        pr: pr.clone(),
        comments: vec![old],
        is_whole: true,
        named: None,
        read_at: samples::at(6),
    };
    let mut store = open_store(&t.dir);
    store.keep_comments(&read).expect("save");
    drop(store);
    assert_eq!(kept(&t, &me, &pr).len(), 1);

    let again = Engine::with_pause(t.fake.ports(), open_store(&t.dir), true, Duration::ZERO);
    again.sync().await;
    again.saved().await;

    assert_eq!(kept(&t, &me, &pr), []);
}

/// Settings and promises can be about them, also after the pull request has left the list.
#[tokio::test(start_paused = true)]
async fn what_the_pull_request_names_stays_with_its_comments() {
    let (t, _) = reading().await;
    let names = "PAY-142";
    let has_it = |pr: &Pr| pr.branch.contains(names) || pr.title.contains(names);
    let pr = t.now().prs.iter().find(|pr| has_it(pr)).cloned();
    let listed = pr.expect("one with it");
    let pr = listed.id.clone();
    let named = || {
        let store = open_store(&t.dir);
        let known = store.commented_prs(&me(&t), &pr.repo).expect("load").items;
        let named: Option<Vec<StoryKey>> = known.into_iter().find_map(|known| known.named);
        named
    };
    let said = talk();
    let login = *t.engine.github_logins().borrow();
    t.engine.keep_comments(login, &pr, &said);
    let is_merged = |state: &mut State| {
        let mut prs = state.github.data.prs.iter_mut();
        let known = prs.find(|known| known.id == pr).expect("the pull request");
        known.state = PrState::Merged(Timestamp::now());
    };
    t.engine.change(is_merged);
    assert!(t.engine.lock().keys_in_pr(&pr).is_some());
    t.engine.change(|state| state.github.data.prs.clear());
    // The disk hasn't got the first one yet, and the second one takes its place.
    t.engine.keep_comments(login, &pr, &said);
    let waiting = t.engine.lock().comments.waiting().to_vec();
    assert_eq!(waiting.len(), 1);
    t.engine.saved().await;

    let known = named().expect("known");

    assert!(known.contains(&StoryKey(names.into())), "{known:?}");
    // The same comments, but now it names more.
    let mut renamed = listed.clone();
    renamed.title.push_str(" (also PAY-999)");
    for now in [listed, renamed] {
        t.engine.change(|state| state.github.data.prs = vec![now]);
        t.engine.keep_comments(login, &pr, &said);
    }
    t.engine.saved().await;
    let known = named().expect("known");
    assert!(known.contains(&StoryKey("PAY-999".into())), "{known:?}");
    let other = PrId {
        number: 999,
        ..pr.clone()
    };
    t.engine.keep_comments(login, &other, &said);
    t.engine.saved().await;
    let store = open_store(&t.dir);
    let known = store.commented_prs(&me(&t), &pr.repo).expect("load").items;
    assert_eq!(known.len(), 1, "nobody knows what the other one names");
    assert_eq!(kept(&t, &me(&t), &pr).len(), 2);
}
