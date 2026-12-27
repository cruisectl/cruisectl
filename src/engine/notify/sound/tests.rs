use std::fs;
use std::os::unix::fs::PermissionsExt;

use tempfile::TempDir;

use super::*;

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
        Speaker::of_system(|name| match name {
            "PATH" => Some(path.clone().into()),
            "PULSE_SERVER" => Some("a server".into()),
            _ => None,
        })
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.folder.path().join(name)).unwrap_or_default()
    }

    async fn hears(&self, own: Option<&str>) -> String {
        let sound = Play {
            tone: Tone::Failed,
            own: own.map(PathBuf::from),
        };
        self.speaker().play(&sound).await;
        self.read("calls")
    }
}

const PULSE: &str = "paplay --client-name=cruisectl --property=media.role=event --";
const PIPE: &str = "pw-play --media-role=Notification --";

#[tokio::test]
async fn our_sound_gets_to_the_program_without_a_file_of_ours() {
    let computer = Computer::with(&[("paplay", "cat \"$4\" > \"${0%/*}/sound\"")]);

    let calls = computer.hears(None).await;

    assert_eq!(calls, format!("{PULSE} /dev/stdin\n"));
    let sound = fs::read(computer.folder.path().join("sound")).expect("a sound");
    assert_eq!(sound, wav(Tone::Failed));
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

#[tokio::test]
async fn a_sound_that_takes_too_long_ends_and_no_other_one_follows() {
    let computer = Computer::with(&[("paplay", "exec sleep 60"), ("pw-play", "")]);
    let speaker = Speaker {
        patience: Duration::from_secs(1),
        ..computer.speaker()
    };
    let sound = Play {
        tone: Tone::Failed,
        own: Some("/a.oga".into()),
    };

    let start = std::time::Instant::now();
    speaker.play(&sound).await;

    assert!(start.elapsed() < Duration::from_secs(30));
    assert_eq!(computer.read("calls"), format!("{PULSE} /a.oga\n"));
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
        assert_eq!(samples[0], 0, "it would click");
        let loudest = samples.iter().map(|x| x.unsigned_abs()).max();
        assert!((7_000..=8_000).contains(&loudest.expect("samples")));
    }
}
