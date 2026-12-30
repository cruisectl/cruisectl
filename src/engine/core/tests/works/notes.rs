//! Notes on lines that go to the agent of a work instead of GitHub.

use uuid::Uuid;

use super::*;
use crate::domain::samples::review_draft;
use crate::domain::work::{MOST_NOTED, Need, Noted, Open, Step};
use crate::domain::{LineRemark, NotedBranch, NotesOf, PrId, Sha};
use crate::protocol::DraftRequest;

const CHANGED: &str = "Your notes have changed since, so the agent got nothing. Press Ctrl+s to \
    see them as they are now.";

fn head(office: &Office) -> Sha {
    let work = &office.works()[0];
    office.world.truth().remote[&work.branch].sha.clone()
}

/// The work is clean, and the user has written these notes on its pull request.
async fn with_notes(bodies: &[&str]) -> (Office, WorkId, Vec<LineRemark>) {
    let office = Office::open(Plan::default()).await;
    let id = office.begin().await;
    office.until_phase(Phase::Clean).await;
    let mut notes = Vec::new();
    for (line, body) in (1..).zip(bodies) {
        notes = write(&office, line, body).await;
    }
    (office, id, notes)
}

fn pr(office: &Office) -> PrId {
    office.works()[0].pr.clone().expect("a pull request")
}

async fn write(office: &Office, line: u32, body: &str) -> Vec<LineRemark> {
    let note = LineRemark {
        id: Uuid::nil(),
        line,
        body: body.into(),
        ..review_draft().lines[0].clone()
    };
    change(office, None, Some(note)).await
}

async fn change(
    office: &Office,
    was: Option<LineRemark>,
    now: Option<LineRemark>,
) -> Vec<LineRemark> {
    let request = DraftRequest::Note {
        of: pr(office).into(),
        head: head(office),
        was: was.map(Box::new),
        now: now.map(Box::new),
        is_lost: false,
    };
    let draft = office.t.engine.draft(request).await.expect("saves");
    draft.map_or_else(Vec::new, |draft| draft.lines)
}

async fn left(office: &Office) -> Vec<String> {
    let request = DraftRequest::Read(pr(office).into());
    let draft = office.t.engine.draft(request).await.expect("reads");
    let notes = draft.into_iter().flat_map(|draft| {
        let draft = *draft;
        draft.lines.into_iter().chain(draft.lost)
    });
    notes.map(|note| note.body).collect()
}

fn sends(office: &Office, text: &str, notes: &[LineRemark]) -> UserWish {
    let notes = notes.iter().map(|note| Noted {
        is_wanted: false,
        note: note.clone(),
        commit: Some(head(office)),
        may_not_fit: false,
    });
    UserWish::SendNotes {
        text: text.into(),
        notes: notes.collect(),
    }
}

/// What the agent of a work that is paused has still to do, in the words of the user.
fn orders(office: &Office) -> Vec<String> {
    let left = office.works()[0].left.clone().unwrap_or_default();
    let orders = left.orders.into_iter().filter_map(|open| match open {
        Open::Noted { note, .. } => Some(note.note.body),
        Open::Wish { text, .. } => Some(text),
        _ => None,
    });
    orders.collect()
}

#[tokio::test(start_paused = true)]
async fn notes_leave_the_list_once_the_agent_has_them() {
    let (office, id, notes) = with_notes(&["One", "Two", "Three"]).await;

    let outcome = office
        .tell(id, sends(&office, "Also this", &notes[..2]))
        .await;

    assert_eq!(outcome, done("The agent has your 2 notes now."));
    assert_eq!(office.tell(id, UserWish::Pause).await, done(""));
    assert_eq!(orders(&office), ["Also this", "One", "Two"]);
    assert_eq!(left(&office).await, ["Three"]);
    let shown = office.t.now().reviews.clone();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].lines.len(), 1);

    assert_eq!(office.tell(id, UserWish::Go).await, done(""));
    // This agent says nothing about them, so the user decides. That needs no reason.
    let held = office.until_held().await.hold;
    let Some(Hold::Needs(Need::NotesRefused(points))) = held else {
        panic!("{held:?}");
    };
    assert_eq!(points.len(), 2);
    for point in points {
        let leave = Some(String::new());
        let point = Box::new(point);
        let wish = UserWish::Decide { point, leave };
        assert_eq!(office.tell(id, wish).await, done(""));
    }
    office.until_phase(Phase::Clean).await;
    let outcome = office.tell(id, sends(&office, "", &notes[2..])).await;
    assert_eq!(outcome, done("The agent has your note now."));
    assert_eq!(left(&office).await, [""; 0]);
}

/// Also those without a line belong to the user until the agent has them.
#[tokio::test(start_paused = true)]
async fn a_note_without_a_line_goes_too() {
    let (office, id, notes) = with_notes(&["One"]).await;
    let request = DraftRequest::Read(pr(&office).into());
    let was = office.t.engine.draft(request).await.expect("reads");
    let was = was.expect("a draft");
    let mut now = was.clone();
    now.lost.append(&mut now.lines);
    let moved = office.t.engine.draft(DraftRequest::Move { was, now }).await;
    moved.expect("saves");

    let mut wish = sends(&office, "", &notes);
    let UserWish::SendNotes { notes, .. } = &mut wish else {
        panic!("no notes");
    };
    (notes[0].commit, notes[0].may_not_fit) = (None, true);
    let outcome = office.tell(id, wish).await;

    // The user has seen the doubt, so nothing about it is new.
    assert_eq!(outcome, done("The agent has your note now."));
    assert_eq!(left(&office).await, [""; 0]);
}

/// The notes stand under the branch then, since there is no pull request.
#[tokio::test(start_paused = true)]
async fn notes_on_the_files_go_to_the_agent_too() {
    let office = Office::open(Plan::default()).await;
    let id = office.begin().await;
    let work = office
        .until_work("tested", |work| work.phase == Phase::Doing(Step::Test))
        .await;
    assert_eq!(work.pr, None);
    let of = NotesOf::Folder(NotedBranch::new(&work.repo, &work.branch));
    let files = Sha::of_files("9f8e");
    let request = DraftRequest::Note {
        of: of.clone(),
        head: files.clone(),
        was: None,
        now: Some(Box::new(LineRemark {
            id: Uuid::nil(),
            body: "One".into(),
            ..review_draft().lines[0].clone()
        })),
        is_lost: false,
    };
    let draft = office.t.engine.draft(request).await.expect("saves");
    let kept = draft.expect("a draft").lines;
    let sends = |body: &str| UserWish::SendNotes {
        text: String::new(),
        notes: vec![Noted {
            is_wanted: false,
            note: LineRemark {
                body: body.into(),
                ..kept[0].clone()
            },
            commit: Some(files.clone()),
            may_not_fit: false,
        }],
    };

    assert_eq!(office.tell(id, UserWish::Pause).await, done(""));
    assert_eq!(office.tell(id, sends("Other")).await, failed(CHANGED));
    let outcome = office.tell(id, sends("One")).await;
    assert_eq!(outcome, done("The agent has your note now."));
    let read = office.t.engine.draft(DraftRequest::Read(of)).await;
    assert_eq!(read.expect("reads"), None);
    assert_eq!(office.tell(id, UserWish::Pause).await, done(""));
    assert_eq!(orders(&office), ["One"]);
}

/// Another window can have changed or deleted one.
#[tokio::test(start_paused = true)]
async fn the_agent_gets_only_notes_as_they_are_now() {
    let (office, id, notes) = with_notes(&["One", "Two"]).await;
    let other = LineRemark {
        body: "Another".into(),
        ..notes[0].clone()
    };
    change(&office, Some(notes[0].clone()), Some(other)).await;
    let before = office.works();

    let outcome = office.tell(id, sends(&office, "Also this", &notes)).await;

    assert_eq!(outcome, failed(CHANGED));
    assert_eq!(office.works(), before);
    assert_eq!(left(&office).await, ["Another", "Two"]);

    change(&office, Some(notes[1].clone()), None).await;
    let outcome = office.tell(id, sends(&office, "", &notes[1..])).await;
    assert_eq!(outcome, failed(CHANGED));
}

/// The engine has ended after the work was saved, but before the list was.
#[tokio::test(start_paused = true)]
async fn a_note_that_the_agent_has_only_leaves_the_list() {
    let (office, id, notes) = with_notes(&["One"]).await;
    let sent = office.tell(id, sends(&office, "", &notes)).await;
    assert_eq!(sent, done("The agent has your note now."));
    assert_eq!(office.tell(id, UserWish::Pause).await, done(""));
    let back = Some(notes[0].clone());
    assert_eq!(change(&office, back.clone(), back).await, notes);

    let again = office.tell(id, sends(&office, "", &notes)).await;

    assert_eq!(again, done("The agent has your note now."));
    assert_eq!(orders(&office), ["One"]);
    assert_eq!(office.works()[0].hold, Some(Hold::Paused));
    assert_eq!(left(&office).await, [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn notes_stay_if_the_agent_can_not_get_them() {
    let (office, id, notes) = with_notes(&["One"]).await;
    assert_eq!(office.tell(id, UserWish::TakeOver).await, done(""));
    let outcome = office.tell(id, sends(&office, "", &notes)).await;
    let text = "That isn't possible at this point, so nothing was changed. Look at the work again.";
    assert_eq!(outcome, failed(text));
    assert_eq!(left(&office).await, ["One"]);

    let nobody = office
        .tell(WorkId(Uuid::nil()), sends(&office, "", &notes))
        .await;
    assert_eq!(nobody, failed("This work isn't there any more."));
    assert_eq!(left(&office).await, ["One"]);
}

#[tokio::test(start_paused = true)]
async fn too_many_notes_at_once_are_refused() {
    let bodies = vec!["More"; MOST_NOTED + 1];
    let (office, id, notes) = with_notes(&bodies).await;
    let outcome = office.tell(id, sends(&office, "", &notes)).await;
    let text = "The agent can have 30 notes at once. Leave some out and send them later.";
    assert_eq!(outcome, failed(text));
    assert_eq!(left(&office).await.len(), MOST_NOTED + 1);

    let long = LineRemark {
        body: "x".repeat(40_001),
        ..notes[0].clone()
    };
    change(&office, Some(notes[0].clone()), Some(long.clone())).await;
    let outcome = office.tell(id, sends(&office, "", &[long])).await;
    let text = "The agent can have 40,000 characters of notes at once. Leave some out or make \
        them shorter.";
    assert_eq!(outcome, failed(text));
}

/// A question that came up since must not be answered unread.
#[tokio::test(start_paused = true)]
async fn notes_do_not_answer_a_question_that_nobody_has_read() {
    let (office, id, notes) = with_notes(&["One"]).await;
    let seen = office.works()[0].since;
    sleep(Duration::from_secs(2)).await;
    assert_eq!(office.tell(id, UserWish::Pause).await, done(""));
    let late = office
        .tell_about(id, seen, sends(&office, "", &notes))
        .await;
    assert!(
        matches!(&late, Failed(why) if why.contains("has moved on")),
        "{late:?}"
    );
    assert_eq!(left(&office).await, ["One"]);
}

/// The agent has them, so the user must not send them again after a restart.
#[tokio::test(start_paused = true)]
async fn the_user_hears_that_the_list_of_notes_is_not_saved() {
    let (office, id, notes) = with_notes(&["One"]).await;
    let other = rusqlite::Connection::open(database(&office.t.dir)).expect("open");
    let sql = "CREATE TRIGGER kept BEFORE DELETE ON review_drafts
        BEGIN SELECT RAISE(ABORT, 'no'); END";
    other.execute_batch(sql).expect("damage");

    let outcome = office.tell(id, sends(&office, "", &notes)).await;

    let text = "The agent has your note now. That isn't saved in your list of notes yet, so they \
        can be there again after a restart.";
    assert_eq!(outcome, done(text));
}

/// Everybody who looks at the changes sees at once that the note is gone.
#[tokio::test(start_paused = true)]
async fn a_given_note_is_gone_from_every_window() {
    let (office, id, notes) = with_notes(&["One"]).await;
    assert_eq!(office.t.now().reviews.len(), 1);
    office.tell(id, sends(&office, "", &notes)).await;
    assert_eq!(office.t.now().reviews, []);
}

/// The agent has pushed, and the page of the user doesn't know that yet.
#[tokio::test(start_paused = true)]
async fn the_user_hears_that_a_note_is_about_an_older_commit() {
    let (office, id, notes) = with_notes(&["One", "Two"]).await;
    let mut wish = sends(&office, "", &notes);
    let UserWish::SendNotes { notes, .. } = &mut wish else {
        panic!("no notes");
    };
    notes[0].commit = Some(Sha("0ld".into()));

    let outcome = office.tell(id, wish).await;

    let text = "The agent has your 2 notes now. The code has changed since you looked, so it checks \
        first whether everything still fits.";
    assert_eq!(outcome, done(text));
}
