//! Hours that the user enters in the report: only there, or in Jira too. The form is the one
//! for logged time.

use jiff::civil::{Date, DateTime};
use uuid::Uuid;

use super::{App, Effect, Engine, PostSheet, PostYes, Question, title};
use crate::domain::report::StoryLine;
use crate::domain::{
    PostAnswer, PostInput, PostKind, PostPage, PostRequest, Subject, work_minutes, work_start,
};
use crate::ui::app::slides::named;
use crate::ui::screens::report::hours::{EnteredHours, EnteredState, HoursByHand};
use crate::ui::text::clean;

const NO_STORY: &str = "Go to a story first, and then enter its hours.";
const FROM_BEFORE: &str = "You began this before, so check the day and the time.";
const GONE: &str = "The login changed, so your hours in the report are gone.";

/// What a form is about that was opened in the report.
#[derive(Clone, Debug)]
pub(super) struct HoursForm {
    pub story: StoryLine,
    /// `None` if the row has no day.
    pub day: Option<Date>,
    /// The hours in the row, which this form changes.
    pub entered: Option<EnteredHours>,
}

/// Hours on their way to Jira.
#[derive(Debug)]
pub(super) struct SentHours {
    hours: EnteredHours,
    /// Those that were in the report before.
    instead_of: Option<Uuid>,
}

impl HoursForm {
    /// Never fills in how long it took.
    pub fn fill_in(&mut self, page: &mut PostPage) {
        let input = &mut page.input;
        if page.is_kept {
            let begins = work_start(&input.started).map(DateTime::date);
            self.entered
                .take_if(|entered| begins.as_ref() != Ok(&entered.day));
            page.form.notes.insert(0, FROM_BEFORE.into());
        } else if let Some(entered) = &self.entered {
            *input = entered.input.clone();
        } else if let Some(day) = self.day
            && let Some((_, time)) = input.started.split_once(' ')
        {
            input.started = format!("{day} {time}");
        }
    }

    /// The error says what the user has to change.
    fn read(&self, input: PostInput, sheet: &PostSheet) -> Result<EnteredHours, String> {
        let minutes = work_minutes(&input.spent, sheet.page().form.day)?;
        let day = work_start(&input.started)?.date();
        Ok(EnteredHours::new(self.story.clone(), day, minutes, input))
    }
}

impl App {
    /// `None` if no report is open.
    pub(in crate::ui::app) fn enter_hours(&mut self) -> Option<Vec<Effect>> {
        let form = self.open_report()?.form_for_hours();
        let Some((story, day, entered)) = form else {
            self.messages.inform(NO_STORY);
            return Some(Vec::new());
        };
        // As long as the engine still has it, its form knows whether Jira may have it.
        if let Some(EnteredState::Sent { post, .. }) = entered.as_ref().map(|x| x.state)
            && let Some(snapshot) = &self.snapshot
            && snapshot.posts.iter().any(|unsent| unsent.id == post)
        {
            return Some(self.open_unsent(post));
        }
        let (key, kind) = (story.key.clone(), PostKind::Time);
        let heading = title(&key.0, &kind);
        let effects = self.open_post(PostRequest::Start { key, kind }, &heading);
        if let Some(posting) = self.posting() {
            posting.hours = Some(HoursForm {
                story,
                day,
                entered,
            });
        }
        Some(effects)
    }

    /// Whether the row in the report has a story, also one that isn't on the board.
    pub(in crate::ui::app) fn can_enter_hours(&self) -> bool {
        let report = self.open_report();
        report.is_some_and(|report| report.form_for_hours().is_some())
    }

    /// What the form has goes into the report, and Jira doesn't hear of it.
    pub(super) fn keep_hours_here(&mut self) -> Vec<Effect> {
        if self.engine != Engine::Connected {
            self.say_post_alone();
            return Vec::new();
        }
        let Some(posting) = self.posting() else {
            return Vec::new();
        };
        let (Some(form), Some(sheet)) = (&posting.hours, &mut posting.sheet) else {
            return Vec::new();
        };
        let entry = match form.read(sheet.input(), sheet) {
            Ok(entry) => entry,
            Err(why) => {
                sheet.problem = Some(why);
                return Vec::new();
            }
        };
        let instead_of = form.entered.as_ref().map(|entered| entered.id);
        let day = entry.day.strftime("%-d %B %Y");
        let mut said = format!("Added {} for {day}.", entry.name());
        let day = entry.day;
        if let Some(screen) = self.report_screen() {
            screen.hours.put(entry, instead_of);
            if !screen.has_day(day) {
                said += " This report doesn't have that day.";
            }
        }
        let effects = self.throw_post_away();
        self.messages.inform(&said);
        effects
    }

    /// The question before hours leave the report, if the form is about some.
    pub(super) fn question_to_take_out(&mut self) -> Option<Question> {
        let form = self.posting()?.hours.as_ref()?;
        let entered = form.entered.as_ref()?;
        let text = format!("Take {} out of the report?", entered.name());
        Some(Question::post(&text, PostYes::TakeOut(entered.id)))
    }

    pub(super) fn take_hours_out(&mut self, id: Uuid) -> Vec<Effect> {
        if let Some(screen) = self.report_screen() {
            screen.hours.take_out(id);
        }
        self.throw_post_away()
    }

    /// What the open form sends, if it is about hours in the report. If something in it is
    /// wrong, the engine says so.
    pub(super) fn hours_to_send(&mut self) -> Option<SentHours> {
        let posting = self.posting()?;
        let (form, sheet) = (posting.hours.as_ref()?, posting.sheet.as_ref()?);
        Some(SentHours {
            hours: form.read(sheet.input(), sheet).ok()?,
            instead_of: form.entered.as_ref().map(|entered| entered.id),
        })
    }

    /// `answer` is `None` if none will come any more. `post` is the draft that was sent.
    pub(super) fn follow_hours(
        &mut self,
        post: Option<Uuid>,
        sent: Option<SentHours>,
        answer: Option<&PostAnswer>,
    ) {
        let Some(post) = post else {
            return;
        };
        let has_it = match answer {
            Some(PostAnswer::Done(_) | PostAnswer::Careful(_)) => true,
            Some(PostAnswer::Failed(_)) | None => false,
            Some(_) => return,
        };
        let now = self.drawn_at.get();
        let zone = self.time_zone.clone();
        let of = self.report_screen().and_then(|screen| screen.of().cloned());
        let report = of.and_then(|of| self.looks.report(&Subject::Report(of)));
        let others = sent
            .as_ref()
            .map_or(0, |sent| HoursByHand::others(&sent.hours, report, &zone));
        let Some(screen) = self.report_screen() else {
            return;
        };
        if has_it {
            screen.hours.note_logged(post, now);
        }
        let Some(SentHours {
            mut hours,
            instead_of,
        }) = sent
        else {
            return;
        };
        if has_it {
            hours.state = EnteredState::Logged { at: now, others };
        } else if instead_of.is_some() {
            hours.state = EnteredState::Sent { post, others };
        } else {
            // They were never in the report.
            return;
        }
        screen.hours.put(hours, instead_of);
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
            self.messages.fail(GONE);
        }
    }
}
