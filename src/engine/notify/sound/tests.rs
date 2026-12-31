use std::fs;
use std::os::unix::fs::PermissionsExt;

use tempfile::TempDir;

use super::*;
use crate::engine::captured::Captured;

/// Programs with these names, which note how they were called.
struct Computer {
    folder: TempDir,
}

impl Computer {
    fn with(programs: &[(&str, &str)]) -> Self {
        let folder = tempfile::tempdir().expect("temp dir");
        for (name, does) in programs {
            let (file, calls) = (folder.path().join(name), folder.path().join("calls"));
            let text = format!(
                "#!/bin/sh\necho {name} \"$@\" >> '{}'\n{does}\n",
                calls.display()
            );
            fs::write(&file, text).expect("write");
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        Self { folder }
    }

    fn speaker(&self) -> Speaker {
        let system = std::env::var("PATH").expect("a path");
        let path = format!("{}:{system}", self.folder.path().display());
        let speaker = Speaker::of_system(|name| match name {
            "PATH" => Some(path.clone().into()),
            "PULSE_SERVER" => Some("a server".into()),
            _ => None,
        });
        Speaker {
            players: LINUX,
            ..speaker
        }
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.folder.path().join(name)).unwrap_or_default()
    }

    async fn hears(&self, own: Option<&str>) -> String {
        self.speaker().play(&play(Tone::Failed, own)).await;
        self.read("calls")
    }
}

fn play(tone: Tone, own: Option<&str>) -> Play {
    Play {
        tone,
        own: own.map(Into::into),
    }
}

const PULSE: &str = "paplay --client-name=cruisectl --property=media.role=event --";
const PIPE: &str = "pw-play --media-role=Notification --";

#[tokio::test]
#[cfg_attr(
    target_os = "macos",
    ignore = "only Linux opens /dev/stdin from its beginning"
)]
async fn our_sound_gets_to_the_program_without_a_file_of_ours() {
    let computer = Computer::with(&[("paplay", "cat \"$4\" > \"${0%/*}/sound\"")]);

    let calls = computer.hears(None).await;

    assert_eq!(calls, format!("{PULSE} /dev/stdin\n"));
    let sound = fs::read(computer.folder.path().join("sound")).expect("a sound");
    assert_eq!(sound, wav(Tone::Failed));
}

/// Its program finds out from the end of the name what it plays.
#[tokio::test]
async fn on_macos_our_sound_is_a_file_that_is_gone_afterwards() {
    let does = "[ ! -e \"$1\" ] || cat \"$1\" > \"${0%/*}/sound\"";
    let computer = Computer::with(&[("afplay", does)]);
    let files = tempfile::tempdir().expect("temp dir");
    let speaker = Speaker {
        players: MACOS,
        folder: files.path().into(),
        ..computer.speaker()
    };

    let ours = speaker.problem_with(&play(Tone::Failed, None)).await;
    let sound = fs::read(computer.folder.path().join("sound")).expect("a sound");
    let own = play(Tone::Failed, Some("/a b.aiff"));
    let own = speaker.problem_with(&own).await;

    assert_eq!((ours, own), (None, None));
    assert_eq!(sound, wav(Tone::Failed));
    let calls = computer.read("calls");
    let calls: Vec<_> = calls.lines().collect();
    let end = Path::new(calls[0]).extension();
    assert_eq!(end, Some("wav".as_ref()), "{calls:?}");
    assert_eq!(calls[1..], ["afplay /a b.aiff"]);
    let left = fs::read_dir(files.path()).expect("read").count();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn the_program_gets_little_of_the_environment() {
    let computer = Computer::with(&[("paplay", "env > \"${0%/*}/env\"")]);

    computer.hears(None).await;

    let env = computer.read("env");
    let names = env.lines().filter_map(|line| Some(line.split_once('=')?.0));
    let mut names: Vec<_> = names
        // The shell adds some of its own.
        .filter(|x| !["PWD", "SHLVL", "_", "OLDPWD"].contains(x))
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["PATH", "PULSE_SERVER"]);
}

#[tokio::test]
async fn the_file_of_the_user_is_played_as_it_is_called() {
    let computer = Computer::with(&[("paplay", "")]);

    let calls = computer.hears(Some("/a/$(touch x) ;.oga")).await;

    assert_eq!(calls, format!("{PULSE} /a/$(touch x) ;.oga\n"));
}

#[tokio::test]
async fn the_other_program_plays_what_the_first_one_cannot() {
    let computer = Computer::with(&[("paplay", "exit 1"), ("pw-play", "")]);

    let calls = computer.hears(Some("/a.oga")).await;

    assert_eq!(calls, format!("{PULSE} /a.oga\n{PIPE} /a.oga\n"));
}

#[tokio::test]
async fn our_sound_comes_if_the_own_one_cannot_be_played() {
    let does = "case \"$*\" in *oga) exit 1;; esac";
    let computer = Computer::with(&[("paplay", does), ("pw-play", does)]);

    let calls = computer.hears(Some("/a.oga")).await;

    let expected = format!("{PULSE} /a.oga\n{PIPE} /a.oga\n{PULSE} /dev/stdin\n");
    assert_eq!(calls, expected);
}

/// Whoever has a long file hears its beginning. Ours are short, so they weren't heard at all.
#[tokio::test]
async fn a_sound_that_takes_too_long_ends_and_no_other_one_follows() {
    let computer = Computer::with(&[("paplay", "exec sleep 60"), ("pw-play", "")]);
    let speaker = Speaker {
        patience: Duration::from_secs(1),
        ..computer.speaker()
    };
    let mut sound = play(Tone::Failed, Some("/a.oga"));
    let start = std::time::Instant::now();

    let own = speaker.problem_with(&sound).await;
    sound.own = None;
    let ours = speaker.problem_with(&sound).await;

    assert!(start.elapsed() < Duration::from_secs(30));
    assert_eq!(own, None);
    assert_eq!(ours.as_deref(), Some("paplay took too long"));
    let calls = format!("{PULSE} /a.oga\n{PULSE} /dev/stdin\n");
    assert_eq!(computer.read("calls"), calls);
}

/// It is the only trace of a sound that nobody heard.
#[tokio::test]
async fn the_log_says_which_program_could_not_play_what() {
    let no_oga = "case \"$*\" in *oga) exit 1;; esac";
    let failed = "paplay ended with exit status: 1 and pw-play";
    for (programs, own, expected) in [
        (
            vec![("paplay", no_oga), ("pw-play", no_oga)],
            Some("/a.oga"),
            format!("{failed} ended with exit status: 1 for the file in the settings"),
        ),
        (
            vec![("paplay", no_oga)],
            Some("/a.oga"),
            format!("{failed} isn't there for the file in the settings"),
        ),
        (
            vec![],
            None,
            "paplay isn't there and pw-play isn't there".into(),
        ),
        (
            vec![("paplay", "exit 1")],
            Some("/a.oga"),
            format!(
                "{failed} isn't there for the file in the settings, \
                 {failed} isn't there for the usual sound"
            ),
        ),
    ] {
        let speaker = Computer::with(&programs);
        let speaker = Speaker {
            env: vec![("PATH", speaker.folder.path().into())],
            ..speaker.speaker()
        };

        let problem = speaker.problem_with(&play(Tone::Failed, own)).await;

        assert_eq!(problem, Some(expected));
    }
}

#[tokio::test]
async fn a_program_that_may_not_be_run_is_named() {
    let computer = Computer::with(&[("paplay", "")]);
    let program = computer.folder.path().join("paplay");
    fs::set_permissions(&program, fs::Permissions::from_mode(0o644)).expect("chmod");
    let speaker = Speaker {
        env: vec![("PATH", computer.folder.path().into())],
        ..computer.speaker()
    };

    let problem = speaker.problem_with(&play(Tone::Failed, None)).await;

    let expected = "paplay didn't start: Permission denied (os error 13) and pw-play isn't there";
    assert_eq!(problem.as_deref(), Some(expected));
}

/// Then the programs aren't to blame.
#[tokio::test]
async fn a_folder_for_temporary_files_that_is_gone_is_told_as_that() {
    let computer = Computer::with(&[("paplay", ""), ("pw-play", "")]);
    let speaker = Speaker {
        folder: computer.folder.path().join("gone"),
        ..computer.speaker()
    };

    let problem = speaker.problem_with(&play(Tone::Failed, None)).await;

    let problem = problem.expect("a problem");
    let expected = "no temporary file (No such file or directory (os error 2)";
    assert!(problem.starts_with(expected), "{problem}");
    assert_eq!(computer.read("calls"), "");
}

#[tokio::test]
async fn a_problem_is_logged_again_only_after_a_sound_that_worked() {
    let does = "test -e \"${0%/*}/works\"";
    let computer = Computer::with(&[("paplay", does), ("pw-play", does)]);
    let (speaker, works) = (computer.speaker(), computer.folder.path().join("works"));
    let (sound, log) = (play(Tone::Failed, None), Captured::start());
    let lines = || log.text().matches("could not play a sound").count();

    speaker.play(&sound).await;
    speaker.play(&sound).await;
    assert_eq!(lines(), 1);

    fs::write(&works, "").expect("write");
    speaker.play(&sound).await;
    fs::remove_file(&works).expect("remove");
    speaker.play(&sound).await;
    assert_eq!(lines(), 2);
}

#[tokio::test]
async fn the_most_urgent_sound_of_those_that_waited_is_played() {
    let computer = Computer::with(&[("paplay", "")]);
    let (send, sounds) = tokio::sync::mpsc::unbounded_channel();
    for (tone, file) in [
        (Tone::Finished, "/finished.oga"),
        (Tone::Failed, "/failed.oga"),
        (Tone::NeedsMe, "/needs_me.oga"),
    ] {
        send.send(play(tone, Some(file))).expect("a speaker");
    }
    drop(send);

    computer.speaker().play_all(sounds).await;

    assert_eq!(computer.read("calls"), format!("{PULSE} /failed.oga\n"));
}

#[test]
fn our_sounds_differ_and_are_short_and_not_loud() {
    let all = [Tone::NeedsMe, Tone::Finished, Tone::Failed].map(wav);
    assert!(all[0] != all[1] && all[1] != all[2] && all[0] != all[2]);
    for sound in all {
        let (head, samples) = sound.split_at(44);
        assert_eq!((&head[..4], &head[8..16]), (&b"RIFF"[..], &b"WAVEfmt "[..]));
        let length = u32::try_from(samples.len()).expect("short").to_le_bytes();
        assert_eq!(head[40..], length);
        assert!(samples.len() < 2 * 44_100, "less than a second");
        let samples = samples.chunks(2).map(|x| i16::from_le_bytes([x[0], x[1]]));
        let samples: Vec<i16> = samples.collect();
        let note = usize::try_from(NOTE).expect("short");
        for note in samples.chunks(note) {
            let edges = [note[0], *note.last().expect("samples")];
            assert!(edges.iter().all(|x| x.abs() < 50), "{edges:?} would click");
        }
        let loudest = samples.iter().map(|x| x.unsigned_abs()).max();
        assert!((7_000..=8_000).contains(&loudest.expect("samples")));
    }
}
