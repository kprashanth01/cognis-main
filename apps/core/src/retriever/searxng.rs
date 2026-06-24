use serde::{Deserialize, Serialize};
use std::time::Duration;

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SearxResult {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub engine: String,
}

#[derive(Debug, Deserialize)]
pub struct SearxResponse {
    #[serde(default)]
    pub results: Vec<SearxResult>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearxImage {
    pub url: String,
    pub title: String,
    pub thumbnail: String,
    pub source: String,
}

#[derive(Debug, Deserialize)]
struct RawImage {
    #[serde(default)]
    url: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    thumbnail_src: String,
    #[serde(default)]
    thumbnail: String,
    #[serde(default)]
    img_src: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    engine: String,
    #[serde(default)]
    img_format: Option<String>,
}

impl RawImage {
    fn best_thumbnail(&self) -> &str {
        if !self.thumbnail_src.is_empty() {
            return &self.thumbnail_src;
        }
        if !self.thumbnail.is_empty() {
            return &self.thumbnail;
        }
        &self.img_src
    }

    fn best_url(&self) -> &str {
        if !self.url.is_empty() {
            return &self.url;
        }
        if !self.img_src.is_empty() {
            return &self.img_src;
        }
        self.best_thumbnail()
    }
}

#[derive(Debug, Deserialize)]
struct SearxImageResponse {
    #[serde(default)]
    results: Vec<RawImage>,
}

/// Search SearXNG for images. Returns up to `limit` thumbnails.
pub async fn search_images(
    http: &reqwest::Client,
    base_url: &str,
    query: &str,
    limit: usize,
) -> anyhow::Result<Vec<SearxImage>> {
    let url = format!("{}/search", base_url.trim_end_matches('/'));

    let resp = http
        .get(&url)
        .query(&[
            ("q", query),
            ("format", "json"),
            ("categories", "images"),
            ("language", "en"),
            ("safesearch", "0"),
        ])
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .header("Accept-Language", "en-US,en;q=0.9")
        .timeout(Duration::from_secs(8))
        .send()
        .await?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        tracing::warn!(
            "SearXNG image search {status}: {}",
            body.chars().take(200).collect::<String>()
        );
        return Ok(vec![]);
    }

    let raw = resp.text().await?;
    if raw.trim().is_empty() {
        return Ok(vec![]);
    }

    let parsed: SearxImageResponse = match serde_json::from_str(&raw) {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!(
                "SearXNG image JSON parse failed: {e}. Body: {}",
                raw.chars().take(300).collect::<String>()
            );
            return Ok(vec![]);
        }
    };

    let all = parsed.results.len();
    let images: Vec<SearxImage> = parsed
        .results
        .into_iter()
        .filter(|r| !r.best_thumbnail().is_empty())
        .filter(|r| !is_bad_image_result(r))
        .take(limit)
        .map(|r| {
            let thumb = absolutize_image_url(base_url, r.best_thumbnail());
            let url = absolutize_image_url(base_url, r.best_url());
            SearxImage {
                url,
                title: r.title,
                thumbnail: thumb,
                source: r.source,
            }
        })
        .collect();
    tracing::info!(
        "image search: {} total, {} with thumbnails",
        all,
        images.len()
    );
    Ok(images)
}

fn is_bad_image_result(r: &RawImage) -> bool {
    let hay = format!(
        "{} {} {} {} {}",
        r.url, r.title, r.img_src, r.source, r.engine
    )
    .to_lowercase();
    if hay.contains("devicons")
        || hay.contains("lucide-static")
        || hay.contains("icons/")
        || hay.contains("logo")
    {
        return true;
    }
    matches!(r.img_format.as_deref(), Some("SVG") | Some("svg"))
        || r.best_thumbnail().to_lowercase().ends_with(".svg")
        || r.best_url().to_lowercase().ends_with(".svg")
}

fn absolutize_image_url(base_url: &str, value: &str) -> String {
    if value.starts_with("http://") || value.starts_with("https://") {
        return value.to_string();
    }
    if value.starts_with("//") {
        return format!("https:{value}");
    }
    if value.starts_with('/') {
        return format!("{}{}", base_url.trim_end_matches('/'), value);
    }
    value.to_string()
}

pub async fn search(
    http: &reqwest::Client,
    base_url: &str,
    query: &str,
    limit: usize,
) -> anyhow::Result<Vec<SearxResult>> {
    let url = format!("{}/search", base_url.trim_end_matches('/'));

    let resp = http
        .get(&url)
        .query(&[
            ("q", query),
            ("format", "json"),
            ("language", "en"),
            ("safesearch", "0"),
        ])
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .header("Accept-Language", "en-US,en;q=0.9")
        .timeout(Duration::from_secs(10))
        .send()
        .await?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        anyhow::bail!(
            "SearXNG {status}: {}",
            body.chars().take(200).collect::<String>()
        );
    }

    let raw = resp.text().await?;
    if raw.trim().is_empty() {
        tracing::warn!("SearXNG returned empty body for q={query:?}");
        return Ok(vec![]);
    }

    let parsed: SearxResponse = match serde_json::from_str(&raw) {
        Ok(p) => p,
        Err(e) => {
            tracing::error!(
                "SearXNG JSON parse failed: {e}. First 300 chars of body: {}",
                raw.chars().take(300).collect::<String>()
            );
            anyhow::bail!("SearXNG returned non-JSON. Check that JSON format is enabled in settings.yml (search.formats must include 'json'), and that limiter.toml allows scripted access.");
        }
    };

    tracing::info!(
        "SearXNG returned {} results for q={query:?}",
        parsed.results.len()
    );
    Ok(parsed.results.into_iter().take(limit).collect())
}
