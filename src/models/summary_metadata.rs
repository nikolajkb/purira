use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SummarizedGroup {
    pub start_time: u64,
    pub end_time: u64,
    pub message_count: usize,
    pub summary_content: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct SummaryMetadata {
    pub summarized_groups: Vec<SummarizedGroup>,
}

impl SummaryMetadata {
    pub fn load(path: &PathBuf) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::default());
        }

        let json = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read summary metadata: {}", e))?;

        let metadata: Self = serde_json::from_str(&json)
            .map_err(|e| format!("Failed to parse summary metadata: {}", e))?;

        Ok(metadata)
    }

    pub fn save(&self, path: &PathBuf) -> Result<(), String> {
        // Create parent directory if needed
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create summary metadata directory: {}", e))?;
        }

        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize summary metadata: {}", e))?;

        std::fs::write(path, json)
            .map_err(|e| format!("Failed to write summary metadata: {}", e))?;

        Ok(())
    }

    pub fn find_summary(&self, start_time: u64, end_time: u64) -> Option<&SummarizedGroup> {
        self.summarized_groups
            .iter()
            .find(|group| group.start_time == start_time && group.end_time == end_time)
    }

    pub fn add_summary(&mut self, group: SummarizedGroup) {
        // Remove any existing summary for the same time range (if updating)
        self.summarized_groups.retain(|g|
            g.start_time != group.start_time || g.end_time != group.end_time
        );
        self.summarized_groups.push(group);
    }
}
