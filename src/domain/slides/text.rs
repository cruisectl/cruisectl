//! A slide as a text that the user can change in an editor.

use serde::{Deserialize, Serialize};

use super::Slide;
use super::room::SlideRoom;
use crate::domain::StoryKey;

/// What an AI has written for the slide of a story. Everything else on it comes from us.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlideText {
    pub key: StoryKey,
    pub better: String,
    pub for_whom: String,
    /// What to show live. Without it, and without anybody `for_whom`, the slide keeps what it
    /// has.
    pub show: String,
}

impl SlideText {
    /// What is better, for a slide that would have `title` without it. A sentence that is too
    /// long for a title stands below that one, where it has more room.
    pub(super) fn better_below(&self, title: &str) -> String {
        if SlideRoom::TITLE.fits(&self.better) {
            self.better.clone()
        } else {
            format!("{title}\n{}", self.better)
        }
    }
}

/// The texts for several slides.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlidesByAi {
    /// The name of the program.
    pub by: String,
    pub texts: Vec<SlideText>,
    /// The program wrote nothing for these that can stand on a slide.
    pub left_out: Vec<StoryKey>,
}

/// The parts, in their order in the text.
const NAMES: [&str; 5] = [
    "# What is better now. The first line is the title.",
    "# For whom",
    "# Details, one on each line",
    "# Picture: the whole path of its file",
    "# What to show live, one thing on each line. Only you see this.",
];

impl Slide {
    /// Each part below its name.
    pub fn to_text(&self) -> String {
        let details = self.details.join("\n");
        let picture = self.picture.as_deref().unwrap_or_default();
        let parts = [&self.better, &self.for_whom, &details, picture, &self.show];
        let parts = NAMES.iter().zip(parts).map(|(name, text)| {
            let text = text.trim();
            let end = if text.is_empty() { "" } else { "\n" };
            format!("{name}\n{text}{end}")
        });
        parts.collect::<Vec<_>>().join("\n")
    }

    /// The slide with the parts of this text. Without its name, a part belongs to the one
    /// before it, so that no line gets lost.
    #[must_use]
    pub fn with_text(&self, text: &str) -> Self {
        let mut parts: [Vec<&str>; 5] = Default::default();
        let mut open = 0;
        for line in text.lines() {
            match NAMES.iter().position(|name| *name == line.trim()) {
                Some(part) => open = part,
                None => parts[open].push(line),
            }
        }
        let [better, for_whom, details, picture, show] =
            parts.map(|lines| lines.join("\n").trim().to_string());
        let details = details.lines().map(str::trim);
        let details = details.filter(|line| !line.is_empty());
        Self {
            better,
            for_whom,
            details: details.map(String::from).collect(),
            picture: Some(picture).filter(|path| !path.is_empty()),
            show,
            ..self.clone()
        }
    }

    pub fn has_same_text(&self, other: &Self) -> bool {
        self.to_text() == other.to_text()
    }
}
