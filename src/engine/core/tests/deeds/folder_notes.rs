//! Notes on lines of a work folder, until a pull request shows its changes.

use jiff::{SignedDuration, Timestamp};
use uuid::Uuid;

use super::notes::{note, read, texts};
use super::texts::{kept, restarted, world};
use super::*;
use crate::domain::work::Noted;
use crate::domain::{LineRemark, NotedBranch, NotesOf, ReviewDraft, ReviewKind, TextRef};
use crate::protocol::DraftRequest;

const BRANCH: &str = "PAY-151-limit";

fn folder(w: &World) -> NotesOf {
    NotesOf::Folder(NotedBranch::new(&w.pr().id.repo, BRANCH))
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
        is_lost: false,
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
    pr_is(w, 900, state).await
}

/// GitHub says this about the pull request with this number of the branch.
async fn pr_is(w: &World, number: u32, state: PrState) -> PrId {
    let id = PrId {
        number,
        ..w.pr().id
    };
    let pr = Pr {
        id: id.clone(),
        branch: BRANCH.into(),
        head: Sha("abc".into()),
        state,
        ..w.pr()
    };
    w.tell(|data| {
        data.prs.retain(|known| known.id != pr.id);
        data.prs.push(pr.clone());
    })
    .await;
    id
}

/// The texts of all notes, with the number of their pull request, or 0 for a work folder.
fn everywhere(w: &World) -> Vec<(u32, String)> {
    let all = w.t.now().reviews.clone();
    let notes = all.iter().flat_map(|draft| {
        let number = draft.pr().map_or(0, |id| id.number);
        let notes = draft.lines.iter().chain(&draft.lost);
        notes.map(move |note| (number, note.body.clone()))
    });
    notes.collect()
}

fn at(number: u32, text: &str) -> (u32, String) {
    (number, text.into())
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
        is_lost: false,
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

/// The agent goes on in the folder after that, but a window can still have the old note.
#[tokio::test(start_paused = true)]
async fn a_change_reaches_a_note_that_went_to_a_merged_pull_request() {
    let w = World::new().await;
    let one = write(&w, 5, "One").await;
    let two = write(&w, 9, "Two").await;
    let since = Timestamp::now() + SignedDuration::from_hours(1);
    open_pr(&w, PrState::Merged(since)).await;
    w.t.engine.sync().await;

    let draft = change(&w, Some(&one), Some(&note(5, "Newer"))).await;
    let draft = draft.expect("saves").expect("a draft");
    assert_eq!(bodies(&draft.lines), texts(&["Newer", "Two"]));
    change(&w, Some(&two), None).await.expect("saves");
    assert_eq!(everywhere(&w), [at(900, "Newer")]);

    // A new one is about what came after the merge.
    write(&w, 7, "Three").await;
    assert_eq!(everywhere(&w), [at(900, "Newer"), at(0, "Three")]);
}

#[tokio::test(start_paused = true)]
async fn notes_go_back_to_the_folder_if_their_pull_request_is_closed() {
    let w = World::new().await;
    let one = write(&w, 5, "One").await;
    let id = open_pr(&w, PrState::Open).await;
    w.t.engine.sync().await;
    let two = DraftRequest::Note {
        of: id.clone().into(),
        head: files(),
        was: None,
        now: Some(Box::new(note(7, "Two"))),
        is_lost: false,
    };
    ask(&w, two).await.expect("saves");

    pr_is(&w, 900, PrState::Closed(Timestamp::now())).await;
    w.t.engine.sync().await;
    w.t.engine.saved().await;
    let w = w.after_a_crash().await;
    let draft = read_folder(&w).await.expect("a draft");
    assert_eq!(bodies(&draft.lines), texts(&["One", "Two"]));
    assert_eq!((draft.of, draft.folder), (folder(&w), None));
    assert_eq!(read_pr(&w, &id).await, None);
    // A window with the closed one still finds its note.
    let newer = DraftRequest::Note {
        of: id.into(),
        head: files(),
        was: Some(Box::new(one)),
        now: Some(Box::new(note(5, "Newer"))),
        is_lost: false,
    };
    let answer = ask(&w, newer).await.expect("saves").expect("a draft");
    assert_eq!(answer.of, folder(&w));

    pr_is(&w, 901, PrState::Open).await;
    w.t.engine.sync().await;
    assert_eq!(everywhere(&w), [at(901, "Newer"), at(901, "Two")]);
}

/// With a note from the folder, and without any more.
#[tokio::test(start_paused = true)]
async fn the_text_of_a_review_stays_on_its_closed_pull_request() {
    for has_note in [true, false] {
        let w = World::new().await;
        let one = write(&w, 5, "One").await;
        let id = open_pr(&w, PrState::Open).await;
        w.t.engine.sync().await;
        let was = read_pr(&w, &id).await.expect("a draft");
        let with_text = ReviewDraft {
            body: "Nearly.".into(),
            ..was.clone()
        };
        let text = DraftRequest::Move {
            was: Box::new(was),
            now: Box::new(with_text),
        };
        ask(&w, text).await.expect("saves");
        if !has_note {
            change(&w, Some(&one), None).await.expect("saves");
        }

        pr_is(&w, 900, PrState::Closed(Timestamp::now())).await;
        w.t.engine.sync().await;
        w.t.engine.saved().await;
        let w = w.after_a_crash().await;
        let left = read_pr(&w, &id).await.expect("a text");
        assert_eq!((&*left.body, left.has_notes()), ("Nearly.", false));
        let back = read_folder(&w).await;
        assert_eq!(back.is_some(), has_note, "{back:?}");
        assert!(back.is_none_or(|draft| draft.body.is_empty()));
    }
}

/// Its text is about that pull request, and so are notes that never were on a folder.
#[tokio::test(start_paused = true)]
async fn a_closed_pull_request_keeps_its_own_review() {
    let w = World::new().await;
    let id = open_pr(&w, PrState::Open).await;
    let own = DraftRequest::Note {
        of: id.clone().into(),
        head: files(),
        was: None,
        now: Some(Box::new(note(7, "Own"))),
        is_lost: false,
    };
    ask(&w, own).await.expect("saves");
    w.t.engine.sync().await;
    pr_is(&w, 900, PrState::Closed(Timestamp::now())).await;
    w.t.engine.sync().await;
    assert_eq!(everywhere(&w), [at(900, "Own")]);
}

/// The answer would say otherwise that there is none.
#[tokio::test(start_paused = true)]
async fn a_note_that_moves_while_it_is_saved_is_in_the_answer() {
    let since = Timestamp::now() + SignedDuration::from_hours(1);
    for state in [PrState::Open, PrState::Merged(since)] {
        let w = World::new().await;
        open_pr(&w, state).await;
        let mut moved = 0;
        for line in 20..28 {
            let one = note(line, &format!("Line {line}"));
            let ask = change(&w, None, Some(&one));
            let (answer, ()) = tokio::join!(ask, w.t.engine.sync());
            let draft = answer.expect("saves").expect("a draft");
            moved += usize::from(draft.pr().is_some());
            let mut all = draft.lines.iter().chain(&draft.lost);
            assert!(all.any(|note| note.body == one.body), "{draft:?}");
        }
        assert!(moved > 0, "{state:?}");
    }
}

/// Such as after a change of the settings.
#[tokio::test(start_paused = true)]
async fn another_spelling_of_the_repo_has_the_same_notes() {
    let w = World::new().await;
    write(&w, 5, "One").await;
    let repo = w.pr().id.repo.to_uppercase();
    let json = serde_json::json!({ "repo": repo, "branch": BRANCH });
    let read: NotesOf = serde_json::from_value(json).expect("a place");
    for of in [NotesOf::Folder(NotedBranch::new(&repo, BRANCH)), read] {
        let draft = ask(&w, DraftRequest::Read(of)).await.expect("reads");
        assert!(draft.is_some());
    }
}

#[tokio::test(start_paused = true)]
async fn new_places_from_a_window_with_the_folder_reach_the_notes() {
    let w = World::new().await;
    write(&w, 5, "One").await;
    let was = read_folder(&w).await.expect("a draft");
    let id = open_pr(&w, PrState::Open).await;
    w.t.engine.sync().await;

    let mut now = was.clone();
    now.head = Sha("f22".into());
    now.lines[0].line = 8;
    let moves = DraftRequest::Move {
        was: Box::new(was),
        now: Box::new(now),
    };
    let answer = ask(&w, moves).await.expect("saves");
    assert_eq!(everywhere(&w), [at(900, "One")]);
    assert_eq!(answer, read_pr(&w, &id).await);
}

/// Somebody can always change or delete a note of theirs. The page may show other files than
/// the engine knows it from, or none.
#[tokio::test(start_paused = true)]
async fn a_known_note_can_be_changed_whatever_became_of_its_files() {
    for is_lost in [false, true] {
        let w = World::new().await;
        let (one, two) = (write(&w, 5, "One").await, write(&w, 9, "Two").await);
        let was = read_folder(&w).await.expect("a draft");
        let mut now = was.clone();
        now.head = Sha("f22".into());
        if is_lost {
            now.lost.append(&mut now.lines);
        }
        let moves = DraftRequest::Move {
            was: Box::new(was),
            now: Box::new(now),
        };
        ask(&w, moves).await.expect("saves");

        let newer = change(&w, Some(&one), Some(&note(80, "Newer"))).await;
        let newer = newer.expect("saves").expect("a draft");
        let all = [&newer.lines[..], &newer.lost].concat();
        let expected = LineRemark {
            body: "Newer".into(),
            ..one.clone()
        };
        assert_eq!(all, [expected, two.clone()]);
        assert_eq!(newer.lines.is_empty(), is_lost);
        assert_eq!(newer.head, Sha("f22".into()));

        change(&w, Some(&two), None).await.expect("saves");
        assert_eq!(everywhere(&w), [at(0, "Newer")]);
        // A new one needs the files that the user sees.
        let refused = change(&w, None, Some(&note(7, "Three"))).await;
        let why = refused.expect_err("other files");
        assert!(why.starts_with("The files have changed"), "{why}");
    }
}

/// The branch can be gone by then, so nobody would see it on the folder.
#[tokio::test(start_paused = true)]
async fn a_merged_pull_request_keeps_its_notes() {
    let w = World::new().await;
    let one = write(&w, 5, "One").await;
    open_pr(&w, PrState::Merged(Timestamp::now())).await;
    w.t.engine.sync().await;
    // From now on, the note is newer than the merge.
    let newer = change(&w, Some(&one), Some(&note(5, "Newer"))).await;
    newer.expect("saves").expect("a draft");
    w.t.engine.sync().await;
    assert_eq!(everywhere(&w), [at(900, "Newer")]);
}

/// Those that were closed long ago aren't read any more.
#[tokio::test(start_paused = true)]
async fn notes_go_back_if_their_pull_request_is_gone() {
    let w = World::new().await;
    write(&w, 5, "One").await;
    let id = open_pr(&w, PrState::Open).await;
    w.t.engine.sync().await;
    assert_eq!(everywhere(&w), [at(900, "One")]);

    let long_ago = Timestamp::now() - SignedDuration::from_hours(30 * 24);
    pr_is(&w, 900, PrState::Closed(long_ago)).await;
    w.t.engine.sync().await;
    assert!(w.t.now().prs.iter().all(|pr| pr.id != id));
    assert_eq!(everywhere(&w), [at(0, "One")]);
}

/// After a logout, no repo is known any more. That says nothing about the pull requests.
#[tokio::test(start_paused = true)]
async fn notes_stay_if_nobody_has_read_the_pull_requests_of_the_repo() {
    let w = World::new().await;
    write(&w, 5, "One").await;
    let id = open_pr(&w, PrState::Open).await;
    w.t.engine.sync().await;

    let on_folder = folder(&w);
    let mut state = w.t.engine.lock();
    state.github.data.prs.retain(|pr| pr.id != id);
    let read = state.github.data.repos.clone();
    let mut unread = read.clone();
    for repo in &mut unread {
        repo.knows_prs = false;
    }
    for (repos, of) in [
        (unread, NotesOf::Pr(id.clone())),
        (Vec::new(), NotesOf::Pr(id)),
        (read, on_folder),
    ] {
        state.github.data.repos = repos;
        state.move_folder_notes();
        assert_eq!(state.reviews.all()[0].of, of);
    }
}

/// A note went from the folder to a pull request, and stands on its newest commit there.
async fn on_a_pull_request(change: impl Fn(&mut ReviewDraft)) -> (World, Deed, LineRemark) {
    let w = world().await;
    write(&w, 5, "One").await;
    let id = open_pr(&w, PrState::Open).await;
    w.t.engine.sync().await;
    let was = read_pr(&w, &id).await.expect("a draft");
    let mut now = was.clone();
    now.head = Sha("abc".into());
    change(&mut now);
    let one = now.lines.iter().chain(&now.lost).next().expect("a note");
    let one = one.clone();
    let deed = Deed::Review {
        pr: id,
        head: now.head.clone(),
        verdict: ReviewKind::Comment,
        body: "Text".into(),
        lines: now.lines.clone(),
    };
    let moves = DraftRequest::Move {
        was: Box::new(was),
        now: Box::new(now),
    };
    ask(&w, moves).await.expect("saves");
    (w, deed, one)
}

async fn close_pr(w: &World) {
    pr_is(w, 900, PrState::Closed(Timestamp::now())).await;
    w.t.engine.sync().await;
    assert_eq!(everywhere(w), [at(0, "One")]);
}

/// The answer to the review got lost, and the pull request was closed before anybody knew.
#[tokio::test(start_paused = true)]
async fn a_note_that_github_has_leaves_the_folder_too() {
    let (w, deed, _) = on_a_pull_request(|_| {}).await;
    w.hands.answer(Err(lost()));
    let errand = Errand {
        text: Some(Uuid::from_u128(7).into()),
        ..deed.into()
    };
    w.agree_to(1, &errand).await;
    close_pr(&w).await;

    let doubt = w.t.now().doubts[0].clone();
    w.t.engine.settle(&doubt.id, doubt.at, true).await;

    assert_eq!(everywhere(&w), []);
    w.t.engine.saved().await;
    assert_eq!(everywhere(&restarted(w).await), []);
}

/// Also if the engine ends before the note has left the folder.
#[tokio::test(start_paused = true)]
async fn a_note_in_a_kept_text_leaves_the_folder_too() {
    let (w, deed, one) = on_a_pull_request(|draft| draft.lost.append(&mut draft.lines)).await;
    close_pr(&w).await;
    w.t.engine.saved().await;
    run_sql(&w.t, "CREATE TABLE before AS SELECT * FROM folder_notes");

    let keep = DraftRequest::KeepText {
        text: TextRef {
            notes: vec![one],
            ..Uuid::from_u128(7).into()
        },
        me: Some(w.login()),
        deed: Box::new(deed),
    };
    ask(&w, keep).await.expect("kept");
    assert_eq!(everywhere(&w), []);

    w.t.engine.saved().await;
    run_sql(&w.t, "INSERT INTO folder_notes SELECT * FROM before");
    let w = restarted(w).await;
    assert_eq!(kept(&w).len(), 1);
    assert_eq!(everywhere(&w), []);
}

/// The pull request was closed while the agent got it.
#[tokio::test(start_paused = true)]
async fn a_note_that_an_agent_has_leaves_the_folder_too() {
    let (w, _, one) = on_a_pull_request(|_| {}).await;
    close_pr(&w).await;
    assert!(w.t.engine.drop_notes(&[one]).await);
    assert_eq!(everywhere(&w), []);
}

/// Two windows have a note without a line open. The other one changes or deletes it first.
#[tokio::test(start_paused = true)]
async fn a_note_without_a_line_gets_none_from_another_window() {
    for other in [Some("One. B"), None] {
        let w = World::new().await;
        let one = write(&w, 5, "One").await;
        let was = read_folder(&w).await.expect("a draft");
        let mut now = was.clone();
        now.lost.append(&mut now.lines);
        let (was, now) = (Box::new(was), Box::new(now));
        let moved = ask(&w, DraftRequest::Move { was, now }).await;
        moved.expect("saves");
        let with = |body: &str| LineRemark {
            body: body.into(),
            ..one.clone()
        };
        let save = |now: Option<LineRemark>| DraftRequest::Note {
            of: folder(&w),
            // The files can have changed too, which says nothing about a note without a line.
            head: Sha("later".into()),
            was: Some(Box::new(one.clone())),
            now: now.map(Box::new),
            is_lost: true,
        };
        ask(&w, save(other.map(with))).await.expect("saves");
        if other.is_some() {
            // This window has nothing of its own, so nothing of the other one's is doubled.
            assert!(ask(&w, save(Some(with("One")))).await.is_err());
        }

        let kept = ask(&w, save(Some(with("One. A")))).await.expect("saves");
        let kept = kept.expect("a draft");
        assert_eq!(kept.lines, []);
        let both: Vec<_> = other.into_iter().chain(["One. A"]).collect();
        assert_eq!(bodies(&kept.lost), both);
        // The same once more, such as after an answer that got lost.
        let again = ask(&w, save(Some(with("One. A")))).await.expect("saves");
        assert_eq!(bodies(&again.expect("a draft").lost), both);
    }
}
