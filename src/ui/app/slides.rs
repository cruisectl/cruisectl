//! The commands for the slides of a demo.

use std::path::PathBuf;

use super::{App, Effect, Engine, NewFile, Note};
use crate::domain::report::{Missing, ReportOf};
use crate::domain::slides::{AgentsOnSlides, Deck};
use crate::domain::{StoryKey, Subject};
use crate::ui::command::{DaysCommand, SlidesCmd};
use crate::ui::hits::Target;
use crate::ui::saving::{FileAbout, Format, SlidesInFile};
use crate::ui::screens::slides::{NOT_HERE, SlidesScreen};
use crate::ui::text::clean;
use crate::ui::{Cmd, ScreenId};

/// So many characters of the title are in the name of a file.
const LONGEST_NAME: usize = 40;
const NOT_OPEN: &str = "Open the slides first, with :demo.";
const OTHER_ENDING: &str = "The name has to end with .md, for example \":demo save demo.md\".";
/// How many stories or pictures a message names.
const MOST_NAMED: usize = 3;

impl App {
    fn slides_screen(&mut self) -> Option<&mut SlidesScreen> {
        let mut pages = self.pages.iter_mut();
        pages.find_map(|page| page.screen.slides_mut())
    }

    /// The slides, if nothing lies on top of them.
    pub(super) fn open_slides(&self) -> Option<&SlidesScreen> {
        if self.detail.is_some() || self.help.is_some() {
            return None;
        }
        self.pages.get(self.open)?.screen.slides()
    }

    pub(super) fn run_slides(&mut self, cmd: SlidesCmd) {
        self.help = None;
        match cmd {
            SlidesCmd::Open => {
                let of = self.usual_report();
                self.read_slides(of);
            }
            SlidesCmd::Save => self.offer_slides(),
        }
    }

    pub(super) fn run_typed_slides(&mut self, command: Result<DaysCommand, String>) -> Vec<Effect> {
        self.help = None;
        match command {
            Ok(DaysCommand::Days(first, last)) => {
                if let Some(of) = self.days(first, last) {
                    self.read_slides(Some(of));
                }
                Vec::new()
            }
            Ok(DaysCommand::Save(name)) => self.save_slides_as(&name),
            Err(why) => {
                self.messages.fail(&why);
                Vec::new()
            }
        }
    }

    /// Shows the slides about this and reads anew what they can be about.
    fn read_slides(&mut self, of: Option<ReportOf>) {
        self.show(ScreenId::Slides);
        let Some(of) = of else {
            return;
        };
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
        let usual = self.usual_report();
        if let Some(screen) = self.slides_screen()
            && screen.of().is_none()
            && let Some(of) = usual
        {
            screen.open(of);
        }
    }

    /// They were about the stories of somebody else, who can have the same keys.
    pub(super) fn forget_slides(&mut self) {
        let has_texts = self.unsaved_slides().is_some();
        if let Some(screen) = self.slides_screen() {
            screen.forget();
        }
        if has_texts {
            self.messages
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
        if self.engine != Engine::Connected {
            self.note = Some(Note::NoEngine);
        } else if self.looks.awaited() == Some(at) {
            self.messages
                .inform("The stories are on their way already.");
        } else {
            self.looks.read_again(at);
            self.messages.inform("Reading the stories again.");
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
                self.messages.inform(&text);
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
            self.messages.inform_with(NOT_OPEN, Some(offer));
            return None;
        };
        let deck = screen.deck();
        let nothing = screen.nothing_to_give();
        match (deck, nothing) {
            (Some(deck), None) => Some(deck),
            (_, why) => {
                let text = self.with_keys(why.unwrap_or(NOT_HERE).into());
                self.messages.inform(&text);
                None
            }
        }
    }

    /// Shows the name of the file, and lets the user choose whether it names agents.
    fn offer_slides(&mut self) {
        let Some(deck) = self.deck_to_give() else {
            return;
        };
        let name = format!(
            "{}.{}",
            name_of_file(&deck.title),
            Format::Markdown.ending()
        );
        self.offer_file(&name, &deck);
    }

    fn offer_file(&mut self, name: &str, deck: &Deck) {
        let path = self.path_of(name);
        let entry = |what: &str, agents| {
            let label = format!("{}{what}", clean(name));
            (label, Target::SaveSlides(path.clone(), agents))
        };
        let entries = if knows_of_agents(deck) {
            vec![
                entry(" (says where agents worked)", AgentsOnSlides::Named),
                entry(" (without agents)", AgentsOnSlides::LeftOut),
            ]
        } else {
            vec![entry("", AgentsOnSlides::Named)]
        };
        self.list_choices(&self.save_in(), entries);
    }

    fn save_slides_as(&mut self, name: &str) -> Vec<Effect> {
        let path = self.path_of(name);
        let format = Format::of(&path).filter(|_| !name.ends_with('/'));
        if format != Some(Format::Markdown) {
            self.messages.fail(OTHER_ENDING);
            return Vec::new();
        }
        let Some(deck) = self.deck_to_give() else {
            return Vec::new();
        };
        if knows_of_agents(&deck) {
            self.offer_file(name, &deck);
            return Vec::new();
        }
        self.write_slides(path, AgentsOnSlides::Named)
    }

    /// As they are now, which can be another moment than that of the question.
    pub(super) fn write_slides(&mut self, path: PathBuf, agents: AgentsOnSlides) -> Vec<Effect> {
        let Some(deck) = self.deck_to_give() else {
            return Vec::new();
        };
        let text = deck.markdown(agents);
        let dropped = deck.dropped.into_iter().map(|story| story.key);
        self.write(NewFile {
            path,
            text,
            about: FileAbout::Slides(SlidesInFile {
                dropped: dropped.collect(),
                slides: deck.slides,
            }),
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
            entry("Say where agents worked", AgentsOnSlides::Named),
            entry("Without agents", AgentsOnSlides::LeftOut),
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
        self.messages.inform(&with_dropped(said, dropped));
        vec![Effect::Copy(deck.markdown(agents))]
    }

    pub(super) fn on_slides_saved(
        &mut self,
        path: &str,
        slides: &SlidesInFile,
        missing: &[PathBuf],
    ) {
        if let Some(screen) = self.slides_screen() {
            screen.saved(&slides.slides);
        }
        let dot = if slides.dropped.is_empty() && missing.is_empty() {
            ""
        } else {
            "."
        };
        let mut said = with_dropped(format!("Saved {path}{dot}"), slides.dropped.iter());
        if !missing.is_empty() {
            let is = match missing.len() {
                1 => "This picture isn't there",
                _ => "These pictures aren't there",
            };
            let name = |path: &PathBuf| clean(&path.to_string_lossy());
            let names = named(missing.iter().map(name).collect());
            said = format!("{said} {is}: {names}");
        }
        self.messages.inform(&said);
    }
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
        1 => "it isn't",
        _ => "they aren't",
    };
    let names = named(keys);
    format!("{said} Without a slide, because {they} finished any more: {names}.")
}

/// Such as `PAY-1, PAY-2 and 3 others`.
fn named(mut names: Vec<String>) -> String {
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
