use rmcp::model::{ErrorCode, ErrorData};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ServerError {
    #[error("transport error: {0}")]
    Transport(#[from] anyhow::Error),
    #[error("RMCP error: {0}")]
    Rmcp(#[from] ErrorData),
    #[error("server initialization error: {0}")]
    Initialize(#[from] Box<rmcp::service::ServerInitializeError>),
    #[error("server task error: {0}")]
    Join(#[from] tokio::task::JoinError),
    #[error("io error: {0}")]
    Io(String),
    #[error("peer notification error: {0}")]
    Peer(#[from] rmcp::service::ServiceError),
}

#[derive(Debug, Clone)]
pub struct ToolError {
    code: ErrorCode,
    message: String,
    data: Option<serde_json::Value>,
}

impl ToolError {
    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self {
            code: ErrorCode::INVALID_PARAMS,
            message: message.into(),
            data: None,
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            code: ErrorCode::INTERNAL_ERROR,
            message: message.into(),
            data: None,
        }
    }

    pub fn with_data(mut self, data: serde_json::Value) -> Self {
        self.data = Some(data);
        self
    }

    pub fn to_error_data(&self) -> ErrorData {
        ErrorData::new(self.code, self.message.clone(), self.data.clone())
    }
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ToolError {}

impl From<serde_json::Error> for ToolError {
    fn from(err: serde_json::Error) -> Self {
        ToolError::invalid_params(format!("invalid arguments: {err}"))
    }
}

impl From<std::convert::Infallible> for ToolError {
    fn from(_: std::convert::Infallible) -> Self {
        ToolError::internal("infallible conversion")
    }
}
