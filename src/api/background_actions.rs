use axum::{
    extract::State,
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use crate::{
    api::message::MessageResponse,
    services::background_actions::{perform_web_search, perform_reminisce},
    AppState,
};

#[derive(Deserialize)]
pub struct BackgroundActionRequest {}

/// Trigger autonomous web search background action
/// The AI chooses its own topic and performs research
pub async fn trigger_web_search(
    State(state): State<AppState>,
    Json(_request): Json<BackgroundActionRequest>,
) -> Result<Json<MessageResponse>, (StatusCode, String)> {
    tracing::info!("Web search background action triggered");

    // Check if summarization is in progress
    {
        let in_progress = state.summarization_in_progress.read().await;
        if *in_progress {
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "Cannot perform background actions while summarization is in progress".to_string(),
            ));
        }
    }

    // Perform web search
    let message = perform_web_search(
        &state.compact_history,
        &state.full_history,
        state.gpt_client.as_ref(),
    ).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Web search failed: {}", e)))?;

    Ok(Json(MessageResponse {
        messages: vec![message],
    }))
}

/// Trigger reminisce background action
/// Selects 10 random sequential messages and generates thoughtful reflections
pub async fn trigger_reminisce(
    State(state): State<AppState>,
    Json(_request): Json<BackgroundActionRequest>,
) -> Result<Json<MessageResponse>, (StatusCode, String)> {
    tracing::info!("Reminisce background action triggered");

    // Check if summarization is in progress
    {
        let in_progress = state.summarization_in_progress.read().await;
        if *in_progress {
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "Cannot perform background actions while summarization is in progress".to_string(),
            ));
        }
    }

    // Perform reminisce
    let message = perform_reminisce(
        &state.full_history,
        &state.compact_history,
        state.gpt_client.as_ref(),
    ).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Reminisce failed: {}", e)))?;

    Ok(Json(MessageResponse {
        messages: vec![message],
    }))
}
