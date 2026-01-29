use serde::{Deserialize, Serialize};

use crate::CONFIG;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Message {
    pub role: String,
    pub content_raw: String,
    pub content_split: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mood: Option<String>,
    pub time: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_path: Option<String>,
    #[serde(default = "default_message_type")]
    pub message_type: String,
}

fn default_message_type() -> String {
    "message".to_string()
}

impl Message {
    pub fn timestamp() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    pub fn user(content: String) -> Self {
        Self {
            role: "user".to_string(),
            content_raw: content.clone(),
            content_split: vec![content],
            mood: None,
            time: Self::timestamp(),
            image_path: None,
            message_type: "message".to_string(),
        }
    }

    pub fn user_with_image(description: String, user_text: String, image_path: String) -> Self {
        // Format full content for AI context in future chats
        // Make it clear the image and text are part of the same message, not sequential
        let content_raw = format!(
            "[user shared an image ({}): {}]",
            description, user_text
        );

        Self {
            role: "user".to_string(),
            content_raw,
            content_split: vec![description, user_text],  // [0] = description, [1] = user text
            mood: None,
            time: Self::timestamp(),
            image_path: Some(image_path),
            message_type: "message".to_string(),
        }
    }

    pub fn assistant_single(content: String, mood: String) -> Self {
        Self {
            role: "assistant".to_string(),
            content_raw: content.clone(),
            content_split: vec![content],
            mood: Some(mood),
            time: Self::timestamp(),
            image_path: None,
            message_type: "message".to_string(),
        }
    }

    pub fn assistant_multiple(content_raw: String, content_split: Vec<String>, mood: String) -> Self {
        Self {
            role: "assistant".to_string(),
            content_raw,
            content_split,
            mood: Some(mood),
            time: Self::timestamp(),
            image_path: None,
            message_type: "message".to_string(),
        }
    }

    pub fn summary(content: String, time: u64) -> Self {
        Self {
            role: "developer".to_string(),
            content_raw: content.clone(),
            content_split: vec![content],
            mood: None,
            time,
            image_path: None,
            message_type: "summary".to_string(),
        }
    }

    pub fn proactive(content_raw: String, content_split: Vec<String>, mood: String) -> Self {
        Self {
            role: "assistant".to_string(),
            content_raw,
            content_split,
            mood: Some(mood),
            time: Self::timestamp(),
            image_path: None,
            message_type: "proactive_message".to_string(),
        }
    }

    pub fn background_action(content: String, time: u64) -> Self { 
        let with_explaination = format!("[This message is a private note made by {} and is not visible to {}. Considering bringing it up in your conversation] {}", CONFIG.assistant_name, CONFIG.user_name, content);
        Self {
            role: "assistant".to_string(),
            content_raw: with_explaination.clone(),
            content_split: vec![with_explaination.clone()],
            mood: None,
            time,
            image_path: None,
            message_type: "background_action".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_user_message() {
        let content = "Hello, world!".to_string();
        let msg = Message::user(content.clone());

        assert_eq!(msg.role, "user");
        assert_eq!(msg.content_raw, content);
        assert_eq!(msg.content_split, vec![content]);
        assert_eq!(msg.mood, None);
        assert_eq!(msg.image_path, None);
        assert_eq!(msg.message_type, "message");
        assert!(msg.time > 0); // Timestamp should be set
    }

    #[test]
    fn test_user_with_image_message() {
        let description = "A beautiful sunset".to_string();
        let user_text = "Look at this!".to_string();
        let image_path = "images/sunset.png".to_string();

        let msg = Message::user_with_image(
            description.clone(),
            user_text.clone(),
            image_path.clone()
        );

        assert_eq!(msg.role, "user");
        assert_eq!(msg.content_raw, "[user shared an image (A beautiful sunset): Look at this!]");
        assert_eq!(msg.content_split, vec![description, user_text]);
        assert_eq!(msg.mood, None);
        assert_eq!(msg.image_path, Some(image_path));
        assert_eq!(msg.message_type, "message");
    }

    #[test]
    fn test_assistant_single_message() {
        let content = "Hello! How can I help?".to_string();
        let mood = "happy".to_string();

        let msg = Message::assistant_single(content.clone(), mood.clone());

        assert_eq!(msg.role, "assistant");
        assert_eq!(msg.content_raw, content);
        assert_eq!(msg.content_split, vec![content]);
        assert_eq!(msg.mood, Some(mood));
        assert_eq!(msg.image_path, None);
        assert_eq!(msg.message_type, "message");
    }

    #[test]
    fn test_assistant_multiple_message() {
        let content_raw = r#"{"mood":"excited","messages":["Hi!","How are you?","I'm great!"]}"#.to_string();
        let content_split = vec![
            "Hi!".to_string(),
            "How are you?".to_string(),
            "I'm great!".to_string(),
        ];
        let mood = "excited".to_string();

        let msg = Message::assistant_multiple(content_raw.clone(), content_split.clone(), mood.clone());

        assert_eq!(msg.role, "assistant");
        assert_eq!(msg.content_raw, content_raw);
        assert_eq!(msg.content_split, content_split);
        assert_eq!(msg.mood, Some(mood));
        assert_eq!(msg.image_path, None);
        assert_eq!(msg.message_type, "message");
    }

    #[test]
    fn test_summary_message() {
        let content = "Summary of previous conversation".to_string();
        let time = 1234567890u64;

        let msg = Message::summary(content.clone(), time);

        assert_eq!(msg.role, "developer");
        assert_eq!(msg.content_raw, content);
        assert_eq!(msg.content_split, vec![content]);
        assert_eq!(msg.mood, None);
        assert_eq!(msg.image_path, None);
        assert_eq!(msg.message_type, "summary");
        assert_eq!(msg.time, time);
    }

    #[test]
    fn test_timestamp_is_valid() {
        let time1 = Message::timestamp();
        std::thread::sleep(std::time::Duration::from_millis(10));
        let time2 = Message::timestamp();

        // Timestamps should be increasing
        assert!(time2 >= time1);

        // Timestamp should be reasonable (after year 2020)
        assert!(time1 > 1577836800); // Jan 1, 2020
    }

    #[test]
    fn test_serialization_deserialization() {
        let original = Message::user("Test message".to_string());

        // Serialize to JSON
        let json = serde_json::to_string(&original).unwrap();

        // Deserialize back
        let deserialized: Message = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.role, original.role);
        assert_eq!(deserialized.content_raw, original.content_raw);
        assert_eq!(deserialized.content_split, original.content_split);
        assert_eq!(deserialized.mood, original.mood);
        assert_eq!(deserialized.time, original.time);
        assert_eq!(deserialized.image_path, original.image_path);
        assert_eq!(deserialized.message_type, original.message_type);
    }
}
