#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum AiError {
    #[error("network error: {0}")]
    Network(String),
    #[error("{provider} returned {status}: {message}")]
    Api {
        provider: String,
        status: u16,
        message: String,
    },
    #[error("couldn't read the provider's response: {0}")]
    Parse(String),
    #[error("no API key set for {0}")]
    MissingKey(String),
    #[error("no provider configured for {0}")]
    NotConfigured(String),
    #[error("cancelled")]
    Cancelled,
}

impl From<reqwest::Error> for AiError {
    fn from(err: reqwest::Error) -> Self {
        AiError::Network(err.to_string())
    }
}

impl From<serde_json::Error> for AiError {
    fn from(err: serde_json::Error) -> Self {
        AiError::Parse(err.to_string())
    }
}
