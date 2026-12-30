//! Hours that the user enters in the report: only there, or in Jira too. The form is the one
//! for logged time.

use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use uuid::Uuid;

use super::{
    Around, Asked, Effect, Engine, Front, PostSheet, PostYes, Posts, Question, open_form,
    open_form_mut, say_alone,
};
use crate::domain::report::{Report, StoryLine};
use crate::domain::{PostAnswer, PostInput, PostKind, PostPage, Subject, work_minutes, work_start};
use crate::ui::app::kept::{Rest, all_of, rest_of_post};
use crate::ui::app::slides::named;
use crate::ui::screens::Page;
use crate::ui::screens::looks::Looks;
use crate::ui::screens::report::hours::{
    EnteredHours, EnteredState, HoursEnd, HoursOnTheWay, TypedHours,
};
use crate::ui::screens::report::{NOT_HERE, ReportScreen};
use crate::ui::text::clean;

const NO_STORY: &str = "Go to a story first, and then enter its hours.";
const EMPTY_PAGE: &str = "There is no story on this page. Go to one on another day, press \
    {log_time} there, and change the day in the form.";
const ON_THE_WAY: &str = "This is on its way to Jira.";
const FROM_BEFORE: &str = "You began this before, so check the day and the time.";
const LOGIN_CHANGED: &str = "The login changed, so your hours in the report are gone.";

/// What a form is about that was opened in the report.
#[derive(Clone, Debug)]
pub(super) struct HoursForm {
    pub story: StoryLine,
    /// `None` if the row has no day.
    pub day: Option<Date>,
    /// The ID of the hours in the row, which this form changes.
    pub entered: Option<Uuid>,
    /// Not if Jira may have them already.
    pub can_stay_here: bool,
}

impl HoursForm {
    /// Never fills in how long it took.
    fn fill_in(&mut self, page: &mut PostPage, entered: Option<&EnteredHours>) {
        let input = &mut page.input;
        if page.is_kept {
            let begins = work_start(&input.started).map(DateTime::date);
            if entered.is_some_and(|entered| begins.as_ref() != Ok(&entered.typed.day)) {
                self.entered = None;
            }
            page.form.notes.insert(0, FROM_BEFORE.into());
        } else if let Some(entered) = entered {
            *input = entered.typed.input.clone();
        } else if let Some(day) = self.day
            && let Some((_, time)) = input.started.split_once(' ')
        {
            input.started = format!("{day} {time}");
        }
    }

    /// The error says what the user has to change.
    fn read(&self, input: PostInput, sheet: &PostSheet) -> Result<TypedHours, String> {
        Ok(TypedHours {
            story: self.story.clone(),
            day: work_start(&input.started)?.date(),
            minutes: work_minutes(&input.spent, sheet.page().form.day)?,
            input,
        })
    }
}

/// The hours that the user has entered in the report.
pub(in crate::ui::app) struct ReportHours<'a> {
    /// `None` if this window has no report.
    screen: Option<&'a mut ReportScreen>,
    /// The report that is chosen, and when it was asked for.
    read: Option<(&'a Report, Timestamp)>,
}

impl<'a> ReportHours<'a> {
    pub fn of(pages: &'a mut [Page], looks: &'a Looks) -> Self {
        let mut pages = pages.iter_mut();
        let screen = pages.find_map(|page| page.screen.report_mut());
        let of = screen.as_ref().and_then(|screen| screen.of());
        let read = of.and_then(|of| {
            let at = Subject::Report(of.clone());
            Some((looks.report(&at)?, looks.read_at(&at)?))
        });
        Self { screen, read }
    }

    /// Whether nobody knows if Jira has the hours in this draft.
    pub(super) fn has_sent(&self, post: Uuid) -> bool {
        let screen = self.screen.as_ref();
        screen.is_some_and(|screen| screen.hours.sent_as(post).is_some())
    }

    /// What the form with this page is about, if that is hours in the report. `form` is
    /// what it was opened for.
    pub(super) fn of_page(
        &self,
        form: Option<HoursForm>,
        page: &mut PostPage,
    ) -> Option<HoursForm> {
        let hours = &self.screen.as_ref()?.hours;
        // Every way to this draft leads to the hours that were sent with it.
        if let Some(sent) = hours.sent_as(page.id) {
            return Some(HoursForm {
                story: sent.typed.story.clone(),
                day: Some(sent.typed.day),
                entered: Some(sent.id),
                can_stay_here: false,
            });
        }
        let mut form = form?;
        let entered = form.entered.and_then(|id| hours.get(id));
        form.fill_in(page, entered);
        form.can_stay_here &= !page.may_be_there;
        Some(form)
    }

    /// The question before hours leave the report, if the form is about some.
    pub(super) fn question_to_take_out(&self, front: &Front) -> Option<Question> {
        let id = open_form(front)?.hours.as_ref()?.entered?;
        let entered = self.screen.as_ref()?.hours.get(id)?;
        // The report doesn't have them, so only their text can be thrown away.
        if !entered.is_shown() {
            return None;
        }
        let what = entered.typed.name();
        let text = match entered.state {
            EnteredState::Sent { .. } => format!(
                "Jira may have {what} already, because its answer got lost. Then it stays \
                 there.\nTake it out of the report here?"
            ),
            EnteredState::Here | EnteredState::Logged { .. } => {
                format!("Take {what} out of the report?")
            }
        };
        Some(Question::post(&text, PostYes::TakeOut(id)))
    }

    pub(super) fn take_out(&mut self, id: Uuid) {
        if let Some(screen) = &mut self.screen {
            screen.hours.take_out(id);
        }
    }

    /// Notes what the open form sends with this question, if it is about hours in the report.
    /// If something in it is wrong, the engine says so.
    pub(super) fn send(&mut self, ask: u64, post: Uuid, is_agreed: bool, around: &Around) {
        let typed = open_form(around.front).and_then(|posting| {
            let (form, sheet) = (posting.hours.as_ref()?, posting.sheet.as_ref()?);
            Some((form.read(sheet.input(), sheet).ok()?, form.entered))
        });
        let Some((typed, entry)) = typed else {
            return;
        };
        let others = typed.others(self.read.map(|(report, _)| report), around.time_zone);
        if let Some(screen) = &mut self.screen {
            screen.hours.send(HoursOnTheWay {
                ask,
                post,
                is_agreed,
                typed,
                entry,
                others,
            });
        }
    }

    /// `answer` is `None` if none will come any more.
    pub(super) fn follow(
        &mut self,
        asked: &Asked,
        answer: Option<&PostAnswer>,
        around: &mut Around,
    ) {
        let Some(post) = asked.draft else {
            return self.follow_opened(asked, answer, around);
        };
        let end = match answer {
            // The engine shows what became of a draft before it answers.
            Some(PostAnswer::Done(_) | PostAnswer::Careful(_)) => {
                match rest_of_post(around.snapshot, asked.account.as_ref(), post) {
                    Rest::OnDisk | Rest::InMemory => HoursEnd::OlderLogged,
                    _ => HoursEnd::Logged,
                }
            }
            Some(PostAnswer::Failed(_)) | None => HoursEnd::Unknown,
            Some(_) => HoursEnd::NotSent,
        };
        let now = around.drawn_at;
        let Some(screen) = &mut self.screen else {
            return;
        };
        let unknown = screen.hours.end(asked.ask, end, now);
        if end == HoursEnd::Logged {
            screen.hours.note_logged(post, now);
        }
        // The form can still be open, and from now on it is about these.
        if let Some(id) = unknown
            && let Some(posting) = open_form_mut(around.front)
            && let Some(sheet) = posting.sheet.as_mut().filter(|sheet| sheet.id == post)
        {
            sheet.has_report = false;
            if let Some(form) = &mut posting.hours {
                form.entered = Some(id);
            }
        }
        self.follow_report(around.time_zone);
    }

    /// Instead of a form, the engine can say that Jira has what an old draft was about. It
    /// doesn't say which one, but then that one is gone.
    fn follow_opened(&mut self, asked: &Asked, answer: Option<&PostAnswer>, around: &Around) {
        if !matches!(answer, Some(PostAnswer::Done(_) | PostAnswer::Careful(_))) {
            return;
        }
        let is_left = |id: &Uuid| {
            let rest = rest_of_post(around.snapshot, asked.account.as_ref(), *id);
            matches!(rest, Rest::OnDisk | Rest::InMemory | Rest::OnItsWay)
        };
        let gone: Vec<Uuid> = asked
            .opens
            .iter()
            .copied()
            .filter(|x| !is_left(x))
            .collect();
        if let [found] = gone[..]
            && let Some(screen) = &mut self.screen
        {
            screen.hours.note_logged(found, around.drawn_at);
            self.follow_report(around.time_zone);
        }
    }

    /// The report can have by now what the user has entered.
    pub fn follow_report(&mut self, zone: &TimeZone) {
        if let Some((report, asked)) = self.read
            && let Some(screen) = &mut self.screen
        {
            screen.hours.follow_report(report, asked, zone);
        }
    }

    /// The engine looks by itself for hours whose answer got lost.
    pub fn follow_drafts(&mut self, around: &Around) {
        let Some(snapshot) = all_of(around.snapshot, around.account().as_ref()) else {
            return;
        };
        let posts: Vec<Uuid> = snapshot.posts.iter().map(|post| post.id).collect();
        if let Some(screen) = &mut self.screen {
            let is_left = |post| posts.contains(&post);
            screen.hours.follow_drafts(around.drawn_at, is_left);
        }
    }

    /// The other account can have stories with the same keys.
    pub fn forget(&mut self, front: &mut Front) {
        let screen = self.screen.as_mut();
        if screen.is_some_and(|screen| screen.hours.forget()) {
            front.messages.fail(LOGIN_CHANGED);
        }
    }
}

/// Why the end of the program would lose something.
pub(in crate::ui::app) fn unsaved_hours(screen: &ReportScreen) -> Option<String> {
    let keys = screen.hours.unsaved();
    let names = named(keys.iter().map(|key| clean(&key.0)).collect());
    (!keys.is_empty()).then(|| format!("Your hours for {names} are in no file yet."))
}

impl Posts {
    /// Opens the form for the row in the open report. The error says why there is none, and
    /// can name keys as `{action}`.
    pub(super) fn enter_hours(
        &mut self,
        hours: &ReportHours,
        around: &mut Around,
    ) -> Result<Vec<Effect>, String> {
        let report = hours.screen.as_deref().ok_or(NOT_HERE)?;
        let Some((story, day, entered)) = report.form_for_hours() else {
            return Err(match report.has_story() {
                None => NOT_HERE,
                Some(true) => NO_STORY,
                Some(false) => EMPTY_PAGE,
            }
            .into());
        };
        if let Some(entered) = entered {
            if report.hours.is_on_the_way(entered.id) {
                return Err(around.says(ON_THE_WAY));
            }
            if let EnteredState::Sent { post, gone, .. } = entered.state {
                if gone.is_some() {
                    let asked = hours.read.map(|(_, asked)| asked);
                    return say_draft_is_gone(entered, asked, around.front);
                }
                // Its form knows whether Jira may have it.
                return Ok(self.open_unsent(post, around));
            }
        }
        let form = HoursForm {
            story,
            day,
            entered: entered.map(|entered| entered.id),
            can_stay_here: true,
        };
        let effects = self.start(form.story.key.clone(), PostKind::Time, around);
        if let Some(posting) = open_form_mut(around.front) {
            posting.hours = Some(form);
        }
        Ok(effects)
    }

    /// What the form has goes into the report, and Jira doesn't hear of it.
    pub(super) fn keep_hours_here(
        &mut self,
        hours: &mut ReportHours,
        around: &mut Around,
    ) -> Vec<Effect> {
        if around.front.engine != Engine::Connected {
            say_alone(around.front);
            return Vec::new();
        }
        let Some(posting) = open_form_mut(around.front) else {
            return Vec::new();
        };
        let (Some(form), Some(sheet)) = (&posting.hours, &mut posting.sheet) else {
            return Vec::new();
        };
        let typed = match form.read(sheet.input(), sheet) {
            Ok(typed) => typed,
            Err(why) => {
                sheet.problem = Some(why);
                return Vec::new();
            }
        };
        let entered = form.entered;
        let day = typed.day;
        let mut said = format!("Added {} for {}.", typed.name(), day.strftime("%-d %B %Y"));
        if let Some(screen) = &mut hours.screen {
            screen.hours.keep_here(typed, entered);
            if !screen.has_day(day) {
                said += " This report doesn't have that day.";
            }
        }
        let effects = self.throw_away(around);
        around.front.messages.inform(&said);
        effects
    }
}

/// Only a report can tell what became of these. If it can't, the user decides. `asked` is
/// when the report was asked for.
fn say_draft_is_gone(
    entered: &EnteredHours,
    asked: Option<Timestamp>,
    front: &mut Front,
) -> Result<Vec<Effect>, String> {
    let what = entered.typed.name();
    let why = format!("{what}: Jira has it by now, or it was thrown away");
    if !asked.is_some_and(|asked| entered.stays_unclear(asked)) {
        return Err(format!(
            "{why}. Read the report again first, with {{reload}}."
        ));
    }
    let text = format!("{why}, and the report can't tell.\nTake it out of the report?");
    let question = Question::post(&text, PostYes::TakeOut(entered.id));
    front.dialogs.push_front(question.into());
    Ok(Vec::new())
}
