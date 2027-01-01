use std::time::Duration;

use uuid::Uuid;

use super::*;
use crate::domain::{Audience, AudienceKind};
use crate::github::fake::{API, Data, Fake, GitHubReply, Reply, Seen};
use crate::github::issues::Issues;
use crate::github::issues::tests::{user, with};
use crate::github::tests::start;
use crate::ports::{Jira, PortError, WorkEntry};

const COMMENTS: &str = "/repos/shop/pay/issues/12/comments";
const ONE: &str = "/repos/shop/pay/issues/comments/502";
const URL: &str = "https://github.com/shop/pay/issues/12#issuecomment-502";

fn key() -> StoryKey {
    StoryKey("shop/pay#12".into())
}

/// The comment 502 of Alex, who uses cruisectl.
fn comment(body: &str) -> Value {
    json!({
        "id": 502,
        "body": body,
        "html_url": URL,
        "issue_url": "https://api.github.com/repos/shop/pay/issues/12",
        "created_at": "2026-12-23T10:00:00Z",
        "user": {"id": 101, "login": "alex"},
    })
}

fn of_lena(body: &str) -> Value {
    with(
        comment(body),
        &json!({"user": {"id": 102, "login": "lena\u{202e}"}}),
    )
}

fn repo(changes: &Value) -> Value {
    let people = json!({"pageInfo": {"hasNextPage": false}, "nodes": [user(102, "lena")]});
    let repo = json!({
        "viewerPermission": "READ",
        "isArchived": false,
        "issue": {"locked": false},
        "mentionableUsers": people,
    });
    with(repo, changes)
}

struct World {
    fake: Fake,
    issues: Issues,
}

impl World {
    async fn new(data: Data) -> Self {
        let (fake, client) = start(data.person("ghp_made-up-by-alex", 101, "alex")).await;
        let issues = Issues::new(client, vec!["shop/pay".into()]);
        Self { fake, issues }
    }

    async fn with_repo(changes: &Value, errors: &[(&str, &str)]) -> Self {
        let answer = Reply::graph(&json!({"repository": repo(changes)}), errors);
        Self::new(Data::default().query("WriteHere", answer)).await
    }

    /// The usual repo with the comment 502 in it.
    async fn with_comment(comment: Value) -> Self {
        let world = Self::with_repo(&json!({}), &[]).await;
        world.fake.edit(|data| data.put(ONE, comment));
        world
    }

    async fn open(&self, kind: PostKind) -> Result<OpenPost, PortError> {
        self.issues.open_post(&key(), &kind).await
    }

    async fn refusal(&self, kind: PostKind) -> String {
        match self.open(kind).await {
            Err(PortError::Refused(why)) => why,
            other => panic!("not refused: {other:?}"),
        }
    }

    fn answers(&self, method: &str, path: &str, reply: Reply) {
        self.fake.on(method, API, path, reply);
    }

    /// All that was sent to change something.
    fn sent(&self) -> Vec<Seen> {
        let mut seen = self.fake.seen();
        seen.retain(|seen| seen.method != "GET" && seen.url.path() != "/graphql");
        seen
    }
}

fn reply_to() -> PostKind {
    PostKind::Reply("502".into())
}

fn edit_of() -> PostKind {
    PostKind::Edit("502".into())
}

fn new(text: &str, answers: Option<&str>) -> NewPost {
    NewPost::Comment(NewComment {
        key: key(),
        mark: Uuid::from_u128(7),
        text: text.into(),
        people: Vec::new(),
        answers: answers.map(Into::into),
        audience: None,
    })
}

fn edit(text: &str, opened: &str) -> CommentEdit {
    CommentEdit {
        key: key(),
        comment: "502".into(),
        mark: Uuid::from_u128(7),
        text: text.into(),
        people: Vec::new(),
        audience: None,
        opened: opened.into(),
    }
}

fn staff() -> Audience {
    Audience {
        kind: AudienceKind::Group,
        id: None,
        name: "staff".into(),
    }
}

fn created() -> Reply {
    Reply::json(201, &json!({"id": 503}))
}

/// Why nothing was sent.
fn objection(result: Result<Posted, NotPosted>) -> String {
    match result {
        Err(NotPosted::Error(PortError::NotSent(why) | PortError::Refused(why))) => why,
        other => panic!("no objection: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_new_comment_says_who_sees_it_and_who_gets_a_message() {
    let world = World::with_repo(&json!({}), &[]).await;
    let open = world.open(PostKind::Comment).await.expect("a form");
    let form = open.form;
    assert!(form.knows_readers);
    assert_eq!(form.audience, None);
    assert_eq!(form.notes, [TELLS]);
    let lena = Person {
        id: "102".into(),
        name: "lena".into(),
    };
    assert_eq!(form.people, [lena]);
    assert_eq!((open.opened, open.is_gone), (None, false));
}

#[tokio::test(start_paused = true)]
async fn nobody_writes_where_github_would_refuse_it() {
    let locked = json!({"issue": {"locked": true}});
    for kind in [PostKind::Comment, edit_of()] {
        let world = World::with_repo(&locked, &[]).await;
        assert!(world.refusal(kind).await.contains("locked"));
    }
    let may_write = with(locked, &json!({"viewerPermission": "WRITE"}));
    let world = World::with_repo(&may_write, &[]).await;
    assert!(world.open(PostKind::Comment).await.is_ok());

    let world = World::with_repo(&json!({"isArchived": true}), &[]).await;
    assert!(world.refusal(PostKind::Comment).await.contains("archived"));

    let gone = [("NOT_FOUND", "repository.issue")];
    let world = World::with_repo(&json!({"issue": null}), &gone).await;
    assert!(world.refusal(PostKind::Comment).await.contains("Not found"));
}

#[tokio::test(start_paused = true)]
async fn time_has_no_place() {
    let world = World::with_repo(&json!({}), &[]).await;
    assert_eq!(world.refusal(PostKind::Time).await, NO_TIME);
    let entry = NewPost::Time(WorkEntry {
        key: key(),
        mark: Uuid::from_u128(7),
        minutes: 30,
        started: jiff::ZonedDateTime::now(),
        text: String::new(),
        people: Vec::new(),
    });
    assert_eq!(objection(world.issues.post(&entry).await), NO_TIME);
    let found = world.issues.find_post(&lost(PostKind::Time, "")).await;
    assert!(found.is_err());
}

/// A list of people in pages of 100, `count` in all.
fn pages_of_people(count: u64) -> impl FnMut(&Value) -> Reply + Send + 'static {
    move |asked| {
        let after = asked["after"].as_str();
        let from: u64 = after.map_or(0, |after| after.parse().expect("a number"));
        let to = (from + 100).min(count);
        let nodes: Vec<_> = (from..to).map(|id| user(id, &format!("p{id}"))).collect();
        let page = json!({"hasNextPage": to < count, "endCursor": to.to_string()});
        let people = json!({"mentionableUsers": {"pageInfo": page, "nodes": nodes}});
        Reply::graph(&json!({"repository": repo(&people)}), &[])
    }
}

#[tokio::test(start_paused = true)]
async fn many_people_come_in_pages_until_the_list_is_long_enough() {
    for (count, shown, is_all) in [(250, 250, true), (500, 500, true), (501, 500, false)] {
        let data = Data::default().answers("WriteHere", pages_of_people(count));
        let world = World::new(data).await;
        let form = world.open(PostKind::Comment).await.expect("a form").form;
        assert_eq!(form.people.len(), shown);
        assert_eq!(!form.notes.contains(&FIRST_PEOPLE.into()), is_all);
    }
}

#[tokio::test(start_paused = true)]
async fn people_that_are_missing_are_said_and_stop_nobody() {
    let lacks = "GitHub didn't give all people who can be mentioned.";
    let gap = json!({"pageInfo": {"hasNextPage": false}, "nodes": [null, user(102, "lena")]});
    for (people, count) in [(Value::Null, 0), (gap, 1)] {
        let errors = [("FORBIDDEN", "repository.mentionableUsers")];
        for errors in [&errors[..], &[]] {
            let world = World::with_repo(&json!({"mentionableUsers": people}), errors).await;
            let form = world.open(PostKind::Comment).await.expect("a form").form;
            assert_eq!(form.people.len(), count);
            assert!(form.notes[1].starts_with(lacks), "{:?}", form.notes);
        }
    }

    let mut first = pages_of_people(200);
    let later_fails = move |asked: &Value| match asked["after"].as_str() {
        None => first(asked),
        Some(_) => Reply::says(502, "Bad gateway"),
    };
    let world = World::new(Data::default().answers("WriteHere", later_fails)).await;
    let form = world.open(PostKind::Comment).await.expect("a form").form;
    assert_eq!(form.people.len(), 100);
    assert!(form.notes[1].starts_with(lacks));
}

#[tokio::test(start_paused = true)]
async fn a_list_of_people_that_never_ends_is_left() {
    let page = json!({"hasNextPage": true, "endCursor": "again"});
    let people = json!({"pageInfo": page, "nodes": [user(102, "lena")]});
    let world = World::with_repo(&json!({"mentionableUsers": people}), &[]).await;
    let form = world.open(PostKind::Comment).await.expect("a form").form;
    assert_eq!(form.people.len(), 2, "the second page has the same cursor");
}

/// The engine waits for 20 seconds.
#[tokio::test(start_paused = true)]
async fn a_slow_list_of_people_ends_in_time() {
    let mut pages = pages_of_people(500);
    let slow = move |asked: &Value| pages(asked).after(Duration::from_secs(6));
    let world = World::new(Data::default().answers("WriteHere", slow)).await;
    let start = Instant::now();
    let form = world.open(PostKind::Comment).await.expect("a form").form;
    assert!(start.elapsed() < Duration::from_secs(20));
    assert_eq!(form.people.len(), 200);
    assert_eq!(form.notes.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_slow_list_of_people_stops_no_answer_and_no_edit() {
    for kind in [reply_to(), edit_of()] {
        let mut pages = pages_of_people(500);
        let slow = move |asked: &Value| pages(asked).after(Duration::from_secs(4));
        let world = World::new(Data::default().answers("WriteHere", slow)).await;
        world.fake.edit(|data| data.put(ONE, comment("Soon.")));
        let open = world.open(kind).await.expect("a form");
        assert_eq!(open.form.people.len(), 400);
        assert_ne!(open.form.answered.is_some(), open.opened.is_some());
    }
}

#[tokio::test(start_paused = true)]
async fn an_answer_shows_what_it_is_about() {
    let world = World::with_comment(of_lena("Which <!-- really --> totals?")).await;
    let open = world.open(reply_to()).await.expect("a form");
    let answered = open.form.answered.expect("the comment");
    assert_eq!((&*answered.id, &*answered.author.name), ("502", "lena"));
    assert_eq!(answered.text, blocks("Which <!-- really --> totals?"));
    assert_eq!(open.form.notes, [NO_THREADS, TELLS]);
    assert!(!open.is_gone);

    let world = World::with_repo(&json!({}), &[]).await;
    let open = world.open(reply_to()).await.expect("a form");
    assert!(open.is_gone);
    assert_eq!(open.form.answered, None);
}

#[tokio::test(start_paused = true)]
async fn only_an_own_comment_opens_for_a_change() {
    let world = World::with_comment(comment("Soon.\r\n\r\nReally.\r\n")).await;
    let open = world.open(edit_of()).await.expect("a form");
    let opened = open.opened.expect("the comment");
    assert_eq!(opened.text, "Soon.\n\nReally.");
    assert_eq!(opened.body, "Soon.\r\n\r\nReally.\r\n");
    assert_eq!(open.form.answered, None);

    for other in [
        of_lena("Soon."),
        with(comment("Soon."), &json!({"user": null})),
    ] {
        let world = World::with_comment(other).await;
        assert_eq!(world.refusal(edit_of()).await, NOT_YOURS);
    }
    let world = World::with_repo(&json!({}), &[]).await;
    assert_eq!(world.refusal(edit_of()).await, GONE);
}

#[tokio::test(start_paused = true)]
async fn a_comment_that_would_lose_something_does_not_open() {
    for body in ["all:\n\tmake", "Pay\u{202e} now", "a\u{1b}[2Jb"] {
        let world = World::with_comment(comment(body)).await;
        assert_eq!(world.refusal(edit_of()).await, LOSES);
    }
}

#[tokio::test(start_paused = true)]
async fn a_comment_of_another_issue_is_not_taken() {
    // This one ends with the same digits.
    let url = "https://api.github.com/repos/shop/pay/issues/112";
    let other = with(comment("Soon."), &json!({"issue_url": url}));
    for kind in [reply_to(), edit_of()] {
        let world = World::with_comment(other.clone()).await;
        assert_eq!(world.refusal(kind).await, ELSEWHERE);
    }
    let world = World::with_comment(other).await;
    let result = world.issues.post(&new("Yes.", Some("502"))).await;
    assert_eq!(objection(result), ELSEWHERE);
    let result = world
        .issues
        .post(&NewPost::Edit(edit("Now.", "Soon.")))
        .await;
    assert_eq!(objection(result), ELSEWHERE);
    assert_eq!(world.sent().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn an_odd_key_or_number_reaches_no_address() {
    let world = World::with_repo(&json!({}), &[]).await;
    for id in ["", "../../user", "5 2", "５"] {
        for kind in [PostKind::Reply(id.into()), PostKind::Edit(id.into())] {
            assert_eq!(world.refusal(kind).await, NO_ID);
        }
        let result = world.issues.post(&new("Yes.", Some(id))).await;
        assert_eq!(objection(result), NO_ID);
    }
    let NewPost::Comment(comment) = new("Yes.", None) else {
        unreachable!("a comment");
    };
    let odd = NewPost::Comment(NewComment {
        key: StoryKey("PAY-1".into()),
        ..comment
    });
    assert_eq!(objection(world.issues.post(&odd).await), NO_KEY);
    assert_eq!(world.sent().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_comment_goes_out_once_as_it_was_typed() {
    let world = World::new(Data::default()).await;
    world.answers("POST", COMMENTS, created());
    let result = world.issues.post(&new("Yes, **both**. @lena", None)).await;
    assert_eq!(result, Ok(Posted::AsSaid));
    let sent = world.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].json(), json!({"body": "Yes, **both**. @lena"}));
}

#[tokio::test(start_paused = true)]
async fn an_answer_starts_with_a_link() {
    let world = World::with_comment(of_lena("Which?")).await;
    world.answers("POST", COMMENTS, created());
    let result = world.issues.post(&new("Both.", Some("502"))).await;
    assert_eq!(result, Ok(Posted::AsSaid));
    let body = format!("In answer to [this comment]({URL}):\n\nBoth.");
    assert_eq!(world.sent()[0].json(), json!({"body": body}));

    // The comment was deleted while the user wrote.
    let world = World::new(Data::default()).await;
    world.answers("POST", COMMENTS, created());
    let result = world.issues.post(&new("Both.", Some("502"))).await;
    assert_eq!(result, Ok(Posted::AsSaid));
    assert_eq!(world.sent()[0].json(), json!({"body": "Both."}));
}

#[tokio::test(start_paused = true)]
async fn an_answer_is_not_sent_if_its_comment_cannot_be_read() {
    let odd = [
        "https://github.com/shop/pay/issues/12#issuecomment-1",
        "http://github.com/shop/pay/issues/12#issuecomment-502",
        "javascript:alert(1)#issuecomment-502",
        "https://github.com/) @everybody #issuecomment-502",
    ];
    for url in odd {
        let world = World::with_comment(with(of_lena("Which?"), &json!({"html_url": url}))).await;
        objection(world.issues.post(&new("Both.", Some("502"))).await);
        assert_eq!(world.sent().len(), 0);
    }
    let world = World::new(Data::default()).await;
    world.answers("GET", ONE, Reply::says(502, "Bad gateway"));
    objection(world.issues.post(&new("Both.", Some("502"))).await);
    assert_eq!(world.sent().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn nothing_goes_to_everybody_that_was_for_some() {
    let world = World::with_comment(comment("Soon.")).await;
    let NewPost::Comment(comment) = new("Yes.", None) else {
        unreachable!("a comment");
    };
    let limited = [
        NewPost::Comment(NewComment {
            audience: Some(staff()),
            ..comment
        }),
        NewPost::Edit(CommentEdit {
            audience: Some(staff()),
            ..edit("Now.", "Soon.")
        }),
    ];
    for post in limited {
        let result = world.issues.post(&post).await;
        assert_eq!(result, Err(NotPosted::Audience(None)));
    }
    assert_eq!(world.sent().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn an_own_comment_changes() {
    let world = World::with_comment(comment("Soon.\r\n")).await;
    world.answers("PATCH", ONE, Reply::json(200, &json!({"id": 502})));
    let change = NewPost::Edit(edit("Now.", "Soon.\r\n"));
    assert_eq!(world.issues.post(&change).await, Ok(Posted::AsSaid));
    let sent = world.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].json(), json!({"body": "Now."}));
}

#[tokio::test(start_paused = true)]
async fn a_change_of_somebody_else_is_not_overwritten() {
    let world = World::with_comment(comment("Later.\r\n")).await;
    let result = world
        .issues
        .post(&NewPost::Edit(edit("Now.", "Soon.")))
        .await;
    let now = OpenedComment {
        text: "Later.".into(),
        body: "Later.\r\n".into(),
    };
    assert_eq!(result, Err(NotPosted::Changed(now)));

    // An administrator could change it.
    let world = World::with_comment(of_lena("Soon.")).await;
    let result = world
        .issues
        .post(&NewPost::Edit(edit("Now.", "Soon.")))
        .await;
    assert_eq!(objection(result), NOT_YOURS);

    let world = World::new(Data::default()).await;
    let result = world
        .issues
        .post(&NewPost::Edit(edit("Now.", "Soon.")))
        .await;
    assert_eq!(objection(result), GONE);
    assert_eq!(world.sent().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_change_is_not_sent_if_the_comment_cannot_be_read() {
    let world = World::new(Data::default()).await;
    world.answers("GET", ONE, Reply::says(502, "Bad gateway"));
    let result = world
        .issues
        .post(&NewPost::Edit(edit("Now.", "Soon.")))
        .await;
    objection(result);
    assert_eq!(world.sent().len(), 0);
}

/// After 20 seconds the engine would no longer know that nothing was sent.
#[tokio::test(start_paused = true)]
async fn slow_reading_ends_before_the_engine_gives_up() {
    let posts = [
        new("Both.", Some("502")),
        NewPost::Edit(edit("Now.", "Soon.")),
    ];
    for post in posts {
        let world = World::new(Data::default()).await;
        let slow = Reply::json(200, &comment("Soon.")).after(Duration::from_secs(12));
        world.answers("GET", ONE, slow);
        let start = Instant::now();
        objection(world.issues.post(&post).await);
        assert!(start.elapsed() < Duration::from_secs(10));
        assert_eq!(world.sent().len(), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_waited_for_long_is_not_sent() {
    let world = World::new(Data::default()).await;
    let read = Reply::json(200, &of_lena("Which?")).after(Duration::from_secs(6));
    world.answers("GET", ONE, read);
    // The other comment goes out as soon as this is read, and holds up the answer.
    world.answers("POST", COMMENTS, created().after(Duration::from_secs(9)));
    world.answers("POST", COMMENTS, created());
    let (other, second) = (new("Other.", None), new("Both.", Some("502")));
    let start = Instant::now();
    let answer = async {
        let result = world.issues.post(&second).await;
        (result, start.elapsed())
    };
    let ((late, waited), sent) = tokio::join!(answer, world.issues.post(&other));
    assert_eq!(sent, Ok(Posted::AsSaid));
    objection(late);
    assert!(waited < Duration::from_secs(20));
    assert_eq!(world.sent().len(), 1);
}

/// The turn for a request can take long too, not only the one for changes.
#[tokio::test(start_paused = true)]
async fn a_change_that_waits_for_its_turn_ends_before_the_engine_gives_up() {
    let posts = [
        new("Both.", Some("502")),
        NewPost::Edit(edit("Now.", "Soon.")),
    ];
    for post in posts {
        let world = World::new(Data::default()).await;
        let read = Reply::json(200, &comment("Soon.")).after(Duration::from_millis(7900));
        world.answers("GET", ONE, read);
        let long = Reply::json(200, &json!({})).after(Duration::from_secs(14));
        world.answers("GET", "/other", long);
        let other = world.issues.reader().for_user();
        let start = Instant::now();
        let change = async {
            let result = world.issues.post(&post).await;
            (result, start.elapsed())
        };
        let ((result, waited), _) = tokio::join!(change, other.get::<Value>(&["other"], &[]));
        objection(result);
        assert!(waited < Duration::from_secs(16), "{waited:?}");
        assert_eq!(world.sent().len(), 0);
    }
}

/// GitHub wants a second between two changes, so the last ones wait for long. Somebody else
/// can have changed the comment by then.
#[tokio::test(start_paused = true)]
async fn a_change_that_waited_for_long_is_not_sent() {
    let world = World::with_comment(comment("Soon.")).await;
    for _ in 0..6 {
        world.answers("PATCH", ONE, Reply::json(200, &json!({"id": 502})));
    }
    let change = NewPost::Edit(edit("Now.", "Soon."));
    let send = || world.issues.post(&change);
    let results = tokio::join!(send(), send(), send(), send(), send(), send());
    let results = <[_; 6]>::from(results);
    let (sent, late): (Vec<_>, Vec<_>) = results.into_iter().partition(Result::is_ok);
    assert!(sent.len() < 6, "the last one would wait for five seconds");
    assert_eq!(world.sent().len(), sent.len());
    for result in late {
        objection(result);
    }
}

#[tokio::test(start_paused = true)]
async fn only_a_lost_answer_leaves_open_what_became_of_it() {
    let unclear = |result: &Result<Posted, NotPosted>| {
        matches!(result, Err(NotPosted::Error(PortError::NoAnswer(_))))
    };
    let odd = Reply::json(201, &json!({"message": "Hello"}));
    let answers = [
        (created().lost(), true),
        (Reply::text(201, "<html>"), true),
        (odd, true),
        (Reply::says(502, "Bad gateway"), true),
        (Reply::says(403, "Issue is locked"), false),
        (Reply::says(410, "This issue was deleted"), false),
        (Reply::says(422, "Body is too long"), false),
    ];
    for (answer, is_unclear) in answers {
        let world = World::with_comment(comment("Soon.")).await;
        world.answers("POST", COMMENTS, answer.clone());
        world.answers("PATCH", ONE, answer.clone());
        for post in [new("Yes.", None), NewPost::Edit(edit("Now.", "Soon."))] {
            let result = world.issues.post(&post).await;
            assert_eq!(unclear(&result), is_unclear, "{result:?}");
            if !is_unclear {
                objection(result);
            }
        }
        assert_eq!(world.sent().len(), 2, "each is sent once");
    }
}

fn lost(kind: PostKind, text: &str) -> LostPost {
    LostPost {
        key: key(),
        kind,
        mark: Uuid::from_u128(7),
        text: text.into(),
        since: Timestamp::now(),
        started: None,
        audience: None,
    }
}

/// A comment of the user, made this many seconds after the lost one.
fn said(seconds: i64, body: &str) -> Value {
    let at = Timestamp::now() + SignedDuration::from_secs(seconds);
    json!({
        "createdAt": at.strftime("%Y-%m-%dT%H:%M:%SZ").to_string(),
        "body": body,
        "viewerDidAuthor": true,
    })
}

/// An issue with these last comments, and errors as pairs of type and path.
async fn with_last(total: usize, comments: &[Value], errors: &[(&str, &str)]) -> World {
    let comments = json!({"totalCount": total, "nodes": comments});
    let data = json!({"repository": {"issue": {"comments": comments}}});
    let data = Data::default().query("LastWords", Reply::graph(&data, errors));
    World::new(data).await
}

async fn found(
    total: usize,
    comments: &[Value],
    lost: &LostPost,
) -> Result<Option<Posted>, PortError> {
    let world = with_last(total, comments, &[]).await;
    let found = world.issues.find_post(lost).await;
    assert_eq!(world.sent().len(), 0);
    found
}

const THERE: Result<Option<Posted>, PortError> = Ok(Some(Posted::AsSaid));

#[tokio::test(start_paused = true)]
async fn a_lost_comment_is_found_by_its_text_and_time() {
    let of = |text: &str| lost(PostKind::Comment, text);
    let same = said(1, "Yes,\r\nboth.\r\n");
    let looked = of("Yes,\nboth.");
    assert_eq!(found(1, std::slice::from_ref(&same), &looked).await, THERE);
    // GitHub leaves out what is less than a second.
    let at_once = said(0, "Yes,\nboth.");
    assert_eq!(found(1, &[at_once], &looked).await, THERE);
    let twice = [same.clone(), said(2, "Yes,\nboth.")];
    assert_eq!(found(2, &twice, &looked).await, THERE);

    let stranger = with(same, &json!({"viewerDidAuthor": false}));
    let others = [said(-30, "Yes,\nboth."), said(1, "No."), stranger];
    assert_eq!(found(3, &others, &looked).await, Ok(None));
    assert_eq!(found(0, &[], &looked).await, Ok(None));
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_is_found_by_its_link() {
    let looked = lost(reply_to(), "Both.");
    let linked = |id: &str| {
        let link = format!("https://github.com/shop/pay/issues/12#issuecomment-{id}");
        said(
            1,
            &format!("In answer to [this comment]({link}):\r\n\r\nBoth."),
        )
    };
    assert_eq!(found(1, &[linked("502")], &looked).await, THERE);
    assert_eq!(found(1, &[linked("1502")], &looked).await, Ok(None));
    let own_words = format!("See [it]({URL}):\n\nBoth.");
    assert_eq!(found(1, &[said(1, &own_words)], &looked).await, Ok(None));
    let comment = lost(PostKind::Comment, "Both.");
    assert_eq!(found(1, &[linked("502")], &comment).await, Ok(None));
}

/// An answer goes out without a link only if the other comment is gone.
#[tokio::test(start_paused = true)]
async fn the_same_words_without_a_link_are_the_answer_only_if_its_comment_is_gone() {
    let looked = lost(reply_to(), "Thanks!");
    let words = [said(1, "Thanks!")];
    assert_eq!(found(1, &words, &looked).await, THERE);

    let world = with_last(1, &words, &[]).await;
    world.fake.edit(|data| data.put(ONE, of_lena("Done.")));
    assert_eq!(world.issues.find_post(&looked).await, Ok(None));

    let world = with_last(1, &words, &[]).await;
    world.answers("GET", ONE, Reply::says(502, "Bad gateway"));
    assert!(world.issues.find_post(&looked).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn an_error_beside_the_comments_is_not_a_no() {
    let looked = lost(PostKind::Comment, "Yes.");
    let some = [said(-30, "No."), said(1, "No.")];
    for errors in [
        ("FORBIDDEN", "repository.issue.comments"),
        ("FORBIDDEN", ""),
    ] {
        let world = with_last(150, &some, &[errors]).await;
        assert!(world.issues.find_post(&looked).await.is_err(), "{errors:?}");
        let there = [said(1, "Yes.")];
        let world = with_last(150, &there, &[errors]).await;
        assert_eq!(world.issues.find_post(&looked).await, THERE);
    }
}

#[tokio::test(start_paused = true)]
async fn a_clock_that_was_set_back_says_nothing() {
    let looked = LostPost {
        since: Timestamp::now() + SignedDuration::from_secs(30),
        ..lost(PostKind::Comment, "Yes.")
    };
    assert!(found(1, &[said(0, "Yes.")], &looked).await.is_err());
}

/// Looks while something else reads, which nobody waits for.
#[tokio::test(start_paused = true)]
async fn the_search_does_not_wait_behind_others_and_ends_in_time() {
    let looked = lost(PostKind::Comment, "Yes.");
    let world = with_last(1, &[said(1, "Yes.")], &[]).await;
    world.answers(
        "GET",
        "/other",
        Reply::json(200, &json!({})).after(Duration::from_secs(12)),
    );
    let other = world.issues.reader();
    let start = Instant::now();
    let search = async {
        let found = world.issues.find_post(&looked).await;
        (found, start.elapsed())
    };
    let (_, (found, passed)) = tokio::join!(other.get::<Value>(&["other"], &[]), search);
    assert_eq!(found, THERE);
    assert!(passed < Duration::from_secs(1), "{passed:?}");

    let slow = |_: &Value| Reply::json(200, &json!({})).after(Duration::from_secs(60));
    let world = World::new(Data::default().answers("LastWords", slow)).await;
    let start = Instant::now();
    assert!(world.issues.find_post(&looked).await.is_err());
    assert!(start.elapsed() < Duration::from_secs(20));

    // Each of the two reads would be in time alone.
    let answered = lost(reply_to(), "Yes.");
    let comments = json!({"totalCount": 1, "nodes": [said(1, "Yes.")]});
    let data = json!({"repository": {"issue": {"comments": comments}}});
    let slow = Reply::graph(&data, &[]).after(Duration::from_secs(9));
    let world = World::new(Data::default().query("LastWords", slow)).await;
    let gone = Reply::says(404, "Not Found").after(Duration::from_secs(12));
    world.answers("GET", ONE, gone);
    let start = Instant::now();
    assert!(world.issues.find_post(&answered).await.is_err());
    assert!(start.elapsed() < Duration::from_secs(20));
}

#[tokio::test(start_paused = true)]
async fn what_github_does_not_show_does_not_count_as_missing() {
    let looked = lost(PostKind::Comment, "Yes.");
    let many: Vec<_> = (0..100).map(|_| said(1, "No.")).collect();
    assert_eq!(found(100, &many, &looked).await, Ok(None));
    assert!(found(101, &many, &looked).await.is_err());
    let older = [vec![said(-30, "No.")], many[1..].to_vec()].concat();
    assert_eq!(found(150, &older, &looked).await, Ok(None));
    let gap = [said(1, "No."), Value::Null];
    assert!(found(2, &gap, &looked).await.is_err());

    for (issue, path) in [
        (Value::Null, "repository.issue"),
        (json!({"comments": null}), "repository.issue.comments"),
    ] {
        let data = json!({"repository": {"issue": issue}});
        let answer = Reply::graph(&data, &[("FORBIDDEN", path)]);
        let world = World::new(Data::default().query("LastWords", answer)).await;
        assert!(world.issues.find_post(&looked).await.is_err());
    }
}

#[tokio::test(start_paused = true)]
async fn a_wrong_clock_here_hides_no_comment() {
    // By GitHub's clock it is an hour earlier.
    let hour = SignedDuration::from_hours(1);
    let now = Timestamp::now() - hour;
    for (at, is_there) in [(1, true), (-60, false)] {
        let comments = json!({"totalCount": 1, "nodes": [said(at - 3600, "Yes.")]});
        let data = json!({"repository": {"issue": {"comments": comments}}});
        let mut github = Data::default().query("LastWords", Reply::graph(&data, &[]));
        github.time = Some(now);
        let world = World::new(github).await;
        let looked = lost(PostKind::Comment, "Yes.");
        let found = world.issues.find_post(&looked).await;
        assert_eq!(found, Ok(is_there.then_some(Posted::AsSaid)));
    }

    let none = json!({"repository": {"issue": {"comments": {"totalCount": 0, "nodes": []}}}});
    let mut github = Data::default().query("LastWords", Reply::graph(&none, &[]));
    github.time = None;
    let world = World::new(github).await;
    let looked = lost(PostKind::Comment, "Yes.");
    assert!(world.issues.find_post(&looked).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn a_lost_change_is_found_by_its_text() {
    let looked = lost(edit_of(), "Now.\nReally.");
    let world = World::with_comment(comment("Now.\r\nReally.")).await;
    assert_eq!(world.issues.find_post(&looked).await, THERE);
    let world = World::with_comment(comment("Soon.")).await;
    assert_eq!(world.issues.find_post(&looked).await, Ok(None));
    let world = World::new(Data::default()).await;
    assert_eq!(world.issues.find_post(&looked).await, Ok(None));
}

#[tokio::test(start_paused = true)]
async fn a_found_comment_that_was_for_some_is_for_everybody() {
    let looked = LostPost {
        audience: Some(staff()),
        ..lost(PostKind::Comment, "Yes.")
    };
    let everybody = Posted::OtherReaders {
        now: None,
        comment: None,
    };
    let there = [said(1, "Yes.")];
    assert_eq!(found(1, &there, &looked).await, Ok(Some(everybody)));
}
