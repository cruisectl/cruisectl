//! The commands for the report of what was done.

mod text;

use std::path::{Path, PathBuf};

use jiff::ToSpan;
use jiff::civil::Date;

use super::dialogs::Dialog;
use super::menu::Menu;
use super::questions::Question;
use super::{App, Effect, NewFile, SavedFile};
use crate::domain::report::{Detail, Period, ReportOf, Zone};
use crate::domain::{Person, StoryService, Subject};
use crate::ui::browser;
use crate::ui::command::{DaysCommand, ReportCmd};
use crate::ui::hits::Target;
use crate::ui::saving::{FileAbout, Format, SavedGaps};
use crate::ui::screens::report::{NOT_HERE, ReportScreen};
use crate::ui::text::{clean, width};
use crate::ui::{Cmd, ScreenId};

const NOT_OPEN: &str = "Open the report first, with :report.";
const OTHER_ENDING: &str =
    "The name has to end with .md or .csv, for example \":report save week.md\".";
const NO_TABLE: &str =
    "A text can only be saved as .md. Go back to the list first for a .csv file.";
/// How many days before today a report has where there is no sprint.
const DAYS_BEFORE: i64 = 13;
/// So much of a folder fits into the title of a list.
const FOLDER: usize = 40;

/// What reports need beside their screen.
pub(super) struct Reports {
    /// Where the program was started, for the files that the user names.
    folder: PathBuf,
    /// The file with the look that a presentation gets.
    pub(super) demo_template: Option<PathBuf>,
    /// The ID of who was last logged in on GitHub, while a report can be here.
    owner: Option<String>,
    /// How many files are being written.
    pub(super) saving: usize,
}

impl Default for Reports {
    fn default() -> Self {
        Self {
            folder: PathBuf::from("/"),
            demo_template: None,
            owner: None,
            saving: 0,
        }
    }
}

impl App {
    /// Where files go that the user names without a folder.
    #[must_use]
    pub fn with_folder(mut self, folder: PathBuf) -> Self {
        self.reports.folder = folder;
        self
    }

    /// The file with the look that a presentation gets.
    #[must_use]
    pub fn with_demo_template(mut self, template: Option<PathBuf>) -> Self {
        self.reports.demo_template = template;
        self
    }

    pub(super) fn report_screen(&mut self) -> Option<&mut ReportScreen> {
        let mut pages = self.pages.iter_mut();
        pages.find_map(|page| page.screen.report_mut())
    }

    /// The report, if nothing lies on top of it.
    pub(super) fn open_report(&self) -> Option<&ReportScreen> {
        if self.detail.is_some() || self.is_covered() {
            return None;
        }
        self.pages.get(self.open)?.screen.report()
    }

    /// Whether it is open, and there to be saved.
    pub(super) fn has_report(&self) -> bool {
        self.open_report()
            .is_some_and(|report| report.name_of_file().is_some())
    }

    pub(super) fn run_report(&mut self, cmd: ReportCmd) -> Vec<Effect> {
        self.uncover();
        match cmd {
            ReportCmd::Open => {
                let of = self.usual_report();
                self.read_report(of, false);
            }
            ReportCmd::Save => self.offer_files(),
            ReportCmd::Client => self.show_report(Detail::ForClient),
            ReportCmd::Full => self.show_report(Detail::All),
            ReportCmd::Text => return self.turn_to_text(),
        }
        Vec::new()
    }

    fn show_report(&mut self, detail: Detail) {
        if self.open_report().is_none() {
            self.say_not_open();
        } else if let Some(screen) = self.report_screen() {
            screen.show(detail);
        }
    }

    pub(super) fn run_typed_report(&mut self, command: Result<DaysCommand, String>) -> Vec<Effect> {
        self.uncover();
        match command {
            Ok(DaysCommand::Days(first, last)) => {
                if let Some(of) = self.days(first, last) {
                    self.read_report(Some(of), first != last);
                }
                Vec::new()
            }
            Ok(DaysCommand::Save(name)) => self.save_as(&name),
            Err(why) => {
                self.front.messages.fail(&why);
                Vec::new()
            }
        }
    }

    /// Says why if a report can't be about these days.
    pub(super) fn days(&mut self, first: Date, last: Date) -> Option<ReportOf> {
        match Period::of_days(first, last, &self.time_zone) {
            Ok(period) => Some(ReportOf::Days(period)),
            Err(why) => {
                self.front.messages.fail(&why.to_string());
                None
            }
        }
    }

    /// The active sprint, or the last days. `None` as long as nobody knows the sprints.
    /// GitHub can't be asked for one sprint of a Project.
    pub(super) fn usual_report(&self) -> Option<ReportOf> {
        let snapshot = self.snapshot.as_ref()?;
        let is_askable = snapshot.service == StoryService::Jira;
        let sprint = snapshot.sprints.iter().find(|sprint| sprint.active);
        if let Some(sprint) = sprint.filter(|_| is_askable) {
            let zone = Zone::of(&self.time_zone);
            return Some(ReportOf::Sprint(sprint.id, zone));
        }
        let today = self.today();
        let first = today.checked_sub(DAYS_BEFORE.days()).ok()?;
        let period = Period::of_days(first, today, &self.time_zone);
        period.ok().map(ReportOf::Days)
    }

    fn today(&self) -> Date {
        self.time_zone.to_datetime(self.drawn_at.get()).date()
    }

    /// Shows this report and reads it anew. `has_all` says whether the page of all days
    /// comes first.
    fn read_report(&mut self, of: Option<ReportOf>, has_all: bool) {
        self.show(ScreenId::Report);
        let Some(of) = of else {
            return;
        };
        if let Some(screen) = self.report_screen() {
            screen.open(of.clone(), has_all);
        }
        let at = Subject::Report(of);
        if self.looks.awaited() != Some(&at) {
            self.looks.read_again(&at);
        }
    }

    /// The report that the user looks at has to be about something, also before the first
    /// data and after another login.
    pub(super) fn settle_report(&mut self) {
        let usual = self.usual_report();
        if let Some(screen) = self.report_screen()
            && screen.of().is_none()
            && let Some(of) = usual
        {
            screen.open(of, false);
        }
        self.settle_slides();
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
            self.read_slides_anew();
        }
    }

    /// It was about somebody else.
    pub(super) fn forget_reports(&mut self) {
        self.forget_report_texts();
        self.front
            .dialogs
            .retain(|dialog| !dialog.is_about_report());
        self.looks.forget_reports();
        if let Some(screen) = self.report_screen() {
            screen.forget();
        }
    }

    /// For the pages that tell what was done.
    pub(super) fn run_on_told(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let effects = self.run_on_report(cmd);
        effects.or_else(|| self.run_on_slides(cmd))
    }

    /// `None` if the command isn't for the report, or if the report can do it by itself.
    fn run_on_report(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let screen = self.open_report()?;
        if screen.shows_text() && matches!(cmd, Cmd::Reload | Cmd::Edit) {
            return Some(self.run_on_text(cmd));
        }
        match cmd {
            Cmd::Browser => {
                let links = screen.links_in_text();
                if screen.shows_text() && links.len() > 1 {
                    let entry = |(name, link)| (name, Target::Deed(link));
                    self.list_choices("Which page?", links.into_iter().map(entry).collect());
                    return Some(Vec::new());
                }
                let link = screen.link();
                Some(self.open_deed(link))
            }
            Cmd::Reload => {
                let at = Subject::Report(screen.of()?.clone());
                self.read_report_again(&at);
                Some(Vec::new())
            }
            _ => None,
        }
    }

    fn read_report_again(&mut self, at: &Subject) {
        if !self.front.finds_engine() {
            return;
        }
        if self.looks.awaited() == Some(at) {
            self.front
                .messages
                .inform("The report is on its way already.");
            return;
        }
        self.looks.read_again(at);
        self.front
            .messages
            .inform("Putting the report together again.");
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

    fn say_not_open(&mut self) {
        let offer = Target::Typed(":report");
        self.front.messages.inform_with(NOT_OPEN, Some(offer));
    }

    /// Lets the user choose between the kinds of file, and shows their names.
    fn offer_files(&mut self) {
        let Some(screen) = self.open_report() else {
            return self.say_not_open();
        };
        let Some(name) = screen.name_of_file() else {
            return self.front.messages.inform(NOT_HERE);
        };
        let entry = |format: Format, what: &str| {
            let label = format!("{name}.{} {what}", format.ending());
            (label, Target::SaveReport(format))
        };
        let mut entries = vec![entry(Format::Markdown, "(text)")];
        if !screen.shows_text() {
            entries.push(entry(Format::Csv, "(table)"));
        }
        self.list_choices(&self.save_in(), entries);
    }

    /// The title of a list with names of files.
    pub(super) fn save_in(&self) -> String {
        format!("Save in {}", end_of(&self.reports.folder))
    }

    pub(super) fn list_choices(&mut self, title: &str, entries: Vec<(String, Target)>) {
        let menu = Menu::new(title, entries, self.subject());
        self.front.dialogs.extend(menu.map(Dialog::Menu));
    }

    /// Where a file goes that the user calls so.
    pub(super) fn path_of(&self, name: &str) -> PathBuf {
        match name.strip_prefix("~/") {
            Some(rest) => self.panes.home.join(rest),
            None => self.reports.folder.join(name),
        }
    }

    /// Under the name that the list has shown.
    pub(super) fn save_report(&mut self, format: Format) -> Vec<Effect> {
        let name = self.open_report().and_then(ReportScreen::name_of_file);
        let Some(name) = name else {
            self.front.messages.inform(NOT_HERE);
            return Vec::new();
        };
        self.save_as(&format!("{name}.{}", format.ending()))
    }

    fn save_as(&mut self, name: &str) -> Vec<Effect> {
        let path = self.path_of(name);
        let Some(format) = Format::of(&path).filter(|_| !name.ends_with('/')) else {
            self.front.messages.fail(OTHER_ENDING);
            return Vec::new();
        };
        let Some(screen) = self.open_report() else {
            self.say_not_open();
            return Vec::new();
        };
        let for_client = screen.is_for_client();
        if let Some((id, text)) = screen.text_to_save() {
            if format == Format::Csv {
                self.front.messages.fail(NO_TABLE);
                return Vec::new();
            }
            return self.write(NewFile {
                path,
                text,
                about: FileAbout::ReportText { for_client, id },
                replaces: false,
            });
        }
        let hours = screen.hours_on_page();
        let Some(text) = screen.text(format) else {
            self.front.messages.inform(NOT_HERE);
            return Vec::new();
        };
        self.write(NewFile {
            path,
            text,
            about: FileAbout::Report { for_client, hours },
            replaces: false,
        })
    }

    pub(super) fn write(&mut self, file: NewFile) -> Vec<Effect> {
        self.reports.saving += 1;
        self.tell_making(&file);
        vec![Effect::Save(Box::new(file))]
    }

    /// What became of [`Effect::Save`].
    pub fn on_saved(&mut self, file: NewFile, saved: Result<SavedFile, String>) {
        self.reports.saving = self.reports.saving.saturating_sub(1);
        self.end_making(&file);
        match saved {
            Ok(SavedFile::Done) => self.tell_saved(&file, &SavedGaps::default()),
            Ok(SavedFile::WithGaps(gaps)) => self.tell_saved(&file, &gaps),
            Ok(SavedFile::NeedsPandoc(why)) => self.offer_markdown(&file, &why),
            Ok(SavedFile::IsThere(behind)) => {
                let question = Question::replace_file(file, behind);
                self.front.ask_later(question);
            }
            Err(why) => self.front.messages.fail(&why),
        }
    }

    fn tell_saved(&mut self, file: &NewFile, gaps: &SavedGaps) {
        let path = file.path.to_string_lossy();
        let screen = self.report_screen();
        let for_client = match &file.about {
            FileAbout::Report { for_client, hours } => {
                if let Some(screen) = screen {
                    screen.hours.note_saved(hours);
                }
                *for_client
            }
            FileAbout::ReportText { for_client, id } => {
                if let Some(screen) = screen {
                    screen.note_text_saved(*id, &file.text);
                }
                *for_client
            }
            FileAbout::Slides(slides) => return self.on_slides_saved(&path, slides, gaps),
        };
        let client = if for_client { " for a client:" } else { "" };
        self.front.messages.inform(&format!("Saved{client} {path}"));
    }
}

/// The name of a folder or a file, whose end says the most.
pub(super) fn end_of(folder: &Path) -> String {
    let name = clean(&folder.to_string_lossy());
    if width(&name) <= FOLDER {
        return name;
    }
    let parts: Vec<&str> = name.split('/').collect();
    let mut end = String::new();
    for part in parts.iter().rev() {
        let longer = format!("/{part}{end}");
        if width(&longer) >= FOLDER {
            break;
        }
        end = longer;
    }
    if end.is_empty() {
        // Even the last part is too long.
        let mut start = name.len();
        for (at, _) in name.char_indices().rev() {
            if width(&name[at..]) >= FOLDER {
                break;
            }
            start = at;
        }
        end = name[start..].into();
    }
    format!("...{end}")
}
