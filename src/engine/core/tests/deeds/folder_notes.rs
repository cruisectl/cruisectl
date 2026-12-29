//! Notes on lines of a work folder, until a pull request shows its changes.

use jiff::{SignedDuration, Timestamp};
use uuid::Uuid;

use super::notes::{note, read, texts};
use super::*;
use crate::domain::work::Noted;
use crate::domain::{LineRemark, NotedBranch, NotesOf, ReviewDraft};
use crate::protocol::DraftRequest;

const BRANCH: &str = "PAY-151-limit";

fn folder(w: &World) -> NotesOf {
    NotesOf::Folder(NotedBranch {
        repo: w.pr().id.repo,
        branch: BRANCH.into(),
    })
}

/// What stands for the files in the folder.
fn files() -> Sha {
    Sha("f11e5".into())
}

async fn ask(w: &World, request: DraftRequest) -> Result<Option<ReviewDraft>, String> {
    let answer = w.t.engine.draft(request).await?;
    Ok(answer.map(|draft| *draft))
}

async fn change(
    w: &World,
    was: Option<&LineRemark>,
    now: Option<&LineRemark>,
) -> Result<Option<ReviewDraft>, String> {
    let request = DraftRequest::Note {
        of: folder(w),
        head: files(),
        was: was.cloned().map(Box::new),
        now: now.cloned().map(Box::new),
    };
    ask(w, request).await
}

async fn write(w: &World, line: u32, body: &str) -> LineRemark {
    let draft = change(w, None, Some(&note(line, body))).await;
    let draft = draft.expect("saves").expect("a draft");
    draft.lines.last().expect("the new one").clone()
}

async fn read_folder(w: &World) -> Option<ReviewDraft> {
    let answer = ask(w, DraftRequest::Read(folder(w))).await;
    answer.expect("reads")
}

fn bodies(notes: &[LineRemark]) -> Vec<String> {
    notes.iter().map(|note| note.body.clone()).collect()
}

/// GitHub has a pull request of this branch from now on. Returns its ID.
async fn open_pr(w: &World, state: PrState) -> PrId {
    let id = PrId {
        number: 900,
        ..w.pr().id
    };
    let pr = Pr {
        id: id.clone(),
        branch: BRANCH.into(),
        head: Sha("abc".into()),
        state,
        ..w.pr()
    };
    w.tell(|data| data.prs.push(pr.clone())).await;
    id
}

async fn read_pr(w: &World, id: &PrId) -> Option<ReviewDraft> {
    let answer = ask(w, DraftRequest::Read(id.clone().into())).await;
    answer.expect("reads")
}

#[tokio::test(start_paused = true)]
async fn notes_on_a_folder_stay_on_this_computer() {
    let w = World::new().await;
    assert_eq!(read_folder(&w).await, None);
    let first = write(&w, 5, "One").await;
    let second = write(&w, 9, "Two").await;

    let w = w.after_a_crash().await;
    let draft = read_folder(&w).await.expect("a draft");
    assert_eq!(draft.lines, [first.clone(), second.clone()]);
    assert_eq!((draft.of, draft.head), (folder(&w), files()));
    // Those on pull requests have nothing to do with them.
    assert_eq!(read(&w).await, None);

    for note in [first, second] {
        change(&w, Some(&note), None).await.expect("saves");
    }
    assert_eq!(read_folder(&w.after_a_crash().await).await, None);
}

#[tokio::test(start_paused = true)]
async fn notes_that_cannot_be_saved_are_not_called_kept() {
    let w = World::new().await;
    run_sql(&w.t, "ALTER TABLE folder_notes RENAME TO away");
    let answer = change(&w, None, Some(&note(5, "One"))).await;
    assert!(answer.is_err(), "{answer:?}");
}

#[tokio::test(start_paused = true)]
async fn they_go_on_to_the_pull_request_of_their_branch() {
    let w = World::new().await;
    let one = write(&w, 5, "One").await;
    let id = open_pr(&w, PrState::Open).await;
    w.t.engine.sync().await;
    w.t.engine.saved().await;

    let here = w.t.now().reviews.clone();
    assert_eq!(here.len(), 1, "{here:?}");
    let w = w.after_a_crash().await;
    let draft = read_pr(&w, &id).await.expect("a draft");
    assert_eq!(draft.lines, [one]);
    // The lines are looked for in the changes of the pull request, as after new commits.
    assert_eq!((draft.of.clone(), draft.head.clone()), (id.into(), files()));
    // A window that still shows the folder finds them too.
    assert_eq!(read_folder(&w).await, Some(draft));
    assert_eq!(w.t.now().reviews.len(), 1);
}

/// The pull request came while the engine was off, or it ended before the notes had moved.
#[tokio::test(start_paused = true)]
async fn they_go_on_without_an_answer_of_github() {
    let w = World::new().await;
    write(&w, 5, "One").await;
    w.t.engine.saved().await;
    run_sql(&w.t, "CREATE TABLE before AS SELECT * FROM folder_notes");
    let id = open_pr(&w, PrState::Open).await;
    w.t.engine.sync().await;
    w.t.engine.saved().await;
    run_sql(&w.t, "DELETE FROM review_drafts");
    run_sql(&w.t, "INSERT INTO folder_notes SELECT * FROM before");

    let engine = w.next_engine();

    let answer = engine.draft(DraftRequest::Read(id.into())).await;
    let draft = answer.expect("reads").expect("a draft");
    assert_eq!(bodies(&draft.lines), texts(&["One"]));
}

#[tokio::test(start_paused = true)]
async fn they_never_replace_those_on_the_pull_request() {
    let w = World::new().await;
    write(&w, 5, "On the folder").await;
    let id = open_pr(&w, PrState::Open).await;
    // The user is faster on GitHub than the engine.
    let request = DraftRequest::Note {
        of: id.clone().into(),
        head: Sha("abc".into()),
        was: None,
        now: Some(Box::new(note(7, "On the pull request"))),
    };
    ask(&w, request).await.expect("saves");
    w.t.engine.sync().await;

    let draft = read_pr(&w, &id).await.expect("a draft");
    assert_eq!(draft.head, Sha("abc".into()));
    assert_eq!(bodies(&draft.lines), texts(&["On the pull request"]));
    // Its line has another number there, so the user decides what becomes of it.
    assert_eq!(bodies(&draft.lost), texts(&["On the folder"]));
}

#[tokio::test(start_paused = true)]
async fn a_window_with_the_folder_writes_on_the_pull_request() {
    let w = World::new().await;
    let one = write(&w, 5, "One").await;
    let id = open_pr(&w, PrState::Open).await;
    w.t.engine.sync().await;

    write(&w, 9, "Two").await;
    let newer = note(5, "Newer");
    change(&w, Some(&one), Some(&newer)).await.expect("saves");
    let draft = read_pr(&w, &id).await.expect("a draft");
    assert_eq!(bodies(&draft.lines), texts(&["Newer", "Two"]));

    let notes = draft.lines.iter().map(|note| Noted {
        note: note.clone(),
        commit: None,
        may_not_fit: false,
        is_wanted: false,
    });
    let give = DraftRequest::Give {
        of: folder(&w),
        session: Uuid::from_u128(4),
        notes: notes.collect(),
    };
    let draft = ask(&w, give).await.expect("saves").expect("a draft");
    assert_eq!((draft.lines.len(), draft.given.len()), (0, 2));
    for given in draft.given {
        let forget = DraftRequest::Forget {
            of: folder(&w),
            note: given.note.id,
        };
        ask(&w, forget).await.expect("saves");
    }
    assert_eq!(read_pr(&w, &id).await, None);
}

/// Nobody has to look at the moment in which it is open.
#[tokio::test(start_paused = true)]
async fn they_go_on_to_a_pull_request_that_was_merged_since() {
    let hours = SignedDuration::from_hours(1);
    for (state, moves) in [
        (PrState::Merged(Timestamp::now() + hours), true),
        (PrState::Merged(Timestamp::now() - hours), false),
        (PrState::Closed(Timestamp::now() + hours), false),
    ] {
        let w = World::new().await;
        write(&w, 5, "One").await;
        let id = open_pr(&w, state).await;
        w.t.engine.sync().await;
        assert_eq!(read_pr(&w, &id).await.is_some(), moves, "{state:?}");
        assert_eq!(read_folder(&w).await.is_none(), moves, "{state:?}");
    }
}
