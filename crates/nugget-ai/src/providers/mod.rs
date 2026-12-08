//! Provider traits and the adapters behind them.

mod anthropic;
mod images;
mod openai;
mod speech;

use std::sync::Arc;

use futures::future::BoxFuture;

pub use anthropic::AnthropicProvider;
pub use images::OpenAiImages;
pub use openai::OpenAiCompatibleProvider;
pub use speech::{
    ElevenLabsVoice, GeminiVoice, VoiceProvider, elevenlabs_body, gemini_body, gemini_prompt,
    parse_elevenlabs_voices, parse_gemini_audio, voice_provider,
};

use crate::config::{ProviderConfig, ProviderKind};
use crate::error::AiError;
use crate::types::{ChatRequest, ImageRequest, TextStream};

/// A model that streams text.
pub trait TextProvider: Send + Sync {
    fn name(&self) -> &str;
    fn model(&self) -> &str;
    fn stream(&self, request: ChatRequest) -> TextStream;
}

/// A model that generates images (cover artwork). Returns PNG/JPEG bytes.
pub trait ImageProvider: Send + Sync {
    fn name(&self) -> &str;
    fn model(&self) -> &str;
    fn generate(&self, request: ImageRequest) -> BoxFuture<'static, Result<Vec<Vec<u8>>, AiError>>;
}

/// Builds the text adapter for a provider config.
pub fn text_provider(
    config: &ProviderConfig,
    api_key: String,
) -> Result<Arc<dyn TextProvider>, AiError> {
    match config.kind {
        ProviderKind::Anthropic => Ok(Arc::new(AnthropicProvider::new(config, api_key))),
        ProviderKind::OpenAiCompatible => {
            Ok(Arc::new(OpenAiCompatibleProvider::new(config, api_key)))
        }
        ProviderKind::OpenAiImages => Err(AiError::NotConfigured(format!(
            "{} is an image provider",
            config.name
        ))),
        ProviderKind::ElevenLabs | ProviderKind::GeminiVoice => Err(AiError::NotConfigured(
            format!("{} is a voice provider", config.name),
        )),
    }
}

/// Builds the image adapter for a provider config.
pub fn image_provider(
    config: &ProviderConfig,
    api_key: String,
) -> Result<Arc<dyn ImageProvider>, AiError> {
    match config.kind {
        ProviderKind::OpenAiImages => Ok(Arc::new(OpenAiImages::new(config, api_key))),
        _ => Err(AiError::NotConfigured(format!(
            "{} can't generate images",
            config.name
        ))),
    }
}

pub(crate) fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("Nugget/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

/// Turns a non-success response into an [`AiError::Api`] with the body text.
pub(crate) async fn check(
    provider: &str,
    response: reqwest::Response,
) -> Result<reqwest::Response, AiError> {
    if response.status().is_success() {
        return Ok(response);
    }
    let status = response.status().as_u16();
    let body = response.text().await.unwrap_or_default();
    let message = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| {
            v.pointer("/error/message")
                .or_else(|| v.pointer("/message"))
                .and_then(|m| m.as_str())
                .map(str::to_string)
        })
        .unwrap_or(body);
    Err(AiError::Api {
        provider: provider.to_string(),
        status,
        message,
    })
}
