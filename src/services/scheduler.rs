use crate::{AppState, CONFIG};
use super::background_actions::{perform_web_search, perform_reminisce};
use std::time::Duration;

/// Start the background action scheduler
/// Spawns a tokio task that runs every X hours (configured in CONFIG)
/// Each cycle randomly picks either web_search or reminisce to execute
pub fn start_background_scheduler(state: AppState) {
    let interval = CONFIG.background_action_interval;

    tracing::info!(
        "Starting background action scheduler (interval: {})",
        interval
    );

    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(interval));

        // Skip the first immediate tick
        interval.tick().await;

        loop {
            interval.tick().await;

            // Check if summarization is in progress
            {
                let in_progress = state.summarization_in_progress.read().await;
                if *in_progress {
                    tracing::warn!("Skipping scheduled background action - summarization in progress");
                    continue;
                }
            }

            // Randomly choose which action to perform
            let choose_web_search = rand::random::<bool>();

            if choose_web_search {
                tracing::info!("Scheduled background action: executing web_search");

                match perform_web_search(
                    &state.compact_history,
                    &state.full_history,
                    state.gpt_client.as_ref(),
                ).await {
                    Ok(message) => {
                        tracing::info!(
                            "Scheduled web_search completed successfully (message length: {} chars)",
                            message.content_raw.len()
                        );
                    }
                    Err(e) => {
                        tracing::error!("Scheduled web_search failed: {}", e);
                    }
                }
            } else {
                tracing::info!("Scheduled background action: executing reminisce");

                match perform_reminisce(
                    &state.full_history,
                    &state.compact_history,
                    state.gpt_client.as_ref(),
                ).await {
                    Ok(message) => {
                        tracing::info!(
                            "Scheduled reminisce completed successfully (message length: {} chars)",
                            message.content_raw.len()
                        );
                    }
                    Err(e) => {
                        tracing::error!("Scheduled reminisce failed: {}", e);
                    }
                }
            }
        }
    });

    tracing::info!("Background action scheduler started successfully");
}
