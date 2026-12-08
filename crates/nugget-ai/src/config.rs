//! The providers Nugget can talk to. Model IDs live in config, not code,
//! because providers rename and retire models often.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::AiError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Anthropic,
    /// OpenAI's chat completions format: OpenAI, DeepSeek, Gemini, Mistral...
    OpenAiCompatible,
    OpenAiImages,
    /// ElevenLabs text-to-speech.
    ElevenLabs,
    /// Gemini's native text-to-speech endpoint.
    GeminiVoice,
}

/// What the author is choosing a model for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelRole {
    Text,
    Image,
    Voice,
}

impl ModelRole {
    pub const ALL: [ModelRole; 3] = [ModelRole::Text, ModelRole::Image, ModelRole::Voice];

    pub fn label(self) -> &'static str {
        match self {
            ModelRole::Text => "Text",
            ModelRole::Image => "Image",
            ModelRole::Voice => "Voice",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            ModelRole::Text => "Drafting, rewriting and cover copy.",
            ModelRole::Image => "Cover artwork.",
            ModelRole::Voice => "Read aloud and spoken previews.",
        }
    }
}

impl ProviderKind {
    pub fn role(self) -> ModelRole {
        match self {
            ProviderKind::Anthropic | ProviderKind::OpenAiCompatible => ModelRole::Text,
            ProviderKind::OpenAiImages => ModelRole::Image,
            ProviderKind::ElevenLabs | ProviderKind::GeminiVoice => ModelRole::Voice,
        }
    }

    pub fn is_text(self) -> bool {
        self.role() == ModelRole::Text
    }

    pub fn is_image(self) -> bool {
        self.role() == ModelRole::Image
    }

    pub fn is_voice(self) -> bool {
        self.role() == ModelRole::Voice
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
    /// Display name, e.g. "Claude".
    pub name: String,
    pub model: String,
    #[serde(default)]
    pub base_url: Option<String>,
    /// Name of the secret holding the API key (looked up in the Keychain).
    pub key_name: String,
    /// When false, never send a whole manuscript to this provider.
    #[serde(default = "yes")]
    pub allow_full_manuscript: bool,
}

fn yes() -> bool {
    true
}

impl ProviderConfig {
    pub fn base_url(&self) -> String {
        if let Some(url) = &self.base_url {
            return url.trim_end_matches('/').to_string();
        }
        match self.kind {
            ProviderKind::Anthropic => "https://api.anthropic.com".into(),
            ProviderKind::OpenAiCompatible | ProviderKind::OpenAiImages => {
                "https://api.openai.com/v1".into()
            }
            ProviderKind::ElevenLabs => "https://api.elevenlabs.io/v1".into(),
            ProviderKind::GeminiVoice => "https://generativelanguage.googleapis.com/v1beta".into(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AiConfig {
    #[serde(default)]
    pub providers: BTreeMap<String, ProviderConfig>,
}

impl AiConfig {
    pub fn from_toml(text: &str) -> Result<Self, AiError> {
        toml::from_str(text).map_err(|e| AiError::Parse(e.to_string()))
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).unwrap_or_default()
    }

    /// The first configured provider for a role. Used as the fallback when the
    /// author has not picked a preferred model yet.
    pub fn default_provider(&self, role: ModelRole) -> Result<(&str, &ProviderConfig), AiError> {
        self.providers_for(role)
            .next()
            .ok_or_else(|| AiError::NotConfigured(role.label().to_lowercase()))
    }

    /// Configured providers that can serve `role`, in provider-id order.
    pub fn providers_for(&self, role: ModelRole) -> impl Iterator<Item = (&str, &ProviderConfig)> {
        self.providers
            .iter()
            .filter(move |(_, provider)| provider.kind.role() == role)
            .map(|(id, config)| (id.as_str(), config))
    }

    /// The first configured text provider. Used as the default in the assistant
    /// until the author picks one from its header.
    pub fn default_text_provider(&self) -> Result<(&str, &ProviderConfig), AiError> {
        self.default_provider(ModelRole::Text)
    }

    /// A starting configuration covering the text, image and voice providers.
    /// Fill in current model IDs from each provider's docs.
    pub fn example() -> Self {
        Self::from_toml(include_str!("../providers.example.toml")).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_config_has_a_default_text_provider() {
        let config = AiConfig::example();
        let (id, _) = config.default_text_provider().expect("no text provider");
        assert_eq!(id, "claude");
        assert_eq!(
            config.providers["deepseek"].base_url(),
            "https://api.deepseek.com/v1"
        );
        let (voice_id, voice) = config
            .default_provider(ModelRole::Voice)
            .expect("no voice provider");
        assert_eq!(voice_id, "elevenlabs");
        assert_eq!(voice.kind, ProviderKind::ElevenLabs);
        assert_eq!(voice.base_url(), "https://api.elevenlabs.io/v1");
        assert_eq!(config.providers_for(ModelRole::Voice).count(), 2);
        assert_eq!(config.providers_for(ModelRole::Image).count(), 2);
        assert_eq!(config.providers_for(ModelRole::Text).count(), 5);
        assert!(
            config
                .providers_for(ModelRole::Voice)
                .any(|(id, _)| id == "gemini_voice")
        );
        // The example config tracks the providers' current model lines.
        assert_eq!(config.providers["elevenlabs"].model, "eleven_v4");
        assert_eq!(
            config.providers["gemini_voice"].model,
            "gemini-3.8-flash-tts"
        );
        assert_eq!(config.providers["gemini"].model, "gemini-4-carbon");
        assert_eq!(
            config.providers["openai_images"].model,
            "gpt-image-2.6-sunburst"
        );
        assert_eq!(config.providers["flux"].model, "flux-3.1-image");
    }
}
