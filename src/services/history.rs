use sqlx::SqlitePool;
use crate::models::Message;
use super::database::{query_messages, query_messages_limited, count_messages, insert_message, replace_all_messages};

pub struct ChatHistory {
    pool: SqlitePool,
}

impl ChatHistory {
    /// Create a new ChatHistory instance using an existing database pool
    pub fn new(pool: SqlitePool) -> Self {
        tracing::info!("Initializing ChatHistory");
        ChatHistory {
            pool,
        }
    }

    /// Get all messages, ordered by time
    pub async fn get_messages(&self) -> Vec<Message> {
        query_messages(&self.pool).await
    }

    /// Get the latest N messages. If limit >= total messages, returns all messages.
    pub async fn get_messages_limited(&self, limit: usize) -> Vec<Message> {
        query_messages_limited(&self.pool, limit).await
    }

    pub async fn get_message_count(&self) -> usize {
        count_messages(&self.pool).await
    }

    /// Replace all messages with a new set (used by summarizer)
    /// Uses a transaction to ensure atomicity
    pub async fn replace_messages(&self, new_messages: Vec<Message>) -> Result<(), String> {
        replace_all_messages(&self.pool, new_messages.clone()).await?;
        tracing::info!("Replaced all messages. Total: {}", new_messages.len());
        Ok(())
    }

    pub async fn add_message(&self, message: Message) -> Result<(), String> {
        insert_message(&self.pool, &message).await?;

        let count = self.get_message_count().await;
        tracing::debug!("Message added. Total: {}", count);
        Ok(())
    }

    pub async fn add_messages(&self, new_messages: Vec<Message>) -> Result<(), String> {
        for message in new_messages {
            self.add_message(message).await?;
        }

        let count = self.get_message_count().await;
        tracing::debug!("Messages added. Total: {}", count);
        Ok(())
    }

    /// Remove the last N messages (used for error rollback)
    /// NOTE: This gets all messages, removes last N, and replaces - not ideal but matches old behavior
    pub async fn remove_last_n_messages(&self, n: usize) -> Result<(), String> {
        let mut messages = self.get_messages().await;
        let old_len = messages.len();
        let new_len = old_len.saturating_sub(n);
        messages.truncate(new_len);

        self.replace_messages(messages).await?;

        tracing::debug!("Removed {} messages. Total: {}", old_len.saturating_sub(new_len), new_len);
        Ok(())
    }
}

pub async fn add_message_both(
    message: &Message,
    full_history: &ChatHistory,
    compact_history: &ChatHistory,
) -> Result<(), String> {
    full_history.add_message(message.clone()).await?;
    compact_history.add_message(message.clone()).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::database::tests::create_test_pool;

    async fn create_temp_history() -> ChatHistory {
        let pool = create_test_pool().await;
        ChatHistory::new(pool)
    }

    fn create_test_message(content: &str, role: &str) -> Message {
        create_test_message_with_time(content, role, 1)
    }

    fn create_test_message_with_time(content: &str, role: &str, time: u64) -> Message {
        Message {
            role: role.to_string(),
            content_raw: content.to_string(),
            content_split: vec![content.to_string()],
            mood: None,
            time,
            image_path: None,
            message_type: "message".to_string(),
        }
    }

    #[tokio::test]
    async fn test_new_history_empty() {
        let history = create_temp_history().await;
        let messages = history.get_messages().await;
        assert_eq!(messages.len(), 0, "New history should be empty");
    }

    #[tokio::test]
    async fn test_add_single_message() {
        let history = create_temp_history().await;
        let message = create_test_message("Hello world", "user");

        history.add_message(message.clone()).await.unwrap();

        let messages = history.get_messages().await;
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].content_raw, "Hello world");
        assert_eq!(messages[0].role, "user");
    }

    #[tokio::test]
    async fn test_add_multiple_messages() {
        let history = create_temp_history().await;
        let msg1 = create_test_message_with_time("Message 1", "user", 1);
        let msg2 = create_test_message_with_time("Message 2", "assistant", 2);
        let msg3 = create_test_message_with_time("Message 3", "user", 3);

        history.add_message(msg1).await.unwrap();
        history.add_message(msg2).await.unwrap();
        history.add_message(msg3).await.unwrap();

        let messages = history.get_messages().await;
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0].content_raw, "Message 1");
        assert_eq!(messages[1].content_raw, "Message 2");
        assert_eq!(messages[2].content_raw, "Message 3");
    }

    #[tokio::test]
    async fn test_add_messages_batch() {
        let history = create_temp_history().await;
        let messages_to_add = vec![
            create_test_message("Batch 1", "user"),
            create_test_message("Batch 2", "assistant"),
            create_test_message("Batch 3", "user"),
        ];

        history.add_messages(messages_to_add).await.unwrap();

        let messages = history.get_messages().await;
        assert_eq!(messages.len(), 3);
    }

    #[tokio::test]
    async fn test_persistence() {
        let pool = create_test_pool().await;

        // Create history and add messages
        {
            let history = ChatHistory::new(pool.clone());
            history.add_message(create_test_message("Persisted message", "user")).await.unwrap();
        }

        // Load history from same pool
        let history = ChatHistory::new(pool);
        let messages = history.get_messages().await;

        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].content_raw, "Persisted message");
    }

    #[tokio::test]
    async fn test_remove_last_n_messages() {
        let history = create_temp_history().await;

        // Add 5 messages with unique timestamps
        for i in 1..=5 {
            history.add_message(create_test_message_with_time(&format!("Message {}", i), "user", i as u64)).await.unwrap();
        }

        // Remove last 2 messages
        history.remove_last_n_messages(2).await.unwrap();

        let messages = history.get_messages().await;
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[2].content_raw, "Message 3");
    }

    #[tokio::test]
    async fn test_remove_more_than_available() {
        let history = create_temp_history().await;

        history.add_message(create_test_message("Only message", "user")).await.unwrap();

        // Try to remove 10 messages when only 1 exists
        history.remove_last_n_messages(10).await.unwrap();

        let messages = history.get_messages().await;
        assert_eq!(messages.len(), 0, "Should remove all messages without panicking");
    }

    #[tokio::test]
    async fn test_replace_messages() {
        let history = create_temp_history().await;

        // Add initial messages
        history.add_message(create_test_message("Old 1", "user")).await.unwrap();
        history.add_message(create_test_message("Old 2", "assistant")).await.unwrap();

        // Replace with new messages with unique timestamps
        let new_messages = vec![
            create_test_message_with_time("New 1", "user", 1),
            create_test_message_with_time("New 2", "assistant", 2),
            create_test_message_with_time("New 3", "user", 3),
        ];

        history.replace_messages(new_messages).await.unwrap();

        let messages = history.get_messages().await;
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0].content_raw, "New 1");
        assert_eq!(messages[1].content_raw, "New 2");
        assert_eq!(messages[2].content_raw, "New 3");
    }

    #[tokio::test]
    async fn test_get_message_count() {
        let history = create_temp_history().await;

        // Initially empty
        assert_eq!(history.get_message_count().await, 0);

        // Add one message
        history.add_message(create_test_message("First", "user")).await.unwrap();
        assert_eq!(history.get_message_count().await, 1);

        // Add multiple messages
        history.add_messages(vec![
            create_test_message("Second", "assistant"),
            create_test_message("Third", "user"),
            create_test_message("Fourth", "assistant"),
        ]).await.unwrap();
        assert_eq!(history.get_message_count().await, 4);

        // Remove some messages
        history.remove_last_n_messages(2).await.unwrap();
        assert_eq!(history.get_message_count().await, 2);
    }

    #[tokio::test]
    async fn test_get_messages_limited() {
        let history = create_temp_history().await;

        // Add 5 messages with unique timestamps
        history.add_messages(vec![
            create_test_message_with_time("First", "user", 1),
            create_test_message_with_time("Second", "assistant", 2),
            create_test_message_with_time("Third", "user", 3),
            create_test_message_with_time("Fourth", "assistant", 4),
            create_test_message_with_time("Fifth", "user", 5),
        ]).await.unwrap();

        // Test limit = 0 (should return empty)
        let limited_0 = history.get_messages_limited(0).await;
        assert_eq!(limited_0.len(), 0);

        // Test limit = 2 (should return last 2 messages)
        let limited_2 = history.get_messages_limited(2).await;
        assert_eq!(limited_2.len(), 2);
        assert_eq!(limited_2[0].content_raw, "Fourth");
        assert_eq!(limited_2[1].content_raw, "Fifth");

        // Test limit = 3 (should return last 3 messages)
        let limited_3 = history.get_messages_limited(3).await;
        assert_eq!(limited_3.len(), 3);
        assert_eq!(limited_3[0].content_raw, "Third");
        assert_eq!(limited_3[1].content_raw, "Fourth");
        assert_eq!(limited_3[2].content_raw, "Fifth");

        // Test limit >= total (should return all messages)
        let limited_10 = history.get_messages_limited(10).await;
        assert_eq!(limited_10.len(), 5);
        assert_eq!(limited_10[0].content_raw, "First");
        assert_eq!(limited_10[4].content_raw, "Fifth");

        // Test limit = total (should return all messages)
        let limited_5 = history.get_messages_limited(5).await;
        assert_eq!(limited_5.len(), 5);
    }
}
