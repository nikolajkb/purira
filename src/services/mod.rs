pub mod background_actions;
pub mod database;
pub mod gpt;
pub mod graphiti;
pub mod history;
pub mod prompt;
pub mod scheduler;
pub mod summarizer;

pub use database::{
    connect_database,
    create_database,
    query_messages,
    query_messages_limited,
    count_messages,
    insert_message,
    replace_all_messages,
};
pub use gpt::{GptClient, RealGptClient};
pub use graphiti::{GraphitiClient, RealGraphitiClient};
pub use history::ChatHistory;
pub use prompt::enrich_system_prompt;
pub use history::add_message_both;
pub use scheduler::start_background_scheduler;
pub use summarizer::Summarizer;
pub use summarizer::{run_summarization, run_summarization_nonblocking};
