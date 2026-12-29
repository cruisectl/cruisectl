//! What every screen has to make clickable, whatever it shows.

use std::collections::BTreeMap;

use cruisectl::domain::local_models::SuitedModel;
use cruisectl::domain::{Content, Snapshot, Subject, work_list};
use cruisectl::ui::hits::{Hits, Pane, Spot, Target};
use cruisectl::ui::screens::looks::Looks;
use cruisectl::ui::screens::{self, Page, View};
use cruisectl::ui::theme::Theme;
use jiff::tz::TimeZone;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::layout::Position;

use super::lists::with_log;
use super::noticed::several;
use super::put_aside::all as put_aside;
use super::report::{facts, report, sprint};
use super::slides::material;
use super::support::*;
use super::works_support::queue;

/// All screens. A report and slides have to be about something first.
fn screens() -> Vec<Page> {
    let mut pages = screens::all();
    for page in &mut pages {
        if let Some(report) = page.screen.report_mut() {
            report.open(sprint(42), true);
        }
        if let Some(slides) = page.screen.slides_mut() {
            slides.open(sprint(42));
        }
    }
    pages
}

fn looks() -> Looks {
    let repos = ["shop/billing-api", "shop/web-shop"];
    let others = (1..9).map(|number| format!("shop/tool-{number}"));
    let names = repos.map(String::from).into_iter().chain(others).collect();
    let repos = repos.map(|name| {
        let at = Subject::Repo(name.into());
        let page = wait(cruisectl::demo::ports(now()).github.look(&at));
        (at, page.expect("a repo of the demo"))
    });
    let mut looks = Looks::default();
    let report = Content::Report(Box::new(report(facts())));
    let slides = Content::Slides(Box::new(material()));
    let noticed = Content::Noticed(Box::new(several()));
    let mut models = look_in_demo(&Subject::LocalModels).expect("models of the demo");
    if let Content::LocalModels(page) = &mut models {
        let found = &mut page.found;
        let others = (1..9).map(|number| SuitedModel {
            name: format!("tool-{number}:20b"),
            ..found.models[0].clone()
        });
        let others: Vec<_> = others.collect();
        found.models.extend(others);
    }
    let all = [
        (Subject::Report(sprint(42)), report),
        (Subject::Slides(sprint(42)), slides),
        (Subject::Noticed, noticed),
        (Subject::PutAside, Content::PutAside(put_aside())),
        (Subject::Repos, Content::Repos(names)),
        (Subject::LocalModels, models),
    ];
    for (at, content) in all.into_iter().chain(repos) {
        looks.ask(1, at.clone(), &[at], now());
        looks.answer(1, Ok(Box::new(content)));
    }
    looks
}

/// What the screen shows, and what each cell of it stands for.
pub fn draw(page: &Page, data: &Snapshot, (width, height): (u16, u16)) -> (Buffer, Hits) {
    let hits = Hits::default();
    let work = work_list(data);
    let looks = looks();
    let view = View {
        snapshot: data,
        work: &work,
        looks: &looks,
        numbers: &BTreeMap::new(),
        now: now(),
        time_zone: &TimeZone::UTC,
        theme: Theme::default(),
        hits: &hits,
    };
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a terminal");
    let drawn = terminal.draw(|frame| page.screen.draw(frame, frame.area(), &view));
    (drawn.expect("a frame").buffer.clone(), hits)
}

fn with_works(s: Snapshot) -> Snapshot {
    Snapshot {
        works: queue().works,
        ..s
    }
}

fn places((width, height): (u16, u16)) -> impl Iterator<Item = Position> {
    (0..height).flat_map(move |y| (0..width).map(move |x| Position::new(x, y)))
}

/// Everything that a click can select there.
fn spots(hits: &Hits, size: (u16, u16)) -> Vec<Spot> {
    let mut spots = Vec::new();
    for hit in places(size).filter_map(|place| hits.at(place)) {
        match hit.target {
            Target::Spot(Spot::Near(_)) => {}
            Target::Spot(spot) if !spots.contains(&spot) => spots.push(spot),
            _ => {}
        }
    }
    spots
}

fn panes(hits: &Hits, size: (u16, u16)) -> Vec<Pane> {
    let mut panes: Vec<Pane> = Vec::new();
    for pane in places(size).filter_map(|place| hits.pane_at(place)) {
        if !panes.contains(&pane) {
            panes.push(pane);
        }
    }
    panes
}

#[test]
fn every_screen_can_be_clicked() {
    let data = with_works(with_log(snapshot()));
    for size in [(78, 18), (158, 39)] {
        for mut page in screens() {
            let name = page.name;
            let (_, hits) = draw(&page, &data, size);
            let spots = spots(&hits, size);
            assert!(spots.len() > 1, "{name} at {size:?}: {spots:?}");
            let mut seen = Vec::new();
            for spot in spots {
                assert!(page.screen.select(&spot, &data), "{name}: {spot:?}");
                if let Spot::Item(item) = &spot {
                    let current = page.screen.current(&data);
                    assert_eq!(current.as_ref(), Some(item), "{name}");
                }
                seen.push(draw(&page, &data, size).0);
            }
            seen.dedup();
            assert!(seen.len() > 1, "{name}: a click shows no cursor");
        }
    }
}

#[test]
fn every_screen_can_be_scrolled() {
    let data = with_works(with_log(snapshot()));
    // Too small for anything.
    let size = (78, 7);
    for name in screens().iter().map(|page| page.name) {
        let new = || screens().into_iter().find(|page| page.name == name);
        let new = || new().expect("the screen");
        let (before, hits) = draw(&new(), &data, size);
        let panes = panes(&hits, size);
        assert!(!panes.is_empty(), "{name}");
        for pane in panes {
            let scrolls = |lines| {
                let mut page = new();
                draw(&page, &data, size);
                page.screen.wheel(&pane, lines, &data);
                draw(&page, &data, size).0 != before
            };
            assert!(scrolls(3) || scrolls(-3), "{name}: {pane:?}");
        }
    }
}
