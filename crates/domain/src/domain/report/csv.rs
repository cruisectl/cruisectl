//! A page as a table for a spreadsheet, as RFC 4180 describes it.

use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::pages::day_of;
use super::words::{address, deed, gaps, running_time};
use super::{Detail, HoursSource, Item, Page, StoryPart};
use crate::clean::one_line;

/// What a spreadsheet takes for the start of a formula, also in the wide form of East
/// Asian keyboards.
const FORMULA: [char; 8] = [
    '=', '+', '-', '@', '\u{ff1d}', '\u{ff0b}', '\u{ff0d}', '\u{ff20}',
];

#[derive(Default)]
struct Row<'a> {
    day: String,
    story: String,
    title: String,
    who: String,
    what: String,
    link: Option<&'a str>,
    minutes: Option<u32>,
}

/// One row for each thing that was done, and for the hours of each day on a story. What
/// is missing in the report stands at the top. Where a thing has no link of its own, that
/// of its story is there.
pub fn csv(page: &Page, detail: Detail, zone: &TimeZone) -> String {
    let head = match detail {
        Detail::All => "day,story,title,who,what,link,minutes\r\n",
        Detail::ForClient => "day,story,title,what,link,minutes\r\n",
    };
    let gaps = gaps(page, detail).into_iter().map(|gap| Row {
        what: format!("Not read: {gap}"),
        ..Row::default()
    });
    let parts = page.stories.iter();
    let rows = gaps.chain(parts.flat_map(|part| rows(part, detail, zone)));
    let rows = rows.map(|row| row.text(detail));
    head.to_string() + &rows.collect::<String>()
}

fn rows<'a>(part: &'a StoryPart, detail: Detail, zone: &TimeZone) -> Vec<Row<'a>> {
    let row = || {
        let story = part.story.as_ref();
        let title = story.and_then(|story| story.title.as_deref());
        Row {
            story: story.map_or(String::new(), |story| one_line(&story.key.0)),
            title: title.map_or(String::new(), one_line),
            link: address(story.and_then(|story| story.link.as_deref())),
            ..Row::default()
        }
    };
    let of_item = |item: &'a Item| {
        let (what, title) = deed(&item.done, detail);
        Row {
            day: day(item.day(zone)),
            who: item.who.name(),
            what: title.map_or(what.clone(), |title| format!("{what}: {title}")),
            link: item.address(detail).or(row().link),
            ..row()
        }
    };
    let (mine, agents) = part.lists(detail);
    let mut rows: Vec<Row> = mine.into_iter().chain(agents).map(of_item).collect();
    rows.extend(part.running(detail).iter().map(|time| Row {
        day: day(Some(day_of(time.at, zone))),
        who: one_line(&time.agent),
        what: format!("Ran for {}", running_time(time)),
        ..row()
    }));

    let mut hours: BTreeMap<(Date, &str), u32> = BTreeMap::new();
    for time in &part.hours {
        let what = match (detail, time.source) {
            (Detail::ForClient, _) => "Time",
            (Detail::All, HoursSource::Jira) => "Time logged in Jira",
            (Detail::All, HoursSource::Typed) => "Time not logged in Jira",
            (Detail::All, HoursSource::Unclear) => "Time, unclear whether Jira has it",
        };
        let sum = hours.entry((time.day.date(zone), what)).or_default();
        *sum = sum.saturating_add(time.minutes);
    }
    rows.extend(hours.into_iter().map(|((date, what), minutes)| Row {
        day: day(Some(date)),
        who: "me".into(),
        what: what.into(),
        minutes: Some(minutes),
        ..row()
    }));
    rows
}

fn day(day: Option<Date>) -> String {
    day.map_or("not known".into(), |day| day.to_string())
}

impl Row<'_> {
    fn text(self, detail: Detail) -> String {
        let minutes = self.minutes.map(|minutes| minutes.to_string());
        let mut fields = vec![field(&self.day), field(&self.story), field(&self.title)];
        if detail == Detail::All {
            fields.push(field(&self.who));
        }
        fields.extend([
            field(&self.what),
            field(self.link.unwrap_or_default()),
            minutes.unwrap_or_default(),
        ]);
        fields.join(",") + "\r\n"
    }
}

/// `text` is one line. Where a comma stands in numbers, spreadsheets split at semicolons
/// instead, whatever is around them.
fn field(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut is_start = true;
    for c in text.chars() {
        if is_start && FORMULA.contains(&c) {
            out.push('\'');
        }
        // A quote there begins a cell or ends an empty one, and is gone then.
        is_start = c == ';' || (is_start && (c.is_whitespace() || c == '"'));
        out.push(c);
    }
    if out.contains([',', ';', '"']) {
        return format!("\"{}\"", out.replace('"', "\"\""));
    }
    out
}
