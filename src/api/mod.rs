pub mod background_actions;
pub mod history;
pub mod message;
pub mod summarize;
pub mod proactive_message;

pub use background_actions::{trigger_web_search, trigger_reminisce};
pub use history::get_history;
pub use message::send_message as send_unified_message;
pub use summarize::{start_summarization, get_summarization_status};
pub use proactive_message::{send_proactive_message, should_send_proactive_message};
