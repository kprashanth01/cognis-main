use qdrant_client::Qdrant;
use serde::Deserialize;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

pub fn connect(url: &str, api_key: &str) -> anyhow::Result<Qdrant> {
    let mut builder = Qdrant::from_url(url);
    if !api_key.is_empty() {
        builder = builder.api_key(api_key);
    }
    Ok(builder.build()?)
}

#[derive(Debug, Clone)]
pub struct WebChunk<'a> {
    pub url: &'a str,
    pub title: &'a str,
    pub text: &'a str,
    pub domain: &'a str,
    pub rank: usize,
}

#[derive(Debug, Deserialize)]
struct EmbedResponse {
    #[serde(default)]
    embeddings: Vec<Vec<f32>>,
    #[serde(default)]
    embedding: Vec<f32>,
}

pub async fn index_web_chunks(
    http: &reqwest::Client,
    ollama_url: &str,
    embed_model: &str,
    qdrant_url: &str,
    qdrant_api_key: &str,
    chunks: &[WebChunk<'_>],
) -> anyhow::Result<usize> {
    let mut indexed = 0;
    for chunk in chunks.iter().filter(|c| c.text.len() > 150).take(8) {
        let vector = embed_text(http, ollama_url, embed_model, chunk.text).await?;
        if vector.is_empty() {
            continue;
        }
        ensure_collection(http, qdrant_url, qdrant_api_key, vector.len()).await?;
        upsert_chunk(http, qdrant_url, qdrant_api_key, chunk, vector).await?;
        indexed += 1;
    }
    Ok(indexed)
}

async fn embed_text(
    http: &reqwest::Client,
    ollama_url: &str,
    model: &str,
    text: &str,
) -> anyhow::Result<Vec<f32>> {
    let input: String = text.chars().take(1800).collect();
    let resp = http
        .post(format!("{}/api/embed", ollama_url.trim_end_matches('/')))
        .json(&serde_json::json!({ "model": model, "input": input }))
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await?
        .error_for_status()?
        .json::<EmbedResponse>()
        .await?;

    Ok(resp
        .embeddings
        .into_iter()
        .next()
        .filter(|v| !v.is_empty())
        .unwrap_or(resp.embedding))
}

async fn ensure_collection(
    http: &reqwest::Client,
    qdrant_url: &str,
    api_key: &str,
    size: usize,
) -> anyhow::Result<()> {
    let mut req = http.put(format!(
        "{}/collections/web_chunks",
        qdrant_url.trim_end_matches('/')
    ));
    if !api_key.is_empty() {
        req = req.header("api-key", api_key);
    }
    let resp = req
        .json(&serde_json::json!({
            "vectors": { "size": size, "distance": "Cosine" }
        }))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await?;

    if resp.status().is_success() || resp.status().as_u16() == 409 {
        Ok(())
    } else {
        anyhow::bail!("Qdrant create collection {}", resp.status())
    }
}

#[derive(Debug, Clone)]
pub struct VectorHit {
    pub url: String,
    pub title: String,
    pub text: String,
    pub domain: String,
    pub score: f32,
}

#[derive(Deserialize)]
struct SearchResp {
    #[serde(default)]
    result: Vec<SearchPoint>,
}

#[derive(Deserialize)]
struct SearchPoint {
    #[serde(default)]
    score: f32,
    #[serde(default)]
    payload: serde_json::Value,
}

/// Vector-search the `web_chunks` collection. Returns top-k hits scored by cosine.
/// Returns empty vec on any failure (collection missing, qdrant down, embed fails).
pub async fn recall_web_chunks(
    http: &reqwest::Client,
    ollama_url: &str,
    embed_model: &str,
    qdrant_url: &str,
    qdrant_api_key: &str,
    query: &str,
    limit: usize,
) -> Vec<VectorHit> {
    let vector = match embed_text(http, ollama_url, embed_model, query).await {
        Ok(v) if !v.is_empty() => v,
        Ok(_) => return vec![],
        Err(e) => {
            tracing::debug!("qdrant recall: embed failed: {e}");
            return vec![];
        }
    };

    let mut req = http.post(format!(
        "{}/collections/web_chunks/points/search",
        qdrant_url.trim_end_matches('/')
    ));
    if !qdrant_api_key.is_empty() {
        req = req.header("api-key", qdrant_api_key);
    }
    let resp = match req
        .json(&serde_json::json!({
            "vector": vector,
            "limit": limit,
            "with_payload": true,
        }))
        .timeout(std::time::Duration::from_secs(4))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::debug!("qdrant search request failed: {e}");
            return vec![];
        }
    };
    if !resp.status().is_success() {
        tracing::debug!("qdrant search status: {}", resp.status());
        return vec![];
    }
    let parsed = match resp.json::<SearchResp>().await {
        Ok(p) => p,
        Err(e) => {
            tracing::debug!("qdrant search parse failed: {e}");
            return vec![];
        }
    };
    parsed
        .result
        .into_iter()
        .filter_map(|p| {
            let url = p.payload.get("url")?.as_str()?.to_string();
            let title = p.payload.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let text = p.payload.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let domain = p.payload.get("domain").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if text.len() < 80 { return None; }
            Some(VectorHit { url, title, text, domain, score: p.score })
        })
        .collect()
}

async fn upsert_chunk(
    http: &reqwest::Client,
    qdrant_url: &str,
    api_key: &str,
    chunk: &WebChunk<'_>,
    vector: Vec<f32>,
) -> anyhow::Result<()> {
    let mut req = http.put(format!(
        "{}/collections/web_chunks/points?wait=false",
        qdrant_url.trim_end_matches('/')
    ));
    if !api_key.is_empty() {
        req = req.header("api-key", api_key);
    }
    let id = point_id(chunk.url, chunk.rank);
    let resp = req
        .json(&serde_json::json!({
            "points": [{
                "id": id,
                "vector": vector,
                "payload": {
                    "url": chunk.url,
                    "title": chunk.title,
                    "text": chunk.text.chars().take(2000).collect::<String>(),
                    "domain": chunk.domain,
                    "rank": chunk.rank,
                }
            }]
        }))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await?;

    if resp.status().is_success() {
        Ok(())
    } else {
        anyhow::bail!("Qdrant upsert {}", resp.status())
    }
}

fn point_id(url: &str, rank: usize) -> u64 {
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    rank.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_id_is_stable_for_same_url_and_rank() {
        assert_eq!(
            point_id("https://example.com/a", 1),
            point_id("https://example.com/a", 1)
        );
        assert_ne!(
            point_id("https://example.com/a", 1),
            point_id("https://example.com/a", 2)
        );
    }
}
