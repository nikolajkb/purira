use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use chrono::{DateTime, Utc};

/// Trait for Graphiti client abstraction to enable testing
/// All Graphiti API interactions can be mocked by implementing this trait
#[async_trait]
pub trait GraphitiClient: Send + Sync {
    /// Add an episode to the knowledge graph
    async fn add_episode(
        &self,
        name: String,
        content: String,
        source_description: String,
        group_id: String,
    ) -> Result<(), String>;

    /// Search the knowledge graph for relevant context
    /// Returns (facts vector, facts joined as string)
    async fn search(
        &self,
        query: String,
        num_results: usize,
        group_id: String,
    ) -> Result<(Vec<String>, String), String>;

    /// Check if Graphiti service is healthy
    async fn health_check(&self) -> bool;
}

#[derive(Clone)]
pub struct RealGraphitiClient {
    http_client: Client,
    base_url: String,
}

impl RealGraphitiClient {
    pub fn new(base_url: String) -> Self {
        Self {
            http_client: Client::new(),
            base_url,
        }
    }
}

#[async_trait]
impl GraphitiClient for RealGraphitiClient {
    /// Add an episode to the knowledge graph
    async fn add_episode(
        &self,
        name: String,
        content: String,
        source_description: String,
        group_id: String,
    ) -> Result<(), String> {
        let url = format!("{}/add_episode", self.base_url);

        let request = AddEpisodeRequest {
            name,
            content,
            source_description: source_description,
            reference_time: Utc::now(),
            group_id,
        };

        let response = self.http_client
            .post(&url)
            .json(&request)
            .send()
            .await
            .map_err(|e| format!("Failed to send episode to Graphiti: {}", e))?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_else(|_| "Unknown error".to_string());
            return Err(format!("Graphiti returned error: {}", error_text));
        }

        Ok(())
    }

    /// Search the knowledge graph for relevant context
    async fn search(
        &self,
        query: String,
        num_results: usize,
        group_id: String,
    ) -> Result<(Vec<String>,String), String> {
        let url = format!("{}/search", self.base_url);

        let request = SearchRequest {
            query,
            num_results,
            group_id,
        };

        let response = self.http_client
            .post(&url)
            .json(&request)
            .send()
            .await
            .map_err(|e| format!("Failed to search Graphiti: {}", e))?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_else(|_| "Unknown error".to_string());
            return Err(format!("Graphiti search error: {}", error_text));
        }

        let search_response = response.json::<SearchResponse>()
            .await
            .map_err(|e| format!("Failed to parse Graphiti response: {}", e))?;

        // Format facts into a numbered list
        let fact_lines: Vec<String> = search_response.facts
            .iter()
            .enumerate()
            .map(|(i, fact)| format!("{}. {}", i + 1, fact))
            .collect();

        let facts_joined = fact_lines.join("\n");

        Ok((search_response.facts, facts_joined))
    }

    /// Check if Graphiti service is healthy
    async fn health_check(&self) -> bool {
        let url = format!("{}/health", self.base_url);

        match self.http_client.get(&url).send().await {
            Ok(response) => response.status().is_success(),
            Err(_) => false,
        }
    }
}

#[derive(Debug, Serialize)]
struct AddEpisodeRequest {
    name: String,
    content: String,
    source_description: String,
    reference_time: DateTime<Utc>,
    group_id: String,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct AddEpisodeResponse {
    status: String,
    episode_name: String,
    timestamp: String,
}

#[derive(Debug, Serialize)]
struct SearchRequest {
    query: String,
    num_results: usize,
    group_id: String,
}

#[derive(Debug, Deserialize)]
pub struct SearchResponse {
    pub facts: Vec<String>, // facts is a list of information contained in relevant edges of the graph
}







#[cfg(test)]
pub mod tests {
    use super::*;
    use mockito::Server;

    #[derive(Clone)]
    pub struct MockGraphitiClient {
        should_fail: bool,
        search_result: Vec<String>
    }

    impl MockGraphitiClient {
        pub fn new(should_fail: bool, search_result: Vec<String>) -> Self {
            Self {
                should_fail,
                search_result
            }
        }
    }

    #[async_trait]
    impl GraphitiClient for MockGraphitiClient {
        /// Add an episode to the knowledge graph
        async fn add_episode(
            &self,
            _name: String,
            _content: String,
            _source_description: String,
            _group_id: String,
        ) -> Result<(), String> {
            if self.should_fail {
                return Err(format!("Graphiti returned error"));
            } else {
                Ok(())
            }
        }

        /// Search the knowledge graph for relevant context
        async fn search(
            &self,
            _query: String,
            _num_results: usize,
            _group_id: String,
        ) -> Result<(Vec<String>,String), String> {
            if self.should_fail {
                return Err(format!("Graphiti returned error"));
            } else {
                let facts_joined = self.search_result.join("\n");
                Ok((self.search_result.clone(), facts_joined))
            }
        }

        /// Check if Graphiti service is healthy
        async fn health_check(&self) -> bool {
            !self.should_fail
        }
    }

    #[tokio::test]
    async fn test_health_check_success() {
        let mut server = Server::new_async().await;
        let mock = server.mock("GET", "/health")
            .with_status(200)
            .create_async()
            .await;

        let client = RealGraphitiClient::new(server.url());
        let result = client.health_check().await;

        mock.assert_async().await;
        assert!(result);
    }

    #[tokio::test]
    async fn test_health_check_failure() {
        let mut server = Server::new_async().await;
        let mock = server.mock("GET", "/health")
            .with_status(503)
            .create_async()
            .await;

        let client = RealGraphitiClient::new(server.url());
        let result = client.health_check().await;

        mock.assert_async().await;
        assert!(!result);
    }

    #[tokio::test]
    async fn test_search_success() {
        let mut server = Server::new_async().await;
        let response_body = r#"{"facts": ["fact1", "fact2", "fact3"]}"#;

        let mock = server.mock("POST", "/search")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(response_body)
            .create_async()
            .await;

        let client = RealGraphitiClient::new(server.url());
        let result = client.search(
            "test query".to_string(),
            5,
            "test-group".to_string()
        ).await;

        mock.assert_async().await;
        assert!(result.is_ok());

        let (facts, facts_joined) = result.unwrap();
        assert_eq!(facts.len(), 3);
        assert_eq!(facts[0], "fact1");
        assert_eq!(facts[1], "fact2");
        assert_eq!(facts[2], "fact3");

        // Check numbered format
        assert!(facts_joined.contains("1. fact1"));
        assert!(facts_joined.contains("2. fact2"));
        assert!(facts_joined.contains("3. fact3"));
    }

    #[tokio::test]
    async fn test_search_empty_results() {
        let mut server = Server::new_async().await;
        let response_body = r#"{"facts": []}"#;

        let mock = server.mock("POST", "/search")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(response_body)
            .create_async()
            .await;

        let client = RealGraphitiClient::new(server.url());
        let result = client.search(
            "test query".to_string(),
            5,
            "test-group".to_string()
        ).await;

        mock.assert_async().await;
        assert!(result.is_ok());

        let (facts, facts_joined) = result.unwrap();
        assert_eq!(facts.len(), 0);
        assert_eq!(facts_joined, "");
    }

    #[tokio::test]
    async fn test_search_error_response() {
        let mut server = Server::new_async().await;
        let mock = server.mock("POST", "/search")
            .with_status(500)
            .with_body("Internal server error")
            .create_async()
            .await;

        let client = RealGraphitiClient::new(server.url());
        let result = client.search(
            "test query".to_string(),
            5,
            "test-group".to_string()
        ).await;

        mock.assert_async().await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Graphiti search error"));
    }

    #[tokio::test]
    async fn test_add_episode_success() {
        let mut server = Server::new_async().await;
        let response_body = r#"{"status": "success", "episode_name": "test", "timestamp": "2024-01-01"}"#;

        let mock = server.mock("POST", "/add_episode")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(response_body)
            .create_async()
            .await;

        let client = RealGraphitiClient::new(server.url());
        let result = client.add_episode(
            "test episode".to_string(),
            "episode content".to_string(),
            "test source".to_string(),
            "test-group".to_string()
        ).await;

        mock.assert_async().await;
        assert!(result.is_ok());
    }
}
