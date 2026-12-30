//! The two pages that tell what was done, the report and the slides: where they meet with the
//! rest of the window.

use uuid::Uuid;

use super::dialogs::Dialog;
use super::menu::Menu;
use super::questions::Question;
use super::{App, Effect, NewFile, SavedFile, reports, slides};
use crate::domain::report::{ReportOf, ToldPage};
use crate::domain::slides::SlidesByAi;
use crate::domain::{AiRequest, Person};
use crate::ui::command::{DaysCommand, ReportCmd, SlidesCmd};
use crate::ui::hits::Target;
use crate::ui::saving::{FileAbout, SavedGaps};
use crate::ui::{Cmd, ScreenId, browser};

/// What one of these pages wants and only the whole window can do.
pub(super) enum ToldWish {
    Nothing,
    Do(Effect),
    /// It can name an action as `{action}`.
    Say(String, Option<Target>),
    /// A title, and what the user can choose from.
    Choose(String, Vec<(String, Target)>),
    /// The page of a row, if it has one.
    Browse(Option<String>),
    /// The second one says whether the page of all days comes first.
    OpenReport(Option<ReportOf>, bool),
    OpenSlides(Option<ReportOf>),
    LetAi(AiRequest),
    StopAi(Uuid),
}

impl App {
    pub(super) fn run_report(&mut self, cmd: ReportCmd) -> Vec<Effect> {
        self.uncover();
        let wish = self.report().run(cmd);
        self.grant_told(wish)
    }

    pub(super) fn run_typed_report(&mut self, command: Result<DaysCommand, String>) -> Vec<Effect> {
        self.uncover();
        let wish = self.report().run_typed(command);
        self.grant_told(wish)
    }

    pub(super) fn run_slides(&mut self, cmd: SlidesCmd) -> Vec<Effect> {
        self.uncover();
        let wish = self.slides().run(cmd);
        self.grant_told(wish)
    }

    pub(super) fn run_typed_slides(&mut self, command: Result<DaysCommand, String>) -> Vec<Effect> {
        self.uncover();
        let wish = self.slides().run_typed(command);
        self.grant_told(wish)
    }

    /// `None` if the command isn't for these pages, or if they can do it by themselves.
    pub(super) fn run_on_told(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let wish = self.report().run_on(cmd);
        let wish = wish.or_else(|| self.slides().run_on(cmd))?;
        Some(self.grant_told(wish))
    }

    pub(super) fn grant_told(&mut self, wish: ToldWish) -> Vec<Effect> {
        match wish {
            ToldWish::Nothing => {}
            ToldWish::Do(effect) => return vec![effect],
            ToldWish::Say(text, offer) => self.say_with_keys(text, offer),
            ToldWish::Choose(title, entries) => self.list_choices(&title, entries),
            ToldWish::Browse(link) => return self.open_deed(link),
            ToldWish::OpenReport(of, has_all) => {
                self.show(ScreenId::Report);
                if let Some(of) = of {
                    self.report().read(of, has_all);
                }
            }
            ToldWish::OpenSlides(of) => {
                self.show(ScreenId::Slides);
                if let Some(of) = of {
                    self.slides().read(of);
                }
            }
            ToldWish::LetAi(request) => {
                let account = self.account();
                return self.send_to_ai(account, request);
            }
            ToldWish::StopAi(id) => return self.stop_ai(id),
        }
        Vec::new()
    }

    fn say_with_keys(&mut self, text: String, offer: Option<Target>) {
        let text = self.with_keys(text);
        self.front.messages.inform_with(&text, offer);
    }

    fn list_choices(&mut self, title: &str, entries: Vec<(String, Target)>) {
        let menu = Menu::new(title, entries, self.subject());
        self.front.dialogs.extend(menu.map(Dialog::Menu));
    }

    /// Addresses come from outside, so only pages of Jira and GitHub are opened.
    pub(super) fn open_deed(&mut self, link: Option<String>) -> Vec<Effect> {
        let Some(link) = link else {
            self.front.messages.inform("This row has no page.");
            return Vec::new();
        };
        if self.demo {
            let text = "What was done in the demo has no page.";
            self.front.messages.inform(text);
            return Vec::new();
        }
        if let Some(page) = browser::page_on_github(&link) {
            self.front
                .messages
                .inform("Opening the page in the browser.");
            return vec![Effect::Browse(page)];
        }
        self.browse("this row", |site| browser::address(&link, site))
    }

    pub(super) fn on_told(&mut self, id: Option<Uuid>, told: ToldPage) {
        if let Some(text) = self.report().on_told(id, told) {
            self.inform_with_keys(text);
        }
    }

    pub(super) fn on_slides_written(&mut self, written: SlidesByAi) {
        if let Some((text, offer)) = self.slides().on_written(written) {
            self.say_with_keys(text, offer);
        }
    }

    /// These pages have to be about something, also before the first data and after another
    /// login.
    pub(super) fn settle_told(&mut self) {
        self.report().settle();
        self.slides().settle();
    }

    /// Somebody else can be logged in on GitHub now, also after a time without anybody. An
    /// engine that has just started doesn't know the login yet.
    pub(super) fn follow_report_owner(&mut self, me: Option<&Person>) {
        let Some(me) = me else {
            return;
        };
        let before = self.reports.owner.replace(me.id.clone());
        if before.is_some_and(|before| before != me.id) {
            self.forget_reports();
            self.slides().drop_read();
        }
    }

    /// It was about somebody else.
    pub(super) fn forget_reports(&mut self) {
        self.drop_waiting_reports();
        self.report().forget();
    }

    /// The pages that the user worked on, and that the end of the program would lose.
    pub(super) fn unsaved_pages(&self) -> [Option<String>; 3] {
        let mut pages = self.pages.iter();
        let slides = pages.find_map(|page| page.screen.slides());
        let mut pages = self.pages.iter();
        let report = pages.find_map(|page| page.screen.report());
        [
            slides.and_then(slides::unsaved),
            self.unsaved_hours(),
            report.and_then(reports::unsaved_text),
        ]
    }

    /// What became of [`Effect::Save`].
    pub fn on_saved(&mut self, file: NewFile, saved: Result<SavedFile, String>) {
        self.reports.end_writing(&file, &mut self.front);
        match saved {
            Ok(SavedFile::Done) => self.tell_saved(&file, &SavedGaps::default()),
            Ok(SavedFile::WithGaps(gaps)) => self.tell_saved(&file, &gaps),
            Ok(SavedFile::NeedsPandoc(why)) => {
                if let Some(entry) = slides::markdown_instead(&file) {
                    self.list_choices(&why, vec![entry]);
                }
            }
            Ok(SavedFile::IsThere(behind)) => {
                let question = Question::replace_file(file, behind);
                self.front.ask_later(question);
            }
            Err(why) => self.front.messages.fail(&why),
        }
    }

    fn tell_saved(&mut self, file: &NewFile, gaps: &SavedGaps) {
        match &file.about {
            FileAbout::Report { for_client, hours } => {
                self.report().on_list_saved(&file.path, *for_client, hours);
            }
            FileAbout::ReportText { for_client, id } => {
                let saved = (*id, &*file.text);
                self.report().on_text_saved(&file.path, *for_client, saved);
            }
            FileAbout::Slides(slides) => self.slides().on_saved(&file.path, slides, gaps),
        }
    }
}
