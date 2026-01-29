use axum::{
    extract::State,
    http::StatusCode,
    Json,
};
use serde::Serialize;
use base64::{Engine as _, engine::general_purpose};
use crate::{
    models::{ImageData, Message, MessageRequest},
    services::{enrich_system_prompt, add_message_both, run_summarization_nonblocking},
    AppState, CONFIG
};

#[derive(Serialize)]
pub struct MessageResponse {
    pub messages: Vec<Message>,
}

/// Unified message endpoint handling all message types:
/// - Chat: text-only messages (when images is empty)
/// - Upload: user-selected images with custom text (when images is present)
pub async fn send_message(
    State(state): State<AppState>,
    Json(request): Json<MessageRequest>,
) -> Result<Json<MessageResponse>, (StatusCode, String)> {
    // Check if summarization is in progress
    {
        let in_progress = state.summarization_in_progress.read().await;
        if *in_progress {
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "Cannot send messages while summarization is in progress".to_string(),
            ));
        }
    }

    // Route to appropriate handler based on whether images are present
    if request.images.is_empty() {
        handle_chat(request.text, state).await
    } else {
        handle_image_upload(request.text, request.images, state).await
    }
}

/// Handle regular text-only chat messages
async fn handle_chat(
    user_text: String,
    state: AppState
) -> Result<Json<MessageResponse>, (StatusCode, String)> {
    let user_message = Message::user(user_text.clone());

    // Add user message and retrieve graph context in parallel
    let (add_result, graph_context) = tokio::join!(
        add_message_both(&user_message, &state.full_history, &state.compact_history),
        get_graph_context(&user_text, &state)
    );

    // Fail request if message save failed
    add_result.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to save message: {}", e)))?;

    // Get conversation context (after user message is added)
    let messages = state.compact_history.get_messages_limited(200).await;

    // Enrich system prompt with graph knowledge
    let mut enriched_prompt = enrich_system_prompt(&CONFIG.system_prompt_full, &messages);
    if !graph_context.is_empty() {
        enriched_prompt.push_str(&graph_context);
    }

    tracing::debug!(enriched_prompt);

    // Call GPT (no images, no override, no proactive message)
    let chat_result = state.gpt_client.chat(enriched_prompt, &messages, Vec::new(), None, None).await;

    let assistant_message = match chat_result {
        Ok(msg) => msg,
        Err(e) => {
            // Rollback user message on error
            tracing::error!("AI call failed: {}", e);
            let _ = state.compact_history.remove_last_n_messages(1).await;
            let _ = state.full_history.remove_last_n_messages(1).await;
            return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("AI call failed: {}", e)));
        }
    };

    // Save assistant response
    add_message_both(&assistant_message, &state.full_history, &state.compact_history).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to save response: {}", e)))?;

    // Store conversation in knowledge graph (non-blocking)
    let user_text_clone = user_text.clone();
    let assistant_content_clone = assistant_message.content_raw.clone();
    let state_clone = state.clone();
    tokio::spawn(async move {
        store_episode_to_graphiti(&user_text_clone, &assistant_content_clone, &state_clone).await;
    });

    // Check if auto-summarization should trigger (non-blocking)
    run_summarization_nonblocking(
        state.compact_history.clone(),
        state.gpt_client.clone(),
        state.summarization_in_progress.clone(),
        Some(CONFIG.auto_summarize_message_count),
    );

    Ok(Json(MessageResponse {
        messages: vec![assistant_message],
    }))
}

/// Handle user-uploaded images with custom text
/// Flow:
/// 1. Receive base64 image data from client
/// 2. Save image to server's images directory
/// 3. Send image + user text to GPT (initial call with raw text)
/// 4. Generate AI description of image
/// 5. Save formatted message to history: "[user sent an image: {desc} text: {user_text}]"
/// 6. Future GPT calls see the formatted description, not the image
async fn handle_image_upload(
    user_text: String,
    images: Vec<ImageData>,
    state: AppState
) -> Result<Json<MessageResponse>, (StatusCode, String)> {
    if images.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "No image data provided for upload".to_string()));
    }

    // For now, only support single image upload
    let image = &images[0];

    save_image(image).await?;

    // Get conversation context
    let messages = state.compact_history.get_messages_limited(200).await;

    // Retrieve relevant facts from knowledge graph
    let graph_context = get_graph_context(&user_text, &state).await;

    // Enrich system prompt with graph knowledge
    let mut enriched_prompt = enrich_system_prompt(&CONFIG.system_prompt_full, &messages);
    if !graph_context.is_empty() {
        enriched_prompt.push_str(&graph_context);
    }

    // FIRST: Send to GPT with user text + image
    // This allows AI to see the actual image in context of user's question
    let assistant_response = state.gpt_client.chat(
        enriched_prompt,
        &messages,
        vec![image.data.clone()],
        Some(user_text.clone()),
        None
    ).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("AI call failed: {}", e)))?;

    // SECOND: Generate AI description for history
    let description = state.gpt_client.describe_image(image.data.clone()).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to describe image: {}", e)))?;

    // THIRD: Save message with description and user text stored separately
    let user_message = Message::user_with_image(
        description.clone(),
        user_text.clone(),
        image.filename.clone()
    );
    add_message_both(&user_message, &state.full_history, &state.compact_history).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to save user message: {}", e)))?;

    // Save assistant response
    add_message_both(&assistant_response, &state.full_history, &state.compact_history).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to save response: {}", e)))?;

    // Store conversation in knowledge graph (non-blocking, using content_raw which has formatted description)
    store_episode_to_graphiti_async(&user_message.content_raw, &assistant_response.content_raw, &state);

    // Check if auto-summarization should trigger (non-blocking)
    run_summarization_nonblocking(
        state.compact_history.clone(),
        state.gpt_client.clone(),
        state.summarization_in_progress.clone(),
        Some(CONFIG.auto_summarize_message_count),
    );

    Ok(Json(MessageResponse {
        messages: vec![assistant_response],
    }))
}

async fn save_image(image: &ImageData) -> Result<(),(StatusCode, String)>{
    // Ensure images directory exists
    tokio::fs::create_dir_all(&CONFIG.images_dir).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to create images directory: {}", e)))?;

    // Use filename as provided by frontend (already timestamped)
    let image_path = CONFIG.images_dir.join(&image.filename);

    // Decode base64 and save image
    let image_bytes = general_purpose::STANDARD.decode(&image.data)
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("Invalid base64 image data: {}", e)))?;

    tokio::fs::write(&image_path, &image_bytes).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to save image: {}", e)))?;

    Ok(())
}

fn store_episode_to_graphiti_async(user_content: &str, assistant_content: &str, state: &AppState) {
    // Convert to owned Strings so they can be safely moved into the spawned task
    let user_content_owned = user_content.to_string();
    let assistant_content_owned = assistant_content.to_string();
    let state_clone = state.clone();

    // Spawn non-blocking task - doesn't wait for completion
    tokio::spawn(async move {
        store_episode_to_graphiti(&user_content_owned, &assistant_content_owned, &state_clone).await;
    });
}

/// Store a conversation episode in the knowledge graph
async fn store_episode_to_graphiti(
    user_content: &str,
    assistant_content: &str,
    state: &AppState,
) {
    let episode_content = format!(
        "{}: {}\n{}: {}",
        CONFIG.user_name,
        user_content,
        CONFIG.assistant_name,
        assistant_content
    );

    let episode_name = format!("chat_{}", chrono::Utc::now().timestamp_millis());

    // Non-blocking - don't fail request if Graphiti is down
    if let Err(e) = state.graphiti_client.add_episode(
        episode_name,
        episode_content,
        "chat interaction".to_string(),
        "purira".to_string(), 
    ).await {
        tracing::warn!("Failed to store episode in Graphiti: {}", e);
    }
}

/// Retrieve relevant context from knowledge graph
pub async fn get_graph_context(query: &str, state: &AppState) -> String {
    match state.graphiti_client.search(
        query.to_string(),
        5,  // num_results
        "purira".to_string(),  // group_id
    ).await {
        Ok((facts,facts_joined)) => {
            if facts.is_empty() {
                String::new()
            } else {
                format!("\n\nRelevant knowledge from past conversations:\n{}", facts_joined)
            }
        }
        Err(e) => {
            tracing::warn!("Failed to retrieve graph context: {}", e);
            String::new()
        }
    }
}