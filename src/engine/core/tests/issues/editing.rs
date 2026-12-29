//! Issues that are edited here, from the form to GitHub and back.

use super::*;
use crate::domain::{Action, StoryPage, Typing};
use crate::engine::github_account::issues::tests::list_with;
use crate::protocol::ActionOutcome;

const LOST: &str = "GitHub's answer got lost";

/// The one issue as GitHub has it.
struct Issue {
    id: &'static str,
    title: String,
    text: String,
    /// Who wrote the versions of the text, the newest first.
    writers: Vec<u64>,
    /// What happens to the next changes.
    fate: Fate,
    is_down: bool,
    is_deleted: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Fate {
    Made,
    /// GitHub makes the change, and nobody hears of it.
    Lost,
    /// Nobody hears of it, and it wasn't made.
    Missed,
    /// GitHub doesn't answer after that either.
    Unknown,
    /// Nobody hears of it, and after that the issue is gone.
    Deleted,
    /// Nobody hears of it, and after that another issue has the key.
    Another,
    /// GitHub makes something else of the title.
    Altered,
    /// Somebody else saves a text at the same moment.
    Raced,
    /// The same, but only the text gets there, and nobody hears of it.
    HalfRaced,
}

struct Editor {
    /// Its folder goes with it.
    _profile: Profile,
    engine: Engine,
    issue: Arc<Mutex<Issue>>,
}

impl Editor {
    async fn new() -> Self {
        let profile = Profile::new(ISSUES);
        let issue = Arc::new(Mutex::new(Issue {
            id: "I_pay",
            title: "Round the totals".into(),
            text: "Some are wrong.".into(),
            writers: Vec::new(),
            fate: Fate::Made,
            is_down: false,
            is_deleted: false,
        }));
        answer(&profile, &issue);
        let engine = profile.synced().await;
        let desk = Desk::new(drafts(&profile.dir), None);
        engine.keep_drafts(desk).await;
        Self {
            _profile: profile,
            engine,
            issue,
        }
    }

    fn github(&self, change: impl FnOnce(&mut Issue)) {
        change(&mut self.issue.lock().expect("lock"));
    }

    async fn ask(&self, request: StoryRequest) -> StoryAnswer {
        let account = self.engine.lock().whose.account.clone();
        self.engine.story(Uuid::nil(), account, request).await
    }

    async fn open(&self) -> StoryPage {
        let key = StoryKey("shop/pay#1".into());
        match self.ask(StoryRequest::Edit { key }).await {
            StoryAnswer::Page(page) => *page,
            other => panic!("a page, not {other:?}"),
        }
    }

    async fn titled(&self, title: &str) -> StoryPage {
        let mut page = self.open().await;
        page.input.title = title.into();
        page
    }

    async fn send(&self, page: &StoryPage) -> StoryAnswer {
        let request = StoryRequest::Send {
            id: page.id,
            typing: typing(page),
            input: page.input.clone(),
            agreed: true,
            confirmed: false,
        };
        self.ask(request).await
    }

    /// What the engine says to a change that doesn't work.
    async fn said(&self, page: &StoryPage) -> String {
        match self.send(page).await {
            StoryAnswer::NotSent { why, .. }
            | StoryAnswer::NeedsConfirmation(why)
            | StoryAnswer::Failed(why)
            | StoryAnswer::Done(why) => why,
            StoryAnswer::Replaced(notice)
            | StoryAnswer::Partly {
                replaced: Some(notice),
                ..
            } => notice.text,
            other => panic!("{other:?}"),
        }
    }

    async fn drop(&self, page: &StoryPage) -> StoryAnswer {
        let id = page.id;
        let request = StoryRequest::Drop {
            id,
            seen: None,
            known: None,
            texts: Vec::new(),
        };
        self.ask(request).await
    }

    async fn undo(&self) -> ActionOutcome {
        let offer = self.engine.undo_offer(Uuid::nil()).expect("a change");
        let undo = Action::undo(offer.change);
        self.engine.act(Uuid::nil(), 1, undo, false).await
    }

    /// Why the last change can't be taken back.
    async fn not_undone(&self) -> String {
        match self.undo().await {
            ActionOutcome::Failed(why) => why,
            other => panic!("{other:?}"),
        }
    }

    fn title(&self) -> String {
        self.issue.lock().expect("lock").title.clone()
    }
}

fn typing(page: &StoryPage) -> Typing {
    Typing {
        seen: vec![page.version],
        now: Uuid::new_v4(),
        edits: page.edit.as_ref().map(|edit| edit.key.clone()),
        ..Typing::default()
    }
}

fn answer(profile: &Profile, issue: &Arc<Mutex<Issue>>) {
    let (listed, looked, changed) = (issue.clone(), issue.clone(), issue.clone());
    let nobody = || json!({"totalCount": 0, "nodes": []});
    profile.both.world.fake.edit(|data| {
        *data = std::mem::take(data)
            .answers("Issues", move |asked| {
                list_with(asked, &listed.lock().expect("lock").title)
            })
            .answers("IssueForm", |_| {
                Reply::graph(
                    &json!({"repository": {
                        "nameWithOwner": "shop/pay", "viewerPermission": "WRITE",
                        "isArchived": false, "hasIssuesEnabled": true, "isPrivate": true,
                        "issueTypes": null, "assignableUsers": {
                            "pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": [],
                        },
                    }}),
                    &[],
                )
            })
            .answers("IssueToEdit", move |_| {
                let issue = looked.lock().expect("lock");
                if issue.is_down {
                    return Reply::text(502, "");
                }
                if issue.is_deleted {
                    return Reply::graph(
                        &json!({"repository": {"isArchived": false, "issue": null}}),
                        &[("NOT_FOUND", "repository.issue")],
                    );
                }
                let edits = issue.writers.iter().map(|id| {
                    let editor = json!({"login": format!("user{id}"), "databaseId": id});
                    json!({"diff": "A text", "editor": editor})
                });
                let edits: Vec<_> = edits.collect();
                let edits = json!({"totalCount": edits.len(), "nodes": edits});
                let issue = json!({
                    "id": issue.id, "number": 1, "title": issue.title, "body": issue.text,
                    "viewerCanUpdate": true, "viewerCanLabel": true, "viewerCanAssign": true,
                    "issueType": null, "repository": {"nameWithOwner": "shop/pay"},
                    "labels": nobody(), "assignees": nobody(), "userContentEdits": edits,
                });
                let repo = json!({"isArchived": false, "issue": issue});
                Reply::graph(&json!({"repository": repo}), &[])
            })
            .answers("EditIssue", move |asked| {
                let mut issue = changed.lock().expect("lock");
                let fate = issue.fate;
                if let Some(title) = asked["title"].as_str()
                    && !matches!(fate, Fate::Missed | Fate::HalfRaced)
                {
                    issue.title = title.into();
                }
                if let Some(text) = asked["body"].as_str()
                    && fate != Fate::Missed
                {
                    issue.text = text.into();
                }
                if matches!(fate, Fate::Raced | Fate::HalfRaced) {
                    // The user, somebody else and the author.
                    issue.writers = vec![101, 7, 7];
                }
                if fate == Fate::Altered {
                    issue.title.push('!');
                }
                issue.is_down = fate == Fate::Unknown;
                issue.is_deleted = fate == Fate::Deleted;
                if fate == Fate::Another {
                    issue.id = "I_other";
                }
                if !matches!(fate, Fate::Made | Fate::Altered | Fate::Raced) {
                    return Reply::text(502, "");
                }
                let issue = json!({
                    "title": issue.title, "body": issue.text, "assignees": nobody(),
                });
                Reply::graph(&json!({"own": {"issue": issue}}), &[])
            });
    });
}

fn speaks_of_github(text: &str) {
    assert!(text.contains("GitHub") && !text.contains("Jira"), "{text}");
}

#[tokio::test]
async fn the_form_of_an_edit_says_whom_github_writes_to() {
    let page = Editor::new().await.open().await;
    let text = "GitHub can send a message to everybody whose @name you add to the text.";
    assert_eq!(page.form.notes, [text]);
}

#[tokio::test]
async fn an_issue_is_edited_and_the_change_taken_back() {
    let w = Editor::new().await;
    let page = w.titled("Round all totals").await;
    assert_eq!(page.input.text, "Some are wrong.\n");
    let answer = w.send(&page).await;
    assert_eq!(answer, StoryAnswer::Done("Saved shop/pay#1.".into()));
    assert_eq!(w.title(), "Round all totals");
    // Also after the board was read again.
    w.engine.sync().await;
    let now = w.engine.subscribe().borrow().clone();
    assert_eq!(now.stories[0].title, "Round all totals");

    let undone = "Undone: the last change of shop/pay#1.";
    assert_eq!(w.undo().await, ActionOutcome::Done(undone.into()));
    assert_eq!(w.title(), "Round the totals");
}

#[tokio::test]
async fn what_became_of_a_change_is_said_about_github() {
    let w = Editor::new().await;
    let long = w.titled(&"a".repeat(257)).await;
    speaks_of_github(&w.said(&long).await);
    w.drop(&long).await;

    // Somebody else was faster.
    let page = w.titled("Mine").await;
    w.github(|issue| issue.title = "Theirs".into());
    let question = w.said(&page).await;
    assert!(question.contains("On GitHub now:\n"), "{question}");
    speaks_of_github(&question);
    let notes = w.open().await.notes.join("\n");
    assert!(notes.contains("aren't on GitHub yet"), "{notes}");
    assert!(notes.contains("changed this on GitHub since"), "{notes}");
    speaks_of_github(&notes);
    w.drop(&w.open().await).await;

    // The answer got lost.
    let page = w.titled("Mine").await;
    w.github(|issue| issue.fate = Fate::Lost);
    let said = w.said(&page).await;
    assert!(
        said.contains(&format!("{LOST}, but the story has it.")),
        "{said}"
    );
    speaks_of_github(&said);

    let page = w.titled("Mine again").await;
    w.github(|issue| issue.fate = Fate::Missed);
    let said = w.said(&page).await;
    assert!(said.contains("doesn't have your change"), "{said}");
    speaks_of_github(&said);
    let notes = w.open().await.notes.join("\n");
    assert!(notes.contains("can still arrive on GitHub"), "{notes}");
    let StoryAnswer::Done(dropped) = w.drop(&w.open().await).await else {
        panic!("not dropped");
    };
    assert!(dropped.starts_with("Thrown away. GitHub's"), "{dropped}");
    speaks_of_github(&dropped);
}

/// Nobody can say now whether the change was made.
#[tokio::test]
async fn an_unclear_change_of_an_issue_stays_here() {
    let w = Editor::new().await;
    let page = w.titled("Mine").await;
    w.github(|issue| issue.fate = Fate::Unknown);
    let said = w.said(&page).await;
    assert!(said.starts_with(LOST) && said.contains("unclear"), "{said}");
    speaks_of_github(&said);
    let notes = w.open().await.notes.join("\n");
    let still = "GitHub's answer to this change got lost, and it can't be asked right now. \
                 So it's unclear whether the change was saved.";
    assert!(notes.starts_with(still), "{notes}");
    speaks_of_github(&notes);
    let StoryAnswer::Failed(why) = w.drop(&page).await else {
        panic!("dropped");
    };
    speaks_of_github(&why);
}

/// No later look can tell more, so the text has to be the user's again.
#[tokio::test]
async fn an_unclear_change_of_an_issue_that_is_gone_can_be_thrown_away() {
    for (fate, gone) in [
        (Fate::Deleted, "shop/pay#1 isn't on GitHub any more"),
        (Fate::Another, "shop/pay#1 is another issue on GitHub now"),
    ] {
        let w = Editor::new().await;
        let page = w.titled("Mine").await;
        w.github(|issue| issue.fate = fate);
        let said = w.said(&page).await;
        assert!(said.starts_with(&format!("{LOST}. {gone}")), "{said}");
        let copy = "Your text is still here. Copy what you need before you throw it away.";
        assert!(said.ends_with(copy), "{said}");
        speaks_of_github(&said);

        let page = w.open().await;
        assert_eq!(page.input.title, "Mine");
        let notes = page.notes.join("\n");
        assert!(notes.contains(gone), "{notes}");
        assert!(notes.contains("can still arrive on GitHub"), "{notes}");
        assert!(!notes.contains("can't be asked right now"), "{notes}");
        let StoryAnswer::Done(dropped) = w.drop(&page).await else {
            panic!("not dropped");
        };
        assert!(dropped.starts_with("Thrown away. GitHub's"), "{dropped}");
    }
}

#[tokio::test]
async fn an_issue_can_have_the_longest_title_of_github() {
    let w = Editor::new().await;
    let long = "x".repeat(256);
    let page = w.titled(&long).await;
    w.said(&page).await;
    assert_eq!(w.title(), long);
    let page = w.titled(&"y".repeat(257)).await;
    let why = "GitHub takes at most 256 characters for a title.";
    assert_eq!(w.said(&page).await, why);
}

#[tokio::test]
async fn what_others_did_to_an_issue_is_said_about_github() {
    let w = Editor::new().await;
    let page = w.titled("Mine").await;
    w.github(|issue| issue.fate = Fate::Altered);
    let said = w.said(&page).await;
    let other = "GitHub has something else than you typed in";
    assert!(said.contains(other), "{said}");

    let mut page = w.open().await;
    page.input.text = "Mine\n".into();
    w.github(|issue| issue.fate = Fate::Raced);
    let said = w.said(&page).await;
    assert!(said.contains("“Description” by user7:\n"), "{said}");
    assert!(said.contains("GitHub's history of the story"), "{said}");
    speaks_of_github(&said);
}

/// A window has to show what was replaced, also after the user threw the rest away.
#[tokio::test]
async fn an_older_change_and_a_replaced_text_are_both_said() {
    let w = Editor::new().await;
    let page = w.titled("Mine").await;
    w.github(|issue| issue.fate = Fate::Missed);
    w.said(&page).await;
    let mut page = w.titled("Mine again").await;
    page.input.text = "Mine\n".into();
    w.github(|issue| issue.fate = Fate::HalfRaced);
    let said = w.said(&page).await;
    assert!(said.contains("by user7:\n"), "{said}");
    let StoryAnswer::Replaced(left) = w.drop(&page).await else {
        panic!("nothing to show");
    };
    let first = "Thrown away. GitHub's answer to it got lost";
    assert!(left.text.starts_with(first), "{}", left.text);
    speaks_of_github(&left.text);
}

#[tokio::test]
async fn an_old_change_can_arrive_after_one_that_changes_nothing() {
    let w = Editor::new().await;
    let page = w.titled("Mine").await;
    w.github(|issue| issue.fate = Fate::Missed);
    w.said(&page).await;
    let logged = w.engine.subscribe().borrow().log.clone();
    assert!(logged.iter().any(|line| line.result.starts_with(LOST)));
    for line in &*logged {
        assert!(!line.result.contains("Jira"), "{}", line.result);
    }
    let page = w.titled("Round the totals").await;
    let said = w.said(&page).await;
    assert!(said.starts_with("Nothing was changed"), "{said}");
    speaks_of_github(&said);
    let StoryAnswer::Failed(gone) = w.drop(&page).await else {
        panic!("still there");
    };
    speaks_of_github(&gone);
    let gone = w.said(&page).await;
    assert!(gone.starts_with("This change isn't here"), "{gone}");
    speaks_of_github(&gone);
}

#[tokio::test]
async fn an_undo_that_does_not_work_speaks_of_github() {
    let saved = async |then: Fate| {
        let w = Editor::new().await;
        let page = w.titled("Mine").await;
        w.said(&page).await;
        w.github(|issue| issue.fate = then);
        w
    };
    let w = saved(Fate::Missed).await;
    let why = w.not_undone().await;
    assert!(why.contains("still has your change"), "{why}");
    speaks_of_github(&why);

    let w = saved(Fate::Unknown).await;
    let why = w.not_undone().await;
    assert!(why.contains("whether shop/pay#1 was undone"), "{why}");
    speaks_of_github(&why);
    for fate in [Fate::Deleted, Fate::Another] {
        let why = saved(fate).await.not_undone().await;
        assert!(why.contains("whether shop/pay#1 was undone"), "{why}");
    }

    // Nobody knows for sure what was there before.
    let w = Editor::new().await;
    let page = w.titled("Mine").await;
    w.github(|issue| issue.fate = Fate::Lost);
    w.said(&page).await;
    let why = w.not_undone().await;
    assert!(why.contains("GitHub's history"), "{why}");
    speaks_of_github(&why);
}

#[tokio::test]
async fn another_issue_with_this_key_is_not_edited() {
    let w = Editor::new().await;
    let page = w.titled("Mine").await;
    let keep = StoryRequest::Keep {
        id: page.id,
        typing: typing(&page),
        input: page.input.clone(),
    };
    w.ask(keep).await;
    w.github(|issue| issue.id = "I_other");
    let key = StoryKey("shop/pay#1".into());
    let StoryAnswer::Page(page) = w.ask(StoryRequest::Edit { key }).await else {
        panic!("the text is gone");
    };
    assert_eq!(page.input.title, "Mine");
    let notes = page.notes.join("\n");
    assert!(notes.contains("another story on GitHub now"), "{notes}");
}
