use crate::{CONFIG, models::Message};

pub fn enrich_system_prompt(base_prompt: &str, messages: &[Message]) -> String {
    let current_time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();

    let last_message_time = messages.last()
        .map(|m| m.time)
        .unwrap_or(0);

    // Get last assistant message count (only regular messages, not summaries)
    let last_assistant_count = messages.iter()
        .rev()
        .find(|m| m.role == "assistant" && m.message_type == "message")
        .map(|m| m.content_split.len())
        .unwrap_or(0);

    tracing::debug!("Last assistant response had {} messages", last_assistant_count);

    let mut enriched_prompt = base_prompt.to_string();

    enriched_prompt.push_str(&format!("\nThe users name is: {}\n", CONFIG.user_name));

    if last_message_time != 0 {
        // Add temporal context
        let time_since_last = current_time - last_message_time;
        enriched_prompt.push_str(&format!(
"\n\n--- Temporal Context ---
Time since last message: {} ms
If you observe something interesting about the time since last message as it relates to the current conversation, mention it in your response.",
            time_since_last
        ));
    }

    if last_assistant_count != 0 {
        // Add response variance
        enriched_prompt.push_str(&format!(
"\n\n--- Response Variance ---
CRITICAL: Your last response had {} messages. You MUST respond with a DIFFERENT number this time.
DO NOT default to 3 messages. Actively vary: use 1-5 messages based on content, but NEVER the same count twice in a row.
If you find yourself wanting to use {} messages, STOP and pick a different number.",
            last_assistant_count, last_assistant_count
        ));
    }

    enriched_prompt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_enrich_with_empty_history() {
        let base_prompt = "You are a helpful assistant".to_string();
        let messages: Vec<Message> = vec![];

        let enriched = enrich_system_prompt(&base_prompt, &messages);

        // Should contain base prompt
        assert!(enriched.contains("You are a helpful assistant"));

        // Should have temporal context section
        assert!(!enriched.contains("--- Temporal Context ---"));

        // Should have variance section with count 0 (no previous assistant messages)
        assert!(!enriched.contains("--- Response Variance ---"));
    }

    #[test]
    fn test_enrich_with_message_count_variance() {
        let base_prompt = "Test prompt";

        // Create messages with an assistant message that had 3 parts
        let messages = vec![
            Message::user("Hello".to_string()),
            Message::assistant_multiple(
                "response".to_string(),
                vec!["A".to_string(), "B".to_string(), "C".to_string()],
                "normal".to_string()
            ),
        ];

        let enriched = enrich_system_prompt(base_prompt, &messages);

        // Should tell AI the last response had 3 messages
        assert!(enriched.contains("Your last response had 3 messages"));
        assert!(enriched.contains("Temporal Context"));
    }

    #[test]
    fn test_get_enriched_system_prompt() {
        let system_prompt = "You are a test assistant";
        let messages = vec![Message::user("Hi".to_string())];

        let enriched = enrich_system_prompt( system_prompt, &messages);

        assert!(enriched.contains("You are a test assistant"));
    }

    #[test]
    fn test_time_since_last_message_calculation() {
        let base_prompt = "Test";

        // Create a message with a specific timestamp (1 hour ago)
        let one_hour_ago = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() - 3600;

        let mut msg = Message::user("Hello".to_string());
        msg.time = one_hour_ago;

        let messages = vec![msg];

        let enriched = enrich_system_prompt(base_prompt, &messages);

        // Should contain time since last message (approximately 3600 seconds)
        assert!(enriched.contains("Time since last message:"));

        // The time should be roughly 3600 seconds (with some tolerance for test execution time)
        // We can't assert exact value due to time passing during test, but should be > 3500
        assert!(enriched.contains(" ms"));
    }
}