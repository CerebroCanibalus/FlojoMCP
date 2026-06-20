use rmcp::model::{ProgressNotificationParam, ProgressToken};
use rmcp::service::Peer;
use tokio_util::sync::CancellationToken;

/// Tracks progress and cancellation for a single MCP request.
#[derive(Clone, Debug)]
pub struct ProgressTracker {
    cancellation_token: CancellationToken,
    peer: Peer<rmcp::RoleServer>,
    progress_token: ProgressToken,
}

impl ProgressTracker {
    pub fn new(
        cancellation_token: CancellationToken,
        peer: Peer<rmcp::RoleServer>,
        progress_token: ProgressToken,
    ) -> Self {
        Self {
            cancellation_token,
            peer,
            progress_token,
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancellation_token.is_cancelled()
    }

    /// Report progress for this request.
    pub async fn report(
        &self,
        progress: f64,
        total: Option<f64>,
        message: Option<String>,
    ) -> Result<(), crate::error::ServerError> {
        let mut notification =
            ProgressNotificationParam::new(self.progress_token.clone(), progress);
        if let Some(total) = total {
            notification = notification.with_total(total);
        }
        if let Some(message) = message {
            notification = notification.with_message(message);
        }
        self.peer
            .notify_progress(notification)
            .await
            .map_err(crate::error::ServerError::from)
    }
}
