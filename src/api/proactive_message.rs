use axum::{
    extract::State,
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use crate::{AppState, CONFIG, Message};
use crate::api::message::{get_graph_context, MessageResponse};
use crate::services::{add_message_both, enrich_system_prompt, run_summarization_nonblocking};

#[derive(Deserialize)]
pub struct ProactiveMessageRequest {}

#[derive(Serialize)]
pub struct ShouldSendProactiveResponse {
    pub should_send: bool,
}

/// Check if a proactive message should be sent
/// Called by the frontend every 5 minutes
/// Returns true if:
/// - Sufficient time as passed (as defined in config)
/// - The last message is NOT already a proactive message
pub async fn should_send_proactive_message(
    State(state): State<AppState>,
) -> Result<Json<ShouldSendProactiveResponse>, (StatusCode, String)> {
    tracing::debug!("Checking if proactive message should be sent");

    // Get recent messages to check
    let messages = state.compact_history.get_messages().await;

    if messages.is_empty() {
        return Ok(Json(ShouldSendProactiveResponse { should_send: false }));
    }

    // Check if last message is already a proactive message
    if let Some(last_message) = messages.last() {
        if last_message.message_type == "proactive_message" || last_message.message_type == "background_action" {
            tracing::debug!("Last message is proactive or background, skipping");
            return Ok(Json(ShouldSendProactiveResponse { should_send: false }));
        }
    }

    // Find the last user message
    let last_user_message = messages.iter()
        .rev()
        .find(|m| m.role == "user");

    match last_user_message {
        Some(user_msg) => {
            let current_time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs();

            let time_since_last_user = current_time - user_msg.time;

            if time_since_last_user >= CONFIG.proactive_message_interval {
                tracing::info!(
                    "15 minutes ({} seconds) have passed since last user message, should send proactive",
                    time_since_last_user
                );
                Ok(Json(ShouldSendProactiveResponse { should_send: true }))
            } else {
                tracing::debug!(
                    "Only {} seconds since last user message (need {})",
                    time_since_last_user,
                    CONFIG.proactive_message_interval
                );
                Ok(Json(ShouldSendProactiveResponse { should_send: false }))
            }
        }
        None => {
            tracing::debug!("No user messages found");
            Ok(Json(ShouldSendProactiveResponse { should_send: false }))
        }
    }
}

/// Send a proactive message from the assistant without user input
/// Flow:
/// 1. Get conversation context and graph knowledge
/// 2. Build enriched system prompt
/// 3. Send to GPT with special developer instruction at the end
/// 4. Save only the assistant's response (no user message) with proactive_message type
/// 5. Return assistant messages
pub async fn send_proactive_message(
    State(state): State<AppState>,
    Json(_request): Json<ProactiveMessageRequest>,
) -> Result<Json<MessageResponse>, (StatusCode, String)> {
    tracing::info!("Processing proactive message request");

    // Get conversation context (last 200 messages)
    let messages = state.compact_history.get_messages_limited(200).await;

    // Get graph knowledge context
    let graph_context = get_graph_context("", &state).await;

    // Build enriched system prompt
    let mut enriched_prompt = enrich_system_prompt( &CONFIG.system_prompt_full, &messages,);

    if !graph_context.is_empty() {
        enriched_prompt.push_str(&graph_context);
    }

    // Create the proactive instruction message
    let proactive_instruction =
"The user has not sent a message. You should initiate conversation spontaneously.
Send a natural, casual message as if you decided to reach out on your own.
This could be:
- A casual observation or thought
- A question for the user
- Something you found interesting
- A friendly check-in

The message should feel natural and conversational, as if you spontaneously decided to reach out.
You may reference previous conversation topics if relevant, but you don't have to.";

    tracing::debug!("Enriched prompt with proactive instruction prepared");

    // Call GPT with proactive instruction as final developer message
    let chat_result = state.gpt_client.chat(
        enriched_prompt,
        &messages,
        Vec::new(),
        None,
        Some(proactive_instruction.to_string())
    ).await;

    let assistant_response = match chat_result {
        Ok(msg) => msg,
        Err(e) => {
            tracing::error!("AI call failed during proactive message: {}", e);
            return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("AI call failed: {}", e)));
        }
    };

    // Convert to proactive message type
    let proactive_message = Message::proactive(
        assistant_response.content_raw,
        assistant_response.content_split.clone(),
        assistant_response.mood.unwrap_or_else(|| "normal".to_string())
    );

    // Save only the proactive message (no user message)
    add_message_both(&proactive_message, &state.full_history, &state.compact_history).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to save response: {}", e)))?;

    // Check if auto-summarization should trigger (non-blocking)
    run_summarization_nonblocking(
        state.compact_history.clone(),
        state.gpt_client.clone(),
        state.summarization_in_progress.clone(),
        Some(CONFIG.auto_summarize_message_count),
    );

    Ok(Json(MessageResponse {
        messages: vec![proactive_message],
    }))
}
