use axum::{
    extract::State,
    http::StatusCode,
    Json,
};
use serde::Serialize;
use crate::{models::Message, AppState};

#[derive(Serialize)]
pub struct HistoryResponse {
    pub messages: Vec<Message>,
}

pub async fn get_history(
    State(state): State<AppState>,
) -> Result<Json<HistoryResponse>, (StatusCode, String)> {
    tracing::info!("Retrieving chat history");

    let messages = state.compact_history.get_messages().await;

    // Filter out summary and background_action messages - frontend only sees regular messages
    let display_messages: Vec<Message> = messages
        .into_iter()
        .filter(|m| m.message_type != "summary" && m.message_type != "background_action")
        .collect();

    Ok(Json(HistoryResponse { messages: display_messages }))
}
