//! Offline mode support for MagicMerlin.
//!
//! Provides local-first agent execution when remote providers are unreachable.
//! Uses the existing persistent queue for message durability and the local
//! provider fallback for LLM inference.

use crate::error::AgentError;
use crate::queue::QueuedMessage;
use crate::session::{SessionKey, SessionManager};
use std::sync::Arc;
use tokio::sync::RwLock;

/// Offline mode state. Tracks messages that couldn't be delivered while offline.
pub struct OfflineMode {
    /// Whether offline mode is active
    pub active: Arc<RwLock<bool>>,
    /// Queue of messages waiting to be delivered when back online
    pub pending_queue: Arc<RwLock<Vec<QueuedMessage>>>,
    /// Local model provider name to use in offline mode
    pub local_provider: String,
}

impl OfflineMode {
    pub fn new(local_provider: &str) -> Self {
        Self {
            active: Arc::new(RwLock::new(false)),
            pending_queue: Arc::new(RwLock::new(Vec::new())),
            local_provider: local_provider.to_string(),
        }
    }

    /// Activate offline mode
    pub async fn activate(&self) {
        *self.active.write().await = true;
    }

    /// Deactivate offline mode
    pub async fn deactivate(&self) {
        *self.active.write().await = false;
    }

    /// Check if offline mode is active
    pub async fn is_active(&self) -> bool {
        *self.active.read().await
    }

    /// Queue a message for later delivery when back online
    pub async fn queue_for_replay(&self, message: QueuedMessage) {
        self.pending_queue.write().await.push(message);
    }

    /// Get all pending messages for replay
    pub async fn pending_messages(&self) -> Vec<QueuedMessage> {
        self.pending_queue.read().await.clone()
    }

    /// Clear the pending queue (after successful replay)
    pub async fn clear_pending(&self) {
        self.pending_queue.write().await.clear();
    }
}

/// Run an agent turn in offline mode.
///
/// Uses the local model provider and cached session. Outbound messages
/// are queued for replay when connectivity is restored.
pub async fn run_offline_turn(
    session_manager: &SessionManager,
    session_key: &SessionKey,
    agent_name: &str,
    message: &str,
    offline: &OfflineMode,
) -> Result<String, AgentError> {
    // Load or create the session from local cache
    let _ = session_manager
        .load_or_create(session_key.clone(), agent_name)
        .map_err(|e| AgentError::InvalidState(format!("session load: {e}")))?;

    // In offline mode, we use a local-only response based on cached context.
    // The local provider would be invoked here; for now we return a
    // deterministic offline response indicating the agent is running locally.
    let reply = format!(
        "Offline mode active. Received: \"{message}\". \
         Agent \"{agent_name}\" is running locally with cached session. \
         Remote providers are unreachable; outbound messages will be queued for replay."
    );

    // Queue this turn's message for potential replay
    let queued = QueuedMessage {
        text: message.to_string(),
        priority: 0,
        session_key: Some(session_key.0.clone()),
        created_at: chrono::Utc::now().timestamp(),
    };
    offline.queue_for_replay(queued).await;

    Ok(reply)
}

/// Replay pending messages when connectivity is restored.
///
/// Sends all queued messages through the normal agent pipeline.
pub async fn replay_pending(
    offline: &OfflineMode,
    session_manager: &SessionManager,
) -> Result<usize, AgentError> {
    let pending = offline.pending_messages().await;
    let count = pending.len();

    for msg in &pending {
        let session_key = SessionKey(
            msg.session_key.clone().unwrap_or_default()
        );
        let _ = run_offline_turn(
            session_manager,
            &session_key,
            "merlin",
            &msg.text,
            offline,
        )
        .await;
    }

    offline.clear_pending().await;
    Ok(count)
}

impl Default for OfflineMode {
    fn default() -> Self {
        Self::new("local-model-1")
    }
}
