//! The cells of a table and the width of its columns.

use ratatui::style::Style;
use ratatui::text::Span;

use super::{Column, MIN_TITLE};
use crate::ui::text::{fit, width, wrap};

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

/// As wide as the content, but together at most `room`. Titles give way first, then
/// whichever column is the widest, and reasons last. A sign keeps its place without one, so
/// that nothing moves when a row gets one.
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
    let used = columns.iter().zip(&widths).filter(|(_, width)| **width > 0);
    let gaps: Vec<usize> = used.map(|(column, _)| column.gap(gap)).collect();
    // Behind the last one is none.
    let gaps = gaps.iter().rev().skip(1).sum();
    let room = room.saturating_sub(gaps);
    while widths.iter().sum::<usize>() > room {
        let title = (0..widths.len())
            .find(|index| columns[*index] == Column::Title && widths[*index] > MIN_TITLE);
        let widest = |least: &dyn Fn(Column) -> usize| {
            (0..widths.len())
                .filter(|index| widths[*index] > least(columns[*index]))
                .max_by_key(|index| widths[*index])
        };
        let widest = title
            .or_else(|| widest(&Column::least))
            .or_else(|| widest(&Column::least_in_a_small_window))
            .or_else(|| widest(&|_| 1));
        match widest {
            Some(index) => widths[index] -= 1,
            None => break,
        }
    }
    widths
}
