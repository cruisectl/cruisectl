//! The cells of a table and the width of its columns.

use ratatui::style::Style;
use ratatui::text::Span;

use super::Column;
use crate::ui::text::{fit, width, wrap};

/// Until the rows fit, columns are cut to this, one step after the other and in each step
/// the widest one first.
const STEPS: [fn(Column) -> usize; 7] = [
    |column| match column {
        Column::Title => TITLE,
        _ => usize::MAX,
    },
    |column| match column {
        Column::Reason => usize::MAX,
        _ => least(column),
    },
    least,
    |column| match column {
        Column::Title => SHORT_TITLE,
        _ => least(column),
    },
    |column| match column {
        Column::Extra => 0,
        _ => usize::MAX,
    },
    // Of a key, only the end tells which one it is.
    |column| match column {
        Column::Name => KEY,
        _ => 1,
    },
    |_| 1,
];
const TITLE: usize = 20;
const SHORT_TITLE: usize = 8;
const REASON: usize = 20;
/// The number and the key of a pull request fit into it.
const OTHER: usize = 12;
const NAME: usize = 16;
/// Fewer letters say nothing.
const LEAST_EXTRA: usize = 4;
/// Room for the key of a story.
const KEY: usize = 8;

/// What each kind of column keeps in all but very small windows.
fn least(column: Column) -> usize {
    match column {
        Column::Title => TITLE,
        Column::Reason => REASON,
        Column::Name => NAME,
        Column::Sign | Column::Left | Column::Right | Column::Extra => OTHER,
    }
}

/// The cells of one row as those of several, with nothing cut.
pub fn wrapped(cells: Vec<Span<'static>>, widths: &[usize]) -> Vec<Vec<Span<'static>>> {
    let styles: Vec<Style> = cells.iter().map(|cell| cell.style).collect();
    let cells = cells.into_iter().zip(widths);
    let columns: Vec<Vec<String>> = cells
        .map(|(cell, limit)| {
            if width(&cell.content) <= *limit {
                vec![cell.content.into_owned()]
            } else {
                wrap(&cell.content, *limit)
            }
        })
        .collect();
    let height = columns.iter().map(Vec::len).max().unwrap_or(1);
    let part = |index: usize| {
        let texts = columns.iter().map(|lines| lines.get(index).cloned());
        let texts = texts.zip(&styles);
        texts
            .map(|(text, style)| Span::styled(text.unwrap_or_default(), *style))
            .collect()
    };
    (0..height).map(part).collect()
}

pub fn pad_left(text: &str, columns: usize) -> String {
    let fitted = fit(text, columns);
    " ".repeat(columns.saturating_sub(width(&fitted))) + &fitted
}

/// As wide as the content, but together at most `room`. A sign keeps its place without one,
/// so that nothing moves when a row gets one.
pub fn widths(
    columns: &[Column],
    rows: impl Iterator<Item = Vec<Span<'static>>>,
    room: usize,
    gap: usize,
) -> Vec<usize> {
    let mut widths = vec![0; columns.len()];
    for row in rows {
        for (widest, cell) in widths.iter_mut().zip(row) {
            *widest = width(&cell.content).min(room).max(*widest);
        }
    }
    for (width, column) in widths.iter_mut().zip(columns) {
        if *column == Column::Sign {
            *width = 1;
        }
    }
    while needed(columns, &widths, gap) > room {
        let widest = |least: &fn(Column) -> usize| {
            (0..widths.len())
                .filter(|index| widths[*index] > least(columns[*index]))
                .max_by_key(|index| widths[*index])
        };
        match STEPS.iter().find_map(widest) {
            Some(index) if columns[index] == Column::Extra && widths[index] <= LEAST_EXTRA => {
                widths[index] = 0;
            }
            Some(index) => widths[index] -= 1,
            None => break,
        }
    }
    widths
}

/// The room for all columns with the gaps between them.
fn needed(columns: &[Column], widths: &[usize], gap: usize) -> usize {
    let used = columns.iter().zip(widths).filter(|(_, width)| **width > 0);
    let gaps: Vec<usize> = used.map(|(column, _)| column.gap(gap)).collect();
    // Behind the last one is none.
    let gaps: usize = gaps.iter().rev().skip(1).sum();
    widths.iter().sum::<usize>() + gaps
}
