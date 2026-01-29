use axum::{
    extract::State,
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use crate::AppState;

#[derive(Deserialize)]
pub struct SummarizeRequest {}

#[derive(Serialize)]
pub struct SummarizeResponse {
    pub status: String,
    pub message: String,
}

pub async fn start_summarization(
    State(state): State<AppState>,
    Json(_request): Json<SummarizeRequest>,
) -> Result<Json<SummarizeResponse>, (StatusCode, String)> {
    // Check if summarization is already in progress
    {
        let in_progress = state.summarization_in_progress.read().await;
        if *in_progress {
            return Err((
                StatusCode::CONFLICT,
                "Summarization is already in progress".to_string(),
            ));
        }
    }

    // Use the centralized non-blocking function from summarizer
    crate::services::summarizer::run_summarization_nonblocking(
        state.compact_history.clone(),
        state.gpt_client.clone(),
        state.summarization_in_progress.clone(),
        None,
    );

    Ok(Json(SummarizeResponse {
        status: "started".to_string(),
        message: "Summarization has been started in the background".to_string(),
    }))
}

pub async fn get_summarization_status(
    State(state): State<AppState>,
) -> Result<Json<SummarizeResponse>, (StatusCode, String)> {
    let in_progress = state.summarization_in_progress.read().await;

    let status = if *in_progress { "in_progress" } else { "idle" };
    let message = if *in_progress {
        "Summarization is currently running"
    } else {
        "No summarization in progress"
    };

    Ok(Json(SummarizeResponse {
        status: status.to_string(),
        message: message.to_string(),
    }))
}
