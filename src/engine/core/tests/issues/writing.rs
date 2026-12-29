//! Issues that are written here, from the form to GitHub.

use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;

use super::*;
use crate::domain::{Choice, FormKind, KnownDraft, StoryInput, StoryPage, Typing};
use crate::story_draft::{Draft, DraftStage};

const TWO_REPOS: &str = "\n[issues]\nrepos = [\"shop/pay\", \"shop/web\"]";
const PUBLIC: &str = "shop/web is public, so everybody can read this story. Create it?";

/// The issues that GitHub got: the repo, the title and the text.
type Got = Arc<Mutex<Vec<[String; 3]>>>;

/// What is different about each repo.
type Changes = Arc<Mutex<BTreeMap<&'static str, Value>>>;

/// GitHub takes issues in two repos: `shop/web`, which everybody can read, and `shop/pay`.
fn that_takes_issues(profile: &Profile, changes: &Changes) -> Got {
    let got = Got::default();
    let taken = got.clone();
    let found = got.clone();
    let changes = changes.clone();
    let place = move |asked: &Value| {
        let name = asked["name"].as_str().expect("a name");
        let mut repo = json!({
            "id": format!("shop/{name}"),
            "nameWithOwner": format!("shop/{name}"),
            "viewerPermission": "WRITE",
            "isArchived": false,
            "hasIssuesEnabled": true,
            "isPrivate": name == "pay",
            "issueTypes": if name == "pay" {
                json!({"nodes": [{"id": "T", "name": "Bug", "isEnabled": true}]})
            } else {
                Value::Null
            },
            "label0": {"id": "L"},
        });
        let changes = changes.lock().expect("lock");
        let mine = changes.get(name).and_then(Value::as_object);
        for (part, value) in mine.into_iter().flatten() {
            repo[part] = value.clone();
        }
        repo
    };
    let before = place.clone();
    profile.both.world.fake.edit(|data| {
        *data = std::mem::take(data)
            .answers("IssueForm", move |asked| {
                let mut repo = place(asked);
                let here = if asked["name"] == "pay" {
                    "lena"
                } else {
                    "jonas"
                };
                repo["assignableUsers"] = json!({
                    "pageInfo": {"hasNextPage": false, "endCursor": null},
                    "nodes": [{"id": "U_alex", "login": "alex"}, {"id": here, "login": here}],
                });
                Reply::graph(&json!({"repository": repo}), &[])
            })
            .answers("BeforeIssue", move |asked| {
                Reply::graph(&json!({"repository": before(asked)}), &[])
            })
            .answers("CreateIssue", move |asked| {
                let part = |name: &str| asked[name].as_str().expect("a text").to_string();
                let mut taken = taken.lock().expect("lock");
                taken.push([part("repo"), part("title"), part("body")]);
                if part("title") == "Lost" {
                    return Reply::text(502, "");
                }
                // It takes no labels.
                let issue = json!({
                    "id": "I_70",
                    "number": 70,
                    "repository": {"nameWithOwner": part("repo")},
                    "labels": {"nodes": []},
                    "assignees": {"nodes": []},
                    "issueType": null,
                    "projectItems": {"nodes": []},
                });
                Reply::graph(&json!({"made": {"issue": issue}}), &[])
            })
            .answers("IssuesSince", move |_| {
                let found = found.lock().expect("lock");
                let nodes: Vec<_> = found
                    .iter()
                    .map(|[repo, title, body]| {
                        json!({
                            "id": "I_70",
                            "number": 70,
                            "title": title,
                            "body": body,
                            "createdAt": Timestamp::now(),
                            "viewerDidAuthor": true,
                            "repository": {"nameWithOwner": repo},
                            "labels": {"nodes": []},
                            "assignees": {"nodes": []},
                            "issueType": null,
                        })
                    })
                    .collect();
                let page = json!({"hasNextPage": false, "endCursor": null});
                let issues = json!({"pageInfo": page, "nodes": nodes});
                let answer = json!({"viewer": {"login": "alex"}, "repository": {"issues": issues}});
                Reply::graph(&answer, &[])
            });
    });
    got
}

struct Writer {
    profile: Profile,
    engine: Engine,
    got: Got,
    changes: Changes,
}

impl Writer {
    async fn new(settings: &str) -> Self {
        let profile = Profile::new(settings);
        let changes = Changes::default();
        let got = that_takes_issues(&profile, &changes);
        let engine = profile.synced().await;
        let file = Some(profile.both.world.settings());
        let desk = Desk::new(drafts(&profile.dir), file);
        engine.keep_drafts(desk).await;
        Self {
            profile,
            engine,
            got,
            changes,
        }
    }

    /// From now on, this repo is like that.
    fn set(&self, repo: &'static str, change: Value) {
        self.changes.lock().expect("lock").insert(repo, change);
    }

    async fn keep(&self, page: &StoryPage) {
        let keep = StoryRequest::Keep {
            id: page.id,
            typing: typing(page),
            input: page.input.clone(),
        };
        let answer = self.ask(keep).await;
        assert!(matches!(answer, StoryAnswer::Kept { .. }), "{answer:?}");
    }

    async fn open(&self, page: &StoryPage) -> StoryPage {
        opened(self.ask(StoryRequest::Open { id: page.id }).await)
    }

    async fn ask(&self, request: StoryRequest) -> StoryAnswer {
        let account = self.engine.lock().whose.account.clone();
        self.engine.new_story(account, request).await
    }

    async fn page(&self) -> StoryPage {
        opened(self.ask(StoryRequest::Start { sprint: None }).await)
    }

    async fn guide_of(&self, repo: &str) -> StoryPage {
        let request = StoryRequest::ForGuide { repo: repo.into() };
        opened(self.ask(request).await)
    }

    /// The same story in another repo.
    async fn in_repo(&self, page: &StoryPage, repo: &str) -> StoryAnswer {
        let input = StoryInput {
            project: repo.into(),
            ..page.input.clone()
        };
        let request = StoryRequest::Kind {
            id: page.id,
            typing: typing(page),
            kind: input.kind.clone(),
            input,
        };
        self.ask(request).await
    }

    async fn send(&self, page: &StoryPage, confirmed: bool) -> StoryAnswer {
        let request = StoryRequest::Send {
            id: page.id,
            typing: typing(page),
            input: page.input.clone(),
            agreed: true,
            confirmed,
        };
        self.ask(request).await
    }

    fn got(&self) -> Vec<[String; 3]> {
        self.got.lock().expect("lock").clone()
    }
}

fn opened(answer: StoryAnswer) -> StoryPage {
    match answer {
        StoryAnswer::Page(page) => *page,
        other => panic!("a page, not {other:?}"),
    }
}

fn typing(page: &StoryPage) -> Typing {
    Typing {
        seen: vec![page.version],
        now: Uuid::new_v4(),
        ..Typing::default()
    }
}

fn done(text: &str) -> StoryAnswer {
    StoryAnswer::Done(text.into())
}

#[tokio::test]
async fn an_issue_goes_to_the_repo_that_was_picked() {
    let w = Writer::new(TWO_REPOS).await;
    let mut page = w.page().await;
    assert_eq!(page.form.projects, ["shop/pay", "shop/web"]);
    assert_eq!(
        (&*page.input.project, &*page.input.kind),
        ("shop/pay", "Issue")
    );
    page.input.title = "Round the totals".into();
    page.input.kind = "Bug".into();
    page.input.fields = [
        ("labels".to_string(), json!(["good first issue"])),
        ("assignee".to_string(), json!({"accountId": "lena"})),
    ]
    .into();

    let mut page = opened(w.in_repo(&page, "shop/web").await);

    assert_eq!(
        (&*page.form.project, &*page.input.project),
        ("shop/web", "shop/web")
    );
    // This repo has no types and doesn't know Lena.
    assert_eq!(page.input.kind, "Issue");
    let gone = [
        "shop/web has no type Bug, so the type is Issue now.",
        "Assignee: lena isn't in the list of shop/web, so nobody is picked now.",
    ];
    assert_eq!(page.notes, gone);
    let fields: Vec<_> = page.input.fields.keys().cloned().collect();
    assert_eq!(fields, ["labels"]);
    assert_eq!(page.input.title, "Round the totals");
    page.input.text = "Some are wrong.".into();
    let question = w.send(&page, false).await;
    assert_eq!(question, StoryAnswer::NeedsConfirmation(PUBLIC.into()));
    assert!(w.got().is_empty());

    let answer = w.send(&page, true).await;

    let (StoryAnswer::Failed(answer) | StoryAnswer::Done(answer)) = answer else {
        panic!("{answer:?}");
    };
    assert!(answer.contains("shop/web#70"), "{answer}");
    let why = "GitHub didn't take this: Labels. Your login may not be allowed to set it.";
    assert!(answer.contains(why), "{answer}");
    let sent = ["shop/web", "Round the totals", "Some are wrong."].map(String::from);
    assert_eq!(w.got(), [sent]);
}

/// It is about this repo, not about the first one of the settings.
#[tokio::test]
async fn the_story_for_a_guide_becomes_an_issue_of_its_repo() {
    let w = Writer::new(TWO_REPOS).await;

    let mut page = w.guide_of("Shop/Web").await;

    assert_eq!(
        (&*page.form.project, &*page.input.project),
        ("shop/web", "shop/web")
    );
    assert_eq!(page.form.projects, ["shop/pay", "shop/web"]);
    assert_eq!(page.notes, [""; 0]);
    let question = w.send(&page, false).await;
    assert_eq!(question, StoryAnswer::NeedsConfirmation(PUBLIC.into()));
    assert!(w.got().is_empty());

    // Its form knows by name who can't be picked in the other repo.
    let jonas = json!({"accountId": "jonas"});
    page.input.fields = [("assignee".to_string(), jonas)].into();
    let moved = opened(w.in_repo(&page, "shop/pay").await);
    let gone = "Assignee: jonas isn't in the list of shop/pay, so nobody is picked now.";
    assert_eq!(moved.notes, [gone]);
    assert_eq!(moved.input.text, page.input.text);
}

/// The first repo that takes issues is where every other new story begins too.
#[tokio::test]
async fn a_guide_for_a_repo_without_issues_is_asked_for_in_another_one() {
    let w = Writer::new(TWO_REPOS).await;
    let page = w.guide_of("shop/tools").await;
    assert_eq!(page.input.project, "shop/pay");
    assert!(
        page.input.title.ends_with("shop/tools"),
        "{}",
        page.input.title
    );
    assert_eq!(page.notes, [""; 0]);

    // The settings name this one, so the user expects it there.
    w.set("web", json!({"hasIssuesEnabled": false}));
    let page = w.guide_of("shop/web").await;
    assert_eq!(page.input.project, "shop/pay");
    let [why] = &page.notes[..] else {
        panic!("one note: {:?}", page.notes);
    };
    assert!(why.contains("shop/web"), "{why}");

    // The first repo of the settings, so its form begins with the same reason.
    w.set("web", json!({}));
    w.set("pay", json!({"hasIssuesEnabled": false}));
    let page = w.guide_of("shop/pay").await;
    assert_eq!(page.input.project, "shop/web");
    let notes = page.notes.iter().chain(&page.form.notes);
    let about = notes.filter(|note| note.contains("shop/pay"));
    assert_eq!(about.count(), 1, "{page:?}");
}

/// Somebody who can be picked in both repos stays.
#[tokio::test]
async fn a_person_of_both_repos_stays() {
    let w = Writer::new(TWO_REPOS).await;
    let mut page = w.page().await;
    let alex = json!({"accountId": "U_alex"});
    page.input.fields = [("assignee".to_string(), alex.clone())].into();
    let page = opened(w.in_repo(&page, "shop/web").await);
    assert_eq!(page.input.fields["assignee"], alex);
    assert_eq!(page.notes, [""; 0]);
    let FormKind::Person(people) = &page.form.fields[1].kind else {
        panic!("{:?}", page.form.fields);
    };
    let label = |one: &Choice| one.label.clone();
    assert_eq!(
        people.iter().map(label).collect::<Vec<_>>(),
        ["alex", "jonas"]
    );
}

#[tokio::test]
async fn an_issue_that_only_the_team_can_read_goes_without_a_question() {
    let w = Writer::new(ISSUES).await;
    let mut page = w.page().await;
    assert!(page.form.projects.is_empty());
    page.input.title = "Round the totals".into();
    assert_eq!(w.send(&page, false).await, done("Created shop/pay#70."));
}

/// After a start, the engine doesn't know who can read the repo.
#[tokio::test]
async fn what_nobody_knows_yet_is_said() {
    let w = Writer::new(ISSUES).await;
    let mut page = w.page().await;
    page.input.title = "Round the totals".into();
    w.keep(&page).await;
    let StoryAnswer::Page(kept) = w.ask(StoryRequest::Open { id: page.id }).await else {
        panic!("no page");
    };
    let engine = w.profile.synced().await;
    let desk = Desk::new(drafts(&w.profile.dir), None);
    engine.keep_drafts(desk).await;
    let w = Writer { engine, ..w };

    let answer = w.send(&kept, false).await;

    let why = "If shop/pay is public, everybody can read this story. Create it?";
    assert_eq!(answer, StoryAnswer::NeedsConfirmation(why.into()));
    // The form asks for it.
    let kept = opened(w.ask(StoryRequest::Open { id: page.id }).await);
    assert_eq!(w.send(&kept, false).await, done("Created shop/pay#70."));
}

#[tokio::test]
async fn an_issue_whose_answer_got_lost_stays_in_its_repo_and_is_found() {
    let w = Writer::new(TWO_REPOS).await;
    let mut page = w.page().await;
    page.input.title = "Lost".into();

    let StoryAnswer::Failed(why) = w.send(&page, true).await else {
        panic!("no failure");
    };

    let lost = "GitHub's answer got lost, so it's unclear whether the story was created.";
    assert!(why.starts_with(lost), "{why}");
    let moved = w.in_repo(&page, "shop/web").await;
    let why = "An earlier try may have created this story in shop/pay, so it stays there.";
    assert_eq!(moved, StoryAnswer::Failed(why.into()));
    let StoryAnswer::Failed(why) = w.ask(StoryRequest::Open { id: page.id }).await else {
        panic!("no failure");
    };
    assert!(
        why.starts_with("This story is on its way to GitHub"),
        "{why}"
    );
    let found = w.ask(StoryRequest::LookAgain { id: page.id }).await;
    assert_eq!(found, done("Created shop/pay#70."));
    assert_eq!(w.got().len(), 1);
}

#[tokio::test]
async fn an_issue_gets_the_template_of_its_repo() {
    let folder = tempfile::tempdir().expect("temp dir");
    let text = "---\nlabels: good first issue, tax\n---\n## Why here\n";
    fs::write(folder.path().join("issue.md"), text).expect("should write");
    let path = folder.path().display();
    let settings = format!(
        "{TWO_REPOS}\n\n[[repos]]\npath = \"{path}\"\ngithub = \"Shop/Web\"\n\
         templates = {{ issue = \"issue.md\" }}\n"
    );
    let w = Writer::new(&settings).await;
    let page = w.page().await;
    assert!(!page.input.text.contains("Why here"));

    let page = opened(w.in_repo(&page, "shop/web").await);

    assert_eq!(page.input.text, "## Why here\n");
    assert_eq!(page.notes, [""; 0]);
    let page = opened(w.in_repo(&page, "shop/pay").await);
    assert!(!page.input.text.contains("Why here"));
}

/// The words on the way to throwing one away are about GitHub too.
#[tokio::test]
async fn an_unclear_issue_is_not_said_to_be_in_jira() {
    let w = Writer::new(ISSUES).await;
    let mut page = w.page().await;
    page.input.title = "Lost".into();
    w.send(&page, true).await;
    let drop = StoryRequest::Drop {
        id: page.id,
        seen: None,
        known: None::<KnownDraft>,
        texts: Vec::new(),
    };
    let StoryAnswer::WouldLose { question, .. } = w.ask(drop).await else {
        panic!("no question");
    };
    let why = "GitHub may have this story already.";
    assert!(question.contains(why), "{question}");
}

#[tokio::test]
async fn a_new_issue_can_have_the_longest_title_of_github() {
    let w = Writer::new(ISSUES).await;
    let mut page = w.page().await;
    page.input.title = "x".repeat(257);
    let StoryAnswer::NotSent { why, .. } = w.send(&page, true).await else {
        panic!("sent");
    };
    assert_eq!(why, "The title is too long: GitHub takes 256 characters.");
    page.input.title = "x".repeat(256);
    let answer = w.send(&page, true).await;
    let is_too_long = matches!(&answer, StoryAnswer::NotSent { why, .. } if why.contains("long"));
    assert!(!is_too_long, "{answer:?}");
}

const STAYS: &str = "An earlier try may have created this story in shop/pay, so it stays there.";

/// GitHub's no was clear, so nothing can be there.
#[tokio::test]
async fn a_refused_issue_can_go_to_another_repo() {
    let w = Writer::new(TWO_REPOS).await;
    w.set("pay", json!({"label0": null}));
    let mut page = w.page().await;
    page.input.title = "Round the totals".into();
    page.input.fields = [("labels".to_string(), json!(["tax"]))].into();
    for _ in 0..2 {
        let StoryAnswer::NotSent { why, .. } = w.send(&page, true).await else {
            panic!("it was sent");
        };
        assert!(why.starts_with("shop/pay has no label tax."), "{why}");
        page = w.open(&page).await;
    }

    let page = opened(w.in_repo(&page, "shop/web").await);

    assert_eq!(page.input.project, "shop/web");
    w.send(&page, true).await;
    let repos: Vec<_> = w.got().into_iter().map(|[repo, ..]| repo).collect();
    assert_eq!(repos, ["shop/web"]);
}

/// The clear no is only about the last try.
#[tokio::test]
async fn a_lost_issue_stays_in_its_repo_also_after_a_refusal() {
    let w = Writer::new(TWO_REPOS).await;
    let mut page = w.page().await;
    page.input.title = "Lost".into();
    w.send(&page, true).await;
    // Two minutes later, nothing was found and the next try was refused.
    {
        let mut state = w.engine.lock();
        let account = state.whose.account.clone();
        let entry = state.new_stories.find(page.id, account.as_ref());
        let entry = entry.expect("the draft");
        assert!(entry.draft.has_open_try());
        entry.draft.stage = DraftStage::Refused("No.".into());
    }
    let page = w.open(&page).await;

    let moved = w.in_repo(&page, "shop/web").await;

    assert_eq!(moved, StoryAnswer::Failed(STAYS.into()));
    // Another type is no other place.
    let mut page = page;
    page.input.kind = "Bug".into();
    assert_eq!(opened(w.in_repo(&page, "shop/pay").await).input.kind, "Bug");
}

/// While GitHub is asked about the other repo, another window changes the text to this and
/// sends it. Returns where the drafts are then.
async fn repos_if_sent_meanwhile(text: &str) -> Vec<String> {
    let w = Writer::new(TWO_REPOS).await;
    let mut page = w.page().await;
    page.input.title = "Lost".into();
    w.keep(&page).await;
    let page = w.open(&page).await;
    let engine = w.engine.clone();
    let (id, account) = (page.id, engine.lock().whose.account.clone());
    let draft_now = || {
        let mut state = engine.lock();
        let entry = state.new_stories.find(id, account.as_ref());
        entry.expect("the draft").draft.clone()
    };
    let unsent = draft_now();
    w.send(&page, true).await;
    let mut lost = draft_now();
    lost.stage = DraftStage::Missing;
    if lost.text == text {
        lost.version = unsent.version;
    } else {
        lost.text = text.into();
        lost.version = Uuid::new_v4();
    }
    let has = move |engine: &Engine, draft: &Draft| {
        let mut state = engine.lock();
        let entry = state.new_stories.find(id, account.as_ref());
        entry.expect("the draft").draft = draft.clone();
    };
    has(&engine, &unsent);
    w.profile.both.world.fake.edit(|data| {
        *data = std::mem::take(data).answers("IssueForm", move |_| {
            has(&engine, &lost);
            Reply::graph(
                &json!({"repository": {
                    "nameWithOwner": "shop/web", "viewerPermission": "WRITE",
                    "isArchived": false, "hasIssuesEnabled": true, "isPrivate": true,
                    "issueTypes": null, "assignableUsers": null,
                }}),
                &[],
            )
        });
    });

    let moved = w.in_repo(&page, "shop/web").await;

    assert_eq!(moved, StoryAnswer::Failed(STAYS.into()));
    let state = w.engine.lock();
    let drafts = state.new_stories.open.iter().map(|entry| &entry.draft);
    drafts.map(|draft| draft.project.clone()).collect()
}

#[tokio::test]
async fn an_issue_that_is_sent_meanwhile_stays_in_its_repo() {
    let w = Writer::new(TWO_REPOS).await;
    let text = w.page().await.input.text;
    let one = Box::pin(repos_if_sent_meanwhile(&text)).await;
    assert_eq!(one, ["shop/pay"]);
    // The copy with the text of this window may be the same story.
    let both = Box::pin(repos_if_sent_meanwhile("Some are wrong.")).await;
    assert_eq!(both, ["shop/pay", "shop/pay"]);
}

#[tokio::test]
async fn the_type_stays_if_the_other_repo_has_it() {
    let w = Writer::new(TWO_REPOS).await;
    let types = json!({"nodes": [{"id": "T", "name": "Bug", "isEnabled": true}]});
    w.set("web", json!({"issueTypes": types}));
    let mut page = w.page().await;
    page.input.kind = "Bug".into();

    let page = opened(w.in_repo(&page, "shop/web").await);

    assert_eq!((&*page.input.kind, &*page.form.kind), ("Bug", "Bug"));
    assert_eq!(page.notes, [""; 0]);
}

#[tokio::test]
async fn a_repo_without_issues_is_not_in_the_way() {
    let w = Writer::new(TWO_REPOS).await;
    w.set("pay", json!({"hasIssuesEnabled": false}));
    let page = w.page().await;
    assert_eq!(page.input.project, "shop/web");
    assert_eq!(page.form.projects, ["shop/pay", "shop/web"]);
    let why = "Issues are turned off in shop/pay.";
    assert!(page.form.notes[0].starts_with(why), "{:?}", page.form.notes);
}

#[tokio::test]
async fn an_issue_leaves_a_repo_that_was_archived() {
    let w = Writer::new(TWO_REPOS).await;
    let mut page = w.page().await;
    page.input.title = "Round the totals".into();
    w.keep(&page).await;
    w.set("pay", json!({"isArchived": true}));

    let page = w.open(&page).await;

    assert_eq!(page.form.projects, ["shop/pay", "shop/web"]);
    assert_eq!(page.input.project, "shop/pay");
    let why = "shop/pay is archived, so nobody can create issues in it.";
    assert!(page.notes[0].ends_with(why), "{:?}", page.notes);
    let page = opened(w.in_repo(&page, "shop/web").await);
    assert_eq!(page.input.title, "Round the totals");
    let question = w.send(&page, false).await;
    assert_eq!(question, StoryAnswer::NeedsConfirmation(PUBLIC.into()));
}

/// Issues have no epic, so nobody may read that GitHub didn't take it.
#[tokio::test]
async fn the_epic_of_a_template_is_left_out() {
    let folder = tempfile::tempdir().expect("temp dir");
    let text = "---\nepic: PAY-7\n---\n## Why\n";
    fs::write(folder.path().join("issue.md"), text).expect("should write");
    let path = folder.path().display();
    let settings = format!(
        "{ISSUES}\n\n[[repos]]\npath = \"{path}\"\ngithub = \"shop/pay\"\n\
         templates = {{ issue = \"issue.md\" }}\n"
    );
    let w = Writer::new(&settings).await;
    let mut page = w.page().await;
    assert_eq!(page.input.text, "## Why\n");
    page.input.title = "Round the totals".into();
    assert_eq!(w.send(&page, true).await, done("Created shop/pay#70."));
}

/// The names come with each form.
#[tokio::test]
async fn whoever_goes_is_named_also_after_a_start() {
    let w = Writer::new(TWO_REPOS).await;
    let mut page = w.page().await;
    page.input.fields = [("assignee".to_string(), json!({"accountId": "lena"}))].into();
    w.keep(&page).await;
    let engine = w.profile.synced().await;
    let desk = Desk::new(drafts(&w.profile.dir), None);
    engine.keep_drafts(desk).await;
    let w = Writer { engine, ..w };
    let page = w.open(&page).await;

    let mut page = opened(w.in_repo(&page, "shop/web").await);

    let gone = "Assignee: lena isn't in the list of shop/web, so nobody is picked now.";
    assert_eq!(page.notes, [gone]);
    page.input.fields = [("assignee".to_string(), json!({"accountId": "jonas"}))].into();
    let page = opened(w.in_repo(&page, "shop/pay").await);
    let gone = "Assignee: jonas isn't in the list of shop/pay, so nobody is picked now.";
    assert_eq!(page.notes, [gone]);
}
