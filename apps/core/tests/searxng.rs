use cognis_core::retriever::searxng;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn searxng_search_parses_results() {
    let server = MockServer::start().await;

    let body = serde_json::json!({
        "results": [
            { "url": "https://a.example", "title": "A", "content": "snippet a", "engine": "google" },
            { "url": "https://b.example", "title": "B", "content": "snippet b", "engine": "bing" },
            { "url": "https://c.example", "title": "C", "content": "snippet c", "engine": "ddg" },
        ]
    });

    Mock::given(method("GET"))
        .and(path("/search"))
        .and(query_param("q", "rust async"))
        .and(query_param("format", "json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(&server)
        .await;

    let http = reqwest::Client::new();
    let results = searxng::search(&http, &server.uri(), "rust async", 2)
        .await
        .expect("search ok");

    assert_eq!(results.len(), 2);
    assert_eq!(results[0].url, "https://a.example");
    assert_eq!(results[0].title, "A");
    assert_eq!(results[1].engine, "bing");
}

#[tokio::test]
async fn searxng_search_handles_empty() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"results": []})))
        .mount(&server)
        .await;

    let http = reqwest::Client::new();
    let results = searxng::search(&http, &server.uri(), "nope", 5)
        .await
        .unwrap();
    assert!(results.is_empty());
}

#[tokio::test]
async fn searxng_search_propagates_5xx() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;

    let http = reqwest::Client::new();
    let result = searxng::search(&http, &server.uri(), "x", 1).await;
    assert!(result.is_err());
}
