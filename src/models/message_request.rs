use serde::Deserialize;

/// Unified request structure for all message types
/// Message type is automatically determined based on presence of images
#[derive(Debug, Deserialize)]
pub struct MessageRequest {
    /// User's text input
    pub text: String,
    /// Optional base64-encoded image data
    /// If present, message is treated as image upload; otherwise as chat
    #[serde(default)]
    pub images: Vec<ImageData>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ImageData {
    /// Base64-encoded image data
    pub data: String,
    /// Original filename (for reference)
    pub filename: String,
}
