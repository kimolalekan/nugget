//! Microphone recording to a mono 16-bit WAV file.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rodio::Source;
use rodio::microphone::MicrophoneBuilder;

use crate::AudioError;

/// A recording in progress. Dropping it without `stop` still finishes the
/// file, so a crash in the UI never leaves a broken WAV behind.
pub struct Recorder {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    /// Peak level of the last ~50 ms, as `f32` bits (0.0 to 1.0).
    level: Arc<AtomicU32>,
    /// Frames written so far (pauses are not recorded).
    frames: Arc<AtomicU64>,
    rate: u32,
    join: Option<JoinHandle<Result<(), AudioError>>>,
}

impl Recorder {
    /// Opens the default microphone and starts writing `path`. On macOS the
    /// first call shows the system's microphone permission prompt.
    pub fn start(path: &Path) -> Result<Self, AudioError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let level = Arc::new(AtomicU32::new(0));
        let frames = Arc::new(AtomicU64::new(0));
        let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, AudioError>>();
        let thread_path = path.to_path_buf();
        let (t_stop, t_paused, t_level, t_frames) =
            (stop.clone(), paused.clone(), level.clone(), frames.clone());
        let join = thread::Builder::new()
            .name("nugget-record".into())
            .spawn(move || {
                record(
                    &thread_path,
                    ready_tx,
                    &t_stop,
                    &t_paused,
                    &t_level,
                    &t_frames,
                )
            })?;
        let rate = match ready_rx.recv_timeout(Duration::from_secs(20)) {
            Ok(Ok(rate)) => rate,
            Ok(Err(err)) => {
                let _ = join.join();
                return Err(err);
            }
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                return Err(AudioError::Input("the microphone didn't respond".into()));
            }
        };
        Ok(Self {
            path: path.to_path_buf(),
            stop,
            paused,
            level,
            frames,
            rate,
            join: Some(join),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn pause(&self) {
        self.paused.store(true, Ordering::Relaxed);
    }

    pub fn resume(&self) {
        self.paused.store(false, Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    /// Input level for the meter, 0.0 to 1.0.
    pub fn level(&self) -> f32 {
        if self.is_paused() {
            return 0.0;
        }
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    /// Length of the recording so far.
    pub fn elapsed(&self) -> Duration {
        let frames = self.frames.load(Ordering::Relaxed);
        Duration::from_secs_f64(frames as f64 / self.rate.max(1) as f64)
    }

    /// Finishes the file and returns its length.
    pub fn stop(mut self) -> Result<Duration, AudioError> {
        self.finish()?;
        Ok(self.elapsed())
    }

    fn finish(&mut self) -> Result<(), AudioError> {
        self.stop.store(true, Ordering::Relaxed);
        match self.join.take() {
            Some(join) => join
                .join()
                .map_err(|_| AudioError::Input("the recorder stopped unexpectedly".into()))?,
            None => Ok(()),
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

fn record(
    path: &Path,
    ready: mpsc::Sender<Result<u32, AudioError>>,
    stop: &AtomicBool,
    paused: &AtomicBool,
    level: &AtomicU32,
    frames: &AtomicU64,
) -> Result<(), AudioError> {
    let opened = MicrophoneBuilder::new()
        .default_device()
        .and_then(|builder| builder.default_config())
        .map_err(|e| AudioError::Input(e.to_string()))
        .and_then(|builder| {
            let builder = match builder.try_sample_rate(NonZeroRate::RATE) {
                Ok(preferred) => preferred,
                Err(_) => builder,
            };
            builder
                .open_stream()
                .map_err(|e| AudioError::Input(e.to_string()))
        });
    let mut mic = match opened {
        Ok(mic) => mic,
        Err(err) => {
            let _ = ready.send(Err(err.clone()));
            return Err(err);
        }
    };
    let channels = mic.channels().get().max(1) as usize;
    let rate = mic.sample_rate().get();
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = match hound::WavWriter::create(path, spec) {
        Ok(writer) => writer,
        Err(err) => {
            let err = AudioError::from(err);
            let _ = ready.send(Err(err.clone()));
            return Err(err);
        }
    };
    let _ = ready.send(Ok(rate));

    let window = (rate / 20).max(1) as usize;
    let mut peak = 0.0_f32;
    let mut in_window = 0usize;
    let mut frame = Vec::with_capacity(channels);
    let mut written = 0u64;
    while !stop.load(Ordering::Relaxed) {
        let Some(sample) = mic.next() else {
            break;
        };
        frame.push(sample);
        if frame.len() < channels {
            continue;
        }
        let mono = frame.iter().sum::<f32>() / channels as f32;
        frame.clear();
        if paused.load(Ordering::Relaxed) {
            continue;
        }
        writer.write_sample((mono.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
        written += 1;
        peak = peak.max(mono.abs());
        in_window += 1;
        if in_window >= window {
            level.store(peak.min(1.0).to_bits(), Ordering::Relaxed);
            frames.store(written, Ordering::Relaxed);
            peak = 0.0;
            in_window = 0;
        }
    }
    frames.store(written, Ordering::Relaxed);
    writer.finalize()?;
    Ok(())
}

/// 48 kHz when the microphone supports it.
struct NonZeroRate;

impl NonZeroRate {
    const RATE: rodio::SampleRate = match std::num::NonZero::new(48_000) {
        Some(rate) => rate,
        None => unreachable!(),
    };
}
