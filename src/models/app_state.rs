use std::sync::Arc;
use tokio::sync::RwLock;
use crate::services::{ChatHistory, GptClient, GraphitiClient};

/// Application state containing mutable/stateful dependencies
/// Immutable configuration is accessed via the global CONFIG
#[derive(Clone)]
pub struct AppState {
    pub compact_history: Arc<ChatHistory>,
    pub full_history: Arc<ChatHistory>,
    pub gpt_client: Arc<dyn GptClient>,
    pub graphiti_client: Arc<dyn GraphitiClient>,
    pub summarization_in_progress: Arc<RwLock<bool>>,
}
