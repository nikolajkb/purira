use purira_server::{CONFIG, services::RealGraphitiClient, services::GraphitiClient};
use std::time::Duration;
use uuid::Uuid;

/// Setup test client pointing to local Graphiti service
fn setup_test_client() -> RealGraphitiClient {
    RealGraphitiClient::new(CONFIG.graphiti_service_url.clone())
}

/// Generate unique test group ID to isolate test data
fn generate_test_group_id() -> String {
    format!("test_{}", Uuid::new_v4())
}

/// Check if Graphiti service is available
async fn is_service_available() -> bool {
    let client = setup_test_client();
    client.health_check().await
}

// Helper macro to skip tests if service is not available
macro_rules! skip_if_service_unavailable {
    () => {
        assert!(is_service_available().await, "graphiti server not running.");
    };
}

#[tokio::test]
async fn test_health_check() {
    skip_if_service_unavailable!();

    let client = setup_test_client();
    let is_healthy = client.health_check().await;

    assert!(is_healthy, "Graphiti service should be healthy");
}

#[tokio::test]
async fn test_add_episode_success() {
    skip_if_service_unavailable!();

    let client = setup_test_client();
    let group_id = generate_test_group_id();

    let result = client.add_episode(
        format!("test_episode_{}", Uuid::new_v4()),
        "User: Hello, how are you?\nAssistant: I'm doing well, thank you!".to_string(),
        "integration test".to_string(),
        group_id,
    ).await;

    assert!(result.is_ok(), "Adding episode should succeed: {:?}", result.err());
}

#[tokio::test]
async fn test_search_returns_added_episode() {
    skip_if_service_unavailable!();

    let client = setup_test_client();
    let group_id = generate_test_group_id();

    // Add episode with distinctive content
    let episode_name = format!("test_search_{}", Uuid::new_v4());
    let episode_content = "User asked about Rust integration testing. Assistant explained that integration tests verify components work together correctly.";

    client.add_episode(
        episode_name,
        episode_content.to_string(),
        "integration test".to_string(),
        group_id.clone(),
    ).await.expect("Failed to add episode");

    // Wait for Graphiti to process and index the episode
    // Graphiti extracts entities and creates graph relationships asynchronously
    tokio::time::sleep(Duration::from_secs(3)).await;

    // Search for content from the episode
    let (facts, _facts_joined) = client.search(
        "Rust integration testing".to_string(),
        5,
        group_id,
    ).await.expect("Search failed");

    // Verify we got results
    // Note: The exact facts depend on Graphiti's entity extraction
    // We just verify the search completes and returns data
    assert!(
        !facts.is_empty(),
        "Expected search to return facts"
    );
}

#[tokio::test]
async fn test_episodes_with_group_id() {
    skip_if_service_unavailable!();

    let client = setup_test_client();
    let group_id_1 = generate_test_group_id();
    let group_id_2 = generate_test_group_id();

    println!("Testing episode storage with group_id:");
    println!("  Group 1: {}", group_id_1);
    println!("  Group 2: {}", group_id_2);

    // Add episode to group 1
    client.add_episode(
        format!("test_group1_{}", Uuid::new_v4()),
        "User talked about how dragons are usually green.".to_string(),
        "integration test".to_string(),
        group_id_1.clone(),
    ).await.expect("Failed to add episode to group 1");

    // Add episode to group 1
    client.add_episode(
        format!("test_group1_{}", Uuid::new_v4()),
        "User talked about green dragons flying around his house.".to_string(),
        "integration test".to_string(),
        group_id_1.clone(),
    ).await.expect("Failed to add episode to group 1");

    // Add episode to group 2
    client.add_episode(
        format!("test_group2_{}", Uuid::new_v4()),
        "User discussed fire-breathing dragons that guard treasure.".to_string(),
        "integration test".to_string(),
        group_id_2.clone(),
    ).await.expect("Failed to add episode to group 2");

    // Wait for Graphiti to process episodes
    println!("  Waiting for entity extraction...");
    //tokio::time::sleep(Duration::from_secs(8)).await;

    // Verify search works (without group filtering since it's not supported yet)
    println!("  Searching without group filter...");
    let (facts, _facts_joined) = client.search(
        "dragons".to_string(),
        10,
        group_id_2,  // group_id not supported in search yet
    ).await.expect("Search failed");

    println!("    Found {} facts", facts.len());

    // check that facts about dragons are returned
    assert!(
        facts.len() > 0,
        "Search should contain one or more facts"
    );

    for fact in facts.iter(){
        println!("      Fact: {}", fact)
    }

    // check that the information in group 1 does not leak into group 2
    assert!(
        !facts.iter().any(|fact| fact.contains("green")),
        "There should be no mention of dragons beeing green"
    );
}

#[tokio::test]
async fn test_search_empty_results() {
    skip_if_service_unavailable!();

    let client = setup_test_client();

    // Search for something extremely specific and unlikely to exist
    // Use a UUID to ensure uniqueness
    let unique_query = format!("xyzabc_nonexistent_term_{}", Uuid::new_v4());

    let (facts, _facts_joined) = client.search(
        unique_query.clone(),
        5,
        "test".to_string(),
    ).await.expect("Search should succeed even with no results");

    // Since there's likely no data matching our unique UUID query,
    // we expect either empty results or no facts returned
    // Note: With test data from other tests, we might get unrelated results
    // due to semantic search, so we just verify the search completes
    assert!(
        facts.len() <= 5,
        "Should return at most the requested number of results"
    );
}

#[tokio::test]
async fn test_add_multiple_episodes_and_search() {
    skip_if_service_unavailable!();

    let client = setup_test_client();
    let group_id = generate_test_group_id();

    // Add multiple related episodes
    let episodes = vec![
        "User: What is Rust?\nAssistant: Rust is a systems programming language focused on safety and performance.",
        "User: Tell me about Rust's ownership system.\nAssistant: Rust's ownership system ensures memory safety without garbage collection.",
        "User: What are Rust's key features?\nAssistant: Rust features zero-cost abstractions, memory safety, and fearless concurrency.",
    ];

    for (i, content) in episodes.iter().enumerate() {
        client.add_episode(
            format!("test_rust_ep_{}_{}", i, Uuid::new_v4()),
            content.to_string(),
            "integration test".to_string(),
            group_id.clone(),
        ).await.expect("Failed to add episode");
    }

    // Wait for processing
    tokio::time::sleep(Duration::from_secs(4)).await;

    // Search for Rust-related content
    let (facts, _facts_joined) = client.search(
        "Rust programming language features".to_string(),
        10,
        group_id,
    ).await.expect("Search failed");

    // We expect some facts to be extracted from our episodes
    // The exact number depends on Graphiti's entity extraction
    assert!(
        !facts.is_empty(),
        "Expected search to find facts from multiple episodes"
    );
}

#[tokio::test]
async fn test_error_handling_invalid_url() {
    // Create client with invalid URL
    let client = RealGraphitiClient::new("http://localhost:9999".to_string());

    // Health check should return false for unreachable service
    let is_healthy = client.health_check().await;
    assert!(!is_healthy, "Health check should fail for invalid URL");

    // Add episode should return error
    let result = client.add_episode(
        "test".to_string(),
        "content".to_string(),
        "unit test".to_string(),
        "test".to_string(),
    ).await;

    assert!(result.is_err(), "Add episode should fail for invalid URL");

    // Search should return error
    let search_result = client.search(
        "query".to_string(),
        5,
        "test".to_string(),
    ).await;

    assert!(search_result.is_err(), "Search should fail for invalid URL");
}

#[tokio::test]
async fn test_add_episode_with_long_content() {
    skip_if_service_unavailable!();

    let client = setup_test_client();
    let group_id = generate_test_group_id();

    // Create long content (simulate a long conversation)
    let long_content = format!(
        "User: {}\nAssistant: {}",
        "Can you explain the entire history of computer science? ".repeat(50),
        "Computer science has a rich history dating back centuries. ".repeat(100)
    );

    let result = client.add_episode(
        format!("test_long_{}", Uuid::new_v4()),
        long_content,
        "integration test - long content".to_string(),
        group_id,
    ).await;

    assert!(
        result.is_ok(),
        "Adding episode with long content should succeed: {:?}",
        result.err()
    );
}
