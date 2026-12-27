//! What an AI gets of a pull request, and what it doesn't get.

use std::path::Path;

use serde_json::{Value, json};

use super::{CRITERIA, ToReviewWithHints};
use crate::ai::prompt::{length, start};
use crate::domain::pr_text::{code_without_secrets, without_secrets};
use crate::domain::{
    ChangeBody, ChangeKind, Changes, FileChange, HintGap, HintLine, Hunk, LeftOut, NoLines, Row,
    RowKind, Side, StoryDetails, is_cut, missing, plain_without_names,
};
use crate::git::is_private;

/// In characters, as they are sent: some signs take several there. Neither GitHub nor Jira
/// takes a title that is half as long.
const TITLE: usize = 500;
const TEXT: usize = 20_000;
/// For all criteria together.
const TEXT_OF_CRITERIA: usize = 10_000;
/// For the lines of one file.
const FILE: usize = 40_000;
/// For all files together, with their names.
const FILES: usize = 200_000;
/// For the names of what the AI doesn't get.
const LEFT_OUT: usize = 5_000;
/// What stands around each of them in JSON.
const AROUND_LINE: usize = 3;
const AROUND_FILE: usize = 80;
const AROUND_CRITERION: usize = 30;
const CUT: &str = "[cut here]";

/// It is the same each time for the same pull request, so an answer can be compared with
/// what was asked.
pub(super) struct Material<'a> {
    title: String,
    text: String,
    story: Option<Story>,
    /// Those that the AI gets, as GitHub sorts them.
    pub files: Vec<Shown<'a>>,
    pub gaps: Vec<HintGap>,
}

struct Story {
    title: String,
    description: String,
    /// With their places in the story, from 1.
    criteria: Vec<(usize, String)>,
}

/// A file with the lines that the AI gets.
pub(super) struct Shown<'a> {
    pub file: &'a FileChange,
    /// As the AI gets them, without anything that looks like a secret.
    pub path: String,
    pub old_path: Option<String>,
    lines: Vec<(Option<HintLine>, String)>,
    is_cut: bool,
}

impl<'a> Material<'a> {
    pub fn new(about: &ToReviewWithHints<'a>) -> Self {
        let mut gaps = Vec::new();
        let mut short = |text: &str, most, gap| {
            let (text, is_cut) = cut(&without_secrets(text), most);
            gaps.extend(is_cut.then_some(gap));
            text
        };
        let title = short(about.title, TITLE, HintGap::TitleOfPr);
        let text = short(about.text, TEXT, HintGap::TextOfPr);
        let story = about.story.map(|story| {
            let (story, of_story) = Story::new(story);
            gaps.extend(of_story);
            story
        });
        let (files, of_files) = files(about.changes);
        gaps.extend(of_files);
        Self {
            title,
            text,
            story,
            files,
            gaps,
        }
    }

    pub fn has_lines(&self) -> bool {
        self.files.iter().any(Shown::has_lines)
    }

    /// Whether the AI got the criterion at this place in the story, from 1.
    pub fn has_criterion(&self, number: usize) -> bool {
        let mut criteria = self.story.iter().flat_map(|story| &story.criteria);
        criteria.any(|(known, _)| *known == number)
    }

    pub fn data(&self) -> Value {
        let files: Vec<_> = self.files.iter().map(Shown::data).collect();
        json!({
            "title": self.title,
            "text": self.text,
            "story": self.story.as_ref().map(Story::data),
            "files": files,
            "left_out": self.left_out(),
        })
    }

    /// Only so many, since thousands of files can be missing.
    fn left_out(&self) -> Vec<String> {
        let mut room = LEFT_OUT;
        let mut names = Vec::new();
        for gap in &self.gaps {
            let words = code_without_secrets(&gap.words());
            let Some(rest) = room.checked_sub(size_of(&words)) else {
                names.push(format!("and {} more", self.gaps.len() - names.len()));
                break;
            };
            room = rest;
            names.push(words);
        }
        names
    }
}

impl Story {
    fn new(story: &StoryDetails) -> (Self, Vec<HintGap>) {
        let (title, is_title_cut) = cut(&without_secrets(&story.title), TITLE);
        // In the criteria, a name is a word like any other.
        let description = without_secrets(&plain_without_names(&story.description));
        let (description, is_description_cut) = cut(&description, TEXT);
        let mut room = TEXT_OF_CRITERIA;
        let mut criteria = Vec::new();
        // Half of one would ask for something else.
        for (at, text) in story.criteria.iter().enumerate() {
            let text = without_secrets(text);
            let rest = room.checked_sub(length(&text) + AROUND_CRITERION);
            if let Some(rest) = rest.filter(|_| criteria.len() < CRITERIA) {
                room = rest;
                criteria.push((at + 1, text));
            }
        }
        let are_criteria_cut = criteria.len() < story.criteria.len();
        let is_description_cut = is_description_cut || is_cut(&story.description);
        let parts = [
            (LeftOut::Title, is_title_cut),
            (LeftOut::Description, is_description_cut),
            (LeftOut::Criteria, are_criteria_cut),
        ];
        let cut = parts.into_iter().filter(|(_, is_cut)| *is_cut);
        let unread = missing(&story.description).into_iter();
        let gaps = cut.map(|(part, _)| part);
        let gaps = gaps.chain(unread.map(LeftOut::InDescription));
        let has_comments = !story.comments.is_empty()
            || story.older_comments > 0
            || story.comments_problem.is_some();
        let around = [
            (HintGap::Comments, has_comments),
            (HintGap::Attachments, !story.attachments.is_empty()),
        ];
        let around = around.into_iter().filter(|(_, is_there)| *is_there);
        let gaps = gaps.map(HintGap::Story).chain(around.map(|(gap, _)| gap));
        let gaps = gaps.collect();
        let story = Self {
            title,
            description,
            criteria,
        };
        (story, gaps)
    }

    fn data(&self) -> Value {
        let criterion =
            |(number, text): &(usize, String)| json!({"number": number.to_string(), "text": text});
        json!({
            "title": self.title,
            "description": self.description,
            "criteria": self.criteria.iter().map(criterion).collect::<Vec<_>>(),
        })
    }
}

impl<'a> Shown<'a> {
    /// All that GitHub gave of a file, or why none of it may be sent.
    fn of(file: &'a FileChange) -> Result<Self, NoLines> {
        let hunks = match &file.body {
            ChangeBody::Rows(hunks) => hunks.as_slice(),
            ChangeBody::OnlyRenamed => &[],
            ChangeBody::TooLarge => return Err(NoLines::TooLarge),
            ChangeBody::Binary => return Err(NoLines::Binary),
            ChangeBody::NoPatch | ChangeBody::Unreadable => return Err(NoLines::Unread),
        };
        if looks_private(file, hunks) {
            return Err(NoLines::Private);
        }
        let mut shown = Self {
            file,
            path: code_without_secrets(&file.path),
            old_path: file.old_path.as_deref().map(code_without_secrets),
            lines: Vec::new(),
            is_cut: false,
        };
        for hunk in hunks {
            shown.lines.push((None, code_without_secrets(&hunk.header)));
            hunk.lines.iter().for_each(|row| shown.add(row));
        }
        Ok(shown)
    }

    fn add(&mut self, row: &Row) {
        let (sign, side, number) = match row.kind {
            RowKind::Same => (' ', Side::New, row.new),
            RowKind::Added => ('+', Side::New, row.new),
            RowKind::Removed => ('-', Side::Old, row.old),
            RowKind::NoNewline => return self.lines.push((None, row.text.clone())),
            RowKind::Cut => {
                self.is_cut = true;
                return;
            }
        };
        let (code, is_cut) = row.code();
        self.is_cut |= is_cut;
        let code = code_without_secrets(&code.replace('\t', "    "));
        let end = if is_cut { CUT } else { "" };
        let line = number.map(|number| HintLine { side, number });
        let name = line.map(name_of).unwrap_or_default();
        self.lines.push((line, format!("{name} {sign}{code}{end}")));
    }

    fn size(&self) -> usize {
        let lines = self.lines.iter().map(|(_, text)| size_of(text));
        self.size_of_name() + lines.sum::<usize>()
    }

    fn size_of_name(&self) -> usize {
        let old = self.old_path.as_deref().unwrap_or_default();
        length(&self.path) + length(old) + AROUND_FILE
    }

    /// Leaves only as many lines as there is room for, and says how much they take. `None`
    /// if not even one of its lines has room: without any, it would look as if it had none.
    fn fit(&mut self, room: usize) -> Option<usize> {
        let most = room.checked_sub(self.size_of_name())?.min(FILE);
        let mut size = 0;
        let fits = |(_, text): &&(_, String)| {
            size += size_of(text);
            size <= most
        };
        let count = self.lines.iter().take_while(fits).count();
        if count < self.lines.len() {
            self.lines.truncate(count);
            self.is_cut = true;
            if !self.has_lines() {
                return None;
            }
        }
        Some(self.size())
    }

    /// More than the start of a part and notes about it.
    fn has_lines(&self) -> bool {
        self.lines.iter().any(|(line, _)| line.is_some())
    }

    /// The line that the AI calls so. `None` if it didn't get such a line.
    pub fn line(&self, name: &str) -> Option<HintLine> {
        let name = name.trim();
        let name = name.strip_prefix('+').unwrap_or(name);
        let mut lines = self.lines.iter().filter_map(|(line, _)| *line);
        lines.find(|line| name_of(*line) == name)
    }

    fn data(&self) -> Value {
        let lines = self.lines.iter().map(|(_, text)| text.as_str());
        let cut = self.is_cut.then_some(CUT);
        json!({
            "path": self.path,
            "old_path": self.old_path,
            "kind": kind(self.file.kind),
            "lines": lines.chain(cut).collect::<Vec<_>>(),
        })
    }
}

/// What the AI gets of the files, and what is missing.
fn files(changes: &Changes) -> (Vec<Shown<'_>>, Vec<HintGap>) {
    let mut found: Vec<_> = changes.files.iter().map(Shown::of).collect();
    // The smallest ones first, so that a huge one doesn't push out all others.
    let mut order: Vec<_> = found.iter_mut().collect();
    order.sort_by_cached_key(|one| one.as_ref().map_or(0, Shown::size));
    let mut room = FILES;
    for one in order {
        let Ok(shown) = one else { continue };
        match shown.fit(room) {
            Some(size) => room -= size,
            None => *one = Err(NoLines::NoRoom),
        }
    }
    let mut shown = Vec::new();
    let mut gaps = Vec::new();
    for (file, one) in changes.files.iter().zip(found) {
        let path = file.path.clone();
        match one {
            Ok(one) => {
                gaps.extend(one.is_cut.then_some(HintGap::PartOfFile { path }));
                shown.push(one);
            }
            Err(why) => gaps.push(HintGap::File { path, why }),
        }
    }
    gaps.extend(changes.is_cut.then_some(HintGap::MoreFiles));
    (shown, gaps)
}

/// By its names, and by what is in it.
fn looks_private(file: &FileChange, hunks: &[Hunk]) -> bool {
    let rows = hunks.iter().flat_map(|hunk| {
        let rows = hunk.lines.iter().map(|row| row.text.as_str());
        rows.chain([hunk.header.as_str()])
    });
    let text: Vec<_> = rows.collect();
    if text.iter().any(|line| begins_key(line)) {
        return true;
    }
    let text = text.join("\n");
    let mut names = [Some(&file.path), file.old_path.as_ref()]
        .into_iter()
        .flatten();
    names.any(|name| is_private(Path::new(name), text.as_bytes()))
}

/// Whether a private key begins in this line and goes on in the next ones. One that ends in
/// the same line is taken out there.
fn begins_key(line: &str) -> bool {
    line.split("-----BEGIN ").skip(1).any(|key| {
        let name = key.split("-----").next().unwrap_or_default();
        let is_private = name.ends_with("PRIVATE KEY") || name.ends_with("PRIVATE KEY BLOCK");
        is_private && !key.contains("-----END ")
    })
}

/// How the AI sees and names a line: `12`, or `-12` for one that is gone.
fn name_of(line: HintLine) -> String {
    match line.side {
        Side::Old => format!("-{}", line.number),
        Side::New => line.number.to_string(),
    }
}

fn kind(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => "added",
        ChangeKind::Removed => "removed",
        ChangeKind::Modified => "modified",
        ChangeKind::Renamed => "renamed",
        ChangeKind::Copied => "copied",
        ChangeKind::Other => "other",
    }
}

/// In JSON.
fn size_of(line: &str) -> usize {
    length(line) + AROUND_LINE
}

/// The start of the text with a mark, if it is longer than `most` characters, and whether
/// it is.
fn cut(text: &str, most: usize) -> (String, bool) {
    match start(text, most) {
        Some(start) => (format!("{start} {CUT}"), true),
        None => (text.into(), false),
    }
}
