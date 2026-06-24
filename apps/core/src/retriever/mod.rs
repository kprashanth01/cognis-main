pub mod searxng;

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Passage {
    pub id: usize,
    pub url: String,
    pub title: String,
    pub text: String,
    pub domain: String,
    pub score: f32,
}

/// Fast path: SearXNG snippets only, no scraping. <2s typical.
pub async fn search_snippets(
    http: &reqwest::Client,
    config: &crate::Config,
    query: &str,
) -> anyhow::Result<Vec<Passage>> {
    let t0 = Instant::now();
    tracing::info!("search_snippets: q={query:?}");

    // 50 sources — synth gets all of them in context
    let results = tokio::time::timeout(
        Duration::from_secs(10),
        searxng::search(http, &config.searxng_url, query, 50),
    )
    .await
    .map_err(|_| anyhow::anyhow!("SearXNG timed out after 10s"))??;

    tracing::info!(
        "search_snippets: SearXNG returned {} results in {}ms",
        results.len(),
        t0.elapsed().as_millis()
    );

    let passages: Vec<Passage> = results
        .into_iter()
        .enumerate()
        .map(|(i, r)| Passage {
            id: i + 1,
            domain: extract_domain(&r.url),
            url: r.url,
            title: r.title,
            text: r.content,
            score: 1.0,
        })
        .collect();

    Ok(passages)
}

/// Try to upgrade snippet text to full-page text via ML sidecar.
/// Bounded by `budget` (e.g. 5s). Whatever finishes in time is used.
pub async fn enrich_with_scrape(
    http: &reqwest::Client,
    ml_url: &str,
    passages: &mut [Passage],
    budget: Duration,
) {
    if ml_url.is_empty() || passages.is_empty() {
        return;
    }
    let deadline = tokio::time::Instant::now() + budget;
    let mut handles = Vec::with_capacity(passages.len());

    for p in passages.iter() {
        let http = http.clone();
        let ml_url = ml_url.to_string();
        let url = p.url.clone();
        handles.push(tokio::spawn(async move {
            scrape_via_ml(&http, &ml_url, &url).await
        }));
    }

    for (i, h) in handles.into_iter().enumerate() {
        match tokio::time::timeout_at(deadline, h).await {
            Ok(Ok(Some(text))) if text.len() > passages[i].text.len() => {
                tracing::debug!(
                    "enrich: replaced snippet ({} chars) with scrape ({} chars) for {}",
                    passages[i].text.len(),
                    text.len(),
                    passages[i].url
                );
                passages[i].text = text;
            }
            _ => {}
        }
    }
}

pub async fn scrape_via_ml(http: &reqwest::Client, ml_url: &str, url: &str) -> Option<String> {
    #[derive(serde::Serialize)]
    struct Req<'a> {
        url: &'a str,
        timeout: u32,
        render_js: bool,
    }
    #[derive(serde::Deserialize)]
    struct Resp {
        text: String,
        #[serde(default)]
        status: String,
    }

    // YouTube — skip HTML scrape, fetch transcript instead.
    if let Some(text) = youtube_transcript(http, ml_url, url).await {
        return Some(text);
    }

    let tier1: Option<Resp> = http
        .post(format!("{}/scrape", ml_url))
        .json(&Req { url, timeout: 9, render_js: false })
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json::<Resp>()
        .await
        .ok();

    if let Some(r) = tier1 {
        if r.text.len() > 600 {
            return Some(r.text);
        }
        // Tier 1 too short or failed — retry with browser tiers.
        tracing::debug!("scrape_via_ml: tier1 yielded {} chars, escalating browser fallback for {}", r.text.len(), url);
    }

    let tier2: Resp = http
        .post(format!("{}/scrape", ml_url))
        .json(&Req { url, timeout: 18, render_js: true })
        .timeout(Duration::from_secs(22))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json::<Resp>()
        .await
        .ok()?;
    if tier2.status == "ok" && tier2.text.len() > 150 {
        Some(tier2.text)
    } else {
        None
    }
}

/// Fetch YouTube transcript via ML sidecar `/youtube/transcript`.
/// Returns formatted text like: `[mm:ss] line\n...`
async fn youtube_transcript(http: &reqwest::Client, ml_url: &str, url: &str) -> Option<String> {
    if !is_youtube_url(url) {
        return None;
    }
    #[derive(serde::Serialize)]
    struct Req<'a> {
        url: &'a str,
    }
    #[derive(serde::Deserialize)]
    struct Resp {
        text: String,
    }
    http.post(format!("{}/youtube/transcript", ml_url))
        .json(&Req { url })
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json::<Resp>()
        .await
        .ok()
        .filter(|r| r.text.len() > 200)
        .map(|r| r.text)
}

fn is_youtube_url(url: &str) -> bool {
    let u = url.to_lowercase();
    u.contains("youtube.com/watch") || u.contains("youtu.be/") || u.contains("youtube.com/shorts/")
}

pub async fn scrape_cached(
    http: &reqwest::Client,
    db: Option<PgPool>,
    ml_url: &str,
    url: &str,
    title: &str,
) -> Option<String> {
    if let Some(pool) = db.as_ref() {
        if let Some(text) = cached_document(pool, url).await {
            tracing::debug!("document cache hit: {url}");
            return Some(text);
        }
    }

    let text = scrape_via_ml(http, ml_url, url).await?;
    if let Some(pool) = db.as_ref() {
        if let Err(e) = upsert_document(pool, url, title, &text).await {
            tracing::warn!("document cache upsert failed for {url}: {e}");
        }
    }
    Some(text)
}

pub async fn recall_cached_passages(
    db: &PgPool,
    query: &str,
    start_id: usize,
    limit: i64,
) -> anyhow::Result<Vec<Passage>> {
    use sqlx::Row;
    let words = query_terms(query);
    if words.is_empty() {
        return Ok(vec![]);
    }

    let mut sql = String::from(
        "SELECT url, title, content_md FROM documents WHERE content_md IS NOT NULL AND (",
    );
    for i in 0..words.len() {
        if i > 0 {
            sql.push_str(" OR ");
        }
        sql.push_str(&format!("content_md ILIKE ${}", i + 1));
    }
    sql.push_str(") ORDER BY fetched_at DESC LIMIT $");
    sql.push_str(&(words.len() + 1).to_string());

    let mut q = sqlx::query(&sql);
    for word in &words {
        q = q.bind(format!("%{word}%"));
    }
    q = q.bind(limit);

    let rows = q.fetch_all(db).await?;
    Ok(rows
        .into_iter()
        .enumerate()
        .map(|(idx, r)| {
            let url = r
                .try_get::<Option<String>, _>("url")
                .ok()
                .flatten()
                .unwrap_or_default();
            let title = r
                .try_get::<Option<String>, _>("title")
                .ok()
                .flatten()
                .unwrap_or_else(|| url.clone());
            let text = r
                .try_get::<Option<String>, _>("content_md")
                .ok()
                .flatten()
                .unwrap_or_default();
            Passage {
                id: start_id + idx,
                domain: extract_domain(&url),
                url,
                title,
                text,
                score: 0.75,
            }
        })
        .collect())
}

async fn cached_document(db: &PgPool, url: &str) -> Option<String> {
    sqlx::query_scalar::<_, String>(
        "SELECT content_md FROM documents WHERE hash = $1 AND content_md IS NOT NULL LIMIT 1",
    )
    .bind(document_hash(url))
    .fetch_optional(db)
    .await
    .ok()
    .flatten()
    .filter(|text| text.len() > 150)
}

async fn upsert_document(db: &PgPool, url: &str, title: &str, text: &str) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO documents (hash, url, title, content_md, chunks_count, fetched_at)
         VALUES ($1, $2, $3, $4, $5, NOW())
         ON CONFLICT (hash) DO UPDATE
         SET url = EXCLUDED.url,
             title = EXCLUDED.title,
             content_md = EXCLUDED.content_md,
             chunks_count = EXCLUDED.chunks_count,
             fetched_at = NOW()",
    )
    .bind(document_hash(url))
    .bind(url)
    .bind(title)
    .bind(text)
    .bind(chunk_count(text) as i32)
    .execute(db)
    .await?;
    Ok(())
}

fn document_hash(url: &str) -> String {
    let mut hasher = DefaultHasher::new();
    normalize_url_for_cache(url).hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn normalize_url_for_cache(url: &str) -> String {
    url.trim()
        .split('#')
        .next()
        .unwrap_or(url)
        .trim_end_matches('/')
        .to_lowercase()
}

fn chunk_count(text: &str) -> usize {
    (text.split_whitespace().count().max(1) + 599) / 600
}

fn query_terms(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 3)
        .filter(|w| {
            !matches!(
                *w,
                "what" | "which" | "when" | "where" | "about" | "with" | "from" | "does"
            )
        })
        .take(6)
        .map(str::to_string)
        .collect()
}

fn extract_domain(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| {
            u.host_str()
                .map(|h| h.trim_start_matches("www.").to_string())
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_hash_normalizes_fragments_and_slashes() {
        assert_eq!(
            document_hash("https://Example.com/Page/#section"),
            document_hash("https://example.com/page")
        );
    }

    #[test]
    fn chunk_count_uses_rough_600_word_chunks() {
        let text = (0..1201).map(|_| "word").collect::<Vec<_>>().join(" ");
        assert_eq!(chunk_count(&text), 3);
    }

    #[test]
    fn query_terms_drop_short_stop_words() {
        assert_eq!(
            query_terms("what about Shubman Gill IPL Orange Cap"),
            vec!["shubman", "gill", "orange"]
        );
    }
}

// Back-compat for tests/code that still call retrieve()
pub async fn retrieve(
    http: &reqwest::Client,
    config: &crate::Config,
    query: &str,
) -> anyhow::Result<Vec<Passage>> {
    search_snippets(http, config, query).await
}
