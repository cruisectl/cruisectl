//! The commands for the slides of a demo.

mod text;

use std::path::{Path, PathBuf};

use uuid::Uuid;

use super::reports::{Reports, days, end_of, usual_report};
use super::told::ToldWish;
use super::{App, Around, Effect, Front, NewFile, around};
use crate::domain::report::{Missing, ReportOf};
use crate::domain::slides::{AgentsOnSlides, Deck};
use crate::domain::{AiRequest, StoryKey, Subject};
use crate::ui::Cmd;
use crate::ui::command::{DaysCommand, SlidesCmd};
use crate::ui::hits::Target;
use crate::ui::saving::{FileAbout, SavedGaps, SlidesFormat, SlidesInFile};
use crate::ui::screens::looks::Looks;
use crate::ui::screens::slides::{NOT_HERE, SlidesScreen};
use crate::ui::text::clean;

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

/// The slides, and all that their commands work with.
pub(super) struct SlidesPart<'a> {
    screen: Option<&'a mut SlidesScreen>,
    /// Whether nothing lies on top of them.
    is_open: bool,
    /// The texts that an AI writes now.
    under_way: Option<Uuid>,
    looks: &'a mut Looks,
    own: &'a mut Reports,
    home: &'a Path,
    around: Around<'a>,
}

impl App {
    pub(super) fn slides(&mut self) -> SlidesPart<'_> {
        let is_open = self.open_slides().is_some();
        let under_way = self.request_under_way(|wanted| match wanted {
            AiRequest::Slides { id, .. } => Some(*id),
            _ => None,
        });
        let mut pages = self.pages.iter_mut();
        SlidesPart {
            screen: pages.find_map(|page| page.screen.slides_mut()),
            is_open,
            under_way,
            looks: &mut self.looks,
            own: &mut self.reports,
            home: &self.panes.home,
            around: around!(self),
        }
    }

    /// The slides, if nothing lies on top of them.
    pub(super) fn open_slides(&self) -> Option<&SlidesScreen> {
        if self.detail.is_some() || self.is_covered() {
            return None;
        }
        self.pages.get(self.open)?.screen.slides()
    }
}

impl SlidesPart<'_> {
    /// The slides, if nothing lies on top of them.
    fn open(&self) -> Option<&SlidesScreen> {
        self.screen.as_deref().filter(|_| self.is_open)
    }

    pub(super) fn run(&mut self, cmd: SlidesCmd) -> ToldWish {
        match cmd {
            SlidesCmd::Open => self.open_usual(),
            SlidesCmd::Save => self.offer_files(),
            SlidesCmd::Text => self.write_texts(),
        }
    }

    pub(super) fn run_typed(&mut self, command: Result<DaysCommand, String>) -> ToldWish {
        match command {
            Ok(DaysCommand::Days(first, last)) => match days(first, last, &mut self.around) {
                Some(of) => ToldWish::OpenSlides(Some(of)),
                None => ToldWish::Nothing,
            },
            Ok(DaysCommand::Save(name)) => self.save_as(&name),
            Err(why) => {
                self.around.front.messages.fail(&why);
                ToldWish::Nothing
            }
        }
    }

    /// Teams often end a sprint before they show it. So the user is asked if these slides
    /// were about another one before.
    fn open_usual(&self) -> ToldWish {
        let Some(usual) = usual_report(&self.around) else {
            return ToldWish::OpenSlides(None);
        };
        let screen = self.screen.as_deref();
        let before = screen.map(|screen| screen.before(&usual, self.around.time_zone));
        let before = before.unwrap_or_default();
        if before.is_empty() {
            return ToldWish::OpenSlides(Some(usual));
        }
        let name = self.name_of_usual(&usual);
        let all = before.into_iter().chain([(name, usual)]);
        let entries = all.map(|(name, of)| (name, Target::OpenSlides(of)));
        ToldWish::Choose("Which slides?".into(), entries.collect())
    }

    fn name_of_usual(&self, of: &ReportOf) -> String {
        let sprints = self.around.snapshot.iter().flat_map(|s| &s.sprints);
        let sprint = match of {
            ReportOf::Sprint(id, _) => sprints.into_iter().find(|sprint| sprint.id == *id),
            ReportOf::Days(_) => None,
        };
        sprint.map_or_else(|| LAST_DAYS.into(), |sprint| sprint.name.clone())
    }

    /// Reads anew what the slides can be about.
    pub(super) fn read(&mut self, of: ReportOf) {
        self.note_usual(&of);
        if let Some(screen) = &mut self.screen {
            screen.open(of.clone());
        }
        let at = Subject::Slides(of);
        if self.looks.awaited() != Some(&at) {
            self.looks.read_again(&at);
        }
    }

    /// They have to be about something, also before the first data and after another login.
    pub(super) fn settle(&mut self) {
        let usual = usual_report(&self.around);
        if let Some(screen) = &mut self.screen {
            if let Some(snapshot) = self.around.snapshot {
                screen.follow_sprints(snapshot);
            }
            if screen.of().is_none()
                && let Some(of) = usual
            {
                screen.open(of);
            }
        }
        // Whoever never looks at them isn't asked about an old sprint.
        let shown = self.open().and_then(SlidesScreen::of).cloned();
        if let Some(of) = shown {
            self.note_usual(&of);
        }
    }

    fn note_usual(&mut self, of: &ReportOf) {
        if usual_report(&self.around).as_ref() != Some(of) {
            return;
        }
        let name = self.name_of_usual(of);
        if let Some(screen) = &mut self.screen {
            screen.note_usual(of, &name);
        }
    }

    /// Somebody else is logged in on GitHub. The board and its stories are the same, so what
    /// the user has chosen and written stays.
    pub(super) fn drop_read(&mut self) {
        if let Some(screen) = &mut self.screen {
            screen.drop_read();
        }
    }

    /// They were about the stories of somebody else, who can have the same keys.
    pub(super) fn forget(&mut self) {
        let Some(screen) = &mut self.screen else {
            return;
        };
        let has_texts = unsaved(screen).is_some();
        screen.forget();
        if has_texts {
            self.around
                .front
                .messages
                .fail("The login changed, so your texts for the slides are gone.");
        }
    }

    /// `None` if the command isn't for the slides, or if they can do it by themselves.
    pub(super) fn run_on(&mut self, cmd: Cmd) -> Option<ToldWish> {
        let screen = self.open()?;
        match cmd {
            Cmd::Browser => Some(ToldWish::Browse(screen.link())),
            Cmd::Reload => {
                let at = Subject::Slides(screen.of()?.clone());
                self.read_again(&at);
                Some(ToldWish::Nothing)
            }
            Cmd::Copy => Some(self.offer_copy()),
            Cmd::Edit => Some(self.edit()),
            _ => None,
        }
    }

    fn read_again(&mut self, at: &Subject) {
        let front = &mut *self.around.front;
        if !front.finds_engine() {
            return;
        }
        if self.looks.awaited() == Some(at) {
            front
                .messages
                .inform("The stories are on their way already.");
        } else {
            self.looks.read_again(at);
            front.messages.inform("Reading the stories again.");
        }
    }

    fn edit(&mut self) -> ToldWish {
        match self.screen.as_mut().map(|screen| screen.edit()) {
            Some(Ok(text)) => ToldWish::Do(Effect::EditText(text)),
            Some(Err(why)) => ToldWish::Say(why, None),
            None => ToldWish::Nothing,
        }
    }

    /// What came back from the user's editor. `false` if it wasn't a slide.
    pub(super) fn on_edited(&mut self, text: Option<&str>) -> bool {
        let screen = self.screen.as_mut();
        screen.is_some_and(|screen| screen.on_edited(text))
    }

    /// The slides as they would be saved now, or else what tells the user why there are none.
    fn deck_to_give(&self) -> Result<Deck, Box<ToldWish>> {
        let Some(screen) = self.open() else {
            return Err(Box::new(not_open()));
        };
        match (screen.deck(), screen.nothing_to_give()) {
            (Some(deck), None) => Ok(deck),
            (_, why) => {
                let why = why.unwrap_or(NOT_HERE).into();
                Err(Box::new(ToldWish::Say(why, None)))
            }
        }
    }

    /// Lets the user choose what to write, under a name that they see.
    fn offer_files(&self) -> ToldWish {
        let deck = match self.deck_to_give() {
            Ok(deck) => deck,
            Err(wish) => return *wish,
        };
        let name = name_of_file(&deck.title);
        let entry = |format: SlidesFormat| {
            let name = format!("{name}.{}", format.ending());
            let path = self.own.path_of(&name, self.home);
            (labeled(&name, format), Target::SaveSlides(path, None))
        };
        let entries = vec![
            entry(SlidesFormat::Markdown),
            entry(SlidesFormat::PowerPoint),
        ];
        ToldWish::Choose(self.own.save_in(), entries)
    }

    fn save_as(&mut self, name: &str) -> ToldWish {
        let path = self.own.path_of(name, self.home);
        if name.ends_with('/') || SlidesFormat::of(&path).is_none() {
            self.around.front.messages.fail(OTHER_ENDING);
            return ToldWish::Nothing;
        }
        self.write(path, None)
    }

    /// As they are now, which can be another moment than that of the question. `agents` is
    /// `None` as long as nobody was asked about them.
    pub(super) fn write(&mut self, path: PathBuf, agents: Option<AgentsOnSlides>) -> ToldWish {
        let Some(format) = SlidesFormat::of(&path) else {
            self.around.front.messages.fail(OTHER_ENDING);
            return ToldWish::Nothing;
        };
        let deck = match self.deck_to_give() {
            Ok(deck) => deck,
            Err(wish) => return *wish,
        };
        if agents.is_none() && knows_of_agents(&deck) {
            return which_agents(&path);
        }
        let agents = agents.unwrap_or(AgentsOnSlides::Named);
        let text = match format {
            SlidesFormat::Markdown => deck.markdown(agents),
            SlidesFormat::PowerPoint => String::new(),
        };
        let template = self.own.demo_template.clone();
        let file = NewFile {
            path,
            text,
            about: FileAbout::Slides(Box::new(SlidesInFile {
                deck,
                agents,
                format,
                template,
            })),
            replaces: false,
        };
        ToldWish::Do(self.own.write(file, self.around.front))
    }

    fn offer_copy(&mut self) -> ToldWish {
        let deck = match self.deck_to_give() {
            Ok(deck) => deck,
            Err(wish) => return *wish,
        };
        if !knows_of_agents(&deck) {
            return self.copy(AgentsOnSlides::Named);
        }
        let entry = |label: &str, agents| (label.to_string(), Target::CopySlides(agents));
        let entries = vec![
            entry(WITH_AGENTS, AgentsOnSlides::Named),
            entry(WITHOUT_AGENTS, AgentsOnSlides::LeftOut),
        ];
        ToldWish::Choose("Copy the slides".into(), entries)
    }

    pub(super) fn copy(&mut self, agents: AgentsOnSlides) -> ToldWish {
        let deck = match self.deck_to_give() {
            Ok(deck) => deck,
            Err(wish) => return *wish,
        };
        let slides = match deck.slides.len() {
            1 => "1 slide".into(),
            count => format!("{count} slides"),
        };
        let said = format!("Copied {slides} as Markdown.");
        let dropped = deck.dropped.iter().map(|story| &story.key);
        let messages = &mut self.around.front.messages;
        messages.inform(&with_dropped(said, dropped));
        ToldWish::Do(Effect::Copy(deck.markdown(agents)))
    }

    pub(super) fn on_saved(&mut self, path: &Path, slides: &SlidesInFile, gaps: &SavedGaps) {
        if let Some(screen) = &mut self.screen {
            screen.saved(&slides.deck.slides);
        }
        let path = path.to_string_lossy();
        let dropped = slides.deck.dropped.iter().map(|story| &story.key);
        let is_whole = slides.deck.dropped.is_empty() && *gaps == SavedGaps::default();
        let dot = if is_whole { "" } else { "." };
        let mut said = with_dropped(format!("Saved {path}{dot}"), dropped);
        let lacks = lacks(gaps);
        if !lacks.is_empty() {
            said = format!("{said} {}", lacks.join(". "));
        }
        self.around.front.messages.inform(&said);
    }
}

fn not_open() -> ToldWish {
    ToldWish::Say(NOT_OPEN.into(), Some(Target::Typed(":demo")))
}

/// Why the end of the program would lose something.
pub(super) fn unsaved(screen: &SlidesScreen) -> Option<String> {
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

/// The user has to know what others will read, so each choice says only that.
fn which_agents(path: &Path) -> ToldWish {
    let entry = |label: &str, agents| {
        let target = Target::SaveSlides(path.to_path_buf(), Some(agents));
        (label.to_string(), target)
    };
    let entries = vec![
        entry(WITH_AGENTS, AgentsOnSlides::Named),
        entry(WITHOUT_AGENTS, AgentsOnSlides::LeftOut),
    ];
    ToldWish::Choose(format!("Save as {}", end_of(path)), entries)
}

/// Pandoc only runs once nothing has to be asked any more, and this is the last step
/// before it.
pub(super) fn tell_making(file: &NewFile, front: &mut Front) {
    if is_presentation(file) {
        front.messages.inform(MAKING);
    }
}

pub(super) fn end_making(file: &NewFile, front: &mut Front) {
    if is_presentation(file) {
        front.messages.take_back(MAKING);
    }
}

/// What to offer if nothing here can make the presentation that the user wanted.
pub(super) fn markdown_instead(file: &NewFile) -> Option<(String, Target)> {
    let FileAbout::Slides(slides) = &file.about else {
        return None;
    };
    let format = SlidesFormat::Markdown;
    let path = file.path.with_extension(format.ending());
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let label = labeled(&format!("Save {name} instead"), format);
    let target = Target::SaveSlides(path, Some(slides.agents));
    Some((label, target))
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
