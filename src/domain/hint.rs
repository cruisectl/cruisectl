//! What an AI tells a reviewer about the pull request of a colleague. Only this user sees
//! it, and nothing in it is a verdict.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{LeftOut, PrId, Sha, Side, StoryKey};

/// The last hints about a pull request. They are only on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownHints {
    pub pr: PrId,
    /// The commit that they are about. The pull request can have a newer one by now.
    pub head: Sha,
    /// The program that they are from, such as `Claude Code`.
    pub by: String,
    pub at: Timestamp,
    pub hints: ReviewHints,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewHints {
    /// What the pull request does.
    pub summary: String,
    /// One for each criterion of the story, in its order.
    pub criteria: Vec<CriterionHint>,
    /// The most important first. None doesn't mean that there is no risk.
    pub places: Vec<RiskyPlace>,
    /// How many hints named a file that the AI didn't get, so they were made up.
    pub made_up: usize,
    /// What the AI didn't get. The user has to look at it without any hint.
    pub gaps: Vec<HintGap>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CriterionHint {
    pub criterion: String,
    pub is_there: IsThere,
    /// The file that the AI looked at for it, as in the changes. There is always one with
    /// `Yes`, and the AI says that it does what the criterion asks for. Nobody has checked it.
    pub path: Option<String>,
    /// What does it, or what is missing. There are always some with `Yes`.
    pub words: Option<String>,
}

/// Whether a criterion is met by the lines that the AI got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IsThere {
    Yes,
    No,
    /// The AI can't tell, contradicts itself, says nothing about it, or says yes without
    /// a file and a reason that somebody could check.
    #[default]
    Unsure,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskyPlace {
    pub at: HintPlace,
    pub words: String,
}

/// What a hint is about. Paths are as in the changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HintPlace {
    /// The title or the text of the pull request, or the story.
    Texts,
    File(String),
    Line(String, HintLine),
    /// A line in this file that the AI didn't get, or that nobody can find for sure. So the
    /// hint may be wrong.
    UnknownLine(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HintLine {
    pub side: Side,
    pub number: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HintGap {
    /// None of its changed lines.
    File {
        path: String,
        why: NoLines,
    },
    /// Not all of its changed lines.
    PartOfFile {
        path: String,
    },
    /// GitHub doesn't tell all files, so nobody knows their names.
    MoreFiles,
    TitleOfPr,
    TextOfPr,
    Story(LeftOut),
    /// The story has comments, and none of them was sent. One of them can change what the
    /// story asks for.
    Comments,
    /// The story has files, and the AI got none of them.
    Attachments,
    /// The pull request names them, but the board has no story of their projects. So nobody
    /// knows whether one of them is its story, or something else such as `UTF-8`.
    PerhapsStories(Vec<StoryKey>),
}

/// Why the AI got no line of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoLines {
    /// It looks like a key or a login.
    Private,
    TooLarge,
    Binary,
    /// GitHub gave none, or none that make sense.
    Unread,
    /// The other files took all the room.
    NoRoom,
}

impl HintGap {
    /// For the user and for the AI.
    pub fn words(&self) -> String {
        match self {
            Self::File { path, why } => format!("{path} ({})", why.words()),
            Self::PartOfFile { path } => format!("a part of {path}"),
            Self::MoreFiles => "more files than GitHub tells".into(),
            Self::TitleOfPr => "the end of the pull request's title".into(),
            Self::TextOfPr => "the end of the pull request's text".into(),
            Self::Story(part) => format!("in the story: {}", part.words()),
            Self::Comments => "the comments of the story".into(),
            Self::Attachments => "the files attached to the story".into(),
            Self::PerhapsStories(keys) => {
                let keys: Vec<_> = keys.iter().map(StoryKey::to_string).collect();
                format!(
                    "the story, if one of these names is one: {}",
                    keys.join(", ")
                )
            }
        }
    }
}

impl NoLines {
    fn words(self) -> &'static str {
        match self {
            Self::Private => "looks like a key or a login",
            Self::TooLarge => "too large",
            Self::Binary => "not a text",
            Self::Unread => "its lines couldn't be read",
            Self::NoRoom => "no room for it",
        }
    }
}
