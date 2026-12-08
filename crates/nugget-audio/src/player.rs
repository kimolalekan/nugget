//! The app-wide player. The audio device lives on its own thread (it isn't
//! `Send` on every platform); the UI sends commands and polls a status.

use std::fs::File;
use std::num::NonZero;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use rodio::Source;
use rodio::buffer::SamplesBuffer;

use crate::AudioError;

/// What to play.
#[derive(Clone)]
pub enum Clip {
    /// Mono 16-bit samples at `rate` (AI voice, system voice).
    Pcm { samples: Arc<[i16]>, rate: u32 },
    /// An audio file the author recorded or uploaded.
    File(PathBuf),
}

impl std::fmt::Debug for Clip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Clip::Pcm { samples, rate } => write!(f, "Pcm({} samples @ {rate})", samples.len()),
            Clip::File(path) => write!(f, "File({})", path.display()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayerState {
    #[default]
    Idle,
    Playing,
    Paused,
    /// The last clip played to its end.
    Finished,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlayerStatus {
    /// Bumped by every `play`, so the UI can ignore a stale "finished".
    pub generation: u64,
    pub state: PlayerState,
    /// Position in the current clip.
    pub position: Duration,
    pub error: Option<AudioError>,
}

enum Command {
    Play {
        clip: Clip,
        start: Duration,
        generation: u64,
    },
    Pause,
    Resume,
    Stop,
}

/// Cheap to clone; every clone drives the same player.
#[derive(Clone)]
pub struct AudioPlayer {
    tx: mpsc::Sender<Command>,
    status: Arc<Mutex<PlayerStatus>>,
    generation: Arc<Mutex<u64>>,
}

impl Default for AudioPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioPlayer {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let shared = status.clone();
        let spawned = thread::Builder::new()
            .name("nugget-audio".into())
            .spawn(move || run(rx, shared));
        if let Err(err) = spawned {
            tracing::warn!("couldn't start the audio thread: {err}");
        }
        Self {
            tx,
            status,
            generation: Arc::new(Mutex::new(0)),
        }
    }

    /// Replaces whatever is playing. Returns the new generation.
    pub fn play(&self, clip: Clip, start: Duration) -> u64 {
        let generation = {
            let mut generation = self.generation.lock().unwrap_or_else(|e| e.into_inner());
            *generation += 1;
            *generation
        };
        if let Ok(mut status) = self.status.lock() {
            status.generation = generation;
            status.state = PlayerState::Playing;
            status.position = start;
            status.error = None;
        }
        let _ = self.tx.send(Command::Play {
            clip,
            start,
            generation,
        });
        generation
    }

    pub fn pause(&self) {
        let _ = self.tx.send(Command::Pause);
    }

    pub fn resume(&self) {
        let _ = self.tx.send(Command::Resume);
    }

    pub fn stop(&self) {
        let _ = self.tx.send(Command::Stop);
    }

    pub fn status(&self) -> PlayerStatus {
        self.status
            .lock()
            .map(|status| status.clone())
            .unwrap_or_default()
    }
}

struct Current {
    player: rodio::Player,
    generation: u64,
    /// Where playback started in the clip; `get_pos` counts from here for
    /// PCM clips, which are sliced rather than seeked.
    offset: Duration,
}

fn run(rx: mpsc::Receiver<Command>, status: Arc<Mutex<PlayerStatus>>) {
    let mut sink: Option<rodio::MixerDeviceSink> = None;
    let mut current: Option<Current> = None;
    loop {
        let command = match rx.recv_timeout(Duration::from_millis(30)) {
            Ok(command) => Some(command),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        match command {
            Some(Command::Play {
                clip,
                start,
                generation,
            }) => {
                if let Some(old) = current.take() {
                    old.player.stop();
                }
                if sink.is_none() {
                    match rodio::DeviceSinkBuilder::open_default_sink() {
                        Ok(mut opened) => {
                            opened.log_on_drop(false);
                            sink = Some(opened);
                        }
                        Err(err) => {
                            set(&status, generation, PlayerState::Idle, start, |s| {
                                s.error = Some(AudioError::Output(err.to_string()));
                            });
                            continue;
                        }
                    }
                }
                let Some(device) = sink.as_ref() else {
                    continue;
                };
                let player = rodio::Player::connect_new(device.mixer());
                match append(&player, clip, start) {
                    Ok(offset) => {
                        player.play();
                        current = Some(Current {
                            player,
                            generation,
                            offset,
                        });
                    }
                    Err(err) => {
                        set(&status, generation, PlayerState::Idle, start, |s| {
                            s.error = Some(err);
                        });
                    }
                }
            }
            Some(Command::Pause) => {
                if let Some(current) = &current {
                    current.player.pause();
                }
            }
            Some(Command::Resume) => {
                if let Some(current) = &current {
                    current.player.play();
                }
            }
            Some(Command::Stop) => {
                if let Some(old) = current.take() {
                    old.player.stop();
                    let generation = old.generation;
                    set(
                        &status,
                        generation,
                        PlayerState::Idle,
                        Duration::ZERO,
                        |_| {},
                    );
                }
            }
            None => {}
        }
        if let Some(playing) = &current {
            let position = playing.offset + playing.player.get_pos();
            let state = if playing.player.empty() {
                PlayerState::Finished
            } else if playing.player.is_paused() {
                PlayerState::Paused
            } else {
                PlayerState::Playing
            };
            let generation = playing.generation;
            set(&status, generation, state, position, |_| {});
            if state == PlayerState::Finished {
                current = None;
            }
        }
    }
}

fn set(
    status: &Arc<Mutex<PlayerStatus>>,
    generation: u64,
    state: PlayerState,
    position: Duration,
    extra: impl FnOnce(&mut PlayerStatus),
) {
    if let Ok(mut status) = status.lock() {
        // A newer `play` already owns the status.
        if status.generation != generation {
            return;
        }
        status.state = state;
        status.position = position;
        extra(&mut status);
    }
}

/// Queues `clip` from `start`. Returns the offset `get_pos` is relative to.
fn append(player: &rodio::Player, clip: Clip, start: Duration) -> Result<Duration, AudioError> {
    match clip {
        Clip::Pcm { samples, rate } => {
            let rate = NonZero::new(rate).ok_or_else(|| AudioError::Decode("rate 0".into()))?;
            let skip = ((start.as_secs_f64() * rate.get() as f64) as usize).min(samples.len());
            let data: Vec<f32> = samples[skip..]
                .iter()
                .map(|sample| *sample as f32 / i16::MAX as f32)
                .collect();
            let channels = NonZero::new(1).ok_or_else(|| AudioError::Decode("channels".into()))?;
            player.append(SamplesBuffer::new(channels, rate, data));
            Ok(start)
        }
        Clip::File(path) => {
            let file = File::open(&path)?;
            let decoder =
                rodio::Decoder::try_from(file).map_err(|e| AudioError::Decode(e.to_string()))?;
            if start.is_zero() {
                player.append(decoder);
                return Ok(Duration::ZERO);
            }
            // Skipping decodes up to `start`; it works for every format,
            // unlike seeking, and recordings are short enough.
            player.append(decoder.skip_duration(start));
            Ok(start)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_bumps_the_generation() {
        let player = AudioPlayer::new();
        let first = player.play(
            Clip::Pcm {
                samples: Arc::from(vec![0_i16; 10]),
                rate: 24_000,
            },
            Duration::ZERO,
        );
        let second = player.play(
            Clip::Pcm {
                samples: Arc::from(vec![0_i16; 10]),
                rate: 24_000,
            },
            Duration::ZERO,
        );
        assert!(second > first);
        assert_eq!(player.status().generation, second);
        player.stop();
    }
}
