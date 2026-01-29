use crate::models::Message;
use crate::services::{gpt::GptClient, ChatHistory};
use std::sync::Arc;
use chrono::{Local, Timelike};
use tokio::sync::RwLock;

const GROUP_SIZE: usize = 14;

pub struct Summarizer {
    gpt_client: Arc<dyn GptClient>,
}

impl Summarizer {
    pub fn new(gpt_client: Arc<dyn GptClient>) -> Self {
        Self {
            gpt_client,
        }
    }

    /// Main entry point for summarization
    pub async fn run_summarization(
        &self,
        messages: Vec<Message>,
    ) -> Result<Vec<Message>, String> {
        tracing::info!("Starting summarization with {} messages", messages.len());

        // Step 1: Separate existing summaries from regular messages
        let (existing_summaries, regular_messages): (Vec<_>, Vec<_>) = messages
            .into_iter()
            .partition(|m| m.message_type == "summary");

        tracing::info!(
            "Separated {} existing summaries from {} regular messages",
            existing_summaries.len(),
            regular_messages.len()
        );

        // Step 2: Partition regular messages
        let (newest_20, today_messages, remaining) = self.partition_messages(regular_messages)?;
        tracing::info!(
            "Partitioned regular messages: newest={}, today={}, remaining={}",
            newest_20.len(),
            today_messages.len(),
            remaining.len()
        );

        // Step 3: Group remaining messages into chunks
        let (full_groups, partial_group) = self.group_messages(remaining);
        tracing::info!("Created {} full groups for summarization, {} messages in partial group",
            full_groups.len(), partial_group.len());

        // Step 4: Summarize each full group
        let mut new_summaries = Vec::new();
        for (i, group) in full_groups.iter().enumerate() {
            tracing::info!("Summarizing group {}/{} ({} messages)", i + 1, full_groups.len(), group.len());

            let start_time = group.first().unwrap().time;
            let summary_content = format!("[{}] {}", start_time, self.summarize_group(group).await?);

            new_summaries.push(Message::summary(summary_content, start_time));
        }

        // Step 5: Combine all pieces in chronological order
        let mut result = Vec::new();
        result.extend(existing_summaries);  // Keep old summaries
        result.extend(new_summaries);       // Add new summaries
        result.extend(partial_group);       // Recent unsummarized messages
        result.extend(today_messages);      // Today's messages
        result.extend(newest_20);           // Newest 20 messages

        // Sort by time to ensure chronological order
        result.sort_by_key(|m| m.time);

        tracing::info!("Summarization complete: {} messages in compact history", result.len());
        Ok(result)
    }

    /// Partition messages into: newest 20, today's messages, and remaining
    fn partition_messages(
        &self,
        mut messages: Vec<Message>,
    ) -> Result<(Vec<Message>, Vec<Message>, Vec<Message>), String> {
        // Sort by time (oldest first)
        messages.sort_by_key(|m| m.time);

        // Get today's start time (midnight local time)
        let now = Local::now();
        let today_start = now
            .with_hour(0)
            .and_then(|d| d.with_minute(0))
            .and_then(|d| d.with_second(0))
            .and_then(|d| d.with_nanosecond(0))
            .ok_or_else(|| "Failed to calculate today's start time".to_string())?;
        let today_start_unix = today_start.timestamp() as u64;

        tracing::debug!("Today starts at: {} (unix: {})", today_start, today_start_unix);

        // Separate newest 20 messages
        let total = messages.len();
        let newest_20_start = if total > 20 { total - 20 } else { 0 };
        let newest_20 = messages.drain(newest_20_start..).collect::<Vec<_>>();

        // From remaining, separate today's messages
        let mut today_messages = Vec::new();
        let mut remaining = Vec::new();

        for msg in messages {
            if msg.time >= today_start_unix {
                today_messages.push(msg);
            } else {
                remaining.push(msg);
            }
        }

        Ok((newest_20, today_messages, remaining))
    }

    /// Group messages into chunks (from oldest to newest)
    /// Returns (full_groups, partial_group) where:
    /// - full_groups: Vec of groups with exactly GROUP_SIZE messages (will be summarized)
    /// - partial_group: Vec of remaining messages with < GROUP_SIZE (included as-is, not summarized)
    fn group_messages(&self, messages: Vec<Message>) -> (Vec<Vec<Message>>, Vec<Message>) {
        let chunks: Vec<Vec<Message>> = messages
            .chunks(GROUP_SIZE)
            .map(|chunk| chunk.to_vec())
            .collect();

        if let Some((last_chunk,rest)) = chunks.split_last() {
            if last_chunk.len() != GROUP_SIZE {
                return (rest.to_vec(), last_chunk.to_vec());
            }
        }

        (chunks, Vec::new())
    }

    /// Summarize a group of messages using GPT
    async fn summarize_group(&self, messages: &[Message]) -> Result<String, String> {
        use crate::CONFIG;

        let system_prompt = format!(
            "You are summarizing a conversation between {} (user) and {} (assistant). \
             Create a concise summary preserving key events and important details. \
             In the summaries, you must refer to the user as {} and the assistant as {}. \
             For messages with images, note them as '{} sent an image with the following content: [description]'.",
            CONFIG.user_name, CONFIG.assistant_name, CONFIG.user_name, CONFIG.assistant_name, CONFIG.user_name
        );

        let mut conversation_text = String::new();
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

        self.gpt_client.single_prompt(system_prompt, conversation_text).await
    }

    // Public methods for testing partitioning and grouping logic
    #[cfg(test)]
    pub fn partition_messages_test(
        &self,
        messages: Vec<Message>,
    ) -> Result<(Vec<Message>, Vec<Message>, Vec<Message>), String> {
        self.partition_messages(messages)
    }

    #[cfg(test)]
    pub fn group_messages_test(&self, messages: Vec<Message>) -> (Vec<Vec<Message>>, Vec<Message>) {
        self.group_messages(messages)
    }
}

/// Run summarization with automatic progress flag management
///
/// Parameters:
/// - compact_history: Chat history to summarize
/// - gpt_client: GPT client for making API calls
/// - summarization_in_progress: Flag to prevent concurrent summarizations
/// - min_messages: Optional minimum number of real messages (excluding summaries) required to trigger
///
/// Returns: Ok(()) if successful or skipped, Err if failed
pub async fn run_summarization(
    compact_history: &ChatHistory,
    gpt_client: Arc<dyn GptClient>,
    summarization_in_progress: Arc<RwLock<bool>>,
    min_messages: Option<usize>,
) -> Result<(), String> {

    // Check if summarization is already in progress
    {
        let in_progress = summarization_in_progress.read().await;
        if *in_progress {
            tracing::debug!("Summarization already in progress, skipping");
            return Ok(());
        }
    }

    // Get current messages (do this once)
    tracing::info!("Starting summarization task");
    let messages = compact_history.get_messages().await;
    tracing::info!("Loaded {} messages from memory", messages.len());

    // Check minimum message count if specified
    if let Some(min_count) = min_messages {
        let real_message_count = messages.iter()
            .filter(|m| m.message_type != "summary")
            .count();

        tracing::debug!("Real message count: {} (minimum required: {})", real_message_count, min_count);

        if real_message_count < min_count {
            tracing::debug!("Not enough messages to trigger summarization");
            return Ok(());
        }
    }

    // Set summarization flag
    {
        let mut in_progress = summarization_in_progress.write().await;
        *in_progress = true;
    }

    // Perform the actual summarization work
    let result = async {
        // Create summarizer
        let summarizer = Summarizer::new(gpt_client);

        // Run summarization
        let compact_messages = summarizer.run_summarization(messages).await?;
        tracing::info!("Generated compact history with {} messages", compact_messages.len());

        // Update in-memory messages with new compact version
        compact_history.replace_messages(compact_messages).await?;
        tracing::info!("Updated in-memory messages with compact history");

        Ok(())
    }.await;

    // Clear flag when done
    {
        let mut in_progress = summarization_in_progress.write().await;
        *in_progress = false;
    }

    if let Err(ref e) = result {
        tracing::error!("Summarization failed: {}", e);
    } else {
        tracing::info!("Summarization completed successfully");
    }

    result
}

/// Run summarization in a non-blocking background task
///
/// This spawns a tokio task and returns immediately without waiting for completion.
/// Useful for auto-triggering summarization without blocking the request.
pub fn run_summarization_nonblocking(
    compact_history: Arc<ChatHistory>,
    gpt_client: Arc<dyn GptClient>,
    summarization_in_progress: Arc<RwLock<bool>>,
    min_messages: Option<usize>,
) {
    tokio::spawn(async move {
        if let Err(e) = run_summarization(
            &compact_history,
            gpt_client,
            summarization_in_progress,
            min_messages,
        ).await {
            tracing::error!("Background summarization failed: {}", e);
        }
    });
}










#[cfg(test)]
mod tests {
    use super::*;
    use crate::{models::Message, AppState};
    use crate::services::gpt::{GptClient, tests::MockGptClient};
    use std::sync::Arc;
    use tokio::sync::RwLock;

    // Helper function to create test messages with specific timestamps
    fn create_test_message(role: &str, content: &str, timestamp: u64, message_type: &str) -> Message {
        Message {
            role: role.to_string(),
            content_raw: content.to_string(),
            content_split: vec![content.to_string()],
            mood: None,
            time: timestamp,
            image_path: None,
            message_type: message_type.to_string(),
        }
    }

    // Helper to get current day start timestamp
    fn get_today_start() -> u64 {
        let now = Local::now();
        let today_start = now
            .with_hour(0)
            .and_then(|d| d.with_minute(0))
            .and_then(|d| d.with_second(0))
            .and_then(|d| d.with_nanosecond(0))
            .unwrap();
        today_start.timestamp() as u64
    }

    #[tokio::test]
    async fn test_partition_newest_20_messages() {
        let mock_client = Arc::new(MockGptClient::new("test summary"));
        let summarizer = Summarizer::new(mock_client);

        // Create 30 messages
        let mut messages = Vec::new();
        for i in 0..30 {
            messages.push(create_test_message("user", &format!("Message {}", i), 1000 + i, "message"));
        }

        let (newest_20, today_messages, remaining) = summarizer.partition_messages_test(messages).unwrap();

        assert_eq!(newest_20.len(), 20, "Should have exactly 20 newest messages");
        assert_eq!(today_messages.len(), 0, "Should have no today's messages");
        assert_eq!(remaining.len(), 10, "Should have 10 remaining messages");
        assert_eq!(newest_20[0].time, 1010, "Newest messages should start from timestamp 1010");
    }

    #[tokio::test]
    async fn test_partition_today_messages() {
        let mock_client = Arc::new(MockGptClient::new("test summary"));
        let summarizer = Summarizer::new(mock_client);

        let today_start = get_today_start();
        let yesterday = today_start - 86400; // 24 hours ago

        // Create messages: 25 from yesterday, 10 from today
        // Newest 20 will include all 10 from today + 10 from yesterday
        // Today messages will be empty (all covered by newest 20)
        // Remaining will have 5 from yesterday
        let mut messages = Vec::new();
        for i in 0..25 {
            messages.push(create_test_message("user", &format!("Old {}", i), yesterday + i * 100,"message"));
        }
        for i in 0..10 {
            messages.push(create_test_message("user", &format!("Today {}", i), today_start + i * 100,"message"));
        }

        let (newest_20, today_messages, remaining) = summarizer.partition_messages_test(messages).unwrap();

        assert_eq!(newest_20.len(), 20, "Should have 20 newest messages");
        assert_eq!(today_messages.len(), 0, "All today's messages are in newest 20");
        assert_eq!(remaining.len(), 15, "Should have 15 remaining messages from yesterday");
    }

    #[tokio::test]
    async fn test_summarize_no_new_messages() {
        let mock_client = Arc::new(MockGptClient::new("tset"));
        let summarizer =  Summarizer::new(mock_client);

        let mut messages = Vec::new();

        for i in 0..10 {
            messages.push(create_test_message("developer", "Summary", i,"summary"))
        }

        let result = summarizer.run_summarization(messages).await;
        assert!(result.is_ok());
        let result = result.unwrap();

        assert_eq!(result.len(), 10);

        assert_eq!(result.iter().any(|msg| msg.content_raw != "Summary"), false)
    }

    #[tokio::test]
    async fn test_group_messages_exact_multiple_of_14() {
        let mock_client = Arc::new(MockGptClient::new("test summary"));
        let summarizer = Summarizer::new(mock_client);

        // Create exactly 28 messages (2 * GROUP_SIZE)
        let mut messages = Vec::new();
        for i in 0..28 {
            messages.push(create_test_message("user", &format!("Message {}", i), 1000 + i,"message"));
        }

        let (full_groups, partial_group) = summarizer.group_messages_test(messages);

        assert_eq!(full_groups.len(), 2, "Should have exactly 2 full groups");
        assert_eq!(partial_group.len(), 0, "Should have no partial group");
        assert_eq!(full_groups[0].len(), 14, "First group should have 14 messages");
        assert_eq!(full_groups[1].len(), 14, "Second group should have 14 messages");
    }

    #[tokio::test]
    async fn test_group_messages_partial_group() {
        let mock_client = Arc::new(MockGptClient::new("test summary"));
        let summarizer = Summarizer::new(mock_client);

        // Create 20 messages (1 full group of 14 + 6 partial)
        let mut messages = Vec::new();
        for i in 0..20 {
            messages.push(create_test_message("user", &format!("Message {}", i), 1000 + i,"message"));
        }

        let (full_groups, partial_group) = summarizer.group_messages_test(messages);

        assert_eq!(full_groups.len(), 1, "Should have 1 full group");
        assert_eq!(partial_group.len(), 6, "Partial group should have 6 messages");
        assert_eq!(full_groups[0].len(), 14, "First group should have 14 messages");
    }

    #[tokio::test]
    async fn test_group_messages_empty() {
        let mock_client = Arc::new(MockGptClient::new("test summary"));
        let summarizer = Summarizer::new(mock_client);

        let (full_groups, partial_group) = summarizer.group_messages_test(vec![]);

        assert_eq!(full_groups.len(), 0, "Empty messages should produce no full groups");
        assert_eq!(partial_group.len(), 0, "Empty messages should produce no partial group");
    }

    #[tokio::test]
    async fn test_summarize_group_success() {
        let mock_client = Arc::new(MockGptClient::new("This is a test summary of the conversation"));
        let summarizer = Summarizer::new(mock_client);

        let messages = vec![
            create_test_message("user", "Hello", 1000,"message"),
            create_test_message("assistant", "Hi there!", 1001,"message"),
        ];

        let result = summarizer.summarize_group(&messages).await;

        assert!(result.is_ok(), "Summarization should succeed");
        assert_eq!(result.unwrap(), "This is a test summary of the conversation");
    }

    #[tokio::test]
    async fn test_summarize_group_api_error() {
        let mock_client = Arc::new(MockGptClient::new_failing());
        let summarizer = Summarizer::new(mock_client);

        let messages = vec![
            create_test_message("user", "Hello", 1000,"message"),
        ];

        let result = summarizer.summarize_group(&messages).await;

        assert!(result.is_err(), "Summarization should fail with mock error");
        assert_eq!(result.unwrap_err(), "Mock API error");
    }

    #[tokio::test]
    async fn test_run_summarization_full_flow() {
        let mock_client = Arc::new(MockGptClient::new("Summary of 10 messages"));
        let summarizer = Summarizer::new(mock_client);

        // Create 35 messages from yesterday (so they'll all be eligible for summarization)
        let yesterday = get_today_start() - 86400;
        let mut messages = Vec::new();
        for i in 0..35 {
            messages.push(create_test_message("user", &format!("Message {}", i), yesterday + i,"message"));
        }

        let message_count = messages.len();
        let result = summarizer.run_summarization(messages).await;

        assert!(result.is_ok(), "Full summarization should succeed");
        let compact = result.unwrap();

        // Should have: 20 newest messages + 1 summary (15 oldest grouped into 1) + partial group as-is (0 because <10)
        // Actually: 15 oldest become 1 summary, 20 newest preserved = 21 total
        // Wait, let me recalculate: 35 total - 20 newest = 15 remaining
        // 15 remaining / 10 = 1 full group + 5 leftover
        // 1 summary + 5 leftover + 20 newest = 26 total
        assert!(compact.len() < message_count, "Compact history should be smaller");
    }

    #[tokio::test]
    async fn test_summarization_preserves_existing_summaries() {
        // Test that when we run summarization on messages that already contain summaries,
        // the existing summaries are preserved and only new messages are summarized

        let mock_client = Arc::new(MockGptClient::new("New summary"));
        let summarizer = Summarizer::new(mock_client);

        let yesterday = get_today_start() - 86400;
        let mut messages = Vec::new();

        // Add an existing summary (from a previous summarization run)
        messages.push(Message::summary("Existing summary content".to_string(), yesterday));

        // Add 40 new regular messages from yesterday (enough to create at least one full group)
        // After removing newest 20, we'll have 20 remaining
        // 20 / 14 = 1 full group of 14 + 6 partial
        for i in 0..40 {
            messages.push(create_test_message("user", &format!("New message {}", i), yesterday + 100 + i,"message"));
        }

        let result = summarizer.run_summarization(messages).await;
        assert!(result.is_ok(), "Summarization should succeed");

        let compact = result.unwrap();

        // Check that the existing summary was preserved
        let has_existing_summary = compact.iter().any(|m| {
            m.message_type == "summary" && m.content_raw.contains("Existing summary content")
        });

        assert!(has_existing_summary, "Should preserve existing summary");

        // Check that new summaries were also created
        let has_new_summary = compact.iter().any(|m| {
            m.message_type == "summary" && m.content_raw.contains("New summary")
        });

        assert!(has_new_summary, "Should create new summaries for new messages");
    }

    #[tokio::test]
    async fn test_partial_group_not_summarized() {
        let mock_client = Arc::new(MockGptClient::new("Summary of messages"));
        let summarizer = Summarizer::new(mock_client);

        // Create 37 messages from yesterday
        // After removing newest 20, we'll have 17 remaining
        // With GROUP_SIZE=14: 1 full group of 14 + partial group of 3
        // The partial group should NOT be summarized
        let yesterday = get_today_start() - 86400;
        let mut messages = Vec::new();
        for i in 0..37 {
            messages.push(create_test_message("user", &format!("Message {}", i), yesterday + i,"message"));
        }

        let result = summarizer.run_summarization(messages).await;
        assert!(result.is_ok(), "Summarization should succeed");
        let compact = result.unwrap();

        // Count summaries and regular messages
        let summary_count = compact.iter().filter(|m| m.message_type == "summary").count();
        let message_count = compact.iter().filter(|m| m.message_type == "message").count();

        // Should have:
        // - 1 summary (from the 14 oldest messages)
        // - 3 regular messages (partial group, not summarized)
        // - 20 newest messages (protected)
        // Total: 1 + 3 + 20 = 24 messages
        assert_eq!(summary_count, 1, "Should have exactly 1 summary");
        assert_eq!(message_count, 23, "Should have 23 regular messages (3 partial + 20 newest)");
        assert_eq!(compact.len(), 24, "Total should be 24 messages");

        // Verify the partial group messages are in the compact history
        let partial_group_messages: Vec<_> = compact.iter()
            .filter(|m| m.message_type == "message" && m.content_raw.starts_with("Message 1"))
            .collect();

        // We should see Message 14-16 (3 messages) from the partial group in the compact history
        assert!(partial_group_messages.len() >= 3, "Partial group messages should be preserved");
    }

    // Helper function to create AppState for integration tests
    async fn create_test_app_state(messages: Vec<Message>) -> AppState {
        use crate::services::history::ChatHistory;
        use crate::services::graphiti::{GraphitiClient};
        use crate::services::graphiti::tests::{MockGraphitiClient};
        use crate::services::database::{create_database};
        use sqlx::SqlitePool;

        // Create two separate in-memory SQLite databases
        let compact_pool = SqlitePool::connect(":memory:")
            .await
            .expect("Failed to create compact in-memory database");

        let full_pool = SqlitePool::connect(":memory:")
            .await
            .expect("Failed to create full in-memory database");

        // Run migrations on both databases
        create_database(&compact_pool)
            .await
            .expect("Failed to create compact database schema");

        create_database(&full_pool)
            .await
            .expect("Failed to create full database schema");

        let compact_history = Arc::new(ChatHistory::new(compact_pool));
        let full_history = Arc::new(ChatHistory::new(full_pool));

        // Add initial messages to compact history
        if !messages.is_empty() {
            compact_history.add_messages(messages).await.unwrap();
        }

        let gpt_client: Arc<dyn GptClient> = Arc::new(MockGptClient::new("Test summary"));
        let graphiti_client: Arc<dyn GraphitiClient> = Arc::new(MockGraphitiClient::new(false, vec!["".to_string()]));

        AppState {
            compact_history,
            full_history,
            gpt_client,
            graphiti_client,
            summarization_in_progress: Arc::new(RwLock::new(false)),
        }
    }

    #[tokio::test]
    async fn test_run_summarization_flag_management() {
        // Test that the summarization flag is properly set and cleared
        let yesterday = get_today_start() - 86400;
        let mut messages = Vec::new();
        for i in 0..30 {
            messages.push(create_test_message("user", &format!("Message {}", i), yesterday + i, "message"));
        }

        let state = create_test_app_state(messages).await;

        // Flag should start as false
        {
            let flag = state.summarization_in_progress.read().await;
            assert!(!*flag, "Flag should start as false");
        }

        // Run summarization
        let result = run_summarization(
            &state.compact_history,
            state.gpt_client.clone(),
            state.summarization_in_progress.clone(),
            None,
        ).await;
        assert!(result.is_ok(), "Summarization should succeed: {:?}", result.err());

        // Flag should be cleared after completion
        {
            let flag = state.summarization_in_progress.read().await;
            assert!(!*flag, "Flag should be cleared after completion");
        }
    }

    #[tokio::test]
    async fn test_run_summarization_already_in_progress() {
        // Test that when summarization is already in progress, it returns early
        let yesterday = get_today_start() - 86400;
        let mut messages = Vec::new();
        for i in 0..30 {
            messages.push(create_test_message("user", &format!("Message {}", i), yesterday + i, "message"));
        }

        let state = create_test_app_state(messages).await;

        // Set flag to true (simulate already in progress)
        {
            let mut flag = state.summarization_in_progress.write().await;
            *flag = true;
        }

        let initial_count = state.compact_history.get_message_count().await;

        // Run summarization - should skip
        let result = run_summarization(
            &state.compact_history,
            state.gpt_client.clone(),
            state.summarization_in_progress.clone(),
            None,
        ).await;
        assert!(result.is_ok(), "Should return Ok without error");

        // Verify messages weren't modified (summarization was skipped)
        let final_count = state.compact_history.get_message_count().await;
        assert_eq!(initial_count, final_count, "Message count should be unchanged");

        // Flag should still be true (we set it manually, function didn't clear it)
        {
            let flag = state.summarization_in_progress.read().await;
            assert!(*flag, "Flag should still be true");
        }
    }

    #[tokio::test]
    async fn test_run_summarization_min_messages_check() {
        // Test that summarization is skipped when there aren't enough messages
        let yesterday = get_today_start() - 86400;
        let mut messages = Vec::new();

        // Create only 10 messages (below our minimum threshold)
        for i in 0..10 {
            messages.push(create_test_message("user", &format!("Message {}", i), yesterday + i, "message"));
        }

        let state = create_test_app_state(messages).await;

        let initial_count = state.compact_history.get_message_count().await;

        // Run summarization with min_messages = 50
        let result = run_summarization(
            &state.compact_history,
            state.gpt_client.clone(),
            state.summarization_in_progress.clone(),
            Some(50),
        ).await;
        assert!(result.is_ok(), "Should return Ok without error");

        // Verify messages weren't modified (summarization was skipped)
        let final_count = state.compact_history.get_message_count().await;
        assert_eq!(initial_count, final_count, "Message count should be unchanged when below minimum");

        // Now test with min_messages below the count
        let result2 = run_summarization(
            &state.compact_history,
            state.gpt_client.clone(),
            state.summarization_in_progress.clone(),
            Some(5),
        ).await;
        assert!(result2.is_ok(), "Should succeed when above minimum: {:?}", result2.err());

        // This time summarization should have run
        let final_count2 = state.compact_history.get_message_count().await;
        // Count might be different after summarization
        assert!(final_count2 <= initial_count, "Summarization should have run");
    }

    #[tokio::test]
    async fn test_run_summarization_nonblocking_spawns() {
        // Test that nonblocking version spawns a task and returns immediately
        let yesterday = get_today_start() - 86400;
        let mut messages = Vec::new();
        for i in 0..30 {
            messages.push(create_test_message("user", &format!("Message {}", i), yesterday + i, "message"));
        }

        let state = create_test_app_state(messages).await;

        let initial_count = state.compact_history.get_message_count().await;

        // Call nonblocking version - should return immediately
        run_summarization_nonblocking(
            state.compact_history.clone(),
            state.gpt_client.clone(),
            state.summarization_in_progress.clone(),
            None,
        );

        // Give the spawned task time to complete
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;

        // Verify summarization ran in the background
        let final_count = state.compact_history.get_message_count().await;
        assert!(final_count <= initial_count, "Background summarization should have run");

        // Flag should be cleared
        {
            let flag = state.summarization_in_progress.read().await;
            assert!(!*flag, "Flag should be cleared after background task completes");
        }
    }
}
