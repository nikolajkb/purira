use sqlx::{SqlitePool, Row};
use std::path::PathBuf;
use crate::models::Message;

/// Creates a SQLite connection string with proper formatting for the platform
/// Converts Windows backslashes to forward slashes and adds mode=rwc parameter
fn create_connection_string(db_path: &PathBuf) -> String {
    format!(
        "sqlite:///{}?mode=rwc",
        db_path.display().to_string().replace('\\', "/")
    )
}

/// Connects to a SQLite database at the given path
/// Creates the database file if it doesn't exist (mode=rwc)
pub async fn connect_database(db_path: &PathBuf) -> Result<SqlitePool, sqlx::Error> {
    let db_url = create_connection_string(db_path);
    SqlitePool::connect(&db_url).await
}

/// Run database migrations - creates tables and indexes
pub async fn create_database(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    // Create messages table
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS messages (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            role TEXT NOT NULL,
            content_raw TEXT NOT NULL,
            content_split TEXT NOT NULL,
            mood TEXT,
            time INTEGER NOT NULL,
            image_path TEXT,
            message_type TEXT NOT NULL DEFAULT 'message',
            created_at INTEGER NOT NULL DEFAULT (unixepoch())
        )"
    )
    .execute(pool)
    .await?;

    // Create indexes
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_messages_time ON messages(time DESC)")
        .execute(pool)
        .await?;

    sqlx::query("CREATE INDEX IF NOT EXISTS idx_messages_type ON messages(message_type)")
        .execute(pool)
        .await?;

    sqlx::query("CREATE INDEX IF NOT EXISTS idx_messages_role ON messages(role)")
        .execute(pool)
        .await?;

    Ok(())
}

// ============================================================================
// Message Query Functions
// ============================================================================

/// Get all messages, ordered by time ascending
pub async fn query_messages(pool: &SqlitePool) -> Vec<Message> {
    let query = "
        SELECT role, content_raw, content_split, mood, time, image_path, message_type
        FROM messages
        ORDER BY time ASC
    ";

    match sqlx::query(query)
        .fetch_all(pool)
        .await
    {
        Ok(rows) => {
            rows.iter()
                .filter_map(|row| {
                    Some(Message {
                        role: row.get("role"),
                        content_raw: row.get("content_raw"),
                        content_split: serde_json::from_str(row.get("content_split")).ok()?,
                        mood: row.get("mood"),
                        time: row.get::<i64, _>("time") as u64,
                        image_path: row.get("image_path"),
                        message_type: row.get("message_type"),
                    })
                })
                .collect()
        }
        Err(e) => {
            tracing::error!("Failed to query messages: {}", e);
            vec![]
        }
    }
}

/// Get the latest N messages, ordered by time ascending
/// Returns messages in chronological order (oldest first)
pub async fn query_messages_limited(pool: &SqlitePool, limit: usize) -> Vec<Message> {
    let query = "
        SELECT role, content_raw, content_split, mood, time, image_path, message_type
        FROM messages
        ORDER BY time DESC
        LIMIT ?
    ";

    match sqlx::query(query)
        .bind(limit as i64)
        .fetch_all(pool)
        .await
    {
        Ok(rows) => {
            let mut messages: Vec<Message> = rows
                .iter()
                .filter_map(|row| {
                    Some(Message {
                        role: row.get("role"),
                        content_raw: row.get("content_raw"),
                        content_split: serde_json::from_str(row.get("content_split")).ok()?,
                        mood: row.get("mood"),
                        time: row.get::<i64, _>("time") as u64,
                        image_path: row.get("image_path"),
                        message_type: row.get("message_type"),
                    })
                })
                .collect();

            // Reverse to get chronological order (we queried DESC for LIMIT)
            messages.reverse();
            messages
        }
        Err(e) => {
            tracing::error!("Failed to query limited messages: {}", e);
            vec![]
        }
    }
}

/// Count all messages
pub async fn count_messages(pool: &SqlitePool) -> usize {
    let query = "
        SELECT COUNT(*) as count
        FROM messages
    ";

    match sqlx::query(query)
        .fetch_one(pool)
        .await
    {
        Ok(row) => row.get::<i64, _>("count") as usize,
        Err(e) => {
            tracing::error!("Failed to count messages: {}", e);
            0
        }
    }
}

/// Insert a single message
pub async fn insert_message(pool: &SqlitePool, message: &Message) -> Result<(), String> {
    let content_split_json = serde_json::to_string(&message.content_split)
        .map_err(|e| format!("Failed to serialize content_split: {}", e))?;

    sqlx::query("
        INSERT INTO messages (role, content_raw, content_split, mood, time, image_path, message_type)
        VALUES (?, ?, ?, ?, ?, ?, ?)
    ")
        .bind(&message.role)
        .bind(&message.content_raw)
        .bind(&content_split_json)
        .bind(&message.mood)
        .bind(message.time as i64)
        .bind(&message.image_path)
        .bind(&message.message_type)
        .execute(pool)
        .await
        .map_err(|e| format!("Failed to add message: {}", e))?;

    Ok(())
}

/// Replace all messages with a new set (atomic transaction)
pub async fn replace_all_messages(pool: &SqlitePool, new_messages: Vec<Message>) -> Result<(), String> {
    let mut tx = pool.begin()
        .await
        .map_err(|e| format!("Failed to start transaction: {}", e))?;

    // Delete all existing messages
    sqlx::query("DELETE FROM messages")
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("Failed to delete messages: {}", e))?;

    // Insert all new messages
    for message in &new_messages {
        let content_split_json = serde_json::to_string(&message.content_split)
            .map_err(|e| format!("Failed to serialize content_split: {}", e))?;

        sqlx::query("
            INSERT INTO messages (role, content_raw, content_split, mood, time, image_path, message_type)
            VALUES (?, ?, ?, ?, ?, ?, ?)
        ")
            .bind(&message.role)
            .bind(&message.content_raw)
            .bind(&content_split_json)
            .bind(&message.mood)
            .bind(message.time as i64)
            .bind(&message.image_path)
            .bind(&message.message_type)
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("Failed to insert message: {}", e))?;
    }

    tx.commit()
        .await
        .map_err(|e| format!("Failed to commit transaction: {}", e))?;

    Ok(())
}







#[cfg(test)]
pub mod tests {
    use super::*;
    use tempfile::TempDir;

    /// Create an in-memory SQLite pool for testing with migrations already run
    pub async fn create_test_pool() -> SqlitePool {
        let pool = SqlitePool::connect(":memory:")
            .await
            .expect("Failed to create in-memory database");

        // Run migrations
        create_database(&pool)
            .await
            .expect("Failed to run migrations");

        pool
    }

    #[tokio::test]
    async fn test_create_connection_string() {
        let path = PathBuf::from("C:\\test\\data\\db.sqlite");
        let conn_str = create_connection_string(&path);

        // Should convert backslashes to forward slashes
        assert!(conn_str.contains("C:/test/data/db.sqlite"));
        // Should include mode parameter
        assert!(conn_str.contains("?mode=rwc"));
        // Should start with sqlite:///
        assert!(conn_str.starts_with("sqlite:///"));
    }

    #[tokio::test]
    async fn test_connect_database() {
        let temp_dir = TempDir::new().unwrap();
        let db_path = temp_dir.path().join("test.db");

        // Database file doesn't exist yet
        assert!(!db_path.exists());

        // Connect should create the database file
        let pool = connect_database(&db_path).await;
        assert!(pool.is_ok(), "Failed to connect: {:?}", pool.err());

        // Verify we can execute a simple query
        let pool = pool.unwrap();
        let result: i32 = sqlx::query_scalar("SELECT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(result, 1);
    }

    #[tokio::test]
    async fn test_connect_database_creates_file() {
        let temp_dir = TempDir::new().unwrap();
        let db_path = temp_dir.path().join("test.db");

        // Connect to database
        let _pool = connect_database(&db_path).await.unwrap();

        // Verify database file was created
        assert!(db_path.exists(), "Database file should be created");
    }

    #[tokio::test]
    async fn test_connection_string_with_forward_slashes() {
        let path = PathBuf::from("C:/Users/test/data.db");
        let conn_str = create_connection_string(&path);

        // Should preserve forward slashes
        assert!(conn_str.contains("C:/Users/test/data.db"));
        assert!(conn_str.contains("?mode=rwc"));
    }

    #[tokio::test]
    async fn test_create_database() {
        let pool = SqlitePool::connect(":memory:")
            .await
            .expect("Failed to create in-memory database");

        // Run migrations
        let result = create_database(&pool).await;
        assert!(result.is_ok(), "Migrations should succeed");

        // Verify table was created
        let table_exists: bool = sqlx::query_scalar(
            "SELECT COUNT(*) > 0 FROM sqlite_master
             WHERE type='table' AND name='messages'"
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(table_exists, "Messages table should be created");

        // Verify indexes were created
        let index_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master
             WHERE type='index' AND name LIKE 'idx_messages_%'"
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(index_count, 3, "Should have 3 indexes");
    }

    #[tokio::test]
    async fn test_create_database_idempotent() {
        let pool = SqlitePool::connect(":memory:")
            .await
            .expect("Failed to create in-memory database");

        // Run migrations twice
        create_database(&pool).await.unwrap();
        let result = create_database(&pool).await;

        // Should succeed (CREATE IF NOT EXISTS)
        assert!(result.is_ok(), "Running migrations twice should succeed");
    }

    #[tokio::test]
    async fn test_insert_and_query_messages() {
        let pool = create_test_pool().await;

        // Create test messages
        let msg1 = Message {
            role: "user".to_string(),
            content_raw: "Hello".to_string(),
            content_split: vec!["Hello".to_string()],
            mood: None,
            time: 1,
            image_path: None,
            message_type: "message".to_string(),
        };

        let msg2 = Message {
            role: "assistant".to_string(),
            content_raw: "Hi there".to_string(),
            content_split: vec!["Hi there".to_string()],
            mood: Some("friendly".to_string()),
            time: 2,
            image_path: None,
            message_type: "message".to_string(),
        };

        // Insert messages
        insert_message(&pool, &msg1).await.unwrap();
        insert_message(&pool, &msg2).await.unwrap();

        // Query messages
        let messages = query_messages(&pool).await;
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].content_raw, "Hello");
        assert_eq!(messages[1].content_raw, "Hi there");
        assert_eq!(messages[1].mood, Some("friendly".to_string()));
    }

    #[tokio::test]
    async fn test_query_messages_ordered_by_time() {
        let pool = create_test_pool().await;

        // Insert messages in non-chronological order
        let msg1 = Message {
            role: "user".to_string(),
            content_raw: "Third".to_string(),
            content_split: vec!["Third".to_string()],
            mood: None,
            time: 3,
            image_path: None,
            message_type: "message".to_string(),
        };

        let msg2 = Message {
            role: "user".to_string(),
            content_raw: "First".to_string(),
            content_split: vec!["First".to_string()],
            mood: None,
            time: 1,
            image_path: None,
            message_type: "message".to_string(),
        };

        let msg3 = Message {
            role: "user".to_string(),
            content_raw: "Second".to_string(),
            content_split: vec!["Second".to_string()],
            mood: None,
            time: 2,
            image_path: None,
            message_type: "message".to_string(),
        };

        insert_message(&pool, &msg1).await.unwrap();
        insert_message(&pool, &msg2).await.unwrap();
        insert_message(&pool, &msg3).await.unwrap();

        // Should be ordered by time ascending
        let messages = query_messages(&pool).await;
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0].content_raw, "First");
        assert_eq!(messages[1].content_raw, "Second");
        assert_eq!(messages[2].content_raw, "Third");
    }

    #[tokio::test]
    async fn test_query_messages_limited() {
        let pool = create_test_pool().await;

        // Insert 5 messages
        for i in 1..=5 {
            let msg = Message {
                role: "user".to_string(),
                content_raw: format!("Message {}", i),
                content_split: vec![format!("Message {}", i)],
                mood: None,
                time: i as u64,
                image_path: None,
                message_type: "message".to_string(),
            };
            insert_message(&pool, &msg).await.unwrap();
        }

        // Get last 3 messages
        let messages = query_messages_limited(&pool, 3).await;
        assert_eq!(messages.len(), 3);
        // Should be in chronological order (oldest of the 3 first)
        assert_eq!(messages[0].content_raw, "Message 3");
        assert_eq!(messages[1].content_raw, "Message 4");
        assert_eq!(messages[2].content_raw, "Message 5");
    }

    #[tokio::test]
    async fn test_query_messages_limited_zero() {
        let pool = create_test_pool().await;

        let msg = Message {
            role: "user".to_string(),
            content_raw: "Test".to_string(),
            content_split: vec!["Test".to_string()],
            mood: None,
            time: 1,
            image_path: None,
            message_type: "message".to_string(),
        };
        insert_message(&pool, &msg).await.unwrap();

        // Limit of 0 should return empty
        let messages = query_messages_limited(&pool, 0).await;
        assert_eq!(messages.len(), 0);
    }

    #[tokio::test]
    async fn test_count_messages() {
        let pool = create_test_pool().await;

        // Initially 0
        let count = count_messages(&pool).await;
        assert_eq!(count, 0);

        // Insert some messages
        for i in 1..=3 {
            let msg = Message {
                role: "user".to_string(),
                content_raw: format!("Message {}", i),
                content_split: vec![format!("Message {}", i)],
                mood: None,
                time: i as u64,
                image_path: None,
                message_type: "message".to_string(),
            };
            insert_message(&pool, &msg).await.unwrap();
        }

        let count = count_messages(&pool).await;
        assert_eq!(count, 3);
    }

    #[tokio::test]
    async fn test_replace_all_messages() {
        let pool = create_test_pool().await;

        // Insert initial messages
        for i in 1..=3 {
            let msg = Message {
                role: "user".to_string(),
                content_raw: format!("Old {}", i),
                content_split: vec![format!("Old {}", i)],
                mood: None,
                time: i as u64,
                image_path: None,
                message_type: "message".to_string(),
            };
            insert_message(&pool, &msg).await.unwrap();
        }

        // Replace with new messages
        let new_messages = vec![
            Message {
                role: "user".to_string(),
                content_raw: "New 1".to_string(),
                content_split: vec!["New 1".to_string()],
                mood: None,
                time: 1,
                image_path: None,
                message_type: "message".to_string(),
            },
            Message {
                role: "assistant".to_string(),
                content_raw: "New 2".to_string(),
                content_split: vec!["New 2".to_string()],
                mood: None,
                time: 2,
                image_path: None,
                message_type: "message".to_string(),
            },
        ];

        replace_all_messages(&pool, new_messages).await.unwrap();

        // Verify replacement
        let messages = query_messages(&pool).await;
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].content_raw, "New 1");
        assert_eq!(messages[1].content_raw, "New 2");
    }

    #[tokio::test]
    async fn test_replace_all_messages_atomic() {
        let pool = create_test_pool().await;

        // Insert initial message
        let msg = Message {
            role: "user".to_string(),
            content_raw: "Original".to_string(),
            content_split: vec!["Original".to_string()],
            mood: None,
            time: 1,
            image_path: None,
            message_type: "message".to_string(),
        };
        insert_message(&pool, &msg).await.unwrap();

        // Replace should be atomic - even if empty
        replace_all_messages(&pool, vec![]).await.unwrap();

        let messages = query_messages(&pool).await;
        assert_eq!(messages.len(), 0, "All messages should be deleted");
    }

    #[tokio::test]
    async fn test_insert_message_with_all_fields() {
        let pool = create_test_pool().await;

        let msg = Message {
            role: "user".to_string(),
            content_raw: "Test message".to_string(),
            content_split: vec!["Test".to_string(), "message".to_string()],
            mood: Some("happy".to_string()),
            time: 12345,
            image_path: Some("/path/to/image.jpg".to_string()),
            message_type: "proactive_message".to_string(),
        };

        insert_message(&pool, &msg).await.unwrap();

        let messages = query_messages(&pool).await;
        assert_eq!(messages.len(), 1);
        let retrieved = &messages[0];

        assert_eq!(retrieved.role, "user");
        assert_eq!(retrieved.content_raw, "Test message");
        assert_eq!(retrieved.content_split, vec!["Test", "message"]);
        assert_eq!(retrieved.mood, Some("happy".to_string()));
        assert_eq!(retrieved.time, 12345);
        assert_eq!(retrieved.image_path, Some("/path/to/image.jpg".to_string()));
        assert_eq!(retrieved.message_type, "proactive_message");
    }
}
