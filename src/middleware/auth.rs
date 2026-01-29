use axum::{
    extract::Request,
    http::StatusCode,
    middleware::Next,
    response::Response,
};

pub async fn auth_middleware(
    req: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let auth_header = req
        .headers()
        .get("Authorization")
        .and_then(|h| h.to_str().ok());

    let expected_key = std::env::var("SERVER_API_KEY")
        .unwrap_or_else(|_| "dev-key".to_string());

    match auth_header {
        Some(header) if header.starts_with("Bearer ") => {
            let token = &header[7..];
            if token == expected_key {
                Ok(next.run(req).await)
            } else {
                tracing::warn!("Invalid API key attempted");
                Err(StatusCode::UNAUTHORIZED)
            }
        }
        _ => {
            tracing::warn!("Missing or invalid Authorization header");
            Err(StatusCode::UNAUTHORIZED)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use axum::Router;
    use axum::routing::get;
    use tower::ServiceExt;
    use std::sync::Mutex;
    use once_cell::sync::Lazy;

    // Global mutex to prevent concurrent env var modifications
    static ENV_MUTEX: Lazy<Mutex<()>> = Lazy::new(|| Mutex::new(()));

    async fn test_handler() -> &'static str {
        "OK"
    }

    #[tokio::test]
    async fn test_auth_valid_bearer_token() {
        let _lock = ENV_MUTEX.lock().unwrap();

        std::env::set_var("SERVER_API_KEY", "test-secret-key");

        let app = Router::new()
            .route("/test", get(test_handler))
            .layer(axum::middleware::from_fn(auth_middleware));

        let req = Request::builder()
            .uri("/test")
            .header("Authorization", "Bearer test-secret-key")
            .body(Body::empty())
            .unwrap();

        let response = app.oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        std::env::remove_var("SERVER_API_KEY");
    }

    #[tokio::test]
    async fn test_auth_invalid_token() {
        let _lock = ENV_MUTEX.lock().unwrap();

        std::env::set_var("SERVER_API_KEY", "test-secret-key");

        let app = Router::new()
            .route("/test", get(test_handler))
            .layer(axum::middleware::from_fn(auth_middleware));

        let req = Request::builder()
            .uri("/test")
            .header("Authorization", "Bearer wrong-key")
            .body(Body::empty())
            .unwrap();

        let response = app.oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        std::env::remove_var("SERVER_API_KEY");
    }

    #[tokio::test]
    async fn test_auth_missing_header() {
        let _lock = ENV_MUTEX.lock().unwrap();

        std::env::set_var("SERVER_API_KEY", "test-secret-key");

        let app = Router::new()
            .route("/test", get(test_handler))
            .layer(axum::middleware::from_fn(auth_middleware));

        let req = Request::builder()
            .uri("/test")
            .body(Body::empty())
            .unwrap();

        let response = app.oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        std::env::remove_var("SERVER_API_KEY");
    }

    #[tokio::test]
    async fn test_auth_malformed_header() {
        let _lock = ENV_MUTEX.lock().unwrap();

        std::env::set_var("SERVER_API_KEY", "test-secret-key");

        let app = Router::new()
            .route("/test", get(test_handler))
            .layer(axum::middleware::from_fn(auth_middleware));

        let req = Request::builder()
            .uri("/test")
            .header("Authorization", "test-secret-key")  // Missing "Bearer " prefix
            .body(Body::empty())
            .unwrap();

        let response = app.oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        std::env::remove_var("SERVER_API_KEY");
    }

    #[tokio::test]
    async fn test_auth_wrong_scheme() {
        let _lock = ENV_MUTEX.lock().unwrap();

        std::env::set_var("SERVER_API_KEY", "test-secret-key");

        let app = Router::new()
            .route("/test", get(test_handler))
            .layer(axum::middleware::from_fn(auth_middleware));

        let req = Request::builder()
            .uri("/test")
            .header("Authorization", "Basic test-secret-key")  // Wrong auth scheme
            .body(Body::empty())
            .unwrap();

        let response = app.oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        std::env::remove_var("SERVER_API_KEY");
    }

    #[tokio::test]
    async fn test_auth_fallback_to_dev_key() {
        let _lock = ENV_MUTEX.lock().unwrap();

        // Don't set SERVER_API_KEY, should fall back to "dev-key"
        std::env::remove_var("SERVER_API_KEY");

        let app = Router::new()
            .route("/test", get(test_handler))
            .layer(axum::middleware::from_fn(auth_middleware));

        let req = Request::builder()
            .uri("/test")
            .header("Authorization", "Bearer dev-key")
            .body(Body::empty())
            .unwrap();

        let response = app.oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }
}
