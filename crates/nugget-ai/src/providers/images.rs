//! Cover artwork through OpenAI's image generation endpoint.

use base64::Engine;
use futures::future::BoxFuture;
use serde_json::{Value, json};

use super::{ImageProvider, check, http_client};
use crate::config::ProviderConfig;
use crate::error::AiError;
use crate::types::ImageRequest;

pub struct OpenAiImages {
    name: String,
    model: String,
    base_url: String,
    api_key: String,
    client: reqwest::Client,
}

impl OpenAiImages {
    pub fn new(config: &ProviderConfig, api_key: String) -> Self {
        Self {
            name: config.name.clone(),
            model: config.model.clone(),
            base_url: config.base_url(),
            api_key,
            client: http_client(),
        }
    }
}

impl ImageProvider for OpenAiImages {
    fn name(&self) -> &str {
        &self.name
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn generate(&self, request: ImageRequest) -> BoxFuture<'static, Result<Vec<Vec<u8>>, AiError>> {
        let send = self
            .client
            .post(format!("{}/images/generations", self.base_url))
            .bearer_auth(&self.api_key)
            .json(&json!({
                "model": self.model,
                "prompt": request.prompt,
                "size": request.size,
                "n": request.count.max(1),
            }))
            .send();
        let name = self.name.clone();
        Box::pin(async move {
            let response = check(&name, send.await?).await?;
            let value: Value = response.json().await?;
            let images = value
                .get("data")
                .and_then(Value::as_array)
                .ok_or_else(|| AiError::Parse("no image data".into()))?;
            images
                .iter()
                .map(|item| {
                    let b64 = item
                        .get("b64_json")
                        .and_then(Value::as_str)
                        .ok_or_else(|| AiError::Parse("image without b64_json".into()))?;
                    base64::engine::general_purpose::STANDARD
                        .decode(b64)
                        .map_err(|e| AiError::Parse(e.to_string()))
                })
                .collect()
        })
    }
}
