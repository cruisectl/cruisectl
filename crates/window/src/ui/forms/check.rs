//! The user says how a criterion of a story gets checked. That counts more than what any agent
//! says about it.

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;

use super::answer::marked;
use super::fields::{EDIT, Fields, SEND};
use super::start::page::{LEAST_INSIDE, Page};
use super::{Form, FormStep, Opened};
use crate::domain::Snapshot;
use crate::domain::agreed::{Left, NoWay, Point, Way};
use crate::domain::proof::{CriterionId, SeenCheck, SeenWay};
use crate::domain::work::{Hold, Need, Step, UserWish, WorkId, WorkRequest, WorkView};
use crate::ui::app::hints::Hint;
use crate::ui::forms::notices::WAITS_FOR_ENGINE;
use crate::ui::hits::Target;
use crate::ui::screens::View;
use crate::ui::screens::proof::Proven;

const KIND: &str = "Check it with";
const FILE: &str = "In the file";
const WHAT: &str = "What";
/// In the order of [`Kind`].
const KINDS: [&str; 3] = ["a test", "a run", "a look"];
const COUNTS: &str = "Your check counts more than what the agents say. Whoever builds, repairs or \
    reviews the story from now on gets it.";
const LAST_ONE: &str = "No other check is open, so saving it starts the build.";
const NOT_HEARD: &str = "The agent that works on the story now doesn't hear of it.";
/// Then nobody would read it.
const OVER: &str = "The work on this story has ended, so its checks stay as they are.";
const NO_TEXT: &str = "Say first how to check it.";
const TOO_LONG: &str = "A check has at most 2,000 characters. Make it shorter.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Test,
    Run,
    Look,
}

impl Kind {
    /// What the long text says then.
    fn about(self) -> &'static str {
        match self {
            Self::Test => "What does the test have to show? The file can stay empty.",
            Self::Run => "Which run on the pull request has to pass? Write its name.",
            Self::Look => "What do you want to look at in the app?",
        }
    }
}

#[derive(Debug)]
struct CheckForm {
    work: WorkId,
    seen: Timestamp,
    criterion: CriterionId,
    /// The words of the criterion, in lines that are safe to show.
    about: Vec<String>,
    /// What saving does, or doesn't do, as the work stands.
    effects: Vec<&'static str>,
    /// How the fields were laid out.
    kind: Kind,
    fields: Fields,
    /// The file while no test is chosen.
    file: String,
    /// The text and the file at the start.
    before: [String; 2],
    problem: Option<&'static str>,
}

/// The work that this criterion belongs to, as long as somebody still goes by its checks.
pub fn work_of<'a>(proven: &Proven, s: &'a Snapshot) -> Option<&'a WorkView> {
    let mut works = s.works.iter().flatten();
    works.find(|work| work.id == proven.work && !work.phase.is_over())
}

/// What the user is asked about before the build. Empty if they aren't.
fn asked_about(work: &WorkView) -> Vec<&Point> {
    let Some(Hold::Needs(Need::ChecksOpen(list))) = &work.hold else {
        return Vec::new();
    };
    let open = list.waiting_for(Left::Decision).into_iter();
    open.map(|(_, point)| point).collect()
}

/// It begins with the check that the criterion has, or with the one that the user is asked
/// about. An error is for the user.
pub fn open(proven: &Proven, s: &Snapshot) -> Result<Opened, String> {
    let work = work_of(proven, s).ok_or(OVER)?;
    let proof = &proven.proof;
    let open = asked_about(work);
    let asked = open.iter().find(|point| point.id() == proof.criterion);
    let way = match &proof.check {
        Some(SeenCheck::Planned { way, .. }) => Some(way.clone()),
        _ => asked.and_then(|point| point.way()).map(Way::seen),
    };
    let is_last = asked.is_some() && open.len() == 1;
    let is_missed = work.step.is_some_and(Step::needs_agent);
    let effects = [(is_last, LAST_ONE), (is_missed, NOT_HEARD)].into_iter();
    let (kind, what, file) = match &way {
        Some(SeenWay::Test { shows, path }) => {
            (Kind::Test, &**shows, path.as_deref().unwrap_or_default())
        }
        Some(SeenWay::Run { name }) => (Kind::Run, &**name, ""),
        Some(SeenWay::Look { at }) => (Kind::Look, &**at, ""),
        None => (Kind::Test, "", ""),
    };
    Ok(Opened::Form(Box::new(CheckForm {
        work: work.id,
        seen: work.since,
        criterion: proof.criterion.clone(),
        about: marked(std::slice::from_ref(&proof.text)),
        effects: effects
            .filter_map(|(is_so, text)| is_so.then_some(text))
            .collect(),
        kind,
        fields: laid_out(kind, what, file).at(WHAT),
        file: file.into(),
        before: [what.into(), file.into()],
        problem: None,
    })))
}

/// Only a test has a file.
fn laid_out(kind: Kind, what: &str, file: &str) -> Fields {
    let fields = Fields::default().choice(KIND, KINDS.to_vec(), kind as usize);
    let fields = if kind == Kind::Test {
        fields.line(FILE, file)
    } else {
        fields
    };
    fields.long_or(WHAT, what, "Write it here.")
}

impl CheckForm {
    fn what(&self) -> &str {
        self.fields.text(WHAT).trim()
    }

    fn file(&self) -> &str {
        match self.kind {
            Kind::Test => self.fields.text(FILE).trim(),
            Kind::Run | Kind::Look => &self.file,
        }
    }

    /// After another kind was chosen, which keeps the keys.
    fn follow_kind(&mut self) {
        let kind = match self.fields.chosen(KIND) {
            Some(1) => Kind::Run,
            Some(2) => Kind::Look,
            _ => Kind::Test,
        };
        if kind != self.kind {
            self.file = self.file().into();
            let what = self.fields.text(WHAT).to_owned();
            self.fields = laid_out(kind, &what, &self.file);
            self.kind = kind;
        }
    }

    fn way(&self) -> Result<Way, NoWay> {
        let what = self.what();
        match self.kind {
            Kind::Test => Way::test(what, Some(self.file())),
            Kind::Run => Way::run(what),
            Kind::Look => Way::look(what),
        }
    }

    fn save(&mut self) -> FormStep {
        match self.way() {
            Ok(way) => FormStep::Tell(Box::new(WorkRequest::Tell {
                work: self.work,
                seen: self.seen,
                what: UserWish::SetCheck {
                    criterion: self.criterion.clone(),
                    way,
                },
            })),
            Err(why) => {
                self.problem = Some(match why {
                    NoWay::NoWords => NO_TEXT,
                    NoWay::TooLong => TOO_LONG,
                });
                FormStep::Stay
            }
        }
    }

    fn hints(&self) -> Vec<Hint> {
        let save = Hint::new("Ctrl+s", "Save", Target::Key(SEND));
        let close = Hint::key("Esc", "Cancel", KeyCode::Esc);
        let fields = self.fields.hints();
        [save].into_iter().chain(fields).chain([close]).collect()
    }
}

impl Form for CheckForm {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let ours = [COUNTS].into_iter().chain(self.effects.iter().copied());
        let ours = ours.chain([self.kind.about()]).map(String::from);
        let about: Vec<String> = self.about.iter().cloned().chain(ours).collect();
        let page = Page {
            title: "Change how this criterion gets checked",
            about: &about,
            least_inside: LEAST_INSIDE,
            problem: self.problem,
            send: None,
            hints: &self.hints(),
        };
        let inside = page.draw(frame, area, view);
        self.fields.draw(frame, inside, view);
    }

    fn on_key(&mut self, key: KeyEvent) -> FormStep {
        self.problem = None;
        if key.code == KeyCode::Esc {
            return FormStep::Close;
        } else if key == SEND {
            return self.save();
        } else if let Some(text) = self.fields.to_edit().filter(|_| key == EDIT) {
            return FormStep::Edit(text);
        }
        self.fields.on_key(key);
        self.follow_kind();
        FormStep::Stay
    }

    fn on_choice(&mut self, id: &str, _: bool) -> FormStep {
        self.problem = None;
        self.fields.on_choice(id);
        self.follow_kind();
        FormStep::Stay
    }

    fn on_point(&mut self, text: &str, limit: usize, column: usize) {
        self.fields.on_point(text, limit, column);
    }

    fn on_paste(&mut self, text: &str) {
        self.problem = None;
        self.fields.on_paste(text);
    }

    fn on_text(&mut self, text: String) {
        self.problem = None;
        self.fields.edited(text);
    }

    fn has_unkept_text(&self) -> bool {
        let [what, file] = &self.before;
        self.what() != what || self.file() != file
    }

    fn waits_for(&self) -> &'static str {
        WAITS_FOR_ENGINE
    }
}
