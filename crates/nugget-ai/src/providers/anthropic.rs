//! Claude via Anthropic's Messages API, streamed with server-sent events.

use eventsource_stream::Eventsource;
use futures::{TryStreamExt, stream};
use serde_json::{Value, json};

use super::{TextProvider, check, http_client};
use crate::config::ProviderConfig;
use crate::error::AiError;
use crate::types::{ChatRequest, TextStream};

const API_VERSION: &str = "2023-06-01";

pub struct AnthropicProvider {
    name: String,
    model: String,
    base_url: String,
    api_key: String,
    client: reqwest::Client,
}

impl AnthropicProvider {
    pub fn new(config: &ProviderConfig, api_key: String) -> Self {
        Self {
            name: config.name.clone(),
            model: config.model.clone(),
            base_url: config.base_url(),
            api_key,
            client: http_client(),
        }
    }

    pub(crate) fn body(&self, request: &ChatRequest) -> Value {
        let mut body = json!({
            "model": self.model,
            "max_tokens": request.max_tokens,
            "system": request.system,
            "messages": request.messages,
            "stream": true,
        });
        if let Some(t) = request.temperature {
            body["temperature"] = json!(t);
        }
        body
    }
}

/// Extracts text from one streamed event's JSON payload.
pub(crate) fn parse_event(data: &str) -> Result<Option<String>, AiError> {
    let value: Value = serde_json::from_str(data)?;
    match value.get("type").and_then(Value::as_str) {
        Some("content_block_delta") => Ok(value
            .pointer("/delta/text")
            .and_then(Value::as_str)
            .map(str::to_string)),
        Some("error") => Err(AiError::Api {
            provider: "Claude".into(),
            status: 0,
            message: value
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("stream error")
                .to_string(),
        }),
        _ => Ok(None),
    }
}

impl TextProvider for AnthropicProvider {
    fn name(&self) -> &str {
        &self.name
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn stream(&self, request: ChatRequest) -> TextStream {
        let send = self
            .client
            .post(format!("{}/v1/messages", self.base_url))
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", API_VERSION)
            .header("content-type", "application/json")
            .json(&self.body(&request))
            .send();
        let name = self.name.clone();
        let fut = async move {
            let response = check(&name, send.await?).await?;
            let events = response
                .bytes_stream()
                .eventsource()
                .map_err(|e| AiError::Network(e.to_string()))
                .try_filter_map(|event| async move { parse_event(&event.data) });
            Ok::<_, AiError>(events)
        };
        Box::pin(stream::once(fut).try_flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_text_deltas() {
        let data = r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hello"}}"#;
        assert_eq!(parse_event(data).unwrap().as_deref(), Some("Hello"));
        assert_eq!(parse_event(r#"{"type":"message_stop"}"#).unwrap(), None);
        assert!(parse_event(r#"{"type":"error","error":{"message":"overloaded"}}"#).is_err());
    }
}
