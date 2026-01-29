use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};
use crate::models::Message;

const MODEL_VERSION: &str = "gpt-5.1";
const RESPONSES_URL: &str = "https://api.openai.com/v1/responses";

/// Trait for GPT client abstraction to enable testing
/// All GPT API interactions can be mocked by implementing this trait
#[async_trait]
pub trait GptClient: Send + Sync {
    /// Send a chat request with conversation history and optional images
    ///
    /// # Arguments
    /// * `system_prompt` - The system prompt to use
    /// * `messages` - Conversation history
    /// * `images` - Optional base64 encoded images
    /// * `user_text` - Optional user text to accompany images (required if images provided)
    /// * `final_developer_message` - Optional developer message to append at the end (for proactive messaging)
    async fn chat(
        &self,
        system_prompt: String,
        messages: &[Message],
        images: Vec<String>,
        user_text: Option<String>,
        final_developer_message: Option<String>,
    ) -> Result<Message, String>;

    /// Generate a description for a single image
    async fn describe_image(&self, base64_data: String) -> Result<String, String>;

    /// Perform a web search on an autonomous topic chosen by the AI
    /// Returns the AI's summary of findings (no URLs or citations)
    /// Uses the provided system prompt and message history for context
    async fn web_search(&self, system_prompt: String, messages: &[Message]) -> Result<String, String>;

    async fn single_prompt(&self, system_prompt: String, prompt: String) -> Result<String,String>;
}

/// Production implementation that calls the OpenAI API
pub struct RealGptClient {
    api_key: String,
}

impl RealGptClient {
    pub fn new(api_key: String) -> Self {
        Self { api_key }
    }

    async fn send_api_request(&self, body: &Value) -> Result<Value, String> {
        let client = reqwest::Client::new();
        let response = client
            .post(RESPONSES_URL)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("content-type", "application/json")
            .json(body)
            .send()
            .await
            .map_err(|e| format!("Request failed: {}", e))?;

        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|e| format!("Failed to read response body: {}", e))?;

        if !status.is_success() {
            tracing::error!("API error: {} - {}", status, text);
            return Err(format!("API error {}: {}", status, text));
        }

        serde_json::from_str(&text).map_err(|e| {
            tracing::error!("Failed to parse response JSON: {}", e);
            format!("Failed to parse response JSON: {}", e)
        })
    }
}


#[async_trait]
impl GptClient for RealGptClient {
    async fn chat(
        &self,
        system_prompt: String,
        messages: &[Message],
        images: Vec<String>,
        user_text: Option<String>,
        final_developer_message: Option<String>,
    ) -> Result<Message, String> {
        let input_items = build_input_messages(messages, system_prompt, images, user_text, final_developer_message);

        let request_body = json!({
            "model": MODEL_VERSION,
            "input": input_items,
            "reasoning": { "effort": "low" },
            "text": { "format": response_schema() }
        });

        tracing::debug!("Sending chat request with {} messages", request_body["input"].as_array().map(|a| a.len()).unwrap_or(0));
        let response_json = self.send_api_request(&request_body).await?;
        let assistant_text = extract_output_payload(&response_json)
            .ok_or_else(|| format!("No content in response: {}", response_json))?;
        tracing::debug!("Raw assistant text: {}", assistant_text);

        let parsed_response: AssistantResponse = serde_json::from_str(assistant_text.trim())
            .map_err(|e| {
                tracing::error!("JSON parse error: {}", e);
                format!("Failed to parse JSON response: {}", e)
            })?;
        tracing::debug!("Parsed response - mood: {}, message count: {}", parsed_response.mood, parsed_response.messages.len());

        Ok(parse_response(parsed_response, assistant_text))
    }

    async fn describe_image(&self, base64_data: String) -> Result<String, String> {
        let mut input_items = Vec::new();

        input_items.push(json!({
            "role": "developer",
            "content": "You are a helpful assistant that provides concise descriptions of images."
        }));

        let image_data = format!("data:image/png;base64,{}", base64_data);
        input_items.push(json!({
            "role": "user",
            "content": [
                { "type": "input_image", "image_url": image_data },
                { "type": "input_text", "text": "Provide a short description of what's shown in this image." }
            ]
        }));

        let request_body = json!({
            "model": MODEL_VERSION,
            "input": input_items,
            "reasoning": { "effort": "low" }
        });

        tracing::debug!("Sending image description request");
        let response_json = self.send_api_request(&request_body).await?;
        let description = extract_output_payload(&response_json)
            .ok_or_else(|| format!("No content in response: {}", response_json))?;
        tracing::debug!("Image description: {}", description);
        Ok(description.trim().to_string())
    }

    async fn single_prompt(&self, system_prompt: String, prompt: String) -> Result<String,String> {
        let input_items = vec![
            json!({
                "role": "developer",
                "content": system_prompt,
            }),
            json!({
                "role": "user",
                "content": prompt,
            }),
        ];

        let request_body = json!({
            "model": MODEL_VERSION,
            "input": input_items,
            "reasoning": { "effort": "low" }
        });

        let response_json = self.send_api_request(&request_body).await?;
        let summary = extract_output_payload(&response_json)
            .ok_or_else(|| "No content in summarization response".to_string())?;
    
        Ok(summary.trim().to_string())
    }

    async fn web_search(&self, system_prompt: String, messages: &[Message]) -> Result<String, String> {
        let mut input_items: Vec<Value> = Vec::new();

        // System/developer message with personality
        input_items.push(json!({
            "role": "developer",
            "content": system_prompt,
        }));

        // Include message history for context
        for msg in messages {
            input_items.push(json!({
                "role": &msg.role,
                "content": msg.content_raw,
            }));
        }

        // Final user instruction for web search
        let user_prompt = "Research something interesting and creative on the web. \
                          Choose your own topic - be autonomous and creative. \
                          Think of something you're genuinely curious about. \
                          Summarize what you find in a few paragraphs. \
                          Respond with plain text only - no JSON formatting, no URLs or citations.";

        input_items.push(json!({
            "role": "user",
            "content": user_prompt,
        }));

        let request_body = json!({
            "model": MODEL_VERSION,
            "input": input_items,
            "tools": [{"type": "web_search"}],
            "reasoning": { "effort": "low" }
        });

        tracing::info!("Performing autonomous web search with {} messages of context", messages.len());
        let response_json = self.send_api_request(&request_body).await?;
        let search_result = extract_output_payload(&response_json)
            .ok_or_else(|| "No content in web search response".to_string())?;

        tracing::info!("Web search completed successfully");
        tracing::debug!("Search result: {}", search_result);

        Ok(search_result.trim().to_string())
    }
}
// Helper structs and functions

#[derive(Deserialize)]
struct AssistantResponse {
    mood: String,
    messages: Vec<String>,
}

fn response_schema() -> Value {
    json!({
        "type": "json_schema",
        "name": "assistant_response",
        "schema": {
            "type": "object",
            "properties": {
                "messages": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Array of 1-5 short messages. MUST be a different count than your previous response. Vary naturally: 1 message for brief reactions, 2-3 for normal chat, 4-5 when excited or explaining."
                },
                "mood": {
                    "type": "string",
                    "enum": ["normal","angry","excited","offended","pondering","happy","shy","smug","surprised"],
                    "description": "Your current emotional state. Choose the mood that best represents how you feel in this response."
                }
            },
            "required": ["mood", "messages"],
            "additionalProperties": false
        },
        "strict": true
    })
}

fn parse_response(response: AssistantResponse, raw_json: String) -> Message {
    Message::assistant_multiple(
        raw_json,
        response.messages,
        response.mood
    )
}

fn build_input_messages(
    messages: &[Message],
    system_prompt: String,
    images: Vec<String>,
    user_text: Option<String>,
    final_developer_message: Option<String>
) -> Vec<Value> {
    let mut input_items: Vec<Value> = Vec::new();

    // System/developer message
    input_items.push(json!({
        "role": "developer",
        "content": system_prompt,
    }));

    // Chat history - use roles directly as stored
    for msg in messages {
        input_items.push(json!({
            "role": &msg.role,
            "content": msg.content_raw,
        }));
    }

    // Add images if provided (user_text is required when images are present)
    if !images.is_empty() {
        let mut content_parts: Vec<Value> = Vec::new();

        // User text is required when images are provided
        if let Some(text) = user_text {
            content_parts.push(json!({
                "type": "input_text",
                "text": text,
            }));
        }

        for base64 in &images {
            let image_data = format!("data:image/png;base64,{}", base64);
            content_parts.push(json!({
                "type": "input_image",
                "image_url": image_data,
            }));
        }

        input_items.push(json!({
            "role": "user",
            "content": content_parts,
        }));
    }

    // Add final developer message if provided (for proactive messaging)
    if let Some(developer_msg) = final_developer_message {
        input_items.push(json!({
            "role": "developer",
            "content": developer_msg,
        }));
    }

    input_items
}

fn extract_output_payload(response_json: &Value) -> Option<String> {
    let output = response_json.get("output")?.as_array()?;
    for item in output {
        if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }

        if let Some(content_array) = item.get("content").and_then(|c| c.as_array()) {
            if let Some(text) = extract_from_content_array(content_array) {
                return Some(text);
            }
        }

        if let Some(json_schema) = item.get("json_schema") {
            if let Some(content_array) = json_schema.get("content").and_then(|c| c.as_array()) {
                if let Some(text) = extract_from_content_array(content_array) {
                    return Some(text);
                }
            }
        }
    }

    None
}

fn extract_from_content_array(content_array: &[Value]) -> Option<String> {
    for content in content_array {
        if let Some(text) = content.get("text").and_then(|t| t.as_str()) {
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }

        if let Some(json_val) = content
            .get("json")
            .or_else(|| content.get("output_json"))
            .or_else(|| content.get("data"))
        {
            return Some(json_val.to_string());
        }
    }
    None
}
















#[cfg(test)]
pub mod tests {
    use super::*;

    /// Mock GPT client for testing
    /// Can be used by any test module that needs to mock GPT interactions
    pub struct MockGptClient {
        response: String,
        should_fail: bool,
    }

    impl MockGptClient {
        pub fn new(response: &str) -> Self {
            Self {
                response: response.to_string(),
                should_fail: false,
            }
        }

        pub fn new_failing() -> Self {
            Self {
                response: String::new(),
                should_fail: true,
            }
        }
    }

    #[async_trait]
    impl GptClient for MockGptClient {
        async fn chat(
            &self,
            _system_prompt: String,
            _messages: &[Message],
            _images: Vec<String>,
            _user_text: Option<String>,
            _final_developer_message: Option<String>,
        ) -> Result<Message, String> {
            if self.should_fail {
                Err("Mock API error".to_string())
            } else {
                // Return a simple mock message for chat
                Ok(Message::assistant_multiple(
                    self.response.clone(),
                    vec![self.response.clone()],
                    "normal".to_string()
                ))
            }
        }

        async fn describe_image(&self, _base64_data: String) -> Result<String, String> {
            if self.should_fail {
                Err("Mock API error".to_string())
            } else {
                Ok(self.response.clone())
            }
        }

        async fn web_search(&self, _system_prompt: String, _messages: &[Message]) -> Result<String, String> {
            if self.should_fail {
                Err("Mock API error".to_string())
            } else {
                Ok(self.response.clone())
            }
        }

        async fn single_prompt(&self, _system_prompt: String, _prompt: String) -> Result<String, String> {
            if self.should_fail {
                Err("Mock API error".to_string())
            } else {
                Ok(self.response.clone())
            }
        }
    }

    #[test]
    fn test_build_input_messages_basic() {
        let messages = vec![
            Message::user("Hello".to_string()),
            Message::assistant_single("Hi there!".to_string(), "happy".to_string()),
        ];
        let system_prompt = "You are a helpful assistant".to_string();

        let result = build_input_messages(&messages, system_prompt.clone(), vec![], None, None);

        assert_eq!(result.len(), 3); // system + 2 messages
        assert_eq!(result[0]["role"], "developer");
        assert_eq!(result[0]["content"], system_prompt);
        assert_eq!(result[1]["role"], "user");
        assert_eq!(result[2]["role"], "assistant");
    }

    #[test]
    fn test_build_input_messages_with_images() {
        let messages = vec![Message::user("Previous message".to_string())];
        let system_prompt = "System".to_string();
        let images = vec!["base64imagedata".to_string()];
        let user_text = Some("Describe this image".to_string());

        let result = build_input_messages(&messages, system_prompt, images, user_text, None);

        assert_eq!(result.len(), 3); // system + previous message + image message

        // Check the image message structure
        let image_msg = &result[2];
        assert_eq!(image_msg["role"], "user");

        let content = image_msg["content"].as_array().unwrap();
        assert_eq!(content.len(), 2); // text + image
        assert_eq!(content[0]["type"], "input_text");
        assert_eq!(content[1]["type"], "input_image");
        assert!(content[1]["image_url"].as_str().unwrap().contains("data:image/png;base64,"));
    }

    #[test]
    fn test_build_input_messages_with_final_developer_message() {
        let messages = vec![Message::user("Hi".to_string())];
        let system_prompt = "System".to_string();
        let final_dev_msg = Some("Special instruction".to_string());

        let result = build_input_messages(&messages, system_prompt, vec![], None, final_dev_msg);

        assert_eq!(result.len(), 3); // system + user message + final developer
        assert_eq!(result[2]["role"], "developer");
        assert_eq!(result[2]["content"], "Special instruction");
    }

    #[test]
    fn test_parse_response() {
        let assistant_response = AssistantResponse {
            mood: "excited".to_string(),
            messages: vec!["Hello!".to_string(), "How are you?".to_string()],
        };
        let raw_json = r#"{"mood":"excited","messages":["Hello!","How are you?"]}"#.to_string();

        let message = parse_response(assistant_response, raw_json.clone());

        assert_eq!(message.role, "assistant");
        assert_eq!(message.content_raw, raw_json);
        assert_eq!(message.content_split.len(), 2);
        assert_eq!(message.mood, Some("excited".to_string()));
    }

    #[test]
    fn test_extract_output_payload_simple_text() {
        let response = json!({
            "output": [
                {
                    "text": "Response text here"
                }
            ]
        });

        let result = extract_output_payload(&response);
        assert_eq!(result, Some("Response text here".to_string()));
    }

    #[test]
    fn test_extract_output_payload_from_content_array() {
        let response = json!({
            "output": [
                {
                    "content": [
                        {
                            "text": "Content array text"
                        }
                    ]
                }
            ]
        });

        let result = extract_output_payload(&response);
        assert_eq!(result, Some("Content array text".to_string()));
    }

    #[test]
    fn test_extract_output_payload_from_json_schema() {
        let response = json!({
            "output": [
                {
                    "json_schema": {
                        "content": [
                            {
                                "json": {"mood": "happy", "messages": ["Hi"]}
                            }
                        ]
                    }
                }
            ]
        });

        let result = extract_output_payload(&response);
        assert!(result.is_some());
        assert!(result.unwrap().contains("mood"));
    }

    #[test]
    fn test_extract_output_payload_empty_text() {
        let response = json!({
            "output": [
                {
                    "text": ""  // Empty text should be skipped
                },
                {
                    "text": "Valid text"
                }
            ]
        });

        let result = extract_output_payload(&response);
        assert_eq!(result, Some("Valid text".to_string()));
    }

    #[test]
    fn test_extract_from_content_array_with_json() {
        let content = vec![
            json!({"json": {"mood": "normal", "messages": ["Test"]}}),
        ];

        let result = extract_from_content_array(&content);
        assert!(result.is_some());
        let json_str = result.unwrap();
        assert!(json_str.contains("mood"));
    }

    #[test]
    fn test_extract_from_content_array_with_output_json() {
        let content = vec![
            json!({"output_json": {"data": "value"}}),
        ];

        let result = extract_from_content_array(&content);
        assert!(result.is_some());
    }

    #[test]
    fn test_response_schema_structure() {
        let schema = response_schema();

        assert_eq!(schema["type"], "json_schema");
        assert_eq!(schema["name"], "assistant_response");
        assert_eq!(schema["strict"], true);

        let schema_def = &schema["schema"];
        assert_eq!(schema_def["type"], "object");

        // Check required fields
        let required = schema_def["required"].as_array().unwrap();
        assert!(required.contains(&json!("mood")));
        assert!(required.contains(&json!("messages")));
    }
}
