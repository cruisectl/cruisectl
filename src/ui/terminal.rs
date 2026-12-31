//! Runs the [`App`] in the real terminal, and puts the terminal back in order
//! however it ends.

mod asking;
mod clipboard;
mod editing;
mod kind;
mod late;
mod lifecycle;
mod outer;
mod pace;
mod parked;
mod write;

use std::io::{self, BufWriter, Stdout, stdout};
use std::mem::ManuallyDrop;
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};
use std::{env, iter, thread};

use crossterm::event::{self, Event};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use ratatui::Terminal;
use ratatui::backend::{Backend, CrosstermBackend};

use super::app::{App, Effect, Leaving, Outer, Scene};
use super::editor::{Edited, Editor, What};
use super::inbox::{Receiver, Sender};
use super::saving::{NewFile, SavedFile};
use crate::protocol::ToUi;
pub use asking::{can_ask, for_questions};
pub(crate) use clipboard::Clipboard;
use editing::Gate;
use late::Late;
use lifecycle::{ALONE, Modes, Session, listen_for_signals};
pub use lifecycle::{end_on_ctrl_c, end_on_panic, end_program, ends_on_ctrl_c};
use pace::{Pace, next};
use parked::Parked;

/// The age of the data changes even if nothing else does.
const REDRAW: Duration = Duration::from_secs(1);

/// How soon the keys are left to an editor that starts.
const POLL: Duration = Duration::from_millis(100);

/// How long a key waits that could be the start of a late answer. Programs take
/// `Esc` and a key soon after it for `Alt` with that key, Neovim within 50 ms. So
/// this has to be far shorter, or the two would come too close together.
const HOLD: Duration = Duration::from_millis(10);

/// Room for a whole frame, so that the terminal gets it in one piece.
const FRAME: usize = 64 * 1024;

/// Whatever makes the UI do something.
#[derive(Debug)]
pub enum Input {
    /// What the terminal sent, and when.
    Terminal(Event, Timestamp),
    Message(ToUi),
    /// The engine is gone.
    Disconnected,
    /// A restart started a new engine; its messages follow.
    NewEngine,
    /// This window has started the engine.
    StartedEngine,
    /// The engine could not be restarted, and why, for the user.
    NotRestarted(String),
    /// A restart led to an engine that isn't ready yet.
    LateEngine,
    /// This address could not be opened.
    NoBrowser(String),
    /// The same for the picture at this path.
    NoViewer(String),
    /// What became of a file that the user wanted. The error is for the user.
    Saved(Box<NewFile>, Result<SavedFile, String>),
    /// The arrangement of the panes could not be kept, and why.
    NotKept(String),
    /// The terminal can no longer be read.
    Broken(io::Error),
    /// The program was asked to end by a signal.
    Ended,
}

/// Zellij takes some keys for itself. A terminal that was started from there says the same,
/// though nothing takes its keys.
pub fn is_in_zellij() -> bool {
    // It is 0 there.
    env::var_os("ZELLIJ").is_some()
}

/// Shows the app until the user quits. Blocks the thread.
///
/// Keys go through `sender` as well, so give a clone of it to whatever listens
/// to the engine. `on_effect` gets every effect except those that close the UI. It
/// must not block, or the screen freezes.
pub fn run(
    app: App,
    sender: Sender,
    inputs: &Receiver,
    editor: &Editor,
    mut on_effect: impl FnMut(Effect),
) -> io::Result<Leaving> {
    let app = app
        .with_time_zone(TimeZone::system())
        .in_zellij(is_in_zellij());
    // First, so that no signal can end the program before it cleans up.
    listen_for_signals(sender.clone(), ALONE, end_program)?;
    // Dropping it would write to a terminal that may be gone, which panics. The
    // session shows the cursor again.
    let mut terminal = ManuallyDrop::new(screen()?);
    let mouse = app.uses_mouse();
    let (_session, answers) = Session::start(mouse)?;
    for key in answers.typed {
        // The receiver is here, so this can't fail.
        let _ = sender.send(Input::Terminal(Event::Key(key), Timestamp::now()));
    }
    let gate = Arc::new(Gate::default());
    read_events(sender, gate.clone(), answers.late);
    let modes = Modes {
        mouse,
        exact_keys: answers.outer.has_exact_keys,
    };
    let theme = kind::theme(variable, &answers.outer.colors);
    let outer = Outer {
        joins_escape: kind::joins_escape(variable),
        // Most terminals of a Mac type signs with it, unless the user changes that.
        hides_alt: is_in_zellij() || cfg!(target_os = "macos"),
        ..answers.outer
    };
    let mut app = app.with_theme(theme).with_outer(outer);
    let mut drawn = None;
    let mut shape = None;
    let draw = |app: &App| {
        draw(&mut terminal, app, &mut drawn)?;
        if shape != app.cursor_shape() {
            shape = app.cursor_shape();
            write::cursor(&mut stdout(), shape)?;
        }
        Ok(())
    };
    let clipboard = Clipboard::of_system(variable);
    let edit = |what: What| editing::edit(editor, what, &gate, modes);
    let ended = event_loop(&mut app, inputs, draw, edit, |effect| match effect {
        // A terminal that can't take it says nothing either.
        Effect::Copy(text) => drop(clipboard.copy(&mut stdout(), &text)),
        effect => on_effect(effect),
    });
    gate.leave();
    ended
}

type Screen = Terminal<Parked<CrosstermBackend<BufWriter<Stdout>>>>;

fn screen() -> io::Result<Screen> {
    let out = BufWriter::with_capacity(FRAME, stdout());
    Terminal::new(Parked::new(CrosstermBackend::new(out)))
}

/// The value of a variable, also if it isn't valid text.
pub(crate) fn variable(name: &str) -> Option<String> {
    Some(env::var_os(name)?.to_string_lossy().into_owned())
}

/// Usually only what has changed is written. Another scene is written in full,
/// because terminals disagree about the width of some characters, so parts of
/// the last scene could stay.
fn draw<B: Backend>(
    terminal: &mut Terminal<Parked<B>>,
    app: &App,
    drawn: &mut Option<Scene>,
) -> Result<(), B::Error> {
    let scene = Some(app.scene());
    if *drawn != scene {
        // Not `clear`, which asks the terminal for the place of the cursor. The
        // answer would go to the thread that waits for keys.
        let size = terminal.size()?;
        terminal.resize(size.into())?;
        *drawn = scene;
    }
    let place = terminal.backend().place();
    terminal.draw(|frame| {
        app.draw(frame, Timestamp::now());
        place.set(app.chosen_place());
    })?;
    Ok(())
}

/// Draws after every change and once a second.
fn event_loop(
    app: &mut App,
    inputs: &Receiver,
    mut draw: impl FnMut(&App) -> io::Result<()>,
    mut edit: impl FnMut(What) -> io::Result<Edited>,
    mut on_effect: impl FnMut(Effect),
) -> io::Result<Leaving> {
    // When the editor had the keys, which then were for it.
    let mut away = None;
    let mut pace = Pace::default();
    loop {
        let mut tick = |app: &mut App| {
            for effect in app.on_tick(Timestamp::now()) {
                match lend(app, effect, &mut edit)? {
                    Lent::Over(when) => away = Some(when),
                    Lent::Not(effect) => on_effect(effect),
                }
            }
            io::Result::Ok(())
        };
        tick(app)?;
        draw(app)?;
        pace.has_drawn(Instant::now());
        // Only the drawing knows how much room there is for a program.
        tick(app)?;
        let mut first = match next(app, inputs) {
            Ok(input) => input,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(error @ RecvTimeoutError::Disconnected) => return Err(io::Error::other(error)),
        };
        loop {
            // Everything that waits already is handled before the next drawing.
            let mut waiting = iter::once(first).chain(inputs.try_iter());
            while let Some(input) = waiting.next() {
                if is_for_editor(&input, away.as_ref()) {
                    continue;
                }
                pace.note(&input);
                for effect in handle(app, input)? {
                    match lend(app, effect, &mut edit)? {
                        Lent::Over(when) => away = Some(when),
                        Lent::Not(Effect::Quit) => return Ok(Leaving::ForGood),
                        Lent::Not(Effect::SetUp) if tell_to_end(&mut waiting) => {
                            return Ok(Leaving::ForGood);
                        }
                        Lent::Not(Effect::SetUp) => return Ok(Leaving::ForSetup),
                        Lent::Not(effect) => on_effect(effect),
                    }
                }
            }
            let rest = pace.rest(Instant::now());
            match rest.map(|rest| inputs.recv_timeout(rest)) {
                Some(Ok(input)) => first = input,
                // The next wait finds out if nobody is there any more.
                _ => break,
            }
        }
    }
}

/// Whether the program was asked to end by one of them. Whoever goes on after the UI has to
/// look for that in all that the UI left unread.
pub fn tell_to_end(inputs: impl IntoIterator<Item = Input>) -> bool {
    let mut inputs = inputs.into_iter();
    inputs.any(|input| matches!(input, Input::Ended))
}

enum Lent {
    /// When the editor had the keys.
    Over(RangeInclusive<Timestamp>),
    /// The effect is for somebody else.
    Not(Effect),
}

/// Runs the editor if the effect is for it, and tells the app what became of it.
fn lend(
    app: &mut App,
    effect: Effect,
    edit: &mut impl FnMut(What) -> io::Result<Edited>,
) -> io::Result<Lent> {
    let start = Timestamp::now();
    match effect {
        Effect::Edit(about) => app.on_edited(edit(What::Story(&about))?),
        Effect::EditPost(about) => app.on_edited(edit(What::Post(&about))?),
        Effect::EditText(text) => app.on_edited_text(edit(What::Text(&text))?),
        Effect::View(file) => app.on_viewed(&file, &edit(What::File(&file))?),
        effect => return Ok(Lent::Not(effect)),
    }
    Ok(Lent::Over(start..=Timestamp::now()))
}

fn is_for_editor(input: &Input, away: Option<&RangeInclusive<Timestamp>>) -> bool {
    let Input::Terminal(Event::Key(_) | Event::Mouse(_) | Event::Paste(_), at) = input else {
        return false;
    };
    away.is_some_and(|away| away.contains(at))
}

/// Tells the app and returns what it wants done.
pub(super) fn handle(app: &mut App, input: Input) -> io::Result<Vec<Effect>> {
    match input {
        Input::Terminal(Event::Key(key), at) => return Ok(app.on_key(key, at)),
        Input::Terminal(Event::Mouse(event), at) => return Ok(app.on_mouse(event, at)),
        Input::Terminal(Event::Paste(text), _) => return Ok(app.on_paste(&text)),
        Input::Terminal(Event::Resize(..), _) => app.on_resize(),
        Input::Terminal(Event::FocusGained, _) => app.on_focus(true),
        Input::Terminal(Event::FocusLost, _) => app.on_focus(false),
        Input::Message(message) => app.on_message(message),
        Input::Disconnected => app.on_disconnect(),
        Input::NewEngine => app.on_new_engine(),
        Input::StartedEngine => app.on_started_engine(),
        Input::NotRestarted(why) => app.on_failed_restart(&why),
        Input::LateEngine => app.on_late_engine(),
        Input::NoBrowser(address) => app.on_no_browser(&address),
        Input::NoViewer(path) => app.on_no_viewer(&path),
        Input::Saved(file, saved) => app.on_saved(*file, saved),
        Input::NotKept(why) => app.on_not_kept(&why),
        Input::Broken(error) => return Err(error),
        Input::Ended => {
            let last = app.on_end().into_iter();
            return Ok(last.chain([Effect::Quit]).collect());
        }
    }
    Ok(Vec::new())
}

/// Passes on what the terminal sends, until nobody listens any more.
fn read_events(sender: Sender, gate: Arc<Gate>, mut late: Option<Late>) {
    thread::spawn(move || {
        loop {
            gate.pass();
            let holds_a_key = late.as_ref().is_some_and(Late::holds_a_key);
            // Without a limit, it would read the first key of an editor.
            let limit = if holds_a_key { HOLD } else { POLL };
            let event =
                event::poll(limit).and_then(|is_there| is_there.then(event::read).transpose());
            let now = Timestamp::now();
            let events = match (event, &mut late) {
                (Ok(None), None) => continue,
                (Ok(None), Some(late)) => late.on_silence(now),
                (Ok(Some(event)), None) => vec![(event, now)],
                (Ok(Some(event)), Some(late)) => late.take(event, now),
                (Err(error), _) => {
                    let _ = sender.send(Input::Broken(error));
                    gate.close();
                    return;
                }
            };
            for (event, at) in events {
                if sender.send(Input::Terminal(event, at)).is_err() {
                    gate.close();
                    return;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests;
