//! What an AI tells a reviewer about the pull request of a colleague. Only this user sees
//! it, and nothing in it is a verdict.

use serde::{Deserialize, Serialize};

use super::{ChangeBody, FileChange, LeftOut, LineRemark, PrId, Row, RowKind, Sha, Side, StoryKey};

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
    /// Its line as the AI got it, still without a text, to find it again after new commits.
    /// `None` if it has no line, or if an older version has saved this.
    #[serde(default)]
    pub line: Option<Box<LineRemark>>,
    /// Whether the user has put it away.
    #[serde(default)]
    pub is_away: bool,
}

/// The user puts a hint away, or wants it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutAway {
    pub pr: PrId,
    /// The commit of the hints that the user sees.
    pub head: Sha,
    pub place: RiskyPlace,
    pub is_away: bool,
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

impl HintLine {
    /// Where it stands in the file, as the part and its place in there.
    pub fn find_in(self, file: &FileChange) -> Option<(usize, usize)> {
        let ChangeBody::Rows(hunks) = &file.body else {
            return None;
        };
        let mut hunks = hunks.iter().enumerate();
        hunks.find_map(|(at, hunk)| {
            let found = hunk.lines.iter().position(|row| self.is_at(row))?;
            Some((at, found))
        })
    }

    /// A line that didn't change has the name of its new number.
    pub fn is_at(self, row: &Row) -> bool {
        let number = match (self.side, row.kind) {
            (Side::Old, RowKind::Removed) => row.old,
            (Side::New, RowKind::Added | RowKind::Same) => row.new,
            _ => None,
        };
        number == Some(self.number)
    }

    /// A note about it, still without a text.
    pub fn remark(self, file: &FileChange) -> Option<LineRemark> {
        let ChangeBody::Rows(hunks) = &file.body else {
            return None;
        };
        let (hunk, line) = self.find_in(file)?;
        let row = hunks.get(hunk)?.lines.get(line)?;
        Some(LineRemark::about(&file.path, &[row], "")?.within(file))
    }
}

impl RiskyPlace {
    /// Whether both say the same about the same place, put away or not.
    pub fn is_same(&self, other: &Self) -> bool {
        (&self.at, &self.words) == (&other.at, &other.words)
    }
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
    pub fn words(self) -> &'static str {
        match self {
            Self::Private => "looks like a key or a login",
            Self::TooLarge => "too large",
            Self::Binary => "not a text",
            Self::Unread => "its lines couldn't be read",
            Self::NoRoom => "no room for it",
        }
    }
}
