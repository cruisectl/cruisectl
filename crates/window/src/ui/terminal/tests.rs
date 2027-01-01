use std::cell::RefCell;
use std::io::Write;
use std::panic;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Cell;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

use super::lifecycle::*;
use super::*;
use crate::domain::Snapshot;
use crate::domain::fixtures::{snapshot, story};
use crate::protocol::{PROTOCOL, ToEngine};
use crate::ui::forms::probe::Probe;
use crate::ui::inbox::channel;
use crate::ui::keymap::KeyMap;

fn key(code: KeyCode) -> Input {
    Input::Terminal(Event::Key(KeyEvent::from(code)), Timestamp::now())
}

fn type_command(inputs: &Sender, text: &str) {
    for c in text.chars() {
        inputs.send(key(KeyCode::Char(c))).expect("send");
    }
    inputs.send(key(KeyCode::Enter)).expect("send");
}

/// Everything on the screen, as one text.
fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("test terminal");
    let frame = terminal
        .draw(|frame| app.draw(frame, jiff::Timestamp::UNIX_EPOCH))
        .expect("draw");
    frame
        .buffer
        .content
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect()
}

/// Runs the loop until it ends. Returns its result, the effects and the frames.
/// `on_frame` gets the number of each frame and may send more.
fn run_with(on_frame: impl Fn(usize, &Sender)) -> (io::Result<Leaving>, Vec<Effect>, Vec<String>) {
    let (sender, receiver) = channel();
    let mut app = App::new(KeyMap::default());
    let (mut effects, mut frames) = (Vec::new(), Vec::new());
    let result = event_loop(
        &mut app,
        &receiver,
        |app| {
            frames.push(screen(app));
            on_frame(frames.len(), &sender);
            Ok(())
        },
        |what| {
            let text = match what {
                What::Story(about) => &about.input.text,
                What::Post(about) => &about.input.text,
                What::Text(text) => text,
                What::File(file) => &file.path,
            };
            Ok(Edited::failed(format!("{text} and more")))
        },
        |effect| effects.push(effect),
    );
    (result, effects, frames)
}

/// What is typed there isn't for us.
#[test]
fn a_file_goes_to_the_editor_and_its_keys_are_left_out() {
    let mut app = App::new(KeyMap::default());
    let file = crate::domain::FoundFile {
        path: "/work/retry.rs".into(),
        line: 39,
        copy: None,
    };
    let mut opened = Vec::new();
    let lent = lend(&mut app, Effect::View(file), &mut |what| {
        opened.push(format!("{what:?}"));
        Ok(Edited::failed("vim ended with an error.".into()))
    });

    let Ok(Lent::Over(when)) = lent else {
        panic!("the editor had the keys");
    };
    assert!(opened[0].contains("/work/retry.rs"), "{opened:?}");
    let typed = Input::Terminal(Event::Paste("x".into()), *when.start());
    assert!(is_for_editor(&typed, Some(&when)));
    assert!(screen(&app).contains("vim ended with an error."));
}

#[test]
fn quitting_ends_the_loop_after_the_earlier_effects() {
    let (result, effects, _) = run_with(|_, inputs| {
        type_command(inputs, ":sync");
        type_command(inputs, ":q");
        type_command(inputs, ":sync");
    });

    assert_eq!(result.expect("no error"), Leaving::ForGood);
    assert_eq!(effects, [Effect::Send(ToEngine::Sync)]);
}

#[test]
fn whoever_opened_the_ui_hears_that_the_setup_is_wanted() {
    let (result, effects, _) = run_with(|_, inputs| {
        type_command(inputs, ":sync");
        type_command(inputs, ":connect");
        type_command(inputs, ":sync");
    });

    assert_eq!(result.expect("no error"), Leaving::ForSetup);
    assert_eq!(effects, [Effect::Send(ToEngine::Sync)]);
}

#[test]
fn a_signal_right_behind_the_command_goes_before_the_setup() {
    let (result, ..) = run_with(|_, inputs| {
        type_command(inputs, ":connect");
        inputs.send(Input::Ended).expect("still open");
    });

    assert_eq!(result.expect("no error"), Leaving::ForGood);
}

#[test]
fn many_inputs_are_drawn_at_once() {
    let (_, _, frames) = run_with(|_, inputs| {
        inputs
            .send(Input::Terminal(Event::Resize(90, 30), Timestamp::now()))
            .expect("send");
        type_command(inputs, ":board");
        type_command(inputs, ":q");
    });

    assert_eq!(frames.len(), 1, "one frame before all the waiting inputs");
}

#[test]
fn every_kind_of_input_reaches_the_app() {
    let (result, _, frames) = run_with(|frame, inputs| match frame {
        1 => inputs.send(Input::Disconnected).expect("send"),
        2 => {
            let version = env!("CARGO_PKG_VERSION").into();
            let welcome = ToUi::Welcome {
                protocol: PROTOCOL,
                version,
                busy: 0,
            };
            inputs.send(Input::Message(welcome)).expect("send");
        }
        3 => {
            inputs.send(key(KeyCode::Char(':'))).expect("send");
            let paste = Event::Paste("quit".into());
            inputs
                .send(Input::Terminal(paste, Timestamp::now()))
                .expect("send");
        }
        _ => inputs.send(key(KeyCode::Enter)).expect("send"),
    });

    assert!(result.is_ok());
    assert!(frames[1].contains("The engine stopped."));
    assert!(!frames[2].contains("The engine stopped."));
    assert!(frames[3].contains(":quit"));
}

#[test]
fn without_input_it_draws_once_a_second() {
    let start = Instant::now();
    let (_, _, frames) = run_with(|frame, inputs| {
        if frame == 2 {
            type_command(inputs, ":q");
        }
    });

    assert_eq!(REDRAW, Duration::from_secs(1));
    assert!(start.elapsed() >= REDRAW);
    assert_eq!(frames.len(), 2);
}

#[test]
fn a_signal_ends_the_loop() {
    let (result, effects, _) = run_with(|_, inputs| {
        inputs.send(Input::Ended).expect("send");
    });

    assert!(result.is_ok());
    assert_eq!(effects, []);
}

#[test]
fn the_first_signal_asks_and_the_second_one_ends_at_once() {
    let (sender, receiver) = channel();
    let (end, ended) = mpsc::channel();
    let end = move |signal| end.send(signal).expect("send");
    let alone = Duration::from_millis(100);
    listen_for_signals(sender, alone, end).expect("listen");
    let limit = Duration::from_secs(10);

    signal_hook::low_level::raise(SIGTERM).expect("raise");
    let input = receiver.recv_timeout(limit);
    assert!(matches!(input, Ok(Input::Ended)), "{input:?}");
    assert!(ended.try_recv().is_err());

    signal_hook::low_level::raise(SIGINT).expect("raise");
    assert_eq!(ended.recv_timeout(limit), Ok(SIGINT));

    // Nothing here ends by itself.
    signal_hook::low_level::raise(SIGHUP).expect("raise");
    assert_eq!(ended.recv_timeout(limit), Ok(SIGHUP));
}

/// The user's editor can have a window of its own, and the UI waits for it.
#[test]
fn without_a_terminal_the_program_ends_after_a_while() {
    let limit = Duration::from_millis(100);
    let run = |signals: &[i32]| {
        let (end, ended) = mpsc::channel();
        let end = move |signal| end.send(signal).expect("send");
        let passed_on: Vec<_> = end_when_alone(signals.iter().copied(), limit, end).collect();
        assert_eq!(passed_on, signals);
        ended
    };

    let start = Instant::now();
    let ended = run(&[SIGTERM, SIGHUP, SIGHUP]);
    assert_eq!(ended.iter().collect::<Vec<_>>(), [SIGHUP], "once");
    assert!(start.elapsed() >= limit);

    let ended = run(&[SIGTERM, SIGINT]);
    assert_eq!(ended.iter().count(), 0, "the terminal is still there");
    // Ten for the panes, one for the engine and two for the reader of the keys.
    assert!(ALONE > Duration::from_secs(13), "closing has enough time");
}

#[test]
fn a_signal_ends_at_once_if_nobody_listens() {
    let (sender, receiver) = channel();
    drop(receiver);
    for signal in [SIGTERM, SIGHUP, SIGINT] {
        assert_eq!(ending([signal], &sender, false), [signal]);
    }
}

/// The signals that end the program at once.
fn ending(
    signals: impl IntoIterator<Item = i32>,
    sender: &Sender,
    ends_on_ctrl_c: bool,
) -> Vec<i32> {
    let ended = RefCell::new(Vec::new());
    let end = |signal| ended.borrow_mut().push(signal);
    on_signals(signals, sender, || ends_on_ctrl_c, end);
    ended.into_inner()
}

#[test]
fn a_closed_terminal_is_told_twice_and_still_only_asks() {
    let (sender, receiver) = channel();
    assert!(ending([SIGHUP, SIGHUP], &sender, false).is_empty());
    assert_eq!(receiver.try_iter().count(), 1, "it asks once");

    // The user has quit already.
    assert!(ending([SIGTERM, SIGHUP], &sender, true).is_empty());
    // Whoever asks again means it.
    assert_eq!(ending([SIGHUP, SIGTERM], &sender, false), [SIGTERM]);
}

#[test]
fn one_ctrl_c_ends_a_wait_that_the_user_knows_of() {
    let (sender, _receiver) = channel();
    assert!(ending([SIGINT], &sender, false).is_empty());
    assert_eq!(ending([SIGINT], &sender, true), [SIGINT]);
    assert!(ending([SIGTERM], &sender, true).is_empty());
}

#[test]
fn a_step_that_hangs_is_given_up() {
    let (_never, hangs) = mpsc::channel::<()>();
    let start = Instant::now();
    within(Duration::from_millis(50), move || {
        let _ = hangs.recv();
    });
    assert!(start.elapsed() >= Duration::from_millis(50));

    let (done, result) = mpsc::channel();
    within(Duration::from_secs(10), move || {
        done.send(()).expect("send");
    });
    assert!(result.try_recv().is_ok(), "it waits for the step");
}

#[test]
fn a_broken_terminal_ends_the_loop_with_its_error() {
    let (result, _, _) = run_with(|_, inputs| {
        let error = io::Error::other("the terminal is gone");
        inputs.send(Input::Broken(error)).expect("send");
    });
    assert_eq!(
        result.expect_err("an error").to_string(),
        "the terminal is gone"
    );
}

#[test]
fn a_failed_drawing_ends_the_loop() {
    let (_sender, receiver) = channel();
    let mut app = App::new(KeyMap::default());
    let result = event_loop(
        &mut app,
        &receiver,
        |_| Err(io::Error::other("no")),
        |_| Ok(Edited::default()),
        |_| {},
    );

    assert!(result.is_err());
}

fn written(write: impl Fn(&mut Vec<u8>) -> io::Result<()>) -> String {
    let mut out = Vec::new();
    write(&mut out).expect("write");
    String::from_utf8(out).expect("UTF-8")
}

/// Then the terminal selects text as it always does.
#[test]
fn without_the_mouse_the_terminal_keeps_it() {
    let entered = written(|out| enter(out, Modes::default()));
    assert!(entered.contains("?1049h"), "{entered:?}");
    for mode in ["?1000", "?1002", "?1003", "?1006"] {
        assert!(!entered.contains(mode), "{entered:?}");
    }
    // Moving alone is never asked for.
    let modes = Modes {
        mouse: true,
        exact_keys: false,
    };
    let entered = written(|out| enter(out, modes));
    assert!(!entered.contains("?1003"), "{entered:?}");
}

fn mouse(kind: MouseEventKind, (column, row): (u16, u16)) -> Input {
    let event = MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };
    Input::Terminal(Event::Mouse(event), Timestamp::now())
}

/// Some terminals send them although nobody asked.
#[test]
fn moving_the_mouse_draws_nothing() {
    let start = Instant::now();
    let left = MouseButton::Left;
    let (_, _, frames) = run_with(|frame, inputs| {
        if frame == 1 {
            for kind in [
                MouseEventKind::Moved,
                MouseEventKind::Drag(left),
                MouseEventKind::Up(left),
            ] {
                inputs.send(mouse(kind, (3, 1))).expect("send");
            }
        } else {
            type_command(inputs, ":q");
        }
    });
    assert_eq!(frames.len(), 2);
    assert!(start.elapsed() >= REDRAW, "the second one is of the clock");
}

/// Otherwise the age of the data would stand still under a moving pointer.
#[test]
fn a_mouse_that_never_rests_does_not_stop_the_clock() {
    let (stop, stopped) = mpsc::channel::<()>();
    let stop = RefCell::new(Some(stop));
    let mover = RefCell::new(Some(stopped));
    let (_, _, frames) = run_with(|frame, inputs| {
        if let Some(stopped) = mover.borrow_mut().take() {
            let inputs = inputs.clone();
            thread::spawn(move || {
                let pause = Duration::from_millis(20);
                while stopped.recv_timeout(pause) == Err(RecvTimeoutError::Timeout) {
                    let _ = inputs.send(mouse(MouseEventKind::Moved, (3, 1)));
                }
            });
        }
        if frame == 2 {
            stop.take();
            type_command(inputs, ":q");
        }
    });
    assert_eq!(frames.len(), 2);
}

/// Behind `Space Menu   ` in the last row of 24.
const HELP: (u16, u16) = (15, 23);

/// A click can wait behind the message that brings what it would hit.
#[test]
fn an_event_keeps_the_time_when_it_was_read() {
    for (early, shows_help) in [(1, false), (0, true)] {
        let mut app = App::new(KeyMap::default());
        // Drawn at the start of the epoch.
        screen(&app);
        let click = MouseEventKind::Down(MouseButton::Left);
        let Input::Terminal(event, _) = mouse(click, HELP) else {
            panic!("a click")
        };
        let at = Timestamp::UNIX_EPOCH - jiff::SignedDuration::from_millis(early);
        handle(&mut app, Input::Terminal(event, at)).expect("no error");
        assert_eq!(screen(&app).contains("Half a page down"), shows_help);
    }
}

#[test]
fn a_click_reaches_the_app() {
    let (_, _, frames) = run_with(|frame, inputs| match frame {
        1 => {
            let click = MouseEventKind::Down(MouseButton::Left);
            inputs.send(mouse(click, HELP)).expect("send");
        }
        _ => type_command(inputs, ":q"),
    });
    assert!(frames[1].contains("Half a page down"), "{}", frames[1]);
}

#[test]
fn leaving_undoes_what_entering_did() {
    let all = Modes {
        mouse: true,
        exact_keys: true,
    };
    let (entered, left) = (written(|out| enter(out, all)), written(leave));

    // The other screen, pasting in one piece, clicks, drags and their form, and
    // the focus.
    for mode in ["?1049", "?2004", "?1000", "?1002", "?1006", "?1004"] {
        assert!(entered.contains(&format!("{mode}h")), "{entered:?}");
        assert!(left.contains(&format!("{mode}l")), "{left:?}");
    }
    // Each screen has its own keys, so they go first.
    assert!(entered.find("?1049h") < entered.find("\x1b[>7u"));
    let keys = left.find("\x1b[<1u").expect("the keys are as before");
    assert!(keys < left.find("?1049l").expect("the other screen goes"));
    assert!(
        left.contains("\x1b[0 q"),
        "the shape of the cursor: {left:?}"
    );
    assert!(left.ends_with("?25h"), "the cursor is back: {left:?}");
}

#[test]
fn a_panic_is_reported_without_its_message() {
    let (end, ended) = mpsc::channel();
    let (end, me) = (Mutex::new(end), thread::current().id());
    let original = panic::take_hook();

    on_panic(" --profile work".into(), "0.1.0", move |text, _| {
        // Tests in other threads may panic as well.
        if thread::current().id() == me {
            end.lock().expect("lock").send(text).expect("send");
        }
    });
    let result = panic::catch_unwind(|| panic!("made up"));
    panic::set_hook(original);

    assert!(result.is_err());
    let text = ended.try_recv().expect("a text");
    assert!(
        text.starts_with("cruisectl crashed at crates/window/src/ui/terminal/tests.rs:"),
        "{text}"
    );
    let command = "\nTo report it, run: cruisectl bug-report --profile work";
    assert!(text.ends_with(command), "{text}");
    assert!(!text.contains("made up"), "{text}");
}

const NOT_KEPT: &str =
    "This crash couldn't be saved, so add the first line to the report yourself.";

/// The tests that end the process, each in one of its own.
mod crashes {
    use std::fs;
    use std::sync::Barrier;

    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

    use super::*;

    fn say(text: &str) {
        let _ = writeln!(io::stderr(), "{text}");
    }

    /// From now on, there is only memory for this many threads, since each one needs
    /// 2 MB. A limit for the threads themselves doesn't hold for root.
    fn leave_threads(count: u64) {
        const MB: u64 = 1024 * 1024;
        let status = fs::read_to_string("/proc/self/status").expect("read");
        let size = status.lines().find_map(|line| line.strip_prefix("VmSize:"));
        let size = size.and_then(|size| size.trim().strip_suffix(" kB"));
        let size = size.expect("a size").parse::<u64>().expect("a number") * 1024;
        let limit = Rlimit {
            current: Some(size + count * 2 * MB + MB),
            ..getrlimit(Resource::As)
        };
        setrlimit(Resource::As, limit).expect("limit");
        let (end, ended) = mpsc::channel::<()>();
        let ended = std::sync::Arc::new(Mutex::new(ended));
        let threads: Vec<_> = (0..count + 3)
            .map_while(|_| {
                let ended = std::sync::Arc::clone(&ended);
                let wait = move || drop(ended.lock().map(|ended| ended.recv()));
                thread::Builder::new().spawn(wait).ok()
            })
            .collect();
        assert_eq!(threads.len() as u64, count, "of the system");
        drop(end);
        for thread in threads {
            thread.join().expect("ended");
        }
    }

    #[test]
    #[ignore = "started by a test below, in a process of its own"]
    fn on_a_disk_that_hangs() {
        end_after_crash("told".into(), || {
            loop {
                thread::park();
            }
        });
    }

    #[test]
    #[ignore = "started by a test below, in a process of its own"]
    fn on_a_slow_disk() {
        end_after_crash("told".into(), || {
            thread::sleep(Duration::from_millis(100));
            say("kept");
            Ok(())
        });
    }

    #[test]
    #[ignore = "started by a test below, in a process of its own"]
    fn on_a_full_disk() {
        end_after_crash("told".into(), || Err(io::ErrorKind::StorageFull.into()));
    }

    #[test]
    #[ignore = "started by a test below, in a process of its own"]
    fn without_another_thread() {
        leave_threads(0);
        end_after_crash("told".into(), || {
            say("kept");
            Ok(())
        });
    }

    #[test]
    #[ignore = "started by a test below, in a process of its own"]
    fn with_one_more_thread() {
        leave_threads(1);
        end_after_crash("told".into(), || {
            say("kept");
            Ok(())
        });
    }

    /// It comes from the thread that keeps the first one.
    #[test]
    #[ignore = "started by a test below, in a process of its own"]
    fn while_the_first_is_kept() {
        on_panic(String::new(), "0.1.0", |text, _| {
            end_after_crash(text, || panic!("made up"));
        });
        panic!("made up");
    }

    #[test]
    #[ignore = "started by a test below, in a process of its own"]
    fn in_two_threads_at_once() {
        on_panic(String::new(), "0.1.0", |text, crash| {
            let place = crash.place.unwrap_or_default();
            end_after_crash(text, move || {
                say(&format!("kept {place}."));
                Ok(())
            });
        });
        let both = std::sync::Arc::new(Barrier::new(2));
        let other = std::sync::Arc::clone(&both);
        thread::spawn(move || {
            other.wait();
            panic!("made up");
        });
        both.wait();
        panic!("made up");
    }
}

/// What the test says until the crash ends it with 1.
fn crash(test: &str) -> String {
    let test = format!("ui::terminal::tests::crashes::{test}");
    let program = std::env::current_exe().expect("this program");
    let mut crashes = Command::new(program);
    // While the coverage is measured, all processes may add their numbers to one file. That
    // takes memory, which some of these don't have, and it would say so between their words.
    if let Some(shared) = std::env::var_os("LLVM_PROFILE_FILE") {
        let own = Path::new(&shared).with_file_name("cruisectl-crash-%p.profraw");
        crashes.env("LLVM_PROFILE_FILE", own);
    }
    let mut crashes = crashes
        .args(["--exact", &test, "--ignored", "--nocapture"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("should run");
    let end = Instant::now() + Duration::from_secs(30);
    let ended = loop {
        match crashes.try_wait().expect("wait") {
            Some(status) => break Some(status),
            None if Instant::now() >= end => break None,
            None => thread::sleep(Duration::from_millis(20)),
        }
    };
    let _ = crashes.kill();
    let output = crashes.wait_with_output().expect("wait");
    let told = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(ended.and_then(|status| status.code()), Some(1), "{told}");
    told
}

#[test]
fn a_disk_that_hangs_does_not_keep_the_terminal_after_a_crash() {
    assert_eq!(crash("on_a_disk_that_hangs"), format!("told\n{NOT_KEPT}\n"));
}

/// The report would have none, or an older one as the last.
#[test]
fn a_crash_that_could_not_be_kept_says_so() {
    assert_eq!(crash("on_a_full_disk"), format!("told\n{NOT_KEPT}\n"));
}

#[test]
fn the_end_after_a_crash_waits_a_moment_for_the_disk() {
    assert_eq!(crash("on_a_slow_disk"), "told\nkept\n");
}

/// Which can be the reason for the crash. The terminal matters more than the disk.
#[test]
#[cfg_attr(target_os = "macos", ignore = "there is no limit for memory")]
fn a_crash_gives_the_terminal_back_without_another_thread() {
    assert_eq!(crash("without_another_thread"), "told\nkept\n");

    let told = crash("with_one_more_thread");
    let mut lines: Vec<_> = told.lines().collect();
    lines.sort_unstable();
    assert_eq!(lines, ["kept", "told"]);
}

#[test]
fn a_crash_while_another_is_kept_says_nothing() {
    let told = crash("while_the_first_is_kept");

    assert_eq!(told.matches("cruisectl crashed").count(), 1, "{told}");
    assert!(told.ends_with(&format!("{NOT_KEPT}\n")), "{told}");
}

/// Else the shell names one place and the report another.
#[test]
fn of_two_crashes_at_once_the_same_one_is_told_and_kept() {
    for _ in 0..30 {
        let told = crash("in_two_threads_at_once");

        let place = told.split("kept ").nth(1).expect(&told);
        let place = place.lines().next().expect("a line");
        assert_eq!(told.matches("kept ").count(), 1, "{told}");
        assert_eq!(told.matches("cruisectl crashed").count(), 1, "{told}");
        assert!(told.contains(&format!("crashed at {place}\n")), "{told}");
    }
}

/// Terminals disagree about the width of some emojis, so half of one can stay
/// where the app believes that nothing is.
#[test]
fn a_new_screen_leaves_nothing_of_the_last_one() {
    let mut app = App::new(KeyMap::default());
    let backend = Parked::new(TestBackend::new(80, 24));
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut drawn = None;
    let leftover = Cell::new("\u{1f1e8}");
    let has_leftover = |terminal: &mut Terminal<Parked<TestBackend>>| {
        let buffer = terminal.backend_mut().inner().buffer();
        buffer.content.contains(&leftover)
    };
    let enter = KeyCode::Enter;
    for (keys, is_new) in [
        (&[][..], false),
        (&[KeyCode::Char(':'), KeyCode::Esc], false),
        (&[KeyCode::Char('?')], true),
        (
            &[
                KeyCode::Char(':'),
                KeyCode::Char('l'),
                KeyCode::Char('o'),
                KeyCode::Char('g'),
                enter,
            ],
            true,
        ),
        (&[], false),
    ] {
        draw(&mut terminal, &app, &mut drawn).expect("draw");
        let place = std::iter::once((70, 20, &leftover));
        terminal.backend_mut().draw(place).expect("draw");
        for code in keys {
            app.on_key(KeyEvent::from(*code), jiff::Timestamp::UNIX_EPOCH);
        }
        draw(&mut terminal, &app, &mut drawn).expect("draw");
        assert_eq!(has_leftover(&mut terminal), !is_new, "{keys:?}");
    }

    app.on_key(
        KeyEvent::new(KeyCode::Char('l'), KeyModifiers::CONTROL),
        jiff::Timestamp::UNIX_EPOCH,
    );
    draw(&mut terminal, &app, &mut drawn).expect("draw");
    assert!(!has_leftover(&mut terminal), "Ctrl+l draws everything anew");
}

/// Screen readers read the line with it, although it is hidden.
#[test]
fn the_hidden_cursor_follows_the_chosen_row() {
    let mut app = App::new(KeyMap::default());
    let stories = vec![story("PAY-1"), story("PAY-2")];
    let snapshot = Snapshot {
        stories,
        ..snapshot()
    };
    app.on_message(ToUi::Snapshot(Box::new(snapshot)));
    for c in ":backlog\r".chars() {
        let code = if c == '\r' {
            KeyCode::Enter
        } else {
            KeyCode::Char(c)
        };
        app.on_key(code.into(), Timestamp::now());
    }
    let backend = Parked::new(TestBackend::new(80, 24));
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let mut drawn = None;
    let mut place = |app: &App| {
        draw(&mut terminal, app, &mut drawn).expect("draw");
        terminal.get_cursor_position().expect("a place")
    };
    let first = place(&app);
    app.on_key(KeyCode::Down.into(), Timestamp::now());
    let second = place(&app);
    assert!(second.y > first.y, "{first} {second}");
    app.on_key(KeyCode::Up.into(), Timestamp::now());
    assert_eq!(place(&app), first);
}

/// What was typed there was for the editor, and the next keys are for us again.
#[test]
fn the_terminal_comes_back_after_the_editor() {
    let (sender, receiver) = channel();
    let mut app = App::new(KeyMap::default());
    app.on_message(ToUi::Snapshot(Box::new(snapshot())));
    app.show_form(Box::new(Probe::default()), None);
    let before = app.scene();
    let mut frames = Vec::new();
    let result = event_loop(
        &mut app,
        &receiver,
        |app| {
            frames.push(screen(app));
            match frames.len() {
                1 => sender.send(key(KeyCode::Tab)).expect("send"),
                2 => sender.send(key(KeyCode::Char('!'))).expect("send"),
                _ => sender.send(Input::Ended).expect("send"),
            }
            Ok(())
        },
        |what| {
            let What::Text(text) = what else {
                panic!("{what:?}");
            };
            sender.send(key(KeyCode::Char('x'))).expect("send");
            Ok(Edited {
                text: Some(format!("{text}Hello")),
                ..Edited::default()
            })
        },
        |_| {},
    );

    assert!(result.is_ok());
    assert!(frames[1].contains("text=<Hello>"), "{}", frames[1]);
    assert!(frames[2].contains("text=<Hello!>"), "{}", frames[2]);
    // Whatever the editor left there is drawn over.
    assert_ne!(app.scene(), before);
}
