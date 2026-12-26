//! The local (offline) speech engines.
use nugget_ai::speech::VoiceGender;

use crate::settings::SpeechEngine;
use crate::{kitten, kokoro, pocket};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LocalTts {
    Kokoro,
    Kitten,
    Pocket,
}

#[derive(Clone, Copy)]
pub(crate) struct LocalVoice {
    pub id: &'static str,
    pub language: &'static str,
    pub name: &'static str,
}

impl LocalTts {
    pub fn from_settings(engine: SpeechEngine) -> Option<Self> {
        match engine {
            SpeechEngine::Kokoro => Some(Self::Kokoro),
            SpeechEngine::Kitten => Some(Self::Kitten),
            SpeechEngine::Pocket => Some(Self::Pocket),
            SpeechEngine::Cloud | SpeechEngine::System => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Kokoro => "kokoro",
            Self::Kitten => "kitten",
            Self::Pocket => "pocket",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Kokoro => "Kokoro",
            Self::Kitten => "Kitten",
            Self::Pocket => "Pocket",
        }
    }

    pub fn revision(self) -> &'static str {
        match self {
            Self::Kokoro => kokoro::REVISION,
            Self::Kitten => kitten::REVISION,
            Self::Pocket => pocket::REVISION,
        }
    }

    pub fn installed(self) -> bool {
        match self {
            Self::Kokoro => kokoro::installed(),
            Self::Kitten => kitten::installed(),
            Self::Pocket => pocket::installed(),
        }
    }

    pub fn total_bytes(self) -> u64 {
        match self {
            Self::Kokoro => kokoro::total_bytes(),
            Self::Kitten => kitten::total_bytes(),
            Self::Pocket => pocket::total_bytes(),
        }
    }

    pub fn install(self, progress: impl FnMut(u64)) -> Result<(), String> {
        match self {
            Self::Kokoro => kokoro::install(progress),
            Self::Kitten => kitten::install(progress),
            Self::Pocket => pocket::install(progress),
        }
    }

    pub fn voice(self, british: bool, gender: VoiceGender) -> LocalVoice {
        let (id, language, name) = match self {
            Self::Kokoro => kokoro::voice(british, gender),
            Self::Kitten => kitten::voice(gender),
            Self::Pocket => pocket::voice(gender),
        };
        LocalVoice { id, language, name }
    }

    pub fn synthesize(
        self,
        text: &str,
        voice: &str,
        language: &str,
        speed: f32,
    ) -> Result<Vec<i16>, String> {
        match self {
            Self::Kokoro => kokoro::synthesize(text, voice, language, speed),
            Self::Kitten => kitten::synthesize(text, voice, speed),
            Self::Pocket => pocket::synthesize(text, voice, speed),
        }
    }
}
