//! AI assistance for Nugget: text and image providers behind small traits,
//! the prompt library, and a Tokio runtime bridged to the UI with channels so
//! the editor never waits on the network.
//!
//! Two text adapters cover five providers: Anthropic's Messages API, and an
//! OpenAI-compatible adapter for OpenAI, DeepSeek, Gemini and Mistral. Voice
//! goes through Gemini and ElevenLabs (see [`speech`]).

pub mod catalog;
mod config;
mod error;
pub mod prompts;
pub mod providers;
mod runtime;
pub mod speech;
mod types;
pub mod voice;

pub use catalog::{Component, CorrectionItem, Fix, Reply};
pub use config::{AiConfig, ModelRole, ProviderConfig, ProviderKind};
pub use error::AiError;
pub use providers::{ImageProvider, TextProvider, VoiceProvider, voice_provider};
pub use runtime::{AiEvent, AiRuntime, ImageEvent, RequestHandle, SpeechEvent, VoicesEvent};
pub use types::{ChatRequest, ImageRequest, Message, Role, TextStream};
pub use voice::{VoiceBrand, gemini_styles, provider_order, render_text, tag_for_provider};
