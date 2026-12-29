//! Where the user settles what a work can't go on without: a check that an agent has
//! weakened, a finding about which two agents disagree, or one about the title or the
//! description, for which no agent has found better words, a note of theirs that an agent hasn't
//! done, or a file in which a merge may lack something of the main branch. It shows one after
//! the other.

mod losses;
pub(in crate::ui) mod words;

use std::cell::Cell;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;

use self::losses::{is_whole, of_loss};
use self::words::{
    Agents, Text, is_answered, last_words, of_change, of_note, of_point, of_wrong_words,
};
use super::fields::Fields;
use super::start::page::{LEAST_INSIDE, Page, hint};
use super::{Form, FormStep};
use crate::domain::Sha;
use crate::domain::pr_text::fits_as_reason;
use crate::domain::weakened::WeakChange;
use crate::domain::work::{
    AskedLoss, AskedPoint, Dispute, Hold, LossNow, LostFile, LostSeal, Need, Open, RefusedNote,
    ToSettle, Unsettled, UserWish, WeakId, WorkId, WorkPage, WorkRequest, WorkView,
};
use crate::domain::{Content, Subject};
use crate::ui::app::hints::{Hint, end_of};
use crate::ui::hits::Target;
use crate::ui::screens::View;
use crate::ui::text::clean;

/// For the reason, with a row above it that says who reads it, and an empty one.
const ROWS_OF_REASON: u16 = 4;
/// The name of the only field.
const REASON: &str = "Reason";
const SEND: &str = "Send";
/// For the title, the problem, the keys and an empty one.
const FIXED_ROWS: u16 = 4;
const PUBLIC: &str = "Others can read your reason in the pull request.";

const NOT_ALL: &str = "Not all of it is shown here. What you decide counts for the rest too.";

const NOT_HERE: &str = "Wait until all of it is here.";
const NOT_READ: &str = "Read it to the end first.";
const EMPTY: &str = "Write why this is fine.";
const TOO_LONG: &str = "The pull request shows at most 300 characters of it. Make it shorter.";
const HAS_REASON: &str = "Your reason is for this one. Send it or delete it first.";
const LOST: &str = "Nobody knows what it was. Run cruisectl stop, then start cruisectl again.";
const NO_WORDS: &str = "No agent can fix what nobody can read. Leave it for a reason.";
const OTHER: &str = "The question is another one now.";
const AGAIN: &str = "This is asked again.";
const CHANGED: &str = "Something else is shown now. Read it before you send your reason.";
/// They stay while the user types, who may not look up at once.
const NEWS: [&str; 3] = [OTHER, AGAIN, CHANGED];
const SETTLED: &str = "This isn't asked any more, so there is nothing left to answer.";
const OTHERS_LEFT: &str = "This one isn't asked any more. Close the page to answer the others.";
const SETTLED_WITH_REASON: &str =
    "This isn't asked any more. Ctrl+e opens your reason in an editor, to copy it.";

const SURE_UNDO: &str = "Have it undone? The agent starts with that.";
const SURE_UNDO_ALL: &str = "Have all of them undone? The agent starts with that.";
const SURE_FIX: &str = "Have it fixed? The agent starts once all points are decided.";
const SURE_PUT_BACK: &str = "Have it put back? The agent starts with that.";
const SURE_PUT_BACK_LATER: &str = "Have it put back? The agent starts once all files are decided.";
const SURE_FINE: &str = "Commit the merge with this file as it is?";
const SURE_FINE_UNSEEN: &str = "Not all of it is shown here. Commit it as it is all the same?";
const SURE_WITHOUT: &str = "Commit the merge without this file?";
const SURE_WITHOUT_UNSEEN: &str =
    "Not all of it is shown here. Commit without the file all the same?";
/// While other files are asked too.
const SURE_LATER: &str = "Leave this file as it is? Nothing starts before all files are decided.";
const SURE_LATER_UNSEEN: &str =
    "Not all is shown. Leave it as it is? Nothing starts before all are decided.";
const SURE_WITHOUT_LATER: &str =
    "Leave this file out? Nothing starts before all files are decided.";
const SURE_WITHOUT_LATER_UNSEEN: &str =
    "Not all is shown. Leave the file out? Nothing starts before all are decided.";
/// If an agent puts others back.
const SURE_NEXT: &str = "Leave this file as it is? Then the agent starts and puts back the others.";
const SURE_NEXT_UNSEEN: &str =
    "Not all is shown. Leave it as it is? Then the agent puts back the others.";
const SURE_WITHOUT_NEXT: &str =
    "Leave this file out? Then the agent starts and puts back the others.";
const SURE_WITHOUT_NEXT_UNSEEN: &str =
    "Not all is shown. Leave the file out? Then the agent puts back the others.";
const SURE_GO: &str = "Run the tests and commit the merge? What is still missing is asked again.";
const SURE_GO_NEXT: &str =
    "Go on? The agent starts and puts back the others. The rest is compared again.";
const NOTHING_MISSING: &str = "This isn't missing any more, so just go on.";
const FILE_CHANGED: &str = "The file is another one now. Look at it again.";
const SURE_DO: &str = "Have it done all the same? The agent starts once all notes are decided.";
const SURE_LEAVE: &str = "Leave it as it is? Nobody does it then.";
const SURE_LEAVE_LAST: &str = "Leave it as it is? The agent then starts with what you still want.";
const SURE_CORRECTED: &str = "Is all of it corrected on GitHub? The reviewer looks once more.";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Point {
    Check(WeakId),
    Dispute(Open),
    /// About the title or the description.
    Words(Open),
    /// A note of the user.
    Note(Open),
    Loss(LostFile),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Read,
    /// The user writes why it can stay as it is.
    Reason,
    /// The user has to say yes before an agent starts, or before it goes on without a note.
    Sure(Way),
}

/// What the user is about to say yes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// It gets done, undone or looked at once more.
    Act,
    Leave,
}

/// What follows the last answer about the notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Then {
    GoesOn,
    /// It has something to do, which costs money.
    AgentStarts,
}

impl Then {
    fn of(work: &WorkView) -> Self {
        if work.has_orders_after_notes() {
            Self::AgentStarts
        } else {
            Self::GoesOn
        }
    }
}

/// An answer that is on its way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sent {
    /// About the point in front.
    One,
    /// It settles all of them.
    All,
}

/// What is known about the point in front of the user.
enum Known<'a> {
    NotYet,
    Lost,
    Change(&'a WeakChange),
    Dispute(&'a AskedPoint, &'a Dispute),
    Note(&'a RefusedNote),
    Loss(&'a AskedLoss),
}

/// What is known about a merge that may lack something.
#[derive(Debug, Default)]
struct AskedMerge {
    /// The commit of the main branch that it brings in.
    main: Option<Sha>,
    /// The user has had something of another file put back.
    puts_back: bool,
}

#[derive(Debug)]
struct SettleForm {
    work: WorkId,
    /// Its name, which is safe to show.
    story: String,
    /// The program that wrote the code, and what it said last.
    writer: Option<String>,
    said: String,
    /// Since when the work asks this. The engine refuses an answer to another question.
    seen: Timestamp,
    /// All that the question names. Never empty.
    points: Vec<Point>,
    current: usize,
    /// Those that were answered here. A piece of news can still be from before that.
    answered: Vec<Point>,
    then: Then,
    stage: Stage,
    /// Nobody asks this any more.
    is_over: bool,
    asked: Option<ToSettle>,
    folder: Option<String>,
    merge: AskedMerge,
    /// What there is to read about the current point.
    texts: Vec<Text>,
    /// Which content of the file that is. Not all of a change can be seen in the texts.
    seal: Option<LostSeal>,
    /// The first visible row of it, and the last one that can be the first.
    top: Cell<usize>,
    last_top: Cell<usize>,
    /// How many rows of it are visible.
    room: Cell<usize>,
    /// Whether its end was on the screen.
    is_read: Cell<bool>,
    /// The user has to see it before their next key.
    is_new: bool,
    /// Only the reason, and the row that sends it.
    reason: Fields,
    problem: Option<&'static str>,
    /// While an answer is on its way, the work changes because of that.
    sent: Option<Sent>,
    /// The work can still change because of the last answer.
    is_answered: bool,
}

/// `story` is its name, and it is safe to show. `None` if the work asks nothing like this.
pub fn open(work: &WorkView, story: &str) -> Option<Box<dyn Form>> {
    let points = points(work);
    if points.is_empty() {
        return None;
    }
    let mut form = SettleForm {
        work: work.id,
        story: story.into(),
        writer: None,
        said: String::new(),
        seen: work.since,
        points,
        current: 0,
        answered: Vec::new(),
        then: Then::of(work),
        stage: Stage::Read,
        is_over: false,
        asked: None,
        folder: None,
        merge: AskedMerge::default(),
        texts: Vec::new(),
        seal: None,
        top: Cell::default(),
        last_top: Cell::default(),
        room: Cell::new(1),
        is_read: Cell::default(),
        is_new: false,
        reason: no_reason(),
        problem: None,
        sent: None,
        is_answered: false,
    };
    form.take(work);
    Some(Box::new(form))
}

/// What the work asks the user to settle. Empty if it is anything else.
fn points(work: &WorkView) -> Vec<Point> {
    if !work.asks_to_settle() {
        return Vec::new();
    }
    match &work.hold {
        Some(Hold::Weakened(checks)) => checks.iter().cloned().map(Point::Check).collect(),
        Some(Hold::Needs(Need::Disputed(open))) => {
            open.iter().cloned().map(Point::Dispute).collect()
        }
        Some(Hold::Needs(Need::NotesRefused(open))) => {
            open.iter().cloned().map(Point::Note).collect()
        }
        Some(Hold::Needs(Need::LinesLost { files, .. })) => files
            .iter()
            .map(|left| Point::Loss(left.file.clone()))
            .collect(),
        _ => work.wrong_words.iter().cloned().map(Point::Words).collect(),
    }
}

fn no_reason() -> Fields {
    Fields::default()
        .long_or(REASON, "", "Say why this is fine.")
        .and_send()
}

impl SettleForm {
    fn take(&mut self, work: &WorkView) {
        self.seen = work.since;
        self.merge.puts_back = work.puts_back;
        self.writer.clone_from(&work.agent);
        let said = work.last_run.as_ref().map(|run| run.words.clone());
        self.said = said.unwrap_or_default();
        self.merge.main = match &work.hold {
            Some(Hold::Needs(Need::LinesLost { main, .. })) => Some(main.clone()),
            _ => None,
        };
    }

    fn point(&self) -> &Point {
        &self.points[self.current]
    }

    fn known(&self) -> Known<'_> {
        // Another question can be about the same point after something new was said.
        let asked = self.asked.as_ref().filter(|asked| asked.since == self.seen);
        let Some(asked) = asked else {
            return Known::NotYet;
        };
        match (&asked.what, self.point()) {
            (Unsettled::Weakened(all), Point::Check(id)) => {
                match all.iter().find(|one| one.id == *id) {
                    Some(one) => one.change.as_ref().map_or(Known::Lost, Known::Change),
                    None => Known::NotYet,
                }
            }
            (Unsettled::Disputed(dispute), Point::Dispute(point))
            | (Unsettled::WrongWords(dispute), Point::Words(point)) => {
                let mut all = dispute.points.iter();
                let one = all.find(|one| one.point == *point);
                one.map_or(Known::NotYet, |one| Known::Dispute(one, dispute))
            }
            (Unsettled::Notes(all), Point::Note(point)) => {
                let one = all.iter().find(|one| one.point() == *point);
                one.map_or(Known::NotYet, Known::Note)
            }
            (Unsettled::Lost(all), Point::Loss(file)) => {
                let one = all.iter().find(|one| one.file == *file);
                one.map_or(Known::NotYet, Known::Loss)
            }
            _ => Known::NotYet,
        }
    }

    /// The file in front as it is now, if it lacks something.
    fn seal_now(&self) -> Option<LostSeal> {
        match self.known() {
            Known::Loss(AskedLoss {
                now: LossNow::Lacks(change),
                ..
            }) => Some(change.seal.clone()),
            _ => None,
        }
    }

    /// Whether one of the changes is one that nobody knows. All of them are undone at once.
    fn has_lost(&self) -> bool {
        let asked = self.asked.as_ref().map(|asked| &asked.what);
        matches!(asked, Some(Unsettled::Weakened(all)) if all.iter().any(|one| one.change.is_none()))
    }

    fn all_texts(&self) -> Vec<Text> {
        match self.known() {
            Known::NotYet => Vec::new(),
            Known::Lost => vec![Text::Ours(LOST.into())],
            Known::Change(change) => {
                let writer = self.writer.as_deref().map_or("The agent".into(), clean);
                let mut texts = of_change(change, self.folder.as_deref());
                texts.extend(last_words(&writer, &self.said));
                texts
            }
            Known::Dispute(point, dispute) => {
                let agents = Agents {
                    writer: self.writer.clone(),
                    reviewer: dispute.by.clone(),
                };
                let of = match self.point() {
                    Point::Words(_) => of_wrong_words,
                    _ => of_point,
                };
                of(point, dispute, &agents)
            }
            Known::Note(note) => of_note(note, self.writer.as_deref()),
            Known::Loss(asked) => {
                let writer = self.writer.as_deref().map_or("The agent".into(), clean);
                of_loss(
                    asked,
                    self.folder.as_deref(),
                    &writer,
                    self.merge.main.as_ref(),
                )
            }
        }
    }

    /// Something else to read has to be read anew, and before that nobody can say yes to it.
    fn refresh(&mut self) {
        let (texts, seal) = (self.all_texts(), self.seal_now());
        if texts == self.texts && seal == self.seal {
            return;
        }
        if !self.texts.is_empty() && self.is_typing() {
            self.problem = Some(CHANGED);
        } else if self.seal.is_some() && seal.is_some() {
            self.problem = Some(FILE_CHANGED);
        }
        (self.texts, self.seal) = (texts, seal);
        self.start_anew();
    }

    fn show_point(&mut self) {
        (self.texts, self.seal) = (self.all_texts(), self.seal_now());
        self.start_anew();
    }

    /// Who types goes on typing. Their letters must never become keys.
    fn start_anew(&mut self) {
        self.top.set(0);
        self.is_read.set(false);
        self.ask_no_more();
    }

    fn ask_no_more(&mut self) {
        if self.is_sure_asked() {
            self.stage = Stage::Read;
        }
        self.is_new = true;
    }

    fn is_sure_asked(&self) -> bool {
        matches!(self.stage, Stage::Sure(_))
    }

    fn has_reason(&self) -> bool {
        !self.reason.text(REASON).trim().is_empty()
    }

    fn is_typing(&self) -> bool {
        self.stage == Stage::Reason || self.has_reason()
    }

    /// The work asks something else by now, and the user goes on with the point at `at`.
    fn go_on(&mut self, work: &WorkView, points: Vec<Point>, at: usize) {
        let is_known = self.is_answered && points == self.points;
        self.problem = match (self.is_over, is_known) {
            (true, _) => Some(AGAIN),
            (_, true) => None,
            _ => Some(OTHER),
        };
        if work.since != self.seen {
            self.answered.clear();
        }
        self.is_answered = false;
        self.is_over = false;
        let is_same = points[at] == *self.point();
        self.points = points;
        self.current = at;
        self.take(work);
        if is_same && self.all_texts() == self.texts && self.seal_now() == self.seal {
            // It was read already, but a yes was for all that was asked before.
            self.ask_no_more();
        } else {
            self.show_point();
        }
    }

    /// A reason must never go to something that it wasn't written for.
    fn end(&mut self, has_others: bool) {
        self.is_over = true;
        self.texts = Vec::new();
        self.start_anew();
        self.problem = Some(match (self.has_reason(), has_others) {
            (true, _) => SETTLED_WITH_REASON,
            (_, true) => OTHERS_LEFT,
            _ => SETTLED,
        });
    }

    fn move_to(&mut self, next: Option<usize>) {
        let Some(next) = next.filter(|next| *next < self.points.len()) else {
            return;
        };
        if self.has_reason() {
            self.problem = Some(HAS_REASON);
            return;
        }
        self.current = next;
        self.show_point();
    }

    /// Why nobody can say yet that it is fine.
    fn why_not_fine(&self) -> Option<&'static str> {
        match self.known() {
            Known::NotYet => Some(NOT_HERE),
            Known::Lost => Some(LOST),
            _ if !self.is_read.get() => Some(NOT_READ),
            _ => None,
        }
    }

    /// Whoever hasn't read all of it can write too, but not send. If the field stayed closed,
    /// the letters of who types on would be keys.
    fn begin_reason(&mut self) {
        self.problem = self.why_not_fine();
        if !matches!(self.known(), Known::Lost) {
            self.stage = Stage::Reason;
            self.reason.begin();
        }
    }

    /// For what others learn nothing about, so nobody has to write why. But a note is gone then,
    /// and a merge is committed with the file as it is.
    fn ask_to_leave(&mut self) {
        self.problem = self.why_not_fine();
        if self.problem.is_none() {
            self.stage = Stage::Sure(Way::Leave);
            self.is_new = true;
        }
    }

    fn ask_if_sure(&mut self) {
        self.problem = match self.known() {
            _ if self.has_reason() => Some(HAS_REASON),
            Known::NotYet => Some(NOT_HERE),
            Known::Loss(asked) if asked.now == LossNow::Nothing => Some(NOTHING_MISSING),
            Known::Lost | Known::Change(_) if self.has_lost() => Some(LOST),
            Known::Dispute(point, _)
                if point.finding.is_none()
                    && matches!(self.point(), Point::Dispute(Open::Finding(_))) =>
            {
                Some(NO_WORDS)
            }
            _ => {
                self.stage = Stage::Sure(Way::Act);
                self.is_new = true;
                None
            }
        };
    }

    /// What stands above the keys.
    fn notice(&self) -> Option<&'static str> {
        let Stage::Sure(way) = self.stage else {
            return self.problem;
        };
        Some(match self.point() {
            Point::Loss(_) if way == Way::Leave => self.sure_fine(),
            Point::Loss(_) if self.points.len() > 1 => SURE_PUT_BACK_LATER,
            Point::Loss(_) => SURE_PUT_BACK,
            _ if way == Way::Leave && self.points.len() == 1 && self.then == Then::AgentStarts => {
                SURE_LEAVE_LAST
            }
            _ if way == Way::Leave => SURE_LEAVE,
            Point::Check(_) if self.points.len() > 1 => SURE_UNDO_ALL,
            Point::Check(_) => SURE_UNDO,
            Point::Dispute(_) => SURE_FIX,
            Point::Words(_) => SURE_CORRECTED,
            Point::Note(_) => SURE_DO,
        })
    }

    /// The question before the merge gets the file in front as it is.
    fn sure_fine(&self) -> &'static str {
        let now = match self.known() {
            Known::Loss(asked) if self.seal.is_some() => &asked.now,
            _ if self.merge.puts_back => return SURE_GO_NEXT,
            _ => return SURE_GO,
        };
        let is_gone = matches!(now, LossNow::Lacks(change) if change.is_gone);
        let is_last = self.points.len() == 1;
        match (is_whole(now), is_gone) {
            (true, false) if !is_last => SURE_LATER,
            (true, true) if !is_last => SURE_WITHOUT_LATER,
            (false, false) if !is_last => SURE_LATER_UNSEEN,
            (false, true) if !is_last => SURE_WITHOUT_LATER_UNSEEN,
            (true, false) if self.merge.puts_back => SURE_NEXT,
            (true, true) if self.merge.puts_back => SURE_WITHOUT_NEXT,
            (false, false) if self.merge.puts_back => SURE_NEXT_UNSEEN,
            (false, true) if self.merge.puts_back => SURE_WITHOUT_NEXT_UNSEEN,
            (true, false) => SURE_FINE,
            (true, true) => SURE_WITHOUT,
            (false, false) => SURE_FINE_UNSEEN,
            (false, true) => SURE_WITHOUT_UNSEEN,
        }
    }

    fn tell(&mut self, what: UserWish) -> FormStep {
        self.sent = Some(match what {
            UserWish::Undo | UserWish::Go => Sent::All,
            _ => Sent::One,
        });
        FormStep::Tell(Box::new(WorkRequest::Tell {
            work: self.work,
            seen: self.seen,
            what,
        }))
    }

    fn say_yes(&mut self, way: Way) -> FormStep {
        self.stage = Stage::Read;
        self.problem = None;
        self.tell(match self.point() {
            Point::Loss(_) if way == Way::Leave => self.agreement(),
            Point::Check(_) => UserWish::Undo,
            Point::Dispute(point) | Point::Note(point) => UserWish::Decide {
                point: Box::new(point.clone()),
                leave: (way == Way::Leave).then(String::new),
            },
            Point::Words(_) => UserWish::Go,
            Point::Loss(file) => UserWish::DecideLoss {
                file: file.clone(),
                agreed: None,
            },
        })
    }

    /// The merge gets the file as it was on the screen.
    fn agreement(&self) -> UserWish {
        match (self.point(), self.seal.clone()) {
            (Point::Loss(file), Some(seal)) => UserWish::DecideLoss {
                file: file.clone(),
                agreed: Some(seal),
            },
            _ => UserWish::Go,
        }
    }

    fn send_reason(&mut self) -> FormStep {
        let reason = self.reason.text(REASON).trim().to_owned();
        self.problem = if let Some(why) = self.why_not_fine() {
            Some(why)
        } else if !clean(&reason).contains(char::is_alphanumeric) {
            Some(EMPTY)
        } else if !fits_as_reason(&reason) {
            Some(TOO_LONG)
        } else {
            let wish = match self.point() {
                Point::Check(id) => UserWish::Accept {
                    checks: vec![id.clone()],
                    reason,
                },
                Point::Dispute(point) | Point::Words(point) | Point::Note(point) => {
                    UserWish::Decide {
                        point: Box::new(point.clone()),
                        leave: Some(reason),
                    }
                }
                // That needs no reason.
                Point::Loss(_) => return FormStep::Stay,
            };
            return self.tell(wish);
        };
        FormStep::Stay
    }

    fn title(&self) -> String {
        let what = match self.point() {
            Point::Check(_) => match self.known() {
                Known::Change(WeakChange::Controls(files)) if files.are_only_named() => {
                    "Changed file"
                }
                _ => "Weakened check",
            },
            // Nobody has disagreed with it, but others have a say in it or in its words.
            Point::Dispute(_) if matches!(self.known(), Known::Dispute(point, _) if is_answered(point)) => {
                "Comment of an AI"
            }
            Point::Dispute(_) => "Disagreement of the agents",
            Point::Words(_) => "Wrong title or description",
            Point::Note(_) => "Note that isn't done",
            Point::Loss(_) => "What the merge may lack",
        };
        let place = match self.points.len() {
            1 => String::new(),
            all => format!(" {} of {all}", self.current + 1),
        };
        format!("{what}{place} in {}", self.story)
    }

    fn hints(&self) -> Vec<Hint> {
        let ctrl = |keys: &str, what, c| {
            let event = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
            Hint::new(keys, what, Target::Key(event))
        };
        let letter = |keys: &str, what, c| hint(keys, what, KeyCode::Char(c));
        let top = self.top.get();
        let below = (top < self.last_top.get()).then(|| hint("PgDn", "Read on", KeyCode::PageDown));
        let above = (top > 0).then(|| hint("PgUp", "Up", KeyCode::PageUp));
        let (accept, refuse) = match self.point() {
            Point::Check(_) => ("Accept", "Undo"),
            Point::Dispute(_) => ("Leave it", "Fix"),
            Point::Words(_) => ("Leave it", "Go on"),
            Point::Note(_) => ("Leave it", "Do it"),
            Point::Loss(_) if self.seal.is_none() && matches!(self.known(), Known::Loss(_)) => {
                ("Go on", "Put back")
            }
            Point::Loss(_) => ("It's fine", "Put back"),
        };
        let sure = |way| match way {
            Way::Act => refuse,
            Way::Leave => accept,
        };
        let hints = match self.stage {
            _ if self.is_over => vec![
                self.has_reason().then(|| ctrl("Ctrl+e", "Editor", 'e')),
                Some(hint("Esc", "Close", KeyCode::Esc)),
            ],
            Stage::Read => vec![
                Some(letter("a", accept, 'a')),
                Some(letter("x", refuse, 'x')),
                below,
                above,
                (self.current > 0).then(|| hint("←", "Before", KeyCode::Left)),
                (self.current + 1 < self.points.len()).then(|| hint("→", "Next", KeyCode::Right)),
                Some(hint("Esc", "Close", KeyCode::Esc)),
            ],
            Stage::Reason => [self.reason.send_hint(SEND), below, above]
                .into_iter()
                .chain(self.reason.hints().into_iter().map(Some))
                .chain([Some(hint("Esc", "Back", KeyCode::Esc))])
                .collect(),
            Stage::Sure(way) => {
                let no = letter("n", "Not now", 'n');
                let before = [letter("a", accept, 'a'), letter("x", refuse, 'x')];
                let yes = letter("y", sure(way), 'y');
                // A second click on one of those keys must not be a yes.
                let free = Hint::free_up_to(end_of(&before), &no);
                vec![Some(no), free, Some(yes)]
            }
        };
        hints.into_iter().flatten().collect()
    }

    /// The visible rows of what there is to read.
    fn visible(&self, area: Rect) -> Vec<String> {
        let columns = usize::from(area.width);
        let rows = self.texts.iter().flat_map(|text| text.rows(columns));
        let rows: Vec<String> = rows.collect();
        let room = usize::from(area.height);
        self.room.set(room.max(1));
        self.last_top.set(rows.len().saturating_sub(room.max(1)));
        self.top.set(self.top.get().min(self.last_top.get()));
        if self.top.get() == self.last_top.get() {
            self.is_read.set(true);
        }
        rows.into_iter().skip(self.top.get()).take(room).collect()
    }

    fn scroll(&self, code: KeyCode) {
        // A row stays, so that nobody loses the place.
        let page = self.room.get().saturating_sub(1).max(1);
        let top = self.top.get();
        let top = match code {
            KeyCode::PageDown => top + page,
            KeyCode::PageUp => top.saturating_sub(page),
            KeyCode::Down => top + 1,
            KeyCode::Up => top.saturating_sub(1),
            _ => top,
        };
        self.top.set(top.min(self.last_top.get()));
    }

    fn on_read_key(&mut self, code: KeyCode) -> FormStep {
        match code {
            KeyCode::Char('a') if matches!(self.point(), Point::Note(_) | Point::Loss(_)) => {
                self.ask_to_leave();
            }
            KeyCode::Char('a') => self.begin_reason(),
            KeyCode::Char('x') => self.ask_if_sure(),
            KeyCode::Right => self.move_to(Some(self.current + 1)),
            KeyCode::Left => self.move_to(self.current.checked_sub(1)),
            KeyCode::Char('j') => self.scroll(KeyCode::Down),
            KeyCode::Char('k') => self.scroll(KeyCode::Up),
            KeyCode::Esc => return FormStep::Close,
            code => self.scroll(code),
        }
        FormStep::Stay
    }

    fn on_reason_key(&mut self, key: KeyEvent) -> FormStep {
        if self.reason.sends(key) {
            return self.send_reason();
        }
        match key.code {
            KeyCode::Esc => self.stage = Stage::Read,
            KeyCode::PageDown | KeyCode::PageUp => self.scroll(key.code),
            _ => self.reason.on_key(key),
        }
        FormStep::Stay
    }
}

impl Form for SettleForm {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let is_writing = self.stage == Stage::Reason && !self.is_over;
        let is_whole = !matches!(self.known(), Known::Change(change) if !change.is_whole());
        let mut said = vec![Line::styled(PUBLIC, view.theme.warning())];
        said.extend((!is_whole).then(|| Line::styled(NOT_ALL, view.theme.warning())));
        let rows_said = u16::from(!is_whole) + 1;
        let for_reason = if is_writing {
            // A blank one stands above it, and below it the one that sends it.
            ROWS_OF_REASON + 1 + rows_said
        } else {
            0
        };
        // The hints name what can be scrolled, so the rows have to be known before.
        let visible = self.visible(Rect {
            height: area
                .height
                .saturating_sub(FIXED_ROWS + for_reason + u16::from(is_writing)),
            ..area
        });
        let page = Page {
            title: &self.title(),
            about: &[],
            least_inside: LEAST_INSIDE,
            problem: self.notice(),
            send: is_writing.then(|| self.reason.send_row(SEND)).flatten(),
            hints: &self.hints(),
        };
        let inside = page.draw(frame, area, view);
        let rows = [Constraint::Fill(1), Constraint::Length(for_reason)];
        let [text, below] = Layout::vertical(rows).areas(inside);
        // The arrows scroll it, and the first row is where one reads on.
        view.hits.choose(text);
        for (row, line) in visible.into_iter().zip(text.rows()) {
            frame.render_widget(Line::raw(row), line);
        }
        if is_writing {
            let rows = [
                Constraint::Length(1),
                Constraint::Length(rows_said),
                Constraint::Fill(1),
            ];
            let [_, above, reason] = Layout::vertical(rows).areas(below);
            frame.render_widget(ratatui::text::Text::from(said), above);
            self.reason.draw(frame, reason, view);
        }
    }

    fn on_key(&mut self, key: KeyEvent) -> FormStep {
        // The app lets no key through while an answer is on its way.
        self.sent = None;
        let is_editor = key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('e');
        let is_news = |problem: &str| {
            NEWS.contains(&problem) || self.why_not_fine().is_some_and(|why| why == problem)
        };
        let stays = |problem: &&str| self.stage == Stage::Reason && is_news(problem);
        self.problem = self
            .problem
            .filter(|problem| self.is_over || stays(problem));
        match self.stage {
            Stage::Reason if is_editor => FormStep::Edit(self.reason.text(REASON).into()),
            _ if self.is_over && is_editor => FormStep::Edit(self.reason.text(REASON).into()),
            _ if self.is_over && key.code == KeyCode::Esc => FormStep::Close,
            _ if self.is_over => FormStep::Stay,
            Stage::Reason => self.on_reason_key(key),
            _ if !key.modifiers.is_empty() => FormStep::Stay,
            Stage::Read => self.on_read_key(key.code),
            Stage::Sure(way) if key.code == KeyCode::Char('y') => self.say_yes(way),
            Stage::Sure(_) => {
                self.stage = Stage::Read;
                FormStep::Stay
            }
        }
    }

    fn is_answer(&self, key: KeyEvent) -> bool {
        let is_yes = self.is_sure_asked() && key.code == KeyCode::Char('y');
        is_yes || (self.stage == Stage::Reason && self.reason.sends(key))
    }

    fn asks_anew(&mut self) -> bool {
        std::mem::take(&mut self.is_new)
    }

    fn on_point(&mut self, text: &str, limit: usize, column: usize) {
        self.reason.on_point(text, limit, column);
    }

    fn on_paste(&mut self, text: &str) {
        if self.stage == Stage::Reason && !self.is_over {
            self.reason.paste_long(text);
        }
    }

    fn on_text(&mut self, text: String) {
        self.reason.edited(text);
    }

    fn first_look(&self) -> Option<Subject> {
        Some(Subject::Work(self.work))
    }

    fn on_look(&mut self, content: &Content) {
        if let Content::Work(page) = content {
            let WorkPage {
                to_settle, folder, ..
            } = &**page;
            self.asked.clone_from(to_settle);
            // A disk that was slow for once has moved no folder.
            if folder.is_some() {
                self.folder.clone_from(folder);
            }
            if !self.is_over {
                self.refresh();
            }
        }
    }

    fn has_unkept_text(&self) -> bool {
        self.has_reason()
    }

    fn on_refusal(&mut self) {
        self.sent = None;
    }

    fn on_told(&mut self) -> bool {
        if self.sent.take() != Some(Sent::One) || self.points.len() < 2 {
            return false;
        }
        self.answered.push(self.points.remove(self.current));
        self.current = self.current.min(self.points.len() - 1);
        self.is_answered = true;
        self.stage = Stage::Read;
        self.reason = no_reason();
        self.problem = None;
        self.show_point();
        true
    }

    fn on_works(&mut self, works: &[WorkView]) -> bool {
        if self.sent.is_some() {
            return false;
        }
        let work = works.iter().find(|work| work.id == self.work);
        self.then = work.map_or(Then::GoesOn, Then::of);
        self.merge.puts_back = work.is_some_and(|work| work.puts_back);
        let is_same_time = work.is_some_and(|work| work.since == self.seen);
        let mut now = work.map(points).unwrap_or_default();
        now.retain(|point| !is_same_time || !self.answered.contains(point));
        let same = now.iter().position(|point| point == self.point());
        let is_as_seen = if self.is_over {
            same.is_none()
        } else {
            is_same_time && now == self.points
        };
        if is_as_seen {
            return false;
        }
        match (work, same) {
            (Some(work), Some(at)) => self.go_on(work, now, at),
            (Some(work), None) if !now.is_empty() && !self.is_typing() => {
                self.go_on(work, now, 0);
            }
            _ => self.end(!now.is_empty()),
        }
        self.asks_anew()
    }

    fn waits_for(&self) -> &'static str {
        "Waiting for the engine."
    }
}
