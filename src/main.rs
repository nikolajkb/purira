use purira_server::{api, middleware, services, AppState, CONFIG};

use axum::{
    middleware as axum_middleware,
    routing::{get, post},
    Router,
};
use std::sync::Arc;
use tokio::sync::RwLock;
use tower_http::cors::{Any, CorsLayer};
use services::{ChatHistory, GraphitiClient, RealGraphitiClient, RealGptClient, connect_database, create_database, start_background_scheduler};

#[tokio::main]
async fn main() {
    // Initialize tracing
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(tracing::Level::DEBUG.into())
        )
        .init();

    // Initialize global CONFIG (loads environment variables)
    // Access it once to trigger initialization
    let _ = &*CONFIG;

    // Load remaining environment variables
    let openai_key = std::env::var("OPENAI_API_KEY")
        .expect("OPENAI_API_KEY must be set");

    // Create necessary directories
    std::fs::create_dir_all(&CONFIG.data_root)
        .expect("Failed to create data root directory");
    std::fs::create_dir_all(&CONFIG.database_dir)
        .expect("Failed to create database directory");
    std::fs::create_dir_all(&CONFIG.images_dir)
        .expect("Failed to create images directory");

    // Initialize SQLite databases (separate files for compact and full history)
    let compact_db_path = CONFIG.database_dir.join("compact.db");
    let full_db_path = CONFIG.database_dir.join("full.db");

    tracing::info!("Connecting to compact database at: {}", compact_db_path.display());
    let compact_pool = connect_database(&compact_db_path)
        .await
        .expect("Failed to connect to compact database");

    tracing::info!("Connecting to full database at: {}", full_db_path.display());
    let full_pool = connect_database(&full_db_path)
        .await
        .expect("Failed to connect to full database");

    create_database(&compact_pool)
        .await
        .expect("Failed to create compact database");

    create_database(&full_pool)
        .await
        .expect("Failed to create full database");

    tracing::info!("Databases initialized successfully");

    // Initialize GPT client
    let gpt_client = Arc::new(RealGptClient::new(openai_key));

    // Initialize Graphiti client
    let graphiti_base_url = std::env::var("GRAPHITI_SERVICE_URL")
        .unwrap_or_else(|_| "http://localhost:8000".to_string());
    let graphiti_client = Arc::new(RealGraphitiClient::new(graphiti_base_url));

    // Health check Graphiti on startup
    if graphiti_client.health_check().await {
        tracing::info!("Graphiti service connected");
    } else {
        tracing::warn!("Graphiti service not available - memory features disabled");
    }

    // Initialize state (only mutable/injectable dependencies)
    let state = AppState {
        full_history: Arc::new(ChatHistory::new(full_pool)),
        compact_history: Arc::new(ChatHistory::new(compact_pool)),
        gpt_client,
        graphiti_client,
        summarization_in_progress: Arc::new(RwLock::new(false)),
    };

    // Start background action scheduler
    start_background_scheduler(state.clone());

    // Configure CORS
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    // Build router
    let app = Router::new()
        .route("/health", get(health_check))
        .route("/api/message", post(api::send_unified_message))  // Unified endpoint for all message types
        .route("/api/proactive-message", post(api::send_proactive_message))  // Assistant initiates conversation
        .route("/api/proactive-message/should-send", get(api::should_send_proactive_message))  // Check if proactive message should be sent
        .route("/api/history", get(api::get_history))
        .route("/api/summarize", post(api::start_summarization))
        .route("/api/summarize/status", get(api::get_summarization_status))
        .route("/api/background-action/web-search", post(api::trigger_web_search))  // Trigger autonomous web search
        .route("/api/background-action/reminisce", post(api::trigger_reminisce))  // Trigger reminisce on random messages
        .layer(axum_middleware::from_fn(middleware::auth_middleware))
        .layer(cors)
        .with_state(state);

    // Start server
    let port = std::env::var("PORT")
        .unwrap_or_else(|_| "3000".to_string())
        .parse::<u16>()
        .expect("PORT must be a valid number");
    
    let addr = format!("0.0.0.0:{}", port);
    tracing::info!("Server starting on {}", addr);
    
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("Failed to bind to address");
    
    axum::serve(listener, app)
        .await
        .expect("Server failed to start");
}

async fn health_check() -> &'static str {
    "OK"
}
