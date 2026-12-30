//! Hours that the user enters in the report: only there, or in Jira too. The form is the one
//! for logged time.

use jiff::civil::{Date, DateTime};
use uuid::Uuid;

use super::{App, Asked, Effect, Engine, PostSheet, PostYes, Question, title};
use crate::domain::report::{Report, StoryLine};
use crate::domain::{
    PostAnswer, PostInput, PostKind, PostPage, PostRequest, Subject, work_minutes, work_start,
};
use crate::ui::app::kept::Rest;
use crate::ui::app::slides::named;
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

impl App {
    /// `None` if no report is open.
    pub(in crate::ui::app) fn enter_hours(&mut self) -> Option<Vec<Effect>> {
        let report = self.open_report()?;
        let Some((story, day, entered)) = report.form_for_hours() else {
            let why = match report.has_story() {
                None => NOT_HERE,
                Some(true) => NO_STORY,
                Some(false) => EMPTY_PAGE,
            };
            let why = self.with_keys(why.into());
            self.front.messages.inform(&why);
            return Some(Vec::new());
        };
        if let Some(entered) = entered {
            if report.hours.is_on_the_way(entered.id) {
                let why = self.says(ON_THE_WAY);
                self.front.messages.inform(&why);
                return Some(Vec::new());
            }
            if let EnteredState::Sent { post, gone, .. } = entered.state {
                if gone.is_some() {
                    let entered = entered.clone();
                    self.say_draft_is_gone(&entered);
                    return Some(Vec::new());
                }
                // Its form knows whether Jira may have it.
                return Some(self.open_unsent(post));
            }
        }
        let form = HoursForm {
            story,
            day,
            entered: entered.map(|entered| entered.id),
            can_stay_here: true,
        };
        let (key, kind) = (form.story.key.clone(), PostKind::Time);
        let heading = title(&key.0, &kind);
        let effects = self.open_post(PostRequest::Start { key, kind }, &heading);
        if let Some(posting) = self.posting() {
            posting.hours = Some(form);
        }
        Some(effects)
    }

    /// Only a report can tell what became of these. If it can't, the user decides.
    fn say_draft_is_gone(&mut self, entered: &EnteredHours) {
        let what = entered.typed.name();
        let why = format!("{what}: Jira has it by now, or it was thrown away");
        let asked = self.read_report_now().map(|(_, asked)| asked);
        if asked.is_some_and(|asked| entered.stays_unclear(asked)) {
            let text = format!("{why}, and the report can't tell.\nTake it out of the report?");
            let question = Question::post(&text, PostYes::TakeOut(entered.id));
            self.front.dialogs.push_front(question.into());
        } else {
            let text = format!("{why}. Read the report again first, with {{reload}}.");
            let text = self.with_keys(text);
            self.front.messages.inform(&text);
        }
    }

    /// Whether nobody knows if Jira has the hours in this draft.
    pub(super) fn has_sent_hours(&mut self, post: Uuid) -> bool {
        let screen = self.report_screen();
        screen.is_some_and(|screen| screen.hours.sent_as(post).is_some())
    }

    /// What the form with this page is about, if that is hours in the report.
    pub(super) fn hours_of_page(&mut self, page: &mut PostPage) -> Option<HoursForm> {
        let form = self.posting().and_then(|posting| posting.hours.take());
        let hours = &self.report_screen()?.hours;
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

    /// Whether the row in the report has a story, also one that isn't on the board.
    pub(in crate::ui::app) fn can_enter_hours(&self) -> bool {
        let report = self.open_report();
        report.is_some_and(|report| report.form_for_hours().is_some())
    }

    /// What the form has goes into the report, and Jira doesn't hear of it.
    pub(super) fn keep_hours_here(&mut self) -> Vec<Effect> {
        if self.front.engine != Engine::Connected {
            self.say_post_alone();
            return Vec::new();
        }
        let Some(posting) = self.posting() else {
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
        if let Some(screen) = self.report_screen() {
            screen.hours.keep_here(typed, entered);
            if !screen.has_day(day) {
                said += " This report doesn't have that day.";
            }
        }
        let effects = self.throw_post_away();
        self.front.messages.inform(&said);
        effects
    }

    /// The question before hours leave the report, if the form is about some.
    pub(super) fn question_to_take_out(&mut self) -> Option<Question> {
        let id = self.posting()?.hours.as_ref()?.entered?;
        let entered = self.report_screen()?.hours.get(id)?;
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

    pub(super) fn take_hours_out(&mut self, id: Uuid) -> Vec<Effect> {
        if let Some(screen) = self.report_screen() {
            screen.hours.take_out(id);
        }
        self.throw_post_away()
    }

    /// Notes what the open form sends with this question, if it is about hours in the report.
    /// If something in it is wrong, the engine says so.
    pub(super) fn send_hours(&mut self, ask: u64, post: Uuid, is_agreed: bool) {
        let typed = self.posting().and_then(|posting| {
            let (form, sheet) = (posting.hours.as_ref()?, posting.sheet.as_ref()?);
            Some((form.read(sheet.input(), sheet).ok()?, form.entered))
        });
        let Some((typed, entry)) = typed else {
            return;
        };
        let report = self.read_report_now().map(|(report, _)| report);
        let others = typed.others(report, &self.time_zone);
        if let Some(screen) = self.report_screen() {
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
    pub(super) fn follow_hours(&mut self, asked: &Asked, answer: Option<&PostAnswer>) {
        let Some(post) = asked.draft else {
            return self.follow_opened_hours(asked, answer);
        };
        let end = match answer {
            // The engine shows what became of a draft before it answers.
            Some(PostAnswer::Done(_) | PostAnswer::Careful(_)) => {
                match self.rest_of_post(asked.account.as_ref(), post) {
                    Rest::OnDisk | Rest::InMemory => HoursEnd::OlderLogged,
                    _ => HoursEnd::Logged,
                }
            }
            Some(PostAnswer::Failed(_)) | None => HoursEnd::Unknown,
            Some(_) => HoursEnd::NotSent,
        };
        let now = self.drawn_at.get();
        let Some(screen) = self.report_screen() else {
            return;
        };
        let unknown = screen.hours.end(asked.ask, end, now);
        if end == HoursEnd::Logged {
            screen.hours.note_logged(post, now);
        }
        // The form can still be open, and from now on it is about these.
        if let Some(id) = unknown
            && let Some(posting) = self.posting()
            && let Some(sheet) = posting.sheet.as_mut().filter(|sheet| sheet.id == post)
        {
            sheet.has_report = false;
            if let Some(form) = &mut posting.hours {
                form.entered = Some(id);
            }
        }
        self.follow_hours_in_report();
    }

    /// Instead of a form, the engine can say that Jira has what an old draft was about. It
    /// doesn't say which one, but then that one is gone.
    fn follow_opened_hours(&mut self, asked: &Asked, answer: Option<&PostAnswer>) {
        if !matches!(answer, Some(PostAnswer::Done(_) | PostAnswer::Careful(_))) {
            return;
        }
        let is_left = |id: &Uuid| {
            let rest = self.rest_of_post(asked.account.as_ref(), *id);
            matches!(rest, Rest::OnDisk | Rest::InMemory | Rest::OnItsWay)
        };
        let gone: Vec<Uuid> = asked
            .opens
            .iter()
            .copied()
            .filter(|x| !is_left(x))
            .collect();
        let now = self.drawn_at.get();
        if let [found] = gone[..]
            && let Some(screen) = self.report_screen()
        {
            screen.hours.note_logged(found, now);
            self.follow_hours_in_report();
        }
    }

    /// The report that is chosen, and when it was asked for.
    fn read_report_now(&self) -> Option<(&Report, jiff::Timestamp)> {
        let mut pages = self.pages.iter();
        let screen: &ReportScreen = pages.find_map(|page| page.screen.report())?;
        let at = Subject::Report(screen.of()?.clone());
        Some((self.looks.report(&at)?, self.looks.read_at(&at)?))
    }

    /// The report can have by now what the user has entered.
    pub(in crate::ui::app) fn follow_hours_in_report(&mut self) {
        let Some((report, asked)) = self.read_report_now() else {
            return;
        };
        let (report, zone) = (report.clone(), self.time_zone.clone());
        if let Some(screen) = self.report_screen() {
            screen.hours.follow_report(&report, asked, &zone);
        }
    }

    /// The engine looks by itself for hours whose answer got lost.
    pub(in crate::ui::app) fn follow_sent_hours(&mut self) {
        let account = self.account();
        let Some(snapshot) = self.all_of(account.as_ref()) else {
            return;
        };
        let posts: Vec<Uuid> = snapshot.posts.iter().map(|post| post.id).collect();
        let now = self.drawn_at.get();
        if let Some(screen) = self.report_screen() {
            screen
                .hours
                .follow_drafts(now, |post| posts.contains(&post));
        }
    }

    /// Why the end of the program would lose something.
    pub(in crate::ui::app) fn unsaved_hours(&self) -> Option<String> {
        let mut pages = self.pages.iter();
        let screen = pages.find_map(|page| page.screen.report())?;
        let keys = screen.hours.unsaved();
        let names = named(keys.iter().map(|key| clean(&key.0)).collect());
        (!keys.is_empty()).then(|| format!("Your hours for {names} are in no file yet."))
    }

    /// The other account can have stories with the same keys.
    pub(in crate::ui::app) fn forget_hours(&mut self) {
        let is_lost = self
            .report_screen()
            .is_some_and(|screen| screen.hours.forget());
        if is_lost {
            self.front.messages.fail(LOGIN_CHANGED);
        }
    }
}
