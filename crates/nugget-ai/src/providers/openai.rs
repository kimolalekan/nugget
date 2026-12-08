//! The OpenAI chat-completions format, used by OpenAI and offered as a
//! compatible endpoint by DeepSeek, Gemini and Mistral.

use eventsource_stream::Eventsource;
use futures::{TryStreamExt, stream};
use serde_json::{Value, json};

use super::{TextProvider, check, http_client};
use crate::config::ProviderConfig;
use crate::error::AiError;
use crate::types::{ChatRequest, TextStream};

pub struct OpenAiCompatibleProvider {
    name: String,
    model: String,
    base_url: String,
    api_key: String,
    client: reqwest::Client,
}

impl OpenAiCompatibleProvider {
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
        let mut messages = vec![json!({ "role": "system", "content": request.system })];
        messages.extend(
            request
                .messages
                .iter()
                .map(|m| json!({ "role": m.role, "content": m.content })),
        );
        let mut body = json!({
            "model": self.model,
            "messages": messages,
            "max_tokens": request.max_tokens,
            "stream": true,
        });
        if let Some(t) = request.temperature {
            body["temperature"] = json!(t);
        }
        if request.json {
            body["response_format"] = json!({ "type": "json_object" });
        }
        body
    }
}

pub(crate) fn parse_chunk(data: &str) -> Result<Option<String>, AiError> {
    if data.trim() == "[DONE]" {
        return Ok(None);
    }
    let value: Value = serde_json::from_str(data)?;
    if let Some(message) = value.pointer("/error/message").and_then(Value::as_str) {
        return Err(AiError::Api {
            provider: "OpenAI-compatible".into(),
            status: 0,
            message: message.to_string(),
        });
    }
    Ok(value
        .pointer("/choices/0/delta/content")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string))
}

impl TextProvider for OpenAiCompatibleProvider {
    fn name(&self) -> &str {
        &self.name
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn stream(&self, request: ChatRequest) -> TextStream {
        let send = self
            .client
            .post(format!("{}/chat/completions", self.base_url))
            .bearer_auth(&self.api_key)
            .json(&self.body(&request))
            .send();
        let name = self.name.clone();
        let fut = async move {
            let response = check(&name, send.await?).await?;
            let chunks = response
                .bytes_stream()
                .eventsource()
                .map_err(|e| AiError::Network(e.to_string()))
                .try_filter_map(|event| async move { parse_chunk(&event.data) });
            Ok::<_, AiError>(chunks)
        };
        Box::pin(stream::once(fut).try_flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chunks() {
        let data = r#"{"choices":[{"index":0,"delta":{"content":"Hi"}}]}"#;
        assert_eq!(parse_chunk(data).unwrap().as_deref(), Some("Hi"));
        assert_eq!(parse_chunk("[DONE]").unwrap(), None);
        assert_eq!(parse_chunk(r#"{"choices":[{"delta":{}}]}"#).unwrap(), None);
    }

    #[test]
    fn system_prompt_goes_first() {
        let config = crate::config::ProviderConfig {
            kind: crate::config::ProviderKind::OpenAiCompatible,
            name: "Test".into(),
            model: "m".into(),
            base_url: None,
            key_name: "k".into(),
            allow_full_manuscript: true,
        };
        let provider = OpenAiCompatibleProvider::new(&config, "key".into());
        let body = provider.body(&ChatRequest::new("be brief", "hello"));
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["content"], "hello");
    }
}
