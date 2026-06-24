// Smoke tests against running services. Skipped by default.
// Run with: cargo test --test smoke_external -- --ignored --test-threads=1

#[tokio::test]
#[ignore]
async fn searxng_is_reachable() {
    let url = std::env::var("SEARXNG_URL").unwrap_or_else(|_| "http://localhost:8888".into());
    let resp = reqwest::Client::new()
        .get(format!("{url}/search"))
        .query(&[("q", "rust"), ("format", "json")])
        .send()
        .await
        .expect("searxng unreachable");
    assert!(resp.status().is_success(), "status={}", resp.status());

    let json: serde_json::Value = resp
        .json()
        .await
        .expect("not JSON — enable json format in settings.yml");
    assert!(json["results"].is_array());
}

#[tokio::test]
#[ignore]
async fn qdrant_is_reachable() {
    let url = std::env::var("QDRANT_URL").unwrap_or_else(|_| "http://localhost:6333".into());
    let resp = reqwest::Client::new()
        .get(format!("{url}/healthz"))
        .send()
        .await
        .expect("qdrant unreachable");
    assert!(resp.status().is_success(), "status={}", resp.status());
}

#[tokio::test]
#[ignore]
async fn ollama_is_reachable() {
    let urls = std::env::var("OLLAMA_URLS").unwrap_or_else(|_| "http://localhost:11434".into());
    let url = urls.split(',').next().unwrap().trim();
    let resp = reqwest::Client::new()
        .get(format!("{url}/api/tags"))
        .send()
        .await
        .expect("ollama unreachable");
    assert!(resp.status().is_success(), "status={}", resp.status());
}

#[tokio::test]
#[ignore]
async fn postgres_is_reachable() {
    let url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://cognis:cognis_local@127.0.0.1:5433/cognis".into());
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .expect("postgres unreachable");
    let row: (i32,) = sqlx::query_as("SELECT 1").fetch_one(&pool).await.unwrap();
    assert_eq!(row.0, 1);
}
