//! A Tokio runtime on its own threads, bridged to the UI with channels.
//!
//! GPUI runs its own executor, and reqwest needs Tokio, so requests run here
//! and results come back over `flume` channels, which the UI can await from
//! any executor (`receiver.recv_async().await`).

use std::sync::Arc;

use futures::StreamExt;

use crate::error::AiError;
use crate::providers::{ImageProvider, TextProvider, VoiceProvider};
use crate::speech::{SpeechRequest, VoiceInfo};
use crate::types::{ChatRequest, ImageRequest};

#[derive(Debug, Clone, PartialEq)]
pub enum AiEvent {
    /// A piece of streamed text.
    Delta(String),
    /// Finished. Carries the full text and the characters received.
    Done {
        text: String,
    },
    Failed(AiError),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImageEvent {
    Done(Vec<Vec<u8>>),
    Failed(AiError),
}

#[derive(Debug, Clone, PartialEq)]
pub enum SpeechEvent {
    /// 24 kHz mono samples. `tags_dropped` is set when the provider rejected
    /// an expression tag and the clip was generated again without tags.
    Done {
        samples: Vec<i16>,
        tags_dropped: bool,
    },
    Failed(AiError),
}

#[derive(Debug, Clone, PartialEq)]
pub enum VoicesEvent {
    Done(Vec<VoiceInfo>),
    Failed(AiError),
}

pub struct AiRuntime {
    runtime: tokio::runtime::Runtime,
}

/// Dropping the handle cancels the request.
pub struct RequestHandle {
    task: tokio::task::JoinHandle<()>,
}

impl Drop for RequestHandle {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl AiRuntime {
    pub fn new() -> std::io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("nugget-ai")
            .enable_all()
            .build()?;
        Ok(Self { runtime })
    }

    /// Streams a chat completion. Keep the handle alive while the result is wanted.
    pub fn stream(
        &self,
        provider: Arc<dyn TextProvider>,
        request: ChatRequest,
    ) -> (flume::Receiver<AiEvent>, RequestHandle) {
        let (tx, rx) = flume::unbounded();
        let task = self.runtime.spawn(async move {
            let mut stream = provider.stream(request);
            let mut full = String::new();
            while let Some(item) = stream.next().await {
                match item {
                    Ok(delta) => {
                        full.push_str(&delta);
                        if tx.send(AiEvent::Delta(delta)).is_err() {
                            return;
                        }
                    }
                    Err(err) => {
                        let _ = tx.send(AiEvent::Failed(err));
                        return;
                    }
                }
            }
            let _ = tx.send(AiEvent::Done { text: full });
        });
        (rx, RequestHandle { task })
    }

    pub fn generate_images(
        &self,
        provider: Arc<dyn ImageProvider>,
        request: ImageRequest,
    ) -> (flume::Receiver<ImageEvent>, RequestHandle) {
        let (tx, rx) = flume::bounded(1);
        let task = self.runtime.spawn(async move {
            let event = match provider.generate(request).await {
                Ok(images) => ImageEvent::Done(images),
                Err(err) => ImageEvent::Failed(err),
            };
            let _ = tx.send(event);
        });
        (rx, RequestHandle { task })
    }
}

impl AiRuntime {
    /// Generates one clip. When `plain_text` is given and the provider
    /// rejects the request (an unsupported tag, usually), the clip is tried
    /// once more with the tags removed.
    pub fn synthesize(
        &self,
        provider: Arc<dyn VoiceProvider>,
        request: SpeechRequest,
        plain_text: Option<String>,
    ) -> (flume::Receiver<SpeechEvent>, RequestHandle) {
        let (tx, rx) = flume::bounded(1);
        let task = self.runtime.spawn(async move {
            let first = provider.synthesize(request.clone()).await;
            let event = match first {
                Ok(samples) => SpeechEvent::Done {
                    samples,
                    tags_dropped: false,
                },
                Err(AiError::Api { status, .. })
                    if (400..500).contains(&status)
                        && status != 401
                        && status != 403
                        && status != 429 =>
                {
                    match plain_text {
                        Some(text) => {
                            let retry = SpeechRequest { text, ..request };
                            match provider.synthesize(retry).await {
                                Ok(samples) => SpeechEvent::Done {
                                    samples,
                                    tags_dropped: true,
                                },
                                Err(err) => SpeechEvent::Failed(err),
                            }
                        }
                        None => SpeechEvent::Failed(AiError::Parse(
                            "the provider rejected this passage".into(),
                        )),
                    }
                }
                Err(err) => SpeechEvent::Failed(err),
            };
            let _ = tx.send(event);
        });
        (rx, RequestHandle { task })
    }

    pub fn voices(
        &self,
        provider: Arc<dyn VoiceProvider>,
    ) -> (flume::Receiver<VoicesEvent>, RequestHandle) {
        let (tx, rx) = flume::bounded(1);
        let task = self.runtime.spawn(async move {
            let event = match provider.voices().await {
                Ok(voices) => VoicesEvent::Done(voices),
                Err(err) => VoicesEvent::Failed(err),
            };
            let _ = tx.send(event);
        });
        (rx, RequestHandle { task })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::TextStream;

    struct Echo;

    impl TextProvider for Echo {
        fn name(&self) -> &str {
            "echo"
        }
        fn model(&self) -> &str {
            "echo-1"
        }
        fn stream(&self, request: ChatRequest) -> TextStream {
            let words: Vec<Result<String, AiError>> = request.messages[0]
                .content
                .split_inclusive(' ')
                .map(|w| Ok(w.to_string()))
                .collect();
            Box::pin(futures::stream::iter(words))
        }
    }

    #[test]
    fn streams_deltas_then_done() {
        let rt = AiRuntime::new().unwrap();
        let (rx, _handle) = rt.stream(Arc::new(Echo), ChatRequest::new("", "one two three"));
        let events: Vec<AiEvent> = rx.iter().collect();
        assert_eq!(events.len(), 4);
        assert_eq!(
            events.last(),
            Some(&AiEvent::Done {
                text: "one two three".into()
            })
        );
    }
}
