//! The commands for the slides of a demo.

mod text;

use std::path::{Path, PathBuf};

use super::reports::end_of;
use super::{App, Effect, NewFile};
use crate::domain::report::{Missing, ReportOf};
use crate::domain::slides::{AgentsOnSlides, Deck};
use crate::domain::{StoryKey, Subject};
use crate::ui::command::{DaysCommand, SlidesCmd};
use crate::ui::hits::Target;
use crate::ui::saving::{FileAbout, SavedGaps, SlidesFormat, SlidesInFile};
use crate::ui::screens::slides::{NOT_HERE, SlidesScreen};
use crate::ui::text::clean;
use crate::ui::{Cmd, ScreenId};

/// So many characters of the title are in the name of a file.
const LONGEST_NAME: usize = 40;
const NOT_OPEN: &str = "Open the slides first, with :demo.";
const OTHER_ENDING: &str =
    "The name has to end with .md or .pptx, for example \":demo save demo.pptx\".";
/// It can take a moment.
const MAKING: &str = "Making the presentation...";
const LAST_DAYS: &str = "The last 14 days";
const WITH_AGENTS: &str = "Say where agents worked";
const WITHOUT_AGENTS: &str = "Without agents";
/// How many stories or pictures a message names.
const MOST_NAMED: usize = 3;

impl App {
    fn slides_screen(&mut self) -> Option<&mut SlidesScreen> {
        let mut pages = self.pages.iter_mut();
        pages.find_map(|page| page.screen.slides_mut())
    }

    /// The slides, if nothing lies on top of them.
    pub(super) fn open_slides(&self) -> Option<&SlidesScreen> {
        if self.detail.is_some() || self.is_covered() {
            return None;
        }
        self.pages.get(self.open)?.screen.slides()
    }

    pub(super) fn run_slides(&mut self, cmd: SlidesCmd) -> Vec<Effect> {
        self.uncover();
        match cmd {
            SlidesCmd::Open => self.open_usual_slides(),
            SlidesCmd::Save => self.offer_slides(),
            SlidesCmd::Text => return self.write_slide_texts(),
        }
        Vec::new()
    }

    pub(super) fn run_typed_slides(&mut self, command: Result<DaysCommand, String>) -> Vec<Effect> {
        self.uncover();
        match command {
            Ok(DaysCommand::Days(first, last)) => {
                if let Some(of) = self.days(first, last) {
                    self.read_slides(Some(of));
                }
                Vec::new()
            }
            Ok(DaysCommand::Save(name)) => self.save_slides_as(&name),
            Err(why) => {
                self.front.messages.fail(&why);
                Vec::new()
            }
        }
    }

    /// Teams often end a sprint before they show it. So the user is asked if these slides
    /// were about another one before.
    fn open_usual_slides(&mut self) {
        let usual = self.usual_report();
        let zone = self.time_zone.clone();
        let screen = self.slides_screen();
        let before = screen.zip(usual.as_ref());
        let before = before.map_or(Vec::new(), |(screen, usual)| screen.before(usual, &zone));
        let Some(usual) = usual.filter(|_| !before.is_empty()) else {
            return self.read_slides(self.usual_report());
        };
        let name = self.name_of_usual(&usual);
        let all = before.into_iter().chain([(name, usual)]);
        let entries = all.map(|(name, of)| (name, Target::OpenSlides(of)));
        self.list_choices("Which slides?", entries.collect());
    }

    fn name_of_usual(&self, of: &ReportOf) -> String {
        let sprints = self.snapshot.iter().flat_map(|snapshot| &snapshot.sprints);
        let sprint = match of {
            ReportOf::Sprint(id, _) => sprints.into_iter().find(|sprint| sprint.id == *id),
            ReportOf::Days(_) => None,
        };
        sprint.map_or_else(|| LAST_DAYS.into(), |sprint| sprint.name.clone())
    }

    /// Shows the slides about this and reads anew what they can be about.
    pub(super) fn read_slides(&mut self, of: Option<ReportOf>) {
        self.show(ScreenId::Slides);
        let Some(of) = of else {
            return;
        };
        self.note_usual_slides(&of);
        if let Some(screen) = self.slides_screen() {
            screen.open(of.clone());
        }
        let at = Subject::Slides(of);
        if self.looks.awaited() != Some(&at) {
            self.looks.read_again(&at);
        }
    }

    /// They have to be about something, also before the first data and after another login.
    pub(super) fn settle_slides(&mut self) {
        let mut pages = self.pages.iter_mut();
        let screen = pages.find_map(|page| page.screen.slides_mut());
        if let Some((screen, snapshot)) = screen.zip(self.snapshot.as_ref()) {
            screen.follow_sprints(snapshot);
        }
        let usual = self.usual_report();
        if let Some(screen) = self.slides_screen()
            && screen.of().is_none()
            && let Some(of) = usual
        {
            screen.open(of);
        }
        // Whoever never looks at them isn't asked about an old sprint.
        let shown = self.open_slides().and_then(SlidesScreen::of).cloned();
        if let Some(of) = shown {
            self.note_usual_slides(&of);
        }
    }

    fn note_usual_slides(&mut self, of: &ReportOf) {
        if self.usual_report().as_ref() != Some(of) {
            return;
        }
        let name = self.name_of_usual(of);
        if let Some(screen) = self.slides_screen() {
            screen.note_usual(of, &name);
        }
    }

    /// Somebody else is logged in on GitHub. The board and its stories are the same, so what
    /// the user has chosen and written stays.
    pub(super) fn read_slides_anew(&mut self) {
        if let Some(screen) = self.slides_screen() {
            screen.drop_read();
        }
    }

    /// They were about the stories of somebody else, who can have the same keys.
    pub(super) fn forget_slides(&mut self) {
        let has_texts = self.unsaved_slides().is_some();
        if let Some(screen) = self.slides_screen() {
            screen.forget();
        }
        if has_texts {
            self.front
                .messages
                .fail("The login changed, so your texts for the slides are gone.");
        }
    }

    /// Why the end of the program would lose something.
    pub(super) fn unsaved_slides(&self) -> Option<String> {
        let mut pages = self.pages.iter();
        let screen = pages.find_map(|page| page.screen.slides())?;
        let keys = screen.unsaved();
        match &keys[..] {
            [] => None,
            [key] => Some(format!("Your text for {} is in no file yet.", clean(key))),
            _ => {
                let names = named(keys.iter().map(|key| clean(key)).collect());
                Some(format!("Your texts for {names} are in no file yet."))
            }
        }
    }

    /// `None` if the command isn't for the slides, or if they can do it by themselves.
    pub(super) fn run_on_slides(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let screen = self.open_slides()?;
        match cmd {
            Cmd::Browser => {
                let link = screen.link();
                Some(self.open_deed(link))
            }
            Cmd::Reload => {
                let at = Subject::Slides(screen.of()?.clone());
                self.read_stories_again(&at);
                Some(Vec::new())
            }
            Cmd::Copy => Some(self.offer_copy()),
            Cmd::Edit => Some(self.edit_slide()),
            _ => None,
        }
    }

    fn read_stories_again(&mut self, at: &Subject) {
        if !self.front.finds_engine() {
            return;
        }
        if self.looks.awaited() == Some(at) {
            self.front
                .messages
                .inform("The stories are on their way already.");
        } else {
            self.looks.read_again(at);
            self.front.messages.inform("Reading the stories again.");
        }
    }

    fn edit_slide(&mut self) -> Vec<Effect> {
        let Some(screen) = self.slides_screen() else {
            return Vec::new();
        };
        match screen.edit() {
            Ok(text) => vec![Effect::EditText(text)],
            Err(why) => {
                let text = self.with_keys(why);
                self.front.messages.inform(&text);
                Vec::new()
            }
        }
    }

    /// What came back from the user's editor. `false` if it wasn't a slide.
    pub(super) fn on_slide_text(&mut self, text: Option<&str>) -> bool {
        self.slides_screen()
            .is_some_and(|screen| screen.on_edited(text))
    }

    /// The slides as they would be saved now. Says why if there are none.
    fn deck_to_give(&mut self) -> Option<Deck> {
        let Some(screen) = self.open_slides() else {
            let offer = Target::Typed(":demo");
            self.front.messages.inform_with(NOT_OPEN, Some(offer));
            return None;
        };
        let deck = screen.deck();
        let nothing = screen.nothing_to_give();
        match (deck, nothing) {
            (Some(deck), None) => Some(deck),
            (_, why) => {
                let text = self.with_keys(why.unwrap_or(NOT_HERE).into());
                self.front.messages.inform(&text);
                None
            }
        }
    }

    /// Lets the user choose what to write, under a name that they see.
    fn offer_slides(&mut self) {
        let Some(deck) = self.deck_to_give() else {
            return;
        };
        let name = name_of_file(&deck.title);
        let entry = |format: SlidesFormat| {
            let name = format!("{name}.{}", format.ending());
            let path = self.path_of(&name);
            (labeled(&name, format), Target::SaveSlides(path, None))
        };
        let entries = vec![
            entry(SlidesFormat::Markdown),
            entry(SlidesFormat::PowerPoint),
        ];
        self.list_choices(&self.save_in(), entries);
    }

    /// The user has to know what others will read, so each choice says only that.
    fn offer_agents(&mut self, path: &Path) {
        let entry = |label: &str, agents| {
            let target = Target::SaveSlides(path.to_path_buf(), Some(agents));
            (label.to_string(), target)
        };
        let entries = vec![
            entry(WITH_AGENTS, AgentsOnSlides::Named),
            entry(WITHOUT_AGENTS, AgentsOnSlides::LeftOut),
        ];
        self.list_choices(&format!("Save as {}", end_of(path)), entries);
    }

    /// Pandoc only runs once nothing has to be asked any more, and this is the last step
    /// before it.
    pub(super) fn tell_making(&mut self, file: &NewFile) {
        if is_presentation(file) {
            self.front.messages.inform(MAKING);
        }
    }

    pub(super) fn end_making(&mut self, file: &NewFile) {
        if is_presentation(file) {
            self.front.messages.take_back(MAKING);
        }
    }

    /// Nothing here can make the presentation that the user wanted.
    pub(super) fn offer_markdown(&mut self, file: &NewFile, why: &str) {
        let FileAbout::Slides(slides) = &file.about else {
            return;
        };
        let format = SlidesFormat::Markdown;
        let path = file.path.with_extension(format.ending());
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let label = labeled(&format!("Save {name} instead"), format);
        let target = Target::SaveSlides(path, Some(slides.agents));
        self.list_choices(why, vec![(label, target)]);
    }

    fn save_slides_as(&mut self, name: &str) -> Vec<Effect> {
        let path = self.path_of(name);
        if name.ends_with('/') || SlidesFormat::of(&path).is_none() {
            self.front.messages.fail(OTHER_ENDING);
            return Vec::new();
        }
        self.write_slides(path, None)
    }

    /// As they are now, which can be another moment than that of the question. `agents` is
    /// `None` as long as nobody was asked about them.
    pub(super) fn write_slides(
        &mut self,
        path: PathBuf,
        agents: Option<AgentsOnSlides>,
    ) -> Vec<Effect> {
        let Some(format) = SlidesFormat::of(&path) else {
            self.front.messages.fail(OTHER_ENDING);
            return Vec::new();
        };
        let Some(deck) = self.deck_to_give() else {
            return Vec::new();
        };
        if agents.is_none() && knows_of_agents(&deck) {
            self.offer_agents(&path);
            return Vec::new();
        }
        let agents = agents.unwrap_or(AgentsOnSlides::Named);
        let text = match format {
            SlidesFormat::Markdown => deck.markdown(agents),
            SlidesFormat::PowerPoint => String::new(),
        };
        let template = self.reports.demo_template.clone();
        self.write(NewFile {
            path,
            text,
            about: FileAbout::Slides(Box::new(SlidesInFile {
                deck,
                agents,
                format,
                template,
            })),
            replaces: false,
        })
    }

    fn offer_copy(&mut self) -> Vec<Effect> {
        let Some(deck) = self.deck_to_give() else {
            return Vec::new();
        };
        if !knows_of_agents(&deck) {
            return self.copy_slides(AgentsOnSlides::Named);
        }
        let entry = |label: &str, agents| (label.to_string(), Target::CopySlides(agents));
        let entries = vec![
            entry(WITH_AGENTS, AgentsOnSlides::Named),
            entry(WITHOUT_AGENTS, AgentsOnSlides::LeftOut),
        ];
        self.list_choices("Copy the slides", entries);
        Vec::new()
    }

    pub(super) fn copy_slides(&mut self, agents: AgentsOnSlides) -> Vec<Effect> {
        let Some(deck) = self.deck_to_give() else {
            return Vec::new();
        };
        let slides = match deck.slides.len() {
            1 => "1 slide".into(),
            count => format!("{count} slides"),
        };
        let said = format!("Copied {slides} as Markdown.");
        let dropped = deck.dropped.iter().map(|story| &story.key);
        self.front.messages.inform(&with_dropped(said, dropped));
        vec![Effect::Copy(deck.markdown(agents))]
    }

    pub(super) fn on_slides_saved(&mut self, path: &str, slides: &SlidesInFile, gaps: &SavedGaps) {
        if let Some(screen) = self.slides_screen() {
            screen.saved(&slides.deck.slides);
        }
        let dropped = slides.deck.dropped.iter().map(|story| &story.key);
        let is_whole = slides.deck.dropped.is_empty() && *gaps == SavedGaps::default();
        let dot = if is_whole { "" } else { "." };
        let mut said = with_dropped(format!("Saved {path}{dot}"), dropped);
        let lacks = lacks(gaps);
        if !lacks.is_empty() {
            said = format!("{said} {}", lacks.join(". "));
        }
        self.front.messages.inform(&said);
    }
}

fn is_presentation(file: &NewFile) -> bool {
    match &file.about {
        FileAbout::Slides(slides) => slides.format == SlidesFormat::PowerPoint,
        FileAbout::Report { .. } | FileAbout::ReportText { .. } => false,
    }
}

/// Such as `demo.md (text)`.
fn labeled(name: &str, format: SlidesFormat) -> String {
    let what = match format {
        SlidesFormat::Markdown => "text",
        SlidesFormat::PowerPoint => "PowerPoint",
    };
    format!("{name} ({what})")
}

/// A sentence for each thing that isn't in the file, without the dot at its end.
fn lacks(gaps: &SavedGaps) -> Vec<String> {
    let SavedGaps {
        missing,
        unfit,
        layouts,
    } = gaps;
    let sentence = |paths: &[PathBuf], one: &str, more: &str| {
        let names: Vec<_> = paths
            .iter()
            .map(|x| x.to_string_lossy().into_owned())
            .collect();
        let start = if names.len() == 1 { one } else { more };
        (!names.is_empty()).then(|| format!("{start}: {}", named(names)))
    };
    let missing = sentence(
        missing,
        "This picture isn't there",
        "These pictures aren't there",
    );
    let unfit = sentence(
        unfit,
        "This picture is left out, since it isn't a PNG, JPEG or GIF file that can be read",
        "These pictures are left out, since they aren't PNG, JPEG or GIF files that can be read",
    );
    let quoted: Vec<_> = layouts.iter().map(|name| format!("\"{name}\"")).collect();
    let layout = if quoted.len() == 1 {
        "layout"
    } else {
        "layouts"
    };
    let layouts = (!quoted.is_empty()).then(|| {
        let names = named(quoted);
        format!("Your template has no {layout} {names}, so some slides have another look")
    });
    [missing, unfit, layouts].into_iter().flatten().collect()
}

/// Whether the slides would say something about agents.
fn knows_of_agents(deck: &Deck) -> bool {
    let mut gaps = deck.unread.iter();
    deck.slides.iter().any(|slide| slide.by_agent) || gaps.any(|gap| gap.what == Missing::WhoDidIt)
}

/// The user has chosen these, so they have to know that nobody sees them.
fn with_dropped<'a>(said: String, dropped: impl Iterator<Item = &'a StoryKey>) -> String {
    let keys: Vec<String> = dropped.map(|key| clean(&key.0)).collect();
    let they = match keys.len() {
        0 => return said,
        1 => "it doesn't",
        _ => "they don't",
    };
    let names = named(keys);
    format!("{said} Without a slide, because {they} count as finished now: {names}.")
}

/// Such as `PAY-1, PAY-2 and 3 others`.
pub(super) fn named(mut names: Vec<String>) -> String {
    let others = names.len().saturating_sub(MOST_NAMED);
    if others > 0 {
        // "1 other" is no shorter than its name.
        names.truncate(MOST_NAMED - 1);
        return format!("{} and {} others", names.join(", "), others + 1);
    }
    let last = names.pop().unwrap_or_default();
    if names.is_empty() {
        last
    } else {
        format!("{} and {last}", names.join(", "))
    }
}

/// Without an ending. The title comes from Jira, so only letters and digits of it count.
fn name_of_file(title: &str) -> String {
    let title = title.to_lowercase();
    let words = title.split(|c: char| !c.is_alphanumeric());
    let mut name = String::from("demo");
    for word in words.filter(|word| !word.is_empty()) {
        if name.chars().count() + word.chars().count() > LONGEST_NAME {
            break;
        }
        name.push('-');
        name.push_str(word);
    }
    name
}
