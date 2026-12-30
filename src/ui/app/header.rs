//! What the first and the last row say about the sprint and the data.

use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use ratatui::text::{Line, Span};

use super::pauses::is_on;
use crate::domain::Snapshot;
use crate::ui::hits::Target;
use crate::ui::screens::View;
use crate::ui::screens::detail::{PageEdges, PageMark};
use crate::ui::signs::LOOK;
use crate::ui::text::{clean, fit, width};
use crate::ui::{Cmd, ScreenId};

/// Before the sprint, if it is there.
pub(super) const MUTED: &str = "muted";
const DEMO: &str = " DEMO ";
const GAP: &str = "  ";
const COMMA: &str = ", ";
/// Less of the name of a sprint says nothing.
const LEAST_NAME: usize = 12;
/// Jira is asked much more often.
const OLD: SignedDuration = SignedDuration::from_mins(10);

/// All for the right edge, in `room` columns, and whether it begins with [`MUTED`]. Whoever
/// waits for a notification has to see that, so it counts more than the sprint.
pub(super) fn right_side(view: &View, room: usize) -> (Line<'static>, bool) {
    if view.snapshot.is_muted() {
        let mut line = sprint_in(view, room.saturating_sub(MUTED.len() + GAP.len()));
        let gap = if line.width() > 0 { GAP } else { "" };
        line.spans.splice(0..0, [Span::raw(MUTED), Span::raw(gap)]);
        if line.width() <= room {
            return (line, true);
        }
    }
    (sprint_in(view, room), false)
}

/// The sprint for the right edge, in `room` columns. How long it still goes counts more
/// than its name, and nobody may take the demo for real data.
fn sprint_in(view: &View, room: usize) -> Line<'static> {
    let mut spans = Vec::new();
    let mut left = room;
    if view.snapshot.demo {
        let badge = badge(view);
        left = left.saturating_sub(badge.width() + GAP.len());
        spans.extend([badge, Span::raw(GAP)]);
    }
    let (name, days) = sprint(view.snapshot, view.now);
    let days = days.filter(|days| width(days) <= left);
    let behind = days.as_ref().map_or(0, |days| COMMA.len() + width(days));
    let name_room = left.saturating_sub(behind);
    let has_room = name_room >= width(&name).min(LEAST_NAME);
    let name = has_room.then(|| fit(&name, name_room));
    let name = name.filter(|name| !name.is_empty());
    let texts: Vec<String> = name.into_iter().chain(days).collect();
    if texts.is_empty() {
        // Then there is no gap behind the badge either.
        spans.pop();
    }
    spans.push(Span::raw(texts.join(COMMA)));
    Line::from(spans)
}

/// What stands around the title of an open story. The sprint gives way there, but whether
/// notifications are muted doesn't, nor that it is the demo.
pub(super) fn around_page(
    view: &View,
    way_back: Option<(String, Target)>,
    others: usize,
) -> PageEdges {
    // The badge has a space of its own on both sides.
    let (gap, beside_badge) = (3, 2);
    let is_demo = view.snapshot.demo;
    let badge = is_demo.then(|| PageMark {
        gap: beside_badge,
        text: badge(view),
        target: None,
    });
    let muted = view.snapshot.is_muted().then(|| PageMark {
        gap: if is_demo { beside_badge } else { gap },
        text: Span::raw(MUTED),
        target: Some(Target::Unmute),
    });
    let marks: Vec<PageMark> = badge.into_iter().chain(muted).collect();
    let more = if others < view.work.needs_you.len() {
        " more"
    } else {
        ""
    };
    let verb = if others == 1 { "needs" } else { "need" };
    let is_after_badge = is_demo && marks.len() == 1;
    let count = (others > 0).then(|| PageMark {
        gap: if is_after_badge { beside_badge } else { gap },
        text: Span::styled(
            format!("{others}{more} {verb} you"),
            view.theme.warning().bold(),
        ),
        target: Some(Target::Cmd(Cmd::NextNeed)),
    });
    PageEdges {
        way_back,
        marks,
        extra: count,
    }
}

fn badge(view: &View) -> Span<'static> {
    Span::styled(DEMO, view.theme.warning().bold().reversed())
}

/// How many entries of a screen need the user or are at work. `None` for the others, and
/// where there is nothing to do.
pub(super) fn count(id: ScreenId, view: &View) -> Option<usize> {
    let count = match id {
        ScreenId::Work => view.work.needs_you.len(),
        ScreenId::Agents => view.work.agents_working.len(),
        ScreenId::Queue => {
            let works = view.snapshot.works.iter().flatten();
            works.filter(|work| !work.phase.is_over()).count()
        }
        ScreenId::Board
        | ScreenId::Backlog
        | ScreenId::Pipelines
        | ScreenId::Log
        | ScreenId::Report
        | ScreenId::Slides
        | ScreenId::Noticed
        | ScreenId::Numbers
        | ScreenId::PutAside
        | ScreenId::Repos
        | ScreenId::Rules => 0,
    };
    (count > 0).then_some(count)
}

fn sprint(s: &Snapshot, now: Timestamp) -> (String, Option<String>) {
    let Some(sprint) = s.sprints.iter().find(|sprint| sprint.active) else {
        // Without a sync nobody knows.
        let name = if s.synced_at.is_some() && s.board.has_sprints() {
            "No active sprint"
        } else {
            ""
        };
        return (name.into(), None);
    };
    // The end of a sprint is in UTC too, so the difference is never off by one.
    let today = now.to_zoned_datetime(TimeZone::UTC).date();
    let left = sprint
        .ends
        .map(|ends| match ends.duration_since(today).as_hours() / 24 {
            ..0 => "ended".to_string(),
            0 => "last day".to_string(),
            1 => "1 day left".to_string(),
            days => format!("{days} days left"),
        });
    (clean(&sprint.name), left)
}

/// How old the data is.
pub(super) struct Age {
    pub text: String,
    /// Whether nobody may miss it: nobody asks for newer data now, or no answer came
    /// for long.
    pub is_late: bool,
}

/// A screen reader reads out every change, so this one comes once a minute.
pub(super) fn age(view: &View) -> Age {
    let mut pauses = view.snapshot.pauses.iter();
    let is_paused =
        pauses.any(|pause| pause.service == view.snapshot.service.name() && is_on(pause, view.now));
    // The clock may have been set back.
    let passed = view.snapshot.synced_at.map(|synced| {
        let passed = view.now.duration_since(synced);
        passed.max(SignedDuration::ZERO)
    });
    let state = if is_paused { "paused, " } else { "" };
    let synced = match passed.map(|passed| passed.as_secs()) {
        None => "not synced yet".into(),
        Some(0..60) => "synced just now".into(),
        Some(seconds @ 60..3600) => format!("synced {}m ago", seconds / 60),
        Some(seconds @ 3600..86400) => format!("synced {}h ago", seconds / 3600),
        Some(seconds) => format!("synced {}d ago", seconds / 86400),
    };
    let is_late = is_paused || passed.is_some_and(|passed| passed >= OLD);
    let sign = if is_late { LOOK } else { "" };
    let gap = if is_late { " " } else { "" };
    Age {
        text: format!("{sign}{gap}{state}{synced}"),
        is_late,
    }
}
