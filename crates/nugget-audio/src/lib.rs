//! Audio for read aloud and author narration: one app-wide player on its own
//! thread, a microphone recorder that writes WAV, and helpers for raw PCM
//! (the voice cache format) and audio files the author uploads.
//!
//! Nothing here touches the audio device until it is first used, so opening
//! Nugget never asks for the microphone or wakes the speakers.

mod pcm;
mod player;
mod recorder;

pub use pcm::{
    duration_of_file, pcm_duration, read_pcm, read_wav_mono, silence, write_pcm, write_wav,
};
pub use player::{AudioPlayer, Clip, PlayerState, PlayerStatus};
pub use recorder::Recorder;

/// Sample rate of every AI voice clip (Gemini and ElevenLabs both return
/// 24 kHz, 16-bit, mono PCM).
pub const VOICE_RATE: u32 = 24_000;

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum AudioError {
    #[error("couldn't open the speakers: {0}")]
    Output(String),
    #[error("couldn't open the microphone: {0}")]
    Input(String),
    #[error("couldn't read the audio file: {0}")]
    Decode(String),
    #[error("{0}")]
    Io(String),
}

impl From<std::io::Error> for AudioError {
    fn from(err: std::io::Error) -> Self {
        AudioError::Io(err.to_string())
    }
}

impl From<hound::Error> for AudioError {
    fn from(err: hound::Error) -> Self {
        AudioError::Io(err.to_string())
    }
}
