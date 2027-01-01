//! What the tests or the setup of a work wrote. It opens at what failed. What came before that
//! stands at the end of the page, so that nobody has to scroll through it.

use ratatui::style::Style;

use super::doc::Doc;
use crate::domain::BAR;
use crate::domain::work::{SeenTests, WorkPage};
use crate::ui::screens::words::count;

/// So many rows can stand before what failed without being in the way.
const FEW: usize = 10;
/// How many of the last rows are shown if nobody can tell what failed.
const LAST: usize = 20;

/// How many rows stand at the end of the page.
fn earlier(tests: &SeenTests) -> usize {
    let rows = tests.output.trim_end().lines().count();
    let start = tests.failed_at.filter(|row| *row < rows);
    let start = start.unwrap_or_else(|| rows.saturating_sub(LAST));
    if start > FEW { start } else { 0 }
}

pub fn draw(doc: &mut Doc, tests: &SeenTests) {
    let earlier = earlier(tests);
    if earlier > 0 {
        let lines = count(earlier, "line", "lines");
        doc.prose_note(&format!(
            "{lines} came before this. You find them at the end of this page."
        ));
    }
    let rows = tests.output.trim_end().lines().skip(earlier);
    draw_rows(doc, rows);
}

/// What [`draw`] has left out.
pub fn draw_earlier(doc: &mut Doc, name: &str, page: &WorkPage) {
    let tests = page.tests.as_ref();
    let tests = tests.map(|tests| {
        let title = if tests.is_setup {
            "Start of the last setup"
        } else {
            "Start of the last tests"
        };
        (tests, "first rows of the tests", title)
    });
    let setup = page.setup.as_ref();
    let setup = setup.map(|setup| (setup, "first rows of the setup", "Start of the setup"));
    for (run, part, title) in [tests, setup].into_iter().flatten() {
        let earlier = earlier(run);
        if earlier == 0 {
            continue;
        }
        doc.part(format!("{name} {part}"));
        doc.gap();
        doc.heading(title, &count(earlier, "line", "lines"));
        draw_rows(doc, run.output.lines().take(earlier));
    }
}

fn draw_rows<'a>(doc: &mut Doc, rows: impl Iterator<Item = &'a str>) {
    let lead = doc.edge(BAR);
    let rows: Vec<&str> = rows.collect();
    doc.recorded_behind(&lead, &rows.join("\n"), Style::new());
}
