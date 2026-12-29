//! How an AI would split a pull request, above its files. Nobody has checked whether it would
//! work, and it changes nothing.

use std::collections::HashSet;

use ratatui::text::Span;

use super::Context;
use super::changes::ago;
use super::doc::Doc;
use super::hints::{FILES, draw_gaps, one_line};
use super::shorten::Long;
use super::words::count;
use crate::domain::{HintGap, PrId, ProposedPart, ProposedSplit, SplitFile};
use crate::ui::screens::looks::Looks;
use crate::ui::text::clean;

const INDENT: &str = "  ";
/// Of what belongs to a part, below its title.
const DEEPER: usize = 5;

const LIMITS: &str = "It got only the changed lines and those around them. Nobody has checked \
                      that each part works without the later ones.";
const OLDER: &str = "This is about an older commit. :split asks again.";
const ONE_WHOLE: &str = "It would leave this as one pull request.";
const NO_LINES: &str = "nobody counted its lines";
const NO_FILE: &str = "No known file, so nobody knows how big this part is.";

/// Nothing if nobody has asked, or as long as the changes aren't here.
pub fn draw(doc: &mut Doc, looks: &Looks, pr: &PrId, context: &Context) {
    let both = looks.split(pr).zip(looks.changes(pr));
    let Some((known, changes)) = both else {
        return;
    };
    let split = &known.said;
    doc.part("split");
    doc.heading(
        &format!("How {} would split this", clean(&known.by)),
        &format!("{}, only you see this", ago(context.now, known.at)),
    );
    if changes.head != known.head {
        doc.wrapped(Span::raw(""), OLDER, doc.theme.warning());
    }
    doc.prose_note(LIMITS);
    if split.is_one_whole() {
        doc.prose(0, ONE_WHOLE);
    }
    doc.quoted(INDENT.len(), &split.why);
    doc.gap();
    let uses = split.uses();
    for (index, part) in split.parts.iter().enumerate() {
        draw_part(doc, split, (index, part), &uses);
        doc.gap();
    }
    draw_rest(doc, split);
    doc.gap();
    draw_gaps(doc, &split.gaps);
    doc.gap();
}

fn draw_part(
    doc: &mut Doc,
    split: &ProposedSplit,
    (index, part): (usize, &ProposedPart),
    uses: &[usize],
) {
    let number = Span::raw(format!("{INDENT}{}. ", index + 1));
    doc.quoted_behind(number, &one_line(&part.title));
    let deeper = || Span::raw(" ".repeat(DEEPER));
    if part.files.is_empty() {
        doc.wrapped(deeper(), NO_FILE, doc.theme.warning());
    } else {
        let size = size(split, part, uses);
        doc.wrapped(deeper(), &size, doc.theme.dim());
    }
    if let Some(twin) = split.twin_of(index) {
        let text = format!(
            "It has the same files as part {}, so this splits nothing.",
            twin + 1
        );
        doc.wrapped(deeper(), &text, doc.theme.warning());
    }
    doc.quoted(DEEPER, &part.words);
    for criterion in &part.criteria {
        if let Some(criterion) = split.criteria.get(*criterion) {
            doc.quoted(DEEPER, &format!("Criterion: {}", one_line(criterion)));
        }
    }
    let files = part.files.iter().filter_map(|place| {
        let is_shared = uses.get(*place).is_some_and(|uses| *uses > 1);
        let shared = if is_shared {
            ", also in another part"
        } else {
            ""
        };
        let file = split.files.get(*place)?;
        Some((file, format!("{}{shared}", lines_of_file(file))))
    });
    draw_files(doc, DEEPER, &files.collect::<Vec<_>>());
}

fn path_of_unread(gap: &HintGap) -> Option<&str> {
    match gap {
        HintGap::File { path, .. } => Some(path),
        _ => None,
    }
}

fn lines_of_file(file: &SplitFile) -> String {
    lines_in_words(file.lines, "line", "lines")
}

/// Nobody knows which lines of a shared file belong to which part.
fn size(split: &ProposedSplit, part: &ProposedPart, uses: &[usize]) -> String {
    let lines = split.lines_of(part, uses);
    let files = count(part.files.len(), "file", "files");
    let most = lines_in_words(lines.most, "changed line", "changed lines");
    if lines.least == lines.most {
        format!("{most} in {files}")
    } else {
        format!("{} to {most} in {files}", lines.least)
    }
}

fn lines_in_words(lines: u32, one: &str, many: &str) -> String {
    count(usize::try_from(lines).unwrap_or(usize::MAX), one, many)
}

/// What would get lost if somebody split it like this.
fn draw_rest(doc: &mut Doc, split: &ProposedSplit) {
    let left = split.files_left();
    if !left.is_empty() {
        let text = format!(
            "In none of the parts: {}",
            count(left.len(), "file", "files")
        );
        doc.wrapped(Span::raw(""), &text, doc.theme.warning());
        let unread: HashSet<&str> = split.gaps.iter().filter_map(path_of_unread).collect();
        let left = left.into_iter().map(|file| {
            // Such as an image, which has 0 lines although something is in it.
            let is_unread = file.lines == 0 && unread.contains(file.path.as_str());
            let lines = if is_unread {
                NO_LINES.into()
            } else {
                lines_of_file(file)
            };
            (file, lines)
        });
        draw_files(doc, INDENT.len(), &left.collect::<Vec<_>>());
    }
    let left = split.criteria_left();
    if !left.is_empty() {
        // A part without one still says what it would meet.
        let text = if split.parts.iter().any(|part| part.files.is_empty()) {
            "No part with a known file says that it meets:"
        } else {
            "None of the parts says that it meets:"
        };
        doc.wrapped(Span::raw(""), text, doc.theme.warning());
        for criterion in left {
            doc.quoted(INDENT.len(), &one_line(criterion));
        }
    }
    let generated = match split.generated.len() {
        0 => None,
        1 => Some("1 more file was written by a program. It follows from the others.".into()),
        some => Some(format!(
            "{some} more files were written by a program. They follow from the others."
        )),
    };
    let made_up = match split.made_up {
        0 => None,
        1 => Some("It also named 1 file that isn't in this pull request.".into()),
        some => Some(format!(
            "It also named {some} files that aren't in this pull request."
        )),
    };
    for text in [generated, made_up].into_iter().flatten() {
        let text: String = text;
        doc.prose_note(&text);
    }
}

/// With what is known about the size of each.
fn draw_files(doc: &mut Doc, indent: usize, files: &[(&SplitFile, String)]) {
    let (named, more) = files.split_at(files.len().min(FILES));
    for (file, about) in named {
        let after = doc.dim(format!(" ({about})"));
        let before = Span::raw(" ".repeat(indent));
        let path = Long::path(Span::raw(clean(&file.path)));
        doc.line_with(vec![before], path, vec![after]);
    }
    if !more.is_empty() {
        let text = format!("and {} more", more.len());
        doc.wrapped(Span::raw(" ".repeat(indent)), &text, doc.theme.dim());
    }
}
