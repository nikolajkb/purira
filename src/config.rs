use once_cell::sync::Lazy;
use std::path::PathBuf;

/// Global application configuration loaded from environment variables
/// This is initialized once at startup and immutable for the application lifetime
pub static CONFIG: Lazy<AppConfig> = Lazy::new(|| {
    // Load environment variables
    dotenv::dotenv().ok();

    let user_name = std::env::var("USER_NAME")
        .unwrap_or_else(|_| "user".to_string());

    let assistant_name = std::env::var("ASSISTANT_NAME")
        .unwrap_or_else(|_| "assistant".to_string());

    let graphiti_service_url = std::env::var("GRAPHITI_SERVICE_URL")
        .unwrap_or_else(|_| "http://localhost:8000".to_string());

    // Load system prompt files
    let personality_path = PathBuf::from("system_personality.txt");
    let response_path = PathBuf::from("system_response.txt");

    let system_prompt_personality = std::fs::read_to_string(&personality_path)
        .unwrap_or_else(|_| {
            eprintln!("Warning: Could not read system_personality.txt");
            String::new()
        })
        .trim()
        .to_string();

    let system_prompt_response = std::fs::read_to_string(&response_path)
        .unwrap_or_else(|_| {
            eprintln!("Warning: Could not read system_response.txt");
            String::new()
        })
        .trim()
        .to_string();

    let system_prompt_full = format!("{}\n\n{}", system_prompt_personality, system_prompt_response);

    let auto_summarize_message_count = 80;
    let proactive_message_interval = 120 * 60; // 2 hours
    let background_action_interval = 10 * 60;

    // Get data root directory from environment or use default
    let data_root = std::env::var("DATA_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("./data"));

    AppConfig {
        user_name,
        assistant_name,
        system_prompt_personality,
        system_prompt_full,
        data_root: data_root.clone(),
        database_dir: data_root.join("database"),
        images_dir: data_root.join("images"),
        graphiti_service_url,
        auto_summarize_message_count,
        proactive_message_interval,
        background_action_interval,
    }
});

/// Immutable application configuration
pub struct AppConfig {
    pub user_name: String,
    pub assistant_name: String,
    pub system_prompt_personality: String,
    pub system_prompt_full: String,
    pub data_root: PathBuf,
    pub database_dir: PathBuf,
    pub images_dir: PathBuf,
    pub graphiti_service_url: String,
    pub auto_summarize_message_count: usize,
    pub proactive_message_interval: u64,
    pub background_action_interval: u64,
}
