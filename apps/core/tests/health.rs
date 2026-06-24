use axum::body::Body;
use axum::http::{Request, StatusCode};
use cognis_core::{build_router, AppState, Config};
use http_body_util::BodyExt;
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

fn test_state() -> AppState {
    AppState {
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap(),
        config: Arc::new(Config {
            searxng_url: "http://localhost:8888".into(),
            ollama_urls: vec!["http://localhost:11434".into()],
            qdrant_url: "http://localhost:6333".into(),
            qdrant_api_key: String::new(),
            database_url: "postgres://test".into(),
            planner_model: "qwen2.5:1.5b".into(),
            synth_model: "qwen2.5:1.5b".into(),
            embed_model: "nomic-embed-text:latest".into(),
            ml_url: "http://localhost:8090".into(),
        }),
        db: None,
    }
}

#[tokio::test]
async fn health_returns_ok() {
    let app = build_router(test_state());

    let res = app
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let body = res.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["status"], "ok");
    assert!(json["version"].is_string());
}

#[tokio::test]
async fn ask_returns_stub_answer() {
    let app = build_router(test_state());

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/ask")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"query":"hello"}"#))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let body = res.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(json["answer"].as_str().unwrap().contains("hello"));
}

#[tokio::test]
async fn ask_stream_emits_valid_sse() {
    let app = build_router(test_state());

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/ask/stream")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"query":"what is rust"}"#))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let ct = res.headers().get("content-type").unwrap().to_str().unwrap();
    assert!(ct.starts_with("text/event-stream"), "content-type: {ct}");

    let body = res.into_body().collect().await.unwrap().to_bytes();
    let text = std::str::from_utf8(&body).unwrap();

    // Must always start with a status event
    assert!(
        text.contains("event: status"),
        "Missing status event. Body:\n{text}"
    );
    // Must always end with done (success or error path both emit done)
    assert!(
        text.contains("event: done"),
        "Missing done event. Body:\n{text}"
    );
    // Must contain at least one data line
    assert!(text.contains("data:"), "No data lines. Body:\n{text}");
}
