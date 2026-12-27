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
use tokio::sync::mpsc::Receiver;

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
    /// Whether the last sound failed. One line in the log is enough.
    has_failed: AtomicBool,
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
            has_failed: AtomicBool::new(false),
        }
    }

    /// One after the other, until nobody sends any more.
    pub async fn play_all(&self, mut sounds: Receiver<Play>) {
        while let Some(sound) = sounds.recv().await {
            self.play(&sound).await;
        }
    }

    /// Without a program or a sound card, nothing happens.
    async fn play(&self, sound: &Play) {
        let mut result = match &sound.own {
            Some(file) => self.file(file).await,
            None => self.ours(sound.tone).await,
        };
        let had_failed = self.has_failed.swap(is_failure(&result), Ordering::Relaxed);
        if let Err(error) = &result
            && !had_failed
        {
            tracing::warn!("could not play a sound: {error}");
        }
        if sound.own.is_some() && is_failure(&result) {
            result = self.ours(sound.tone).await;
        }
        if let Err(error) = result {
            tracing::debug!("a sound didn't end well: {error}");
        }
    }

    async fn file(&self, file: &Path) -> io::Result<()> {
        self.first_that_plays(|| Ok((file.into(), Stdio::null())))
            .await
    }

    async fn ours(&self, tone: Tone) -> io::Result<()> {
        // It has no name, so nothing is left behind. The program opens it anew, so it reads
        // from the start.
        let give = || {
            let mut file: File = tempfile::tempfile()?;
            file.write_all(&wav(tone))?;
            Ok((PathBuf::from("/dev/stdin"), file.into()))
        };
        self.first_that_plays(give).await
    }

    async fn first_that_plays(
        &self,
        give: impl Fn() -> io::Result<(PathBuf, Stdio)>,
    ) -> io::Result<()> {
        let mut result = Ok(());
        for (program, options) in PLAYERS {
            let (file, stdin) = give()?;
            let mut command = Command::new(program);
            command.args(options).arg("--").arg(file).stdin(stdin);
            result = run(command, &self.env, self.patience).await;
            if !is_failure(&result) {
                break;
            }
        }
        result
    }
}

/// One that was ended because it took too long was heard until then.
fn is_failure(result: &io::Result<()>) -> bool {
    let error = result.as_ref().err();
    error.is_some_and(|error| error.kind() != io::ErrorKind::TimedOut)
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
