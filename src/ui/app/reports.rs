//! The commands for the report of what was done.

mod text;

use std::path::{Path, PathBuf};

use jiff::ToSpan;
use jiff::civil::Date;
use uuid::Uuid;

use super::told::ToldWish;
use super::{App, Around, Effect, Front, NewFile, around, slides};
use crate::domain::report::{Detail, Period, ReportOf, Zone};
use crate::domain::{AiRequest, StoryService, Subject};
use crate::ui::Cmd;
use crate::ui::command::{DaysCommand, ReportCmd};
use crate::ui::hits::Target;
use crate::ui::saving::{FileAbout, Format};
use crate::ui::screens::looks::Looks;
use crate::ui::screens::report::{NOT_HERE, ReportScreen};
use crate::ui::text::{clean, width};

pub(super) use self::text::unsaved_text;

const NOT_OPEN: &str = "Open the report first, with :report.";
const OTHER_ENDING: &str =
    "The name has to end with .md or .csv, for example \":report save week.md\".";
const NO_TABLE: &str =
    "A text can only be saved as .md. Go back to the list first for a .csv file.";
/// How many days before today a report has where there is no sprint.
const DAYS_BEFORE: i64 = 13;
/// So much of a folder fits into the title of a list.
const FOLDER: usize = 40;

/// What reports and slides need beside their screens.
pub(super) struct Reports {
    /// Where the program was started, for the files that the user names.
    folder: PathBuf,
    /// The file with the look that a presentation gets.
    pub(super) demo_template: Option<PathBuf>,
    /// The ID of who was last logged in on GitHub, while a report can be here.
    pub(super) owner: Option<String>,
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

impl Reports {
    /// The title of a list with names of files.
    pub(super) fn save_in(&self) -> String {
        format!("Save in {}", end_of(&self.folder))
    }

    /// Where a file goes that the user calls so.
    pub(super) fn path_of(&self, name: &str, home: &Path) -> PathBuf {
        match name.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => self.folder.join(name),
        }
    }

    pub(super) fn write(&mut self, file: NewFile, front: &mut Front) -> Effect {
        self.saving += 1;
        slides::tell_making(&file, front);
        Effect::Save(Box::new(file))
    }

    pub(super) fn end_writing(&mut self, file: &NewFile, front: &mut Front) {
        self.saving = self.saving.saturating_sub(1);
        slides::end_making(file, front);
    }
}

/// The report, and all that its commands work with.
pub(super) struct ReportPart<'a> {
    screen: Option<&'a mut ReportScreen>,
    /// Whether nothing lies on top of it.
    is_open: bool,
    /// The text that an AI writes now.
    under_way: Option<Uuid>,
    looks: &'a mut Looks,
    own: &'a mut Reports,
    home: &'a Path,
    around: Around<'a>,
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

    pub(super) fn report(&mut self) -> ReportPart<'_> {
        let is_open = self.open_report().is_some();
        let under_way = self.request_under_way(|wanted| match wanted {
            AiRequest::Report { id, .. } => Some(*id),
            _ => None,
        });
        let mut pages = self.pages.iter_mut();
        ReportPart {
            screen: pages.find_map(|page| page.screen.report_mut()),
            is_open,
            under_way,
            looks: &mut self.looks,
            own: &mut self.reports,
            home: &self.panes.home,
            around: around!(self),
        }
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
}

impl ReportPart<'_> {
    /// The report, if nothing lies on top of it.
    fn open(&self) -> Option<&ReportScreen> {
        self.screen.as_deref().filter(|_| self.is_open)
    }

    pub(super) fn run(&mut self, cmd: ReportCmd) -> ToldWish {
        match cmd {
            ReportCmd::Open => {
                return ToldWish::OpenReport {
                    of: usual_report(&self.around),
                    has_all: false,
                };
            }
            ReportCmd::Save => return self.offer_files(),
            ReportCmd::Client => self.show(Detail::ForClient),
            ReportCmd::Full => self.show(Detail::All),
            ReportCmd::Text => return self.turn_to_text(),
        }
        ToldWish::Nothing
    }

    fn show(&mut self, detail: Detail) {
        if !self.is_open {
            self.say_not_open();
        } else if let Some(screen) = &mut self.screen {
            screen.show(detail);
        }
    }

    pub(super) fn run_typed(&mut self, command: Result<DaysCommand, String>) -> ToldWish {
        match command {
            Ok(DaysCommand::Days(first, last)) => match days(first, last, &mut self.around) {
                Some(of) => ToldWish::OpenReport {
                    of: Some(of),
                    has_all: first != last,
                },
                None => ToldWish::Nothing,
            },
            Ok(DaysCommand::Save(name)) => self.save_as(&name),
            Err(why) => {
                self.around.front.messages.fail(&why);
                ToldWish::Nothing
            }
        }
    }

    /// Shows this report and reads it anew. `has_all` says whether the page of all days
    /// comes first.
    pub(super) fn read(&mut self, of: ReportOf, has_all: bool) {
        if let Some(screen) = &mut self.screen {
            screen.open(of.clone(), has_all);
        }
        let at = Subject::Report(of);
        if self.looks.awaited() != Some(&at) {
            self.looks.read_again(&at);
        }
    }

    /// The report that the user looks at has to be about something, also before the first
    /// data and after another login.
    pub(super) fn settle(&mut self) {
        let usual = usual_report(&self.around);
        if let Some(screen) = &mut self.screen
            && screen.of().is_none()
            && let Some(of) = usual
        {
            screen.open(of, false);
        }
    }

    /// It was about somebody else.
    pub(super) fn forget(&mut self) {
        self.forget_texts();
        let dialogs = &mut self.around.front.dialogs;
        dialogs.retain(|dialog| !dialog.is_about_report());
        self.looks.forget_reports();
        if let Some(screen) = &mut self.screen {
            screen.forget();
        }
    }

    /// `None` if the command isn't for the report, or if the report can do it by itself.
    pub(super) fn run_on(&mut self, cmd: Cmd) -> Option<ToldWish> {
        let screen = self.open()?;
        if screen.shows_text() && matches!(cmd, Cmd::Reload | Cmd::Edit) {
            return Some(self.run_on_text(cmd));
        }
        match cmd {
            Cmd::Browser => {
                let links = screen.links_in_text();
                if screen.shows_text() && links.len() > 1 {
                    let entry = |(name, link)| (name, Target::Deed(link));
                    let entries = links.into_iter().map(entry).collect();
                    return Some(ToldWish::Choose("Which page?".into(), entries));
                }
                Some(ToldWish::Browse(screen.link()))
            }
            Cmd::Reload => {
                let at = Subject::Report(screen.of()?.clone());
                self.read_again(&at);
                Some(ToldWish::Nothing)
            }
            _ => None,
        }
    }

    fn read_again(&mut self, at: &Subject) {
        let front = &mut *self.around.front;
        if !front.finds_engine() {
            return;
        }
        if self.looks.awaited() == Some(at) {
            front.messages.inform("The report is on its way already.");
            return;
        }
        self.looks.read_again(at);
        front.messages.inform("Putting the report together again.");
    }

    fn say_not_open(&mut self) {
        let offer = Target::Typed(":report");
        let messages = &mut self.around.front.messages;
        messages.inform_with(NOT_OPEN, Some(offer));
    }

    /// Lets the user choose between the kinds of file, and shows their names.
    fn offer_files(&mut self) -> ToldWish {
        let Some(screen) = self.open() else {
            self.say_not_open();
            return ToldWish::Nothing;
        };
        let Some(name) = screen.name_of_file() else {
            self.around.front.messages.inform(NOT_HERE);
            return ToldWish::Nothing;
        };
        let entry = |format: Format, what: &str| {
            let label = format!("{name}.{} {what}", format.ending());
            (label, Target::SaveReport(format))
        };
        let mut entries = vec![entry(Format::Markdown, "(text)")];
        if !screen.shows_text() {
            entries.push(entry(Format::Csv, "(table)"));
        }
        ToldWish::Choose(self.own.save_in(), entries)
    }

    /// Under the name that the list has shown.
    pub(super) fn save(&mut self, format: Format) -> ToldWish {
        let name = self.open().and_then(ReportScreen::name_of_file);
        let Some(name) = name else {
            self.around.front.messages.inform(NOT_HERE);
            return ToldWish::Nothing;
        };
        self.save_as(&format!("{name}.{}", format.ending()))
    }

    fn save_as(&mut self, name: &str) -> ToldWish {
        let path = self.own.path_of(name, self.home);
        let Some(format) = Format::of(&path).filter(|_| !name.ends_with('/')) else {
            self.around.front.messages.fail(OTHER_ENDING);
            return ToldWish::Nothing;
        };
        let Some(screen) = self.open() else {
            self.say_not_open();
            return ToldWish::Nothing;
        };
        let for_client = screen.is_for_client();
        if let Some((id, text)) = screen.text_to_save() {
            if format == Format::Csv {
                self.around.front.messages.fail(NO_TABLE);
                return ToldWish::Nothing;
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
            self.around.front.messages.inform(NOT_HERE);
            return ToldWish::Nothing;
        };
        self.write(NewFile {
            path,
            text,
            about: FileAbout::Report { for_client, hours },
            replaces: false,
        })
    }

    fn write(&mut self, file: NewFile) -> ToldWish {
        ToldWish::Do(self.own.write(file, self.around.front))
    }

    pub(super) fn on_list_saved(&mut self, path: &Path, for_client: bool, hours: &[Uuid]) {
        if let Some(screen) = &mut self.screen {
            screen.hours.note_saved(hours);
        }
        self.tell_saved(path, for_client);
    }

    /// `saved` is the ID of the text, and how it was then.
    pub(super) fn on_text_saved(&mut self, path: &Path, for_client: bool, saved: (Uuid, &str)) {
        if let Some(screen) = &mut self.screen {
            screen.note_text_saved(saved.0, saved.1);
        }
        self.tell_saved(path, for_client);
    }

    fn tell_saved(&mut self, path: &Path, for_client: bool) {
        let path = path.to_string_lossy();
        let client = if for_client { " for a client:" } else { "" };
        let messages = &mut self.around.front.messages;
        messages.inform(&format!("Saved{client} {path}"));
    }
}

/// Says why if a report can't be about these days.
pub(super) fn days(first: Date, last: Date, around: &mut Around) -> Option<ReportOf> {
    match Period::of_days(first, last, around.time_zone) {
        Ok(period) => Some(ReportOf::Days(period)),
        Err(why) => {
            around.front.messages.fail(&why.to_string());
            None
        }
    }
}

/// The active sprint, or the last days. `None` as long as nobody knows the sprints.
/// GitHub can't be asked for one sprint of a Project.
pub(super) fn usual_report(around: &Around) -> Option<ReportOf> {
    let snapshot = around.snapshot?;
    let is_askable = snapshot.service == StoryService::Jira;
    let sprint = snapshot.sprints.iter().find(|sprint| sprint.active);
    if let Some(sprint) = sprint.filter(|_| is_askable) {
        let zone = Zone::of(around.time_zone);
        return Some(ReportOf::Sprint(sprint.id, zone));
    }
    let today = around.time_zone.to_datetime(around.drawn_at).date();
    let first = today.checked_sub(DAYS_BEFORE.days()).ok()?;
    let period = Period::of_days(first, today, around.time_zone);
    period.ok().map(ReportOf::Days)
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
