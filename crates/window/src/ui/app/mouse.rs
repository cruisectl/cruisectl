//! What the mouse does: a click ends where the key for the same action does,
//! so it asks, waits and refuses in the same way.
//!
//! It counts only for what the last frame showed. Whatever changed since then
//! gets no click that was meant for something else.

use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use jiff::{SignedDuration, Timestamp};
use ratatui::layout::Position;

use super::dialogs::Dialog;
use super::possible::{cmd_of, is_general, is_move};
use super::shown::was_before;
use super::told::ToldWish;
use super::{App, Effect, around};
use crate::ui::Cmd;
use crate::ui::command;
use crate::ui::hits::{Hit, Pane, RowId, Spot, Target};
use crate::ui::screens::post::PostWish;
use crate::ui::screens::prompt::{Kind, Typed};

/// Two clicks within this time open what the first one selected.
const DOUBLE: SignedDuration = SignedDuration::from_millis(400);
const TOO_SOON: &str = "The second click came too soon, so it did nothing.";
/// How far one step of the wheel goes.
const LINES: isize = 3;

/// A click that may be the first of two.
#[derive(Debug)]
pub(super) struct Click {
    target: Target,
    place: Position,
    at: Timestamp,
    /// How many snapshots the clicked frame knew.
    snapshots: Option<u64>,
}

impl Click {
    /// Whether another click at this time can be the second one.
    fn is_soon(&self, now: Timestamp) -> bool {
        (SignedDuration::ZERO..=DOUBLE).contains(&now.duration_since(self.at))
    }

    /// Whether the click selected something, which can move it by a few rows.
    fn can_move(&self) -> bool {
        matches!(self.target, Target::Spot(_) | Target::Row(..))
    }
}

/// Whether it does nothing while the help covers the page.
fn is_for_page(cmd: Cmd) -> bool {
    let works_above = is_general(cmd) || is_move(cmd) || cmd == Cmd::Menu;
    !(cmd.only_looks() && works_above)
}

impl App {
    /// `now` is when it happened.
    pub fn on_mouse(&mut self, event: MouseEvent, now: Timestamp) -> Vec<Effect> {
        if !self.mouse {
            return Vec::new();
        }
        // Some terminals report every move.
        if event.kind != MouseEventKind::Moved {
            self.note_seen(now);
            self.panes.forget_way_out();
            self.deeds.made = None;
            self.way.is_after_ctrl_o = false;
        }
        let does_something = matches!(event.kind, MouseEventKind::Down(_)) || is_scroll(event.kind);
        if let Some(dialog) = self.dialog().filter(|_| does_something) {
            dialog.on_mouse(now);
        }
        if let Some(effects) = self.on_story_mouse(event, now) {
            return effects;
        }
        if let Some(effects) = self.on_split_mouse(event, now) {
            return effects;
        }
        if let Some(effects) = self.on_pane_mouse(event, now) {
            return effects;
        }
        let place = Position::new(event.column, event.row);
        // The user had not seen the last frame at that time.
        let is_early =
            matches!(event.kind, MouseEventKind::Down(_)) && was_before(now, self.drawn_at.get());
        let is_left = event.kind == MouseEventKind::Down(MouseButton::Left);
        let is_second = is_left && self.is_second(place, now);
        if is_early && !self.takes_early(place, now, is_second) {
            self.last_click = None;
            return Vec::new();
        }
        if matches!(event.kind, MouseEventKind::Down(button) if button != MouseButton::Left)
            || is_scroll(event.kind)
        {
            self.last_click = None;
        }
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let effects = self.on_click(place, now);
                self.take_story(place);
                effects
            }
            MouseEventKind::Down(MouseButton::Right) => self.on_right_click(place, now),
            MouseEventKind::ScrollDown => self.on_wheel(place, KeyCode::Down, now),
            MouseEventKind::ScrollUp => self.on_wheel(place, KeyCode::Up, now),
            _ => Vec::new(),
        }
    }

    /// The window has another size.
    pub fn on_resize(&mut self) {
        self.last_click = None;
        self.hits.clear();
        self.give_story_up();
        self.end_drag();
    }

    /// The first click on a session in another pane has selected it.
    pub(super) fn note_click(&mut self, target: Target, place: Position, at: Timestamp) {
        let snapshots = self.seen.borrow().as_ref().map(|seen| seen.snapshots);
        self.last_click = Some(Click {
            target,
            place,
            at,
            snapshots,
        });
    }

    /// Whether a click is the second one on something that can move.
    fn is_second(&self, place: Position, now: Timestamp) -> bool {
        let last = self.last_click.as_ref();
        last.is_some_and(|last| last.is_soon(now) && last.can_move() && last.place == place)
    }

    /// What the click is for, and whether it is the second one on that, with
    /// nothing else between them. What was selected can move by a few rows
    /// because of the first click, so at the same place the second one is for
    /// the same thing, unless the frame has new data.
    fn count_click(&mut self, hit: Target, place: Position, now: Timestamp) -> (Target, bool) {
        let snapshots = self.seen.borrow().as_ref().map(|seen| seen.snapshots);
        let last = self.last_click.take().filter(|last| {
            let has_moved = last.can_move() && (last.place, last.snapshots) == (place, snapshots);
            last.is_soon(now) && (last.target == hit || has_moved)
        });
        if let Some(last) = last {
            return (last.target, true);
        }
        // What is hidden moves on with each click.
        if matches!(hit, Target::Spot(Spot::Near(_))) {
            return (hit, false);
        }
        self.last_click = Some(Click {
            target: hit.clone(),
            place,
            at: now,
            snapshots,
        });
        (hit, false)
    }

    fn on_click(&mut self, place: Position, now: Timestamp) -> Vec<Effect> {
        let Some(hit) = self.take_hit(place, now) else {
            return Vec::new();
        };
        if self.is_left_over(&hit.target, place, now) {
            return Vec::new();
        }
        let (target, is_double) = self.count_click(hit.target, place, now);
        let hit = Hit { target, ..hit };
        if self.prompt.is_some() {
            if hit.target.is_for_text() {
                return self.on_prompt_click(&hit, place);
            }
            self.leave_prompt();
        }
        if self.dialog().is_some() {
            return self.on_dialog_click(&hit, place, is_double, now);
        }
        if self.is_repeated(&hit.target, now) {
            // Nobody misses a second step back, or news that they haven't read yet.
            let is_back = cmd_of(&hit.target) == Some(Cmd::Back);
            if !is_back && !matches!(hit.target, Target::News(_)) {
                self.front.messages.inform(TOO_SOON);
            }
            return Vec::new();
        }
        self.act(hit.target, is_double)
    }

    /// Whether this is the second click on a key that did its work with the first one, and
    /// something else came into its place. It wasn't meant for that.
    fn is_left_over(&mut self, hit: &Target, place: Position, now: Timestamp) -> bool {
        let is_other = |last: &Click| {
            let cmd = cmd_of(&last.target);
            last.is_soon(now) && last.place == place && cmd.is_some() && cmd != cmd_of(hit)
        };
        let is_left_over = self.last_click.as_ref().is_some_and(is_other);
        if is_left_over {
            self.last_click = None;
        }
        is_left_over
    }

    /// Whether this is the second click on something whose first one has done
    /// it already.
    fn is_repeated(&mut self, target: &Target, now: Timestamp) -> bool {
        let cmd = match target {
            Target::Change(cmd, plan) if self.plan(*cmd).as_ref() == Some(&**plan) => *cmd,
            // The way back has several steps, and a double click is one.
            Target::Cmd(cmd) if !cmd.only_looks() || *cmd == Cmd::Back => *cmd,
            Target::BackTo(_) => Cmd::Back,
            Target::Undo(_) => Cmd::Undo,
            // The next message lies where the first one was.
            Target::News(_) => Cmd::OpenNews,
            // It does nothing at all, or nothing that must not happen twice.
            _ => return false,
        };
        let is_soon =
            |at: Timestamp| (SignedDuration::ZERO..=DOUBLE).contains(&now.duration_since(at));
        let is_repeated = self
            .last_run
            .is_some_and(|(last, at)| last == cmd && is_soon(at));
        if !is_repeated {
            self.last_run = Some((cmd, now));
        }
        is_repeated
    }

    /// What is there, and forgets what a key would forget as well.
    pub(super) fn take_hit(&mut self, place: Position, now: Timestamp) -> Option<Hit> {
        let hit = self.hits.at(place)?;
        self.front.note = None;
        self.forget_keys();
        self.front.messages.drop_seen();
        let goes_on = self.is_on_way_to_news();
        self.front.messages.on_input(goes_on, now);
        Some(hit)
    }

    /// Who clicks elsewhere has found what was looked for, or needs no command.
    pub(super) fn leave_prompt(&mut self) {
        let is_filter = self.prompt.as_ref().is_some_and(|p| p.kind == Kind::Filter);
        self.on_typed(if is_filter {
            Typed::Submitted
        } else {
            Typed::Cancelled
        });
    }

    fn on_prompt_click(&mut self, hit: &Hit, place: Position) -> Vec<Effect> {
        let Some(prompt) = &mut self.prompt else {
            return Vec::new();
        };
        prompt.is_clicked |= !matches!(hit.target, Target::Input { .. });
        let typed = match &hit.target {
            Target::Key(key) => prompt.on_key(*key),
            Target::Text(text) => {
                prompt.insert(text);
                Typed::Changed
            }
            Target::Completion(name) => {
                prompt.fill_in(name);
                Typed::Changed
            }
            Target::Input { text, limit } => {
                prompt.point(text, *limit, column(hit, place));
                Typed::Changed
            }
            _ => Typed::Changed,
        };
        self.on_typed(typed)
    }

    fn on_dialog_click(
        &mut self,
        hit: &Hit,
        place: Position,
        is_double: bool,
        now: Timestamp,
    ) -> Vec<Effect> {
        match (&hit.target, self.front.dialogs.front_mut()) {
            (Target::Key(key), Some(_)) => self.on_clicked_key(*key, now),
            (Target::Input { text, limit }, Some(Dialog::Choices(choices))) => {
                choices.point(text, *limit, column(hit, place));
                Vec::new()
            }
            (Target::Input { text, limit }, Some(Dialog::Sprint(sprint))) => {
                sprint.point(text, *limit, column(hit, place));
                Vec::new()
            }
            (Target::Choice(id), Some(Dialog::Sprint(sprint))) => {
                if sprint.select(id, now) && is_double {
                    return self.on_clicked_key(KeyCode::Enter.into(), now);
                }
                Vec::new()
            }
            (Target::Field { row, limit }, Some(Dialog::Story(_))) => {
                let next = self
                    .story_part()
                    .on_form(|form| form.on_click(*row, *limit, column(hit, place)));
                self.go_on_with_story(next)
            }
            (Target::Choice(id), Some(Dialog::Story(_))) => {
                let next = self
                    .story_part()
                    .on_form(|form| form.on_choice(id, is_double));
                self.go_on_with_story(next)
            }
            (Target::Field { row, limit }, Some(Dialog::Post(_))) => self.on_sheet(|sheet| {
                sheet.on_click(*row, *limit, column(hit, place));
                PostWish::Nothing
            }),
            (Target::Choice(id), Some(Dialog::Post(_))) => {
                self.on_sheet(|sheet| sheet.on_choice(id))
            }
            (Target::Field { row, .. }, Some(Dialog::Agent(_))) => {
                self.agent_part().on_click(*row, column(hit, place));
                Vec::new()
            }
            (Target::Choice(id), Some(Dialog::Agent(_))) => {
                self.agent_part().on_choice(id);
                Vec::new()
            }
            (Target::Choice(id), Some(Dialog::Choices(choices))) => {
                if choices.select(id, now) && is_double {
                    return self.on_clicked_key(KeyCode::Enter.into(), now);
                }
                Vec::new()
            }
            (Target::Input { text, limit }, Some(Dialog::Typed(typed))) => {
                typed.point(text, *limit, column(hit, place));
                Vec::new()
            }
            (Target::Input { text, limit }, Some(Dialog::Form(form))) => {
                form.point(text, *limit, column(hit, place));
                Vec::new()
            }
            (Target::Choice(id), Some(Dialog::Form(form))) => {
                let step = form.on_choice(id, is_double);
                self.on_form_step(step)
            }
            (Target::Choice(id), Some(Dialog::Ideas(ideas))) => {
                ideas.select(id);
                Vec::new()
            }
            (Target::Input { text, limit }, Some(Dialog::All(all))) => {
                all.point(text, *limit, column(hit, place));
                Vec::new()
            }
            (Target::Choice(id), Some(Dialog::All(all))) => {
                if all.select(id) {
                    return self.on_dialog_key(KeyCode::Enter.into(), now);
                }
                Vec::new()
            }
            (Target::Choice(id), Some(Dialog::Why(why))) => {
                if why.select(id) {
                    return self.on_dialog_key(KeyCode::Enter.into(), now);
                }
                Vec::new()
            }
            (Target::Choice(id), Some(Dialog::Menu(menu))) => {
                if menu.select(id) {
                    return self.on_dialog_key(KeyCode::Enter.into(), now);
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// A click that stands for a key. It has to wait like an answer.
    fn on_clicked_key(&mut self, key: KeyEvent, now: Timestamp) -> Vec<Effect> {
        match self.front.dialogs.front_mut() {
            Some(dialog) if !dialog.takes_answers(now) => {
                dialog.on_early_click();
                Vec::new()
            }
            _ => self.on_dialog_key(key, now),
        }
    }

    /// Does what the target says, if it is still there.
    pub(super) fn act(&mut self, target: Target, is_double: bool) -> Vec<Effect> {
        match target {
            Target::Cmd(cmd) if self.help.is_some() && is_for_page(cmd) => {
                self.say_what_help_is_for(cmd);
                Vec::new()
            }
            Target::Cmd(cmd) if self.is_still_meant(cmd) => self.run(cmd),
            Target::Undo(offer) => self.undo_offered(&offer),
            Target::Change(cmd, plan) => {
                if self.plan(cmd).as_ref() == Some(&*plan) {
                    return self.run(cmd);
                }
                self.say_changed();
                Vec::new()
            }
            Target::Typed(text) => self.run_or_fill_in(text),
            Target::Unmute => self.unmute(),
            Target::Suggested(name) => {
                self.fill_in(name);
                Vec::new()
            }
            Target::Restart if self.can_restart() => self.on_restart_key(),
            Target::Spot(spot) => {
                let opens = is_double && !matches!(spot, Spot::Near(_) | Spot::Column(_));
                if self.select(&spot) && opens {
                    return self.run(Cmd::Open);
                }
                Vec::new()
            }
            Target::Link(link) => self.open_link(&link),
            Target::Deed(link) => self.open_deed(Some(link)),
            Target::Unsaved(id, step) => self.story_part().on_step(id, step),
            Target::Post(id) => self.posts.open_unsent(id, &mut around!(self)),
            Target::Sprint(step) => self.sprints.on_step(step, &mut around!(self)),
            Target::Way(cmd, name, plan) => self.go_way(cmd, &name, &plan),
            Target::Item(item) => {
                self.open_made(&item);
                Vec::new()
            }
            Target::BackTo(story) => {
                self.go_back_to(story.as_ref());
                Vec::new()
            }
            Target::News(about) => {
                self.open_news(&about);
                Vec::new()
            }
            Target::SaveReport(format) => {
                let wish = self.report().save(format);
                self.grant_told(wish)
            }
            Target::SaveSlides(path, agents) => {
                let wish = self.slides().write(path, agents);
                self.grant_told(wish)
            }
            Target::CopySlides(agents) => {
                let wish = self.slides().copy(agents);
                self.grant_told(wish)
            }
            Target::WriteSlides { also_own } => {
                let wish = self.slides().let_ai_write(also_own);
                self.grant_told(wish)
            }
            Target::OpenSlides(of) => self.grant_told(ToldWish::OpenSlides(Some(of))),
            Target::Folder(folder) => self.start_shell(folder),
            Target::NewPane(at, what) => self.open_new_pane(at, what),
            Target::Row(row, link) => self.on_row(&row, link.filter(|_| is_double), is_double),
            _ => Vec::new(),
        }
    }

    /// A change needs a screen to be for something.
    pub(super) fn say_what_help_is_for(&mut self, cmd: Cmd) {
        if let Some(keys) = self.keys_for(cmd) {
            let text = match cmd {
                Cmd::Undo => format!("Press {keys} to undo the latest change."),
                _ => format!("Close the help first, then press {keys}."),
            };
            self.front.messages.inform(&text);
        } else {
            self.front.messages.inform("Close the help first.");
        }
    }

    /// One click is too little for a command that ends the work of others.
    pub(super) fn run_or_fill_in(&mut self, text: &'static str) -> Vec<Effect> {
        match command::parse(text) {
            Ok(Cmd::Shutdown) => {}
            Ok(Cmd::Improve) => return self.run(Cmd::Improve),
            _ => return self.run_typed(text),
        }
        self.fill_in(text.trim_start_matches(':'));
        Vec::new()
    }

    /// Opens the command line with this command in it.
    fn fill_in(&mut self, name: &str) {
        self.run(Cmd::CommandPrompt);
        if let Some(prompt) = &mut self.prompt {
            prompt.fill_in(name);
            prompt.is_clicked = true;
        }
    }

    pub(super) fn select(&mut self, spot: &Spot) -> bool {
        if !self.is_same_place() || self.fell_back.get() {
            return false;
        }
        let page = self.pages.get_mut(self.open);
        let both = page.zip(self.snapshot.as_ref());
        let spot = match spot {
            Spot::Near(spot) => spot,
            spot => spot,
        };
        both.is_some_and(|(page, snapshot)| page.screen.select(spot, snapshot))
    }

    pub(super) fn select_row(&mut self, row: &RowId) -> bool {
        if let Some(top) = self.page_on_top_mut() {
            // It only finds a row that still says the same.
            return top.select(row);
        }
        let is_same = self.is_same_place();
        let both = self.detail.as_mut().zip(self.snapshot.as_ref());
        both.is_some_and(|(detail, snapshot)| is_same && detail.select(row, snapshot))
    }

    fn on_row(&mut self, row: &RowId, link: Option<usize>, opens: bool) -> Vec<Effect> {
        if !self.select_row(row) || !opens {
            return Vec::new();
        }
        if let Some(top) = &self.on_top {
            let can_open = top.available().contains(&Cmd::Open);
            return if can_open {
                self.run(Cmd::Open)
            } else {
                Vec::new()
            };
        }
        let links = self.links_at_cursor().unwrap_or_default();
        let both = self.detail.as_ref().zip(self.snapshot.as_ref());
        let opens_file = both.is_some_and(|(detail, snapshot)| detail.opens_file(snapshot));
        match link.and_then(|number| links.get(number)) {
            Some((_, link)) => self.open_link(link),
            None if links.is_empty() && !opens_file => {
                let unsent = self.unsent_at_cursor();
                let mut around = around!(self);
                unsent.map_or_else(Vec::new, |id| self.posts.open_unsent(id, &mut around))
            }
            None => self.run(Cmd::Open),
        }
    }

    fn on_dialog_wheel(&mut self, place: Position, key: KeyCode, now: Timestamp) -> Vec<Effect> {
        match self.front.dialogs.front_mut() {
            Some(Dialog::Question(question)) => question.on_wheel(key == KeyCode::Down),
            Some(Dialog::Typed(typed)) => typed.on_wheel(key),
            Some(Dialog::Choices(choices)) => choices.on_wheel(key, now),
            Some(Dialog::Sprint(sprint)) => sprint.on_wheel(key, now),
            Some(Dialog::Agent(_)) => {
                let hit = self.hits.at(place);
                if let Some(Target::Field { row, .. }) = hit.map(|hit| hit.target) {
                    self.agent_part().on_wheel(row, key);
                }
            }
            Some(Dialog::Form(form)) => {
                if !form.on_wheel(key) {
                    return self.on_form_key(key.into(), now);
                }
            }
            _ => return self.on_dialog_key(key.into(), now),
        }
        Vec::new()
    }

    pub(super) fn on_wheel(
        &mut self,
        place: Position,
        key: KeyCode,
        now: Timestamp,
    ) -> Vec<Effect> {
        let Some(pane) = self.hits.pane_at(place) else {
            return Vec::new();
        };
        let lines = if key == KeyCode::Down { LINES } else { -LINES };
        let is_dialog = pane == Pane::Dialog;
        if self.prompt.is_none() && self.dialog().is_some() || is_dialog {
            let steps = (0..LINES).filter(|_| is_dialog);
            return steps
                .flat_map(|_| self.on_dialog_wheel(place, key, now))
                .collect();
        }
        if !self.is_same_place() || self.fell_back.get() {
            return Vec::new();
        }
        if let Some(top) = self.page_on_top_mut() {
            top.wheel(lines);
            return Vec::new();
        }
        let page = self.pages.get_mut(self.open);
        match (&pane, &self.snapshot) {
            (Pane::Help, _) => {
                if let Some(help) = &mut self.help {
                    help.scroll(lines);
                }
            }
            (Pane::Text, Some(snapshot)) => {
                if let Some(detail) = &mut self.detail {
                    detail.wheel(lines, snapshot);
                }
            }
            (_, Some(snapshot)) => {
                if let Some(page) = page {
                    page.screen.wheel(&pane, lines, snapshot);
                }
            }
            (_, None) => {}
        }
        Vec::new()
    }
}

fn column(hit: &Hit, place: Position) -> usize {
    usize::from(place.x.saturating_sub(hit.area.x))
}

fn is_scroll(kind: MouseEventKind) -> bool {
    use MouseEventKind::{ScrollDown, ScrollLeft, ScrollRight, ScrollUp};
    matches!(kind, ScrollDown | ScrollUp | ScrollLeft | ScrollRight)
}
