//! Text-to-speech through Gemini and ElevenLabs. Both return 24 kHz, 16-bit,
//! mono PCM, which is also the voice cache format.

use base64::Engine;
use futures::future::BoxFuture;
use serde_json::{Value, json};

use super::{check, http_client};
use crate::config::{ProviderConfig, ProviderKind};
use crate::error::AiError;
use crate::speech::{SpeechRequest, VoiceGender, VoiceInfo, gemini_voices};

/// A model that turns text into speech.
pub trait VoiceProvider: Send + Sync {
    fn name(&self) -> &str;
    fn model(&self) -> &str;
    /// Mono 16-bit samples at 24 kHz.
    fn synthesize(&self, request: SpeechRequest) -> BoxFuture<'static, Result<Vec<i16>, AiError>>;
    /// The voices this account can use.
    fn voices(&self) -> BoxFuture<'static, Result<Vec<VoiceInfo>, AiError>>;
}

/// Builds the voice adapter for a provider config. `model` overrides the
/// configured model (the author picks one of the two per provider).
pub fn voice_provider(
    config: &ProviderConfig,
    api_key: String,
    model: Option<&str>,
) -> Result<std::sync::Arc<dyn VoiceProvider>, AiError> {
    let model = model.unwrap_or(&config.model).to_string();
    match config.kind {
        ProviderKind::GeminiVoice => Ok(std::sync::Arc::new(GeminiVoice {
            name: config.name.clone(),
            model,
            base_url: config.base_url(),
            api_key,
            client: http_client(),
        })),
        ProviderKind::ElevenLabs => Ok(std::sync::Arc::new(ElevenLabsVoice {
            name: config.name.clone(),
            model,
            base_url: config.base_url(),
            api_key,
            client: http_client(),
        })),
        _ => Err(AiError::NotConfigured(format!(
            "{} isn't a voice provider",
            config.name
        ))),
    }
}

fn pcm_from_le_bytes(bytes: &[u8]) -> Vec<i16> {
    bytes
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect()
}

// ------------------------------------------------------------------ Gemini

pub struct GeminiVoice {
    name: String,
    model: String,
    base_url: String,
    api_key: String,
    client: reqwest::Client,
}

/// The request body for Gemini's speech generation.
pub fn gemini_body(request: &SpeechRequest) -> Value {
    json!({
        "contents": [{ "parts": [{ "text": gemini_prompt(request) }] }],
        "generationConfig": {
            "responseModalities": ["AUDIO"],
            "speechConfig": {
                "voiceConfig": { "prebuiltVoiceConfig": { "voiceName": request.voice } }
            }
        }
    })
}

/// Gemini has no speed setting, so pace is asked for in words, like the
/// expression styles.
pub fn gemini_prompt(request: &SpeechRequest) -> String {
    let pace = if request.speed < 0.85 {
        Some("Read slowly and calmly")
    } else if request.speed < 0.97 {
        Some("Read at a slightly slower, unhurried pace")
    } else if request.speed > 1.15 {
        Some("Read at a brisk pace")
    } else if request.speed > 1.03 {
        Some("Read at a slightly quicker pace")
    } else {
        None
    };
    match pace {
        Some(pace) => format!("{pace}:\n{}", request.text),
        None => request.text.clone(),
    }
}

/// Pulls the PCM out of a Gemini response.
pub fn parse_gemini_audio(value: &Value) -> Result<Vec<i16>, AiError> {
    let parts = value
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            let reason = value
                .pointer("/candidates/0/finishReason")
                .or_else(|| value.pointer("/promptFeedback/blockReason"))
                .and_then(Value::as_str)
                .unwrap_or("no audio in the response");
            AiError::Parse(reason.to_string())
        })?;
    let mut samples = Vec::new();
    for part in parts {
        if let Some(data) = part.pointer("/inlineData/data").and_then(Value::as_str) {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|e| AiError::Parse(e.to_string()))?;
            samples.extend(pcm_from_le_bytes(&bytes));
        }
    }
    if samples.is_empty() {
        return Err(AiError::Parse("no audio in the response".into()));
    }
    Ok(samples)
}

impl VoiceProvider for GeminiVoice {
    fn name(&self) -> &str {
        &self.name
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn synthesize(&self, request: SpeechRequest) -> BoxFuture<'static, Result<Vec<i16>, AiError>> {
        let send = self
            .client
            .post(format!(
                "{}/models/{}:generateContent",
                self.base_url, self.model
            ))
            .header("x-goog-api-key", &self.api_key)
            .json(&gemini_body(&request))
            .send();
        let name = self.name.clone();
        Box::pin(async move {
            let response = check(&name, send.await?).await?;
            let value: Value = response.json().await?;
            parse_gemini_audio(&value)
        })
    }

    fn voices(&self) -> BoxFuture<'static, Result<Vec<VoiceInfo>, AiError>> {
        Box::pin(async { Ok(gemini_voices()) })
    }
}

// -------------------------------------------------------------- ElevenLabs

pub struct ElevenLabsVoice {
    name: String,
    model: String,
    base_url: String,
    api_key: String,
    client: reqwest::Client,
}

/// The request body for ElevenLabs. Speed is limited to 0.7–1.2.
pub fn elevenlabs_body(request: &SpeechRequest, model: &str) -> Value {
    json!({
        "text": request.text,
        "model_id": model,
        "voice_settings": { "speed": request.speed.clamp(0.7, 1.2) }
    })
}

/// Reads the voice list from `GET /v1/voices`.
pub fn parse_elevenlabs_voices(value: &Value) -> Vec<VoiceInfo> {
    value
        .get("voices")
        .and_then(Value::as_array)
        .map(|voices| {
            voices
                .iter()
                .filter_map(|voice| {
                    let id = voice.get("voice_id")?.as_str()?.to_string();
                    let name = voice
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or(&id)
                        .to_string();
                    let gender = voice
                        .pointer("/labels/gender")
                        .and_then(Value::as_str)
                        .and_then(VoiceGender::parse);
                    let accent = voice
                        .pointer("/labels/accent")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    Some(VoiceInfo {
                        id,
                        name,
                        gender,
                        accent,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

impl VoiceProvider for ElevenLabsVoice {
    fn name(&self) -> &str {
        &self.name
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn synthesize(&self, request: SpeechRequest) -> BoxFuture<'static, Result<Vec<i16>, AiError>> {
        let send = self
            .client
            .post(format!(
                "{}/text-to-speech/{}?output_format=pcm_24000",
                self.base_url, request.voice
            ))
            .header("xi-api-key", &self.api_key)
            .json(&elevenlabs_body(&request, &self.model))
            .send();
        let name = self.name.clone();
        Box::pin(async move {
            let response = check(&name, send.await?).await?;
            let bytes = response.bytes().await?;
            if bytes.len() < 2 {
                return Err(AiError::Parse("no audio in the response".into()));
            }
            Ok(pcm_from_le_bytes(&bytes))
        })
    }

    fn voices(&self) -> BoxFuture<'static, Result<Vec<VoiceInfo>, AiError>> {
        let send = self
            .client
            .get(format!("{}/voices", self.base_url))
            .header("xi-api-key", &self.api_key)
            .send();
        let name = self.name.clone();
        Box::pin(async move {
            let response = check(&name, send.await?).await?;
            let value: Value = response.json().await?;
            Ok(parse_elevenlabs_voices(&value))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(speed: f32) -> SpeechRequest {
        SpeechRequest {
            text: "Hello there.".into(),
            voice: "Kore".into(),
            speed,
        }
    }

    #[test]
    fn gemini_body_asks_for_audio_with_the_voice() {
        let body = gemini_body(&request(1.0));
        assert_eq!(
            body.pointer("/generationConfig/responseModalities/0"),
            Some(&json!("AUDIO"))
        );
        assert_eq!(
            body.pointer(
                "/generationConfig/speechConfig/voiceConfig/prebuiltVoiceConfig/voiceName"
            ),
            Some(&json!("Kore"))
        );
        assert_eq!(
            body.pointer("/contents/0/parts/0/text"),
            Some(&json!("Hello there."))
        );
    }

    #[test]
    fn gemini_pace_is_asked_for_in_words() {
        assert!(gemini_prompt(&request(0.9)).starts_with("Read at a slightly slower"));
        assert_eq!(gemini_prompt(&request(1.0)), "Hello there.");
    }

    #[test]
    fn gemini_audio_is_decoded() {
        let pcm: Vec<u8> = [1_i16, -2, 300]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let data = base64::engine::general_purpose::STANDARD.encode(pcm);
        let value = json!({"candidates":[{"content":{"parts":[{"inlineData":{"mimeType":"audio/L16;codec=pcm;rate=24000","data": data}}]}}]});
        assert_eq!(parse_gemini_audio(&value).expect("audio"), vec![1, -2, 300]);
        assert!(parse_gemini_audio(&json!({"candidates":[{"finishReason":"SAFETY"}]})).is_err());
    }

    #[test]
    fn elevenlabs_speed_is_clamped() {
        let body = elevenlabs_body(&request(0.5), "eleven_v4");
        assert_eq!(body["model_id"], "eleven_v4");
        assert!((body["voice_settings"]["speed"].as_f64().unwrap_or(0.0) - 0.7).abs() < 1e-6);
    }

    #[test]
    fn elevenlabs_voices_carry_gender() {
        let value = json!({"voices":[
            {"voice_id":"a","name":"Rachel","labels":{"gender":"female","accent":"american"}},
            {"voice_id":"b","name":"Adam","labels":{"gender":"male"}},
            {"voice_id":"c","name":"Robot","labels":{}}
        ]});
        let voices = parse_elevenlabs_voices(&value);
        assert_eq!(voices.len(), 3);
        assert_eq!(voices[0].gender, Some(VoiceGender::Female));
        assert_eq!(voices[1].gender, Some(VoiceGender::Male));
        assert_eq!(voices[2].gender, None);
        assert_eq!(voices[0].accent.as_deref(), Some("american"));
    }
}
