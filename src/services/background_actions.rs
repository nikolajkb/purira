use crate::{
    models::Message,
    services::{add_message_both, GptClient, ChatHistory},
    CONFIG,
};

/// Perform an autonomous web search on a creative topic
/// The AI chooses what to research and returns a summary
pub async fn perform_web_search(
    compact_history: &ChatHistory,
    full_history: &ChatHistory,
    gpt_client: &dyn GptClient,
) -> Result<Message, String> {
    tracing::info!("Starting autonomous web search background action");

    // Get all messages for context
    let all_messages = compact_history.get_messages().await;

    // Use personality from config
    let system_prompt = &CONFIG.system_prompt_personality;

    // Call GPT to perform web search with Purira's personality and message context
    let search_result = gpt_client.web_search(system_prompt.to_string(), &all_messages).await?;

    // Create background_action message
    let message = Message::background_action(
        search_result,
        Message::timestamp(),
    );

    // Save to both compact and full history
    add_message_both(&message, full_history, compact_history).await?;

    tracing::info!("Web search background action completed");
    Ok(message)
}

/// Select 10 random sequential messages and generate thoughtful reflections
pub async fn perform_reminisce(
    full_history: &ChatHistory,
    compact_history: &ChatHistory,
    gpt_client: &dyn GptClient,
) -> Result<Message, String> {
    tracing::info!("Starting reminisce background action");

    // Get all messages from full history
    let all_messages = full_history.get_messages().await;

    if all_messages.len() < 10 {
        return Err("Not enough messages to reminisce about (need at least 10)".to_string());
    }

    // Use personality from config
    let system_prompt = &CONFIG.system_prompt_personality;

    // Select random starting position for 10 sequential messages
    // Use a block to ensure thread_rng doesn't cross await point
    let start_index = {
        use rand::Rng;
        let mut rng = rand::thread_rng();
        let max_start = all_messages.len() - 10;
        rng.gen_range(0..=max_start)
    };

    let selected_messages: Vec<Message> = all_messages[start_index..start_index + 10].to_vec();

    tracing::info!(
        "Selected 10 messages starting from index {} (timestamps {} to {})",
        start_index,
        selected_messages.first().map(|m| m.time).unwrap_or(0),
        selected_messages.last().map(|m| m.time).unwrap_or(0)
    );

    // Generate thoughtful reflections using GPT
    let prompt = generate_reminisce_prompt(&selected_messages);
    let thoughts = gpt_client.single_prompt(system_prompt.to_string(), prompt).await?;

    // Create background_action message
    let message = Message::background_action(
        thoughts,
        Message::timestamp(),
    );

    // Save to both compact and full history
    add_message_both(&message, full_history, compact_history).await?;

    tracing::info!("Reminisce background action completed");
    Ok(message)
}

/// Generate a prompt for the AI to reminisce about messages
fn generate_reminisce_prompt(messages: &[Message]) -> String {
    let mut conversation_text = String::new();
    conversation_text.push_str("Here are 10 sequential messages from a past conversation:\n\n");

    for (i, msg) in messages.iter().enumerate() {
        if msg.image_path.is_some() {
            conversation_text.push_str(&format!(
                "{}. {} (timestamp: {}): [Sent an image] {}\n",
                i + 1,
                msg.role,
                msg.time,
                msg.content_raw
            ));
        } else {
            conversation_text.push_str(&format!(
                "{}. {} (timestamp: {}): {}\n",
                i + 1,
                msg.role,
                msg.time,
                msg.content_split.join(" ")
            ));
        }
    }

    conversation_text.push_str("\n\nReflect on these messages thoughtfully. ");
    conversation_text.push_str("What stands out? What was the mood or theme? ");
    conversation_text.push_str("What memories does this exchange evoke? ");
    conversation_text.push_str("Write your reflections in a few paragraphs.");

    conversation_text
}
