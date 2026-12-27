//! The programs that play a sound, and the sounds of cruisectl.

use std::f64::consts::TAU;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::process::Command;
use tokio::sync::mpsc::UnboundedReceiver;

use super::desktop::{VARIABLES, run};
use crate::config::{Play, Tone};

/// `paplay` comes first. It also works with `PipeWire`, but `pw-play` waits forever where
/// `PipeWire` is only there for the screen.
const PLAYERS: [(&str, &[&str]); 2] = [
    (
        "paplay",
        &["--client-name=cruisectl", "--property=media.role=event"],
    ),
    ("pw-play", &["--media-role=Notification"]),
];
/// Where the sound of a Linux in Windows goes.
const SERVER: &str = "PULSE_SERVER";
/// A sound that is longer ends here.
const PATIENCE: Duration = Duration::from_secs(5);

/// In each second.
const SAMPLES: u32 = 44_100;
/// How long each note is.
const NOTE: u32 = SAMPLES / 8;
/// How long a note gets louder and softer again. Without that, it clicks.
const FADE: u32 = SAMPLES / 100;
/// A quarter of what is possible.
const LOUDNESS: f64 = 8_000.0;

pub struct Speaker {
    env: Vec<(&'static str, OsString)>,
    patience: Duration,
    /// For temporary files.
    folder: PathBuf,
    /// Whether the last sound failed. One line in the log is enough.
    has_failed: AtomicBool,
}

#[derive(Clone, Copy)]
enum Source<'a> {
    File(&'a Path),
    Ours(Tone),
}

impl Speaker {
    /// `variable` looks up a variable of the environment.
    pub fn of_system(variable: impl Fn(&str) -> Option<OsString>) -> Self {
        let names = VARIABLES.into_iter().chain([SERVER]);
        Self {
            env: names
                .filter_map(|name| Some((name, variable(name)?)))
                .collect(),
            patience: PATIENCE,
            folder: std::env::temp_dir(),
            has_failed: AtomicBool::new(false),
        }
    }

    /// One after the other, until nobody sends any more. What came during a sound is one
    /// sound afterwards, the most urgent one.
    pub async fn play_all(&self, mut sounds: UnboundedReceiver<Play>) {
        while let Some(mut sound) = sounds.recv().await {
            while let Ok(other) = sounds.try_recv() {
                if other.tone > sound.tone {
                    sound = other;
                }
            }
            self.play(&sound).await;
        }
    }

    /// Without a program or a sound card, nothing happens.
    async fn play(&self, sound: &Play) {
        let problem = self.problem_with(sound).await;
        let had_failed = self.has_failed.swap(problem.is_some(), Ordering::Relaxed);
        if let Some(problem) = problem
            && !had_failed
        {
            tracing::warn!("could not play a sound: {problem}");
        }
    }

    /// Plays it, or ours if that doesn't work. Returns what went wrong.
    async fn problem_with(&self, sound: &Play) -> Option<String> {
        let own = match &sound.own {
            Some(file) => Some(self.with_a_program(Source::File(file)).await),
            None => None,
        };
        if let Some(Ok(())) = own {
            return None;
        }
        let ours = self.with_a_program(Source::Ours(sound.tone)).await.err();
        let Some(Err(own)) = own else {
            return ours;
        };
        Some(match ours {
            Some(ours) => format!("{own} for the file in the settings, {ours} for the usual sound"),
            None => format!("{own} for the file in the settings"),
        })
    }

    /// The programs take turns until one can do it. Otherwise says what is wrong with each.
    async fn with_a_program(&self, source: Source<'_>) -> Result<(), String> {
        let mut problems = Vec::new();
        for (program, options) in PLAYERS {
            let mut command = Command::new(program);
            command.args(options).arg("--");
            match source {
                Source::File(file) => command.arg(file).stdin(Stdio::null()),
                Source::Ours(tone) => {
                    let file = self.temporary(tone);
                    let file = file.map_err(|error| format!("no temporary file ({error})"))?;
                    command.arg("/dev/stdin").stdin(file)
                }
            };
            let Err(error) = run(command, &self.env, self.patience).await else {
                return Ok(());
            };
            match (error.kind(), source) {
                // It was heard until then.
                (io::ErrorKind::TimedOut, Source::File(_)) => return Ok(()),
                // Ours is so short that nobody heard it. Where one program waits forever,
                // the other one does too.
                (io::ErrorKind::TimedOut, Source::Ours(_)) => {
                    problems.push(format!("{program} took too long"));
                    break;
                }
                (io::ErrorKind::NotFound, _) => problems.push(format!("{program} isn't there")),
                // It names the program.
                _ => problems.push(error.to_string()),
            }
        }
        Err(problems.join(" and "))
    }

    /// It has no name, so nothing is left behind. The program opens it anew, so it reads from
    /// the start.
    fn temporary(&self, tone: Tone) -> io::Result<File> {
        let mut file = tempfile::tempfile_in(&self.folder)?;
        file.write_all(&wav(tone))?;
        Ok(file)
    }
}

/// The notes of each, in hertz.
fn notes(tone: Tone) -> &'static [f64] {
    match tone {
        Tone::NeedsMe => &[660.0, 880.0],
        Tone::Finished => &[523.0, 659.0, 784.0],
        Tone::Failed => &[392.0, 262.0],
    }
}

/// A file with 16 bits for each sample and one channel.
fn wav(tone: Tone) -> Vec<u8> {
    let samples = notes(tone).iter().flat_map(|hertz| {
        (0..NOTE).map(move |at| {
            let from_edge = f64::from(at.min(NOTE - at).min(FADE)) / f64::from(FADE);
            let wave = (TAU * hertz * f64::from(at) / f64::from(SAMPLES)).sin();
            #[expect(
                clippy::cast_possible_truncation,
                reason = "LOUDNESS is far below the most that fits"
            )]
            let sample = (wave * from_edge * LOUDNESS) as i16;
            sample
        })
    });
    let sound: Vec<u8> = samples.flat_map(i16::to_le_bytes).collect();
    let length = u32::try_from(sound.len()).unwrap_or(u32::MAX);
    let mut file = Vec::with_capacity(sound.len() + 44);
    file.extend(b"RIFF");
    file.extend((length + 36).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(SAMPLES.to_le_bytes());
    file.extend((SAMPLES * 2).to_le_bytes());
    file.extend(2_u16.to_le_bytes());
    file.extend(16_u16.to_le_bytes());
    file.extend(b"data");
    file.extend(length.to_le_bytes());
    file.extend(sound);
    file
}

#[cfg(test)]
mod tests;
