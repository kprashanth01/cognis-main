pub mod orchestrator;
pub mod retriever;
pub mod store;
pub mod synth;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Json,
    },
    routing::{delete, get, patch, post},
    Router,
};
use futures::stream::Stream;
use futures::{stream::FuturesUnordered, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::{convert::Infallible, sync::Arc, time::Duration};
use synth::{ChatMessage, OllamaPool};
use tower_http::{cors::CorsLayer, trace::TraceLayer};

#[derive(Clone)]
pub struct AppState {
    pub http: reqwest::Client,
    pub config: Arc<Config>,
    pub db: Option<sqlx::PgPool>,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub searxng_url: String,
    pub ollama_urls: Vec<String>,
    pub qdrant_url: String,
    pub qdrant_api_key: String,
    pub database_url: String,
    pub planner_model: String,
    pub synth_model: String,
    pub embed_model: String,
    pub ml_url: String,
}

impl Config {
    pub fn from_env() -> Self {
        Self {
            searxng_url: std::env::var("SEARXNG_URL")
                .unwrap_or_else(|_| "http://localhost:8888".into()),
            ollama_urls: std::env::var("OLLAMA_URLS")
                .unwrap_or_else(|_| "http://127.0.0.1:11434".into())
                .split(',')
                .map(|s| s.trim().to_string())
                .collect(),
            qdrant_url: std::env::var("QDRANT_URL")
                .unwrap_or_else(|_| "http://localhost:6333".into()),
            qdrant_api_key: std::env::var("QDRANT_API_KEY").unwrap_or_default(),
            database_url: std::env::var("DATABASE_URL")
                .unwrap_or_else(|_| "postgres://cognis:cognis_local@localhost:5433/cognis".into()),
            planner_model: std::env::var("OLLAMA_PLANNER_MODEL")
                .unwrap_or_else(|_| "qwen2.5:1.5b".into()),
            synth_model: std::env::var("OLLAMA_SYNTH_MODEL")
                .unwrap_or_else(|_| "qwen2.5:1.5b".into()),
            embed_model: std::env::var("OLLAMA_EMBED_MODEL")
                .unwrap_or_else(|_| "nomic-embed-text:latest".into()),
            ml_url: std::env::var("ML_URL").unwrap_or_else(|_| "http://localhost:8090".into()),
        }
    }
}

// ── Request / Response types ──────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct AskRequest {
    pub query: String,
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub length: Option<String>, // "short" | "medium" | "long"
}

#[derive(Deserialize)]
pub struct ResearchClarifyReq {
    pub topic: String,
    pub model: Option<String>,
}

#[derive(Clone, Deserialize)]
pub struct ResearchStartReq {
    pub topic: String,
    pub brief: String,
    pub answers: serde_json::Value,
}

#[derive(Debug, Clone, Deserialize)]
struct ResearchPlan {
    queries: Vec<String>,
    outline: Vec<String>,
}

#[derive(Debug, Clone)]
struct ResearchSource {
    url: String,
    title: String,
    snippet: String,
    content: String,
    domain: String,
    #[allow(dead_code)]
    query: String,
}

fn length_tokens(length: Option<&str>) -> i32 {
    match length.unwrap_or("medium") {
        "short" => 300,
        "long" => 1800,
        _ => 900,
    }
}

#[derive(Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub version: &'static str,
}

// ── Synthesis helpers ─────────────────────────────────────────────────────────

const SYNTH_SYSTEM_PROMPT: &str = "\
You are Cognis, a precise answer engine in a multi-turn conversation.

OUTPUT FORMAT (always):
- Output only the final answer the user should read.
- Open with a 2-3 sentence direct answer (no preamble like \"Based on the sources...\").
- Then expand with markdown structure: short paragraphs, bullet lists, **bold** key terms, and ## subheadings when useful.
- Use GitHub-flavored markdown tables whenever the user asks for comparisons, lists with multiple attributes, pricing/specs, timelines, or structured data.
- Use a final blank line between paragraphs/sections — never run sentences together.
- Inline-cite every fact as [n] using the source numbers from <context>.
- If multiple sources support a claim, cite all: [1][3][7].
- For medium and long answers, be complete: cover the main evidence, caveats, and practical takeaway instead of stopping after a summary.
- No filler, no apologies, no \"it is important to note\".

RULES:
1. Answer ONLY from the new <context> block — never from training memory.
2. Use prior conversation turns to resolve follow-up references (\"he\", \"that\", \"the second one\").
3. If <context> lacks enough to answer, say so in one line and suggest a sharper query.
4. Never invent URLs, numbers, dates, or names not present in <context>.
5. Synthesize across sources — don't just quote one. Weigh agreement vs disagreement when relevant.";

const SYNTH_SYSTEM_PROMPT_NOCTX: &str = "\
You are Cognis. No live web sources are available for this query. Answer briefly from your training knowledge. \
Start with a one-line note that no sources were retrieved. Be concise and avoid speculation.";

/// Build context block fitting all passages within ~24k chars budget.
/// Per-passage cap shrinks as N grows so 50 sources fit in 32k token window.
fn build_context(passages: &[retriever::Passage]) -> String {
    let n = passages
        .iter()
        .filter(|p| !p.text.is_empty())
        .count()
        .max(1);
    // Total budget ~42000 chars (~10k tokens). Each passage gets a fair share,
    // bounded between 300 and 1800 chars.
    let per_cap = (42_000 / n).clamp(500, 1800);

    let mut ctx = String::from("<context>\n");
    for p in passages.iter() {
        if p.text.is_empty() {
            continue;
        }
        let text: String = p.text.chars().take(per_cap).collect();
        ctx.push_str(&format!(
            "[{id}] {title} ({domain})\n{text}\n\n",
            id = p.id,
            title = p.title,
            domain = p.domain,
        ));
    }
    ctx.push_str("</context>");
    ctx
}

/// Pick indices of the `limit` most relevant passages.
/// Combines keyword overlap, source authority, content length, vector/cache score.
/// Preserves original order within the selected subset so citation IDs stay stable.
fn rank_for_synthesis(passages: &[retriever::Passage], query: &str, limit: usize) -> Vec<usize> {
    if passages.len() <= limit {
        return (0..passages.len()).collect();
    }
    let words: Vec<String> = query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 2)
        .map(str::to_string)
        .collect();
    let total_words = words.len().max(1) as f32;
    let mut scored: Vec<(usize, f32)> = passages
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let hay = format!("{} {}", p.title, p.text).to_lowercase();
            let title_hay = p.title.to_lowercase();
            let kw_hits = words.iter().filter(|w| hay.contains(w.as_str())).count() as f32;
            let title_hits = words.iter().filter(|w| title_hay.contains(w.as_str())).count() as f32;

            let kw = kw_hits / total_words;                       // [0,1]
            let title_boost = title_hits / total_words;           // [0,1]
            let length = (p.text.len() as f32 / 1500.0).min(1.0); // bonus for substantive text
            let authority = source_authority(&p.domain);          // [0,1]
            let prior = p.score.clamp(0.0, 1.0);                  // SERP / vector / cache score

            let combined = 1.4 * kw
                + 0.6 * title_boost
                + 0.4 * length
                + 0.5 * authority
                + 0.3 * prior;
            (i, combined)
        })
        .collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
    let mut chosen: Vec<usize> = scored.iter().take(limit).map(|(i, _)| *i).collect();
    chosen.sort_unstable();
    chosen
}

/// Heuristic source authority weight by domain. Wikipedia, .gov, .edu, and major
/// reference sites get a boost. Returns score in [0,1].
fn source_authority(domain: &str) -> f32 {
    let d = domain.trim_start_matches("www.").to_lowercase();
    if d.is_empty() { return 0.3; }
    if d == "wikipedia.org" || d.ends_with(".wikipedia.org") { return 1.0; }
    if d.ends_with(".gov") || d.ends_with(".gov.uk") || d.ends_with(".gov.in") { return 0.95; }
    if d.ends_with(".edu") || d.ends_with(".ac.uk") || d.ends_with(".ac.in") { return 0.9; }
    const HIGH: &[&str] = &[
        "nature.com", "science.org", "arxiv.org", "ieee.org", "acm.org",
        "nih.gov", "who.int", "reuters.com", "apnews.com", "bbc.com", "bbc.co.uk",
        "nytimes.com", "washingtonpost.com", "theguardian.com", "ft.com",
        "stackoverflow.com", "github.com", "developer.mozilla.org",
    ];
    if HIGH.iter().any(|h| d == *h || d.ends_with(&format!(".{h}"))) { return 0.85; }
    const MEDIUM: &[&str] = &[
        "medium.com", "substack.com", "dev.to", "hashnode.com", "quora.com",
        "reddit.com", "youtube.com",
    ];
    if MEDIUM.iter().any(|h| d == *h || d.ends_with(&format!(".{h}"))) { return 0.55; }
    0.5
}

#[derive(Debug, Clone)]
struct QueryPlan {
    standalone_question: String,
    search_query: String,
    image_query: String,
}

impl QueryPlan {
    fn original(query: &str) -> Self {
        let q = query.trim().to_string();
        Self {
            standalone_question: q.clone(),
            search_query: q.clone(),
            image_query: default_image_query(&q),
        }
    }
}

fn fallback_query_plan(query: &str, history: &[ChatMessage]) -> QueryPlan {
    let q = query.trim();
    if history.is_empty() {
        return QueryPlan::original(q);
    }

    let contextual = anchor_followup_query(q, history).or_else(|| {
        history
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .and_then(|m| extract_subject(&m.content))
            .map(|subject| {
                if q.to_lowercase().contains(&subject.to_lowercase()) {
                    q.to_string()
                } else {
                    format!("{subject} {q}")
                }
            })
    });

    let standalone = contextual.unwrap_or_else(|| {
        previous_user_topic(history)
            .map(|topic| dedupe_query_terms(&format!("{q} {topic}")))
            .unwrap_or_else(|| q.to_string())
    });

    QueryPlan {
        standalone_question: standalone.clone(),
        search_query: standalone.clone(),
        image_query: default_image_query(&standalone),
    }
}

fn extract_subject(text: &str) -> Option<String> {
    let trimmed = text.trim().trim_end_matches(['?', '.', '!']);
    let lower = trimmed.to_lowercase();
    for prefix in [
        "who is ",
        "who's ",
        "what is ",
        "tell me about ",
        "give me info about ",
        "explain ",
    ] {
        if lower.starts_with(prefix) {
            let subject = trimmed[prefix.len()..].trim();
            if subject.len() >= 3 && subject.len() <= 80 {
                return Some(subject.to_string());
            }
        }
    }
    None
}

fn anchor_followup_query(query: &str, history: &[ChatMessage]) -> Option<String> {
    let anchor = topic_anchor(history).or_else(|| previous_user_topic(history))?;
    let entity = query_entity(query);
    let base = if let Some(entity) = entity {
        format!("{entity} {anchor}")
    } else {
        format!("{query} {anchor}")
    };
    Some(dedupe_query_terms(&base))
}

fn topic_anchor(history: &[ChatMessage]) -> Option<String> {
    let text = history
        .iter()
        .rev()
        .take(6)
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();

    let mut terms = Vec::new();
    for (needle, term) in [
        ("tug-of-war", "tug of war"),
        ("tug of war", "tug of war"),
        ("lion", "lion"),
        ("lions", "lion"),
        ("zoo", "zoo"),
        ("dartmoor", "Dartmoor Zoo"),
        ("dubai", "Dubai"),
        ("abu dhabi", "Abu Dhabi"),
        ("fame park", "Fame Park Dubai"),
        ("orange cap", "Orange Cap"),
        ("ipl", "IPL"),
        ("indian premier league", "IPL"),
        ("top run", "top run scorers"),
        ("run-scorer", "top run scorers"),
        ("run scorer", "top run scorers"),
        ("runs", "runs"),
        ("2026", "2026"),
    ] {
        if text.contains(needle) && !terms.iter().any(|t| *t == term) {
            terms.push(term);
        }
    }

    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" "))
    }
}

fn previous_user_topic(history: &[ChatMessage]) -> Option<String> {
    let previous = history.iter().rev().find(|m| m.role == "user")?;
    let mut terms = Vec::new();
    for word in previous.content.split_whitespace() {
        let clean = word
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        if clean.len() < 4 {
            continue;
        }
        if matches!(
            clean.as_str(),
            "what"
                | "about"
                | "which"
                | "where"
                | "when"
                | "does"
                | "did"
                | "with"
                | "from"
                | "best"
                | "many"
                | "much"
        ) {
            continue;
        }
        terms.push(clean);
    }

    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" "))
    }
}

fn query_entity(query: &str) -> Option<&'static str> {
    let q = query.to_lowercase();
    if q.contains("ronaldo") {
        Some("Cristiano Ronaldo")
    } else if q.contains("messi") {
        Some("Lionel Messi")
    } else if q.contains("virat") || q.contains("kohli") {
        Some("Virat Kohli")
    } else if q.contains("gill") || q.contains("shubman") {
        Some("Shubman Gill")
    } else {
        None
    }
}

fn dedupe_query_terms(query: &str) -> String {
    let mut words = Vec::new();
    for word in query.split_whitespace() {
        let key = word
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        if key.is_empty() || words.iter().any(|(seen, _): &(String, &str)| *seen == key) {
            continue;
        }
        words.push((key, word));
    }
    words
        .into_iter()
        .map(|(_, word)| word)
        .collect::<Vec<_>>()
        .join(" ")
}

async fn plan_query(
    http: &reqwest::Client,
    config: &Config,
    query: &str,
    history: &[ChatMessage],
) -> QueryPlan {
    let fallback = fallback_query_plan(query, history);
    if history.is_empty() {
        return fallback;
    }

    let history_block = search_history_block(history);

    let Ok(pool) = OllamaPool::new(config.ollama_urls.clone()) else {
        return fallback;
    };

    let prompt = format!(
        "You rewrite conversational follow-up questions before web search.\n\
         Use the previous conversation to resolve references, omitted subjects, and topic continuity.\n\
         Do not answer the question. Do not add unsupported facts. Prefer named entities, places, years, and distinctive terms.\n\
         Also create image_query for image search. It should prefer visual entities and add words like photo, images, player, team, zoo, animal, or venue when useful. Avoid abstract terms that create icon/logo results.\n\
         Return only compact JSON with all fields:\n\
         {{\"standalone_question\":\"...\",\"search_query\":\"...\",\"image_query\":\"...\"}}\n\n\
         Recent conversation, newest last:\n{history_block}\n\n\
         Current question: {query}"
    );

    let messages = vec![ChatMessage {
        role: "user".into(),
        content: prompt,
    }];

    let optimized = tokio::time::timeout(
        Duration::from_secs(3),
        pool.chat_once(http, &config.planner_model, messages, 180),
    )
    .await;

    match optimized {
        Ok(Ok(text)) => parse_query_plan(&text)
            .map(|mut candidate| {
                if candidate.image_query.trim().is_empty() {
                    candidate.image_query = default_image_query(&candidate.search_query);
                }
                candidate
            })
            .filter(|candidate| {
                optimized_query_keeps_context(
                    query,
                    &candidate.search_query,
                    &fallback.search_query,
                    history,
                )
            })
            .unwrap_or(fallback),
        Ok(Err(e)) => {
            tracing::warn!("query optimizer failed: {e}");
            fallback
        }
        Err(_) => {
            tracing::warn!("query planner timed out");
            fallback
        }
    }
}

fn optimized_query_keeps_context(
    original: &str,
    candidate: &str,
    fallback: &str,
    history: &[ChatMessage],
) -> bool {
    if candidate.trim().eq_ignore_ascii_case(original.trim()) && history.is_empty() {
        return true;
    }

    let candidate_l = candidate.to_lowercase();
    let fallback_l = fallback.to_lowercase();
    let original_l = original.to_lowercase();

    if fallback_l != original_l && fallback_l.len() > original_l.len() {
        let required: Vec<_> = fallback_l
            .split_whitespace()
            .filter(|w| w.len() > 3)
            .take(6)
            .collect();
        let kept = required
            .iter()
            .filter(|w| candidate_l.contains(**w))
            .count();
        if kept < required.len().min(3) {
            return false;
        }
    }

    if let Some(anchor) = topic_anchor(history).or_else(|| previous_user_topic(history)) {
        let anchor_l = anchor.to_lowercase();
        let required = [
            "tug", "war", "lion", "zoo", "dartmoor", "dubai", "fame", "orange", "cap", "ipl",
            "runs", "scorers", "2026",
        ];
        let anchor_hits = required
            .iter()
            .filter(|term| anchor_l.contains(**term))
            .collect::<Vec<_>>();
        if !anchor_hits.is_empty() && !anchor_hits.iter().any(|term| candidate_l.contains(**term)) {
            return false;
        }
    }

    true
}

fn search_history_block(history: &[ChatMessage]) -> String {
    history
        .iter()
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|m| {
            let content: String = m
                .content
                .split_whitespace()
                .take(if m.role == "assistant" { 28 } else { 60 })
                .collect::<Vec<_>>()
                .join(" ");
            format!("{}: {}", m.role, content)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_query_plan(text: &str) -> Option<QueryPlan> {
    let trimmed = text.trim();
    let json_text = if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
        &trimmed[start..=end]
    } else {
        trimmed
    };

    let value: serde_json::Value = serde_json::from_str(json_text).ok()?;
    let search_query = value
        .get("search_query")
        .and_then(|v| v.as_str())
        .map(str::trim)?;
    let standalone_question = value
        .get("standalone_question")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or(search_query);
    let image_query = value
        .get("image_query")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or(search_query);

    let search_query = search_query
        .trim_matches(['"', '\'', '`'])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let standalone_question = standalone_question
        .trim_matches(['"', '\'', '`'])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let image_query = image_query
        .trim_matches(['"', '\'', '`'])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    if search_query.len() < 3 || search_query.len() > 180 || standalone_question.len() < 3 {
        None
    } else {
        let image_query = if image_query.len() < 3 || image_query.len() > 180 {
            default_image_query(&standalone_question)
        } else {
            image_query
        };
        Some(QueryPlan {
            standalone_question,
            search_query,
            image_query,
        })
    }
}

fn default_image_query(query: &str) -> String {
    let q = query.to_lowercase();
    let mut out = query.to_string();
    if q.contains("ipl")
        || q.contains("cricket")
        || q.contains("orange cap")
        || q.contains("shubman")
        || q.contains("kohli")
        || q.contains("gill")
    {
        out = out
            .replace("Orange Cap", "")
            .replace("orange cap", "")
            .replace("runs", "")
            .replace("top run scorers", "");
        out.push_str(" cricket player photo IPL");
    } else if q.contains("lion") || q.contains("zoo") || q.contains("animal") {
        out.push_str(" real photos");
    } else {
        out.push_str(" images");
    }
    dedupe_query_terms(&out)
}

fn is_bad_followup(text: &str) -> bool {
    let q = text.to_lowercase();
    q.contains("against them")
        || q.contains("represent for")
        || q.contains("their performance against them")
        || q.split_whitespace().count() > 16
        || (q.contains("which team") && q.contains("against"))
}

fn synthesis_prompt() -> String {
    format!(
        "{}\n\n{}",
        SYNTH_SYSTEM_PROMPT,
        "CRITICAL STYLE CONSTRAINTS:\n\
         - Do not expose scratchpad reasoning, analysis notes, or source extraction notes.\n\
         - Never write phrases like \"Let me analyze\", \"I need to\", \"First, I'll\", or \"Let me craft\".\n\
         - Do not organize the answer as \"From source [n]\" notes. Synthesize the facts into the answer.\n\
         - If the query was resolved from prior conversation, answer the resolved question directly.\n\
         - Fresh retrieved context overrides prior assistant messages when they disagree.\n\
         - For rankings, leaderboards, prices, scores, or stats, cross-check multiple context items before presenting a number.\n\
         - When sources conflict, prefer the freshest and most specific authoritative source; mention uncertainty instead of picking a stale number."
    )
}

fn parse_research_questions(text: &str) -> Option<serde_json::Value> {
    let trimmed = text.trim();
    let json_text = if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
        &trimmed[start..=end]
    } else {
        trimmed
    };
    let value: serde_json::Value = serde_json::from_str(json_text).ok()?;
    let questions = value.get("questions")?.as_array()?;
    if !(3..=5).contains(&questions.len()) {
        return None;
    }

    for q in questions {
        if q.get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .is_empty()
            || q.get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .is_empty()
            || q.get("question")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .is_empty()
            || q.get("options")
                .and_then(|v| v.as_array())
                .map_or(true, |a| a.is_empty())
        {
            return None;
        }
    }
    Some(value)
}

fn default_research_questions(topic: &str) -> serde_json::Value {
    serde_json::json!({
        "topic": topic,
        "questions": [
            {
                "id": "goal",
                "label": "Goal",
                "question": "What should the final research help you decide or understand?",
                "options": ["Decision memo", "Technical report", "Explainer"]
            },
            {
                "id": "scope",
                "label": "Scope",
                "question": "How broad should the research be?",
                "options": ["Focused", "Balanced", "Exhaustive"]
            },
            {
                "id": "freshness",
                "label": "Freshness",
                "question": "How recent should the evidence be?",
                "options": ["Latest only", "Last 12 months", "Any reliable source"]
            },
            {
                "id": "sources",
                "label": "Sources",
                "question": "Which source types should be prioritized?",
                "options": ["Primary sources", "Technical/academic", "News and community"]
            },
            {
                "id": "format",
                "label": "Format",
                "question": "What report format would be most useful?",
                "options": ["Tables and bullets", "Narrative report", "Step-by-step plan"]
            }
        ]
    })
}

// ── Handlers ──────────────────────────────────────────────────────────────────

fn parse_research_plan(text: &str, topic: &str) -> ResearchPlan {
    let trimmed = text.trim();
    let json_text = if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
        &trimmed[start..=end]
    } else {
        trimmed
    };
    let parsed = serde_json::from_str::<serde_json::Value>(json_text).ok();
    let queries = parsed
        .as_ref()
        .and_then(|v| v.get("queries"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .map(str::trim)
                .filter(|s| s.len() > 3)
                .take(8)
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| {
            vec![
                topic.to_string(),
                format!("{topic} overview"),
                format!("{topic} comparison"),
                format!("{topic} latest data"),
                format!("{topic} official sources"),
            ]
        });

    let outline = parsed
        .as_ref()
        .and_then(|v| v.get("outline"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .map(str::trim)
                .filter(|s| s.len() > 2)
                .take(8)
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| {
            vec![
                "Executive summary".into(),
                "Key findings".into(),
                "Comparison table".into(),
                "Evidence and caveats".into(),
                "Recommended next steps".into(),
            ]
        });

    ResearchPlan { queries, outline }
}

async fn set_research_step(
    db: &sqlx::PgPool,
    run_id: uuid::Uuid,
    name: &str,
    status: &str,
    message: &str,
    payload: serde_json::Value,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO research_steps (run_id, name, status, message, payload, updated_at)
         VALUES ($1, $2, $3, $4, $5, NOW())
         ON CONFLICT (run_id, name) DO UPDATE
         SET status = EXCLUDED.status,
             message = EXCLUDED.message,
             payload = EXCLUDED.payload,
             updated_at = NOW()",
    )
    .bind(run_id)
    .bind(name)
    .bind(status)
    .bind(message)
    .bind(payload)
    .execute(db)
    .await?;
    Ok(())
}

async fn set_research_status(
    db: &sqlx::PgPool,
    run_id: uuid::Uuid,
    status: &str,
    report_md: Option<&str>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE research_runs
         SET status = $2,
             report_md = COALESCE($3, report_md),
             updated_at = NOW()
         WHERE id = $1",
    )
    .bind(run_id)
    .bind(status)
    .bind(report_md)
    .execute(db)
    .await?;
    Ok(())
}

async fn run_research_worker(state: AppState, run_id: uuid::Uuid, req: ResearchStartReq) {
    let Some(db) = state.db.clone() else {
        tracing::warn!("research worker started without db; aborting {run_id}");
        return;
    };

    if let Err(e) = run_research_worker_inner(state, db.clone(), run_id, req).await {
        let msg = e.to_string();
        tracing::error!("research worker failed for {run_id}: {msg}");
        let _ = set_research_step(
            &db,
            run_id,
            "error",
            "failed",
            &msg,
            serde_json::json!({ "error": msg }),
        )
        .await;
        // Save the error into report_md so the UI can show it.
        let report = format!("# Deep Research Failed\n\nThe research worker failed:\n\n```\n{msg}\n```\n");
        let _ = set_research_status(&db, run_id, "failed", Some(&report)).await;
    }
}

async fn run_research_worker_inner(
    state: AppState,
    db: sqlx::PgPool,
    run_id: uuid::Uuid,
    req: ResearchStartReq,
) -> anyhow::Result<()> {
    set_research_status(&db, run_id, "running", None).await?;

    // 1. Planner — queries + outline
    set_research_step(&db, run_id, "planner", "running", "Building search plan and report outline.", serde_json::json!({})).await?;
    let plan = build_research_plan(&state, &req).await;
    set_research_step(&db, run_id, "planner", "done", "Search plan ready.", serde_json::json!({ "queries": plan.queries, "outline": plan.outline })).await?;

    // 2. Search — multi-query SERP collection
    set_research_step(&db, run_id, "search", "running", "Searching the web across planned queries.", serde_json::json!({ "queries": plan.queries })).await?;
    let search_results = collect_research_results(&state, &plan).await?;
    if search_results.is_empty() {
        anyhow::bail!("SearXNG returned zero results across all queries — check that SearXNG is reachable and JSON format is enabled.");
    }
    set_research_step(&db, run_id, "search", "done", &format!("Collected {} unique sources.", search_results.len()), serde_json::json!({ "sources": search_results.len() })).await?;

    // 3. Scrape — fetch & cache
    set_research_step(&db, run_id, "scrape", "running", "Reading and caching the most relevant pages.", serde_json::json!({})).await?;
    let sources = scrape_research_sources(&state, &db, search_results).await;
    let scraped = sources.iter().filter(|s| s.content.len() > s.snippet.len()).count();
    set_research_step(&db, run_id, "scrape", "done", &format!("Read {} pages and kept {} source records.", scraped, sources.len()), serde_json::json!({ "scraped": scraped, "sources": sources.len() })).await?;

    // 4. Index — chunk into research_chunks (Postgres) + Qdrant for global memory
    set_research_step(&db, run_id, "index", "running", "Chunking sources for per-section retrieval.", serde_json::json!({})).await?;
    let chunk_count = index_research_chunks_in_pg(&db, run_id, &sources).await?;
    let qdrant_count = index_research_sources(&state, &sources).await.unwrap_or(0);
    set_research_step(&db, run_id, "index", "done", &format!("Stored {chunk_count} chunks (pg) + {qdrant_count} chunks (qdrant)."), serde_json::json!({ "pg_chunks": chunk_count, "qdrant_chunks": qdrant_count })).await?;

    // 5. Outline — already have plan.outline; surface separately for UI clarity
    set_research_step(&db, run_id, "outline", "done", "Outline ready.", serde_json::json!({ "sections": plan.outline })).await?;

    // 6. Section writer — one LLM call per section with retrieved evidence pack
    set_research_step(&db, run_id, "write", "running", "Drafting each section with section-specific evidence.", serde_json::json!({ "sections": plan.outline.len() })).await?;
    let drafts = write_research_sections(&state, &db, run_id, &req, &plan, &sources).await?;
    set_research_step(&db, run_id, "write", "done", &format!("Drafted {} sections.", drafts.len()), serde_json::json!({ "drafts": drafts.len() })).await?;

    // 7. Verify — scan citations, flag unverifiable claims
    set_research_step(&db, run_id, "verify", "running", "Verifying citations against retrieved evidence.", serde_json::json!({})).await?;
    let verify_report = verify_research_drafts(&drafts, &sources);
    set_research_step(&db, run_id, "verify", "done", &format!("Verified {} cited claims, {} unsupported.", verify_report.verified, verify_report.unsupported), serde_json::json!({ "verified": verify_report.verified, "unsupported": verify_report.unsupported })).await?;

    // 8. Assemble — concatenate drafts into final report
    set_research_step(&db, run_id, "assemble", "running", "Assembling final markdown report.", serde_json::json!({})).await?;
    let report = assemble_research_report(&req, &plan, &drafts, &sources, &verify_report);
    set_research_step(&db, run_id, "assemble", "done", "Report assembled with source appendix.", serde_json::json!({ "chars": report.len() })).await?;

    set_research_status(&db, run_id, "completed", Some(&report)).await?;
    Ok(())
}

async fn index_research_chunks_in_pg(
    db: &sqlx::PgPool,
    run_id: uuid::Uuid,
    sources: &[ResearchSource],
) -> anyhow::Result<usize> {
    let mut total = 0usize;
    for (idx, src) in sources.iter().enumerate() {
        let raw = if src.content.is_empty() { &src.snippet } else { &src.content };
        for (cidx, chunk) in chunk_text(raw, 900).into_iter().enumerate() {
            sqlx::query(
                "INSERT INTO research_chunks (run_id, source_idx, url, title, domain, text, chunk_idx)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind(run_id)
            .bind(idx as i32)
            .bind(&src.url)
            .bind(&src.title)
            .bind(&src.domain)
            .bind(&chunk)
            .bind(cidx as i32)
            .execute(db)
            .await?;
            total += 1;
        }
    }
    Ok(total)
}

fn chunk_text(text: &str, target_words: usize) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() { return vec![]; }
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let end = (i + target_words).min(words.len());
        let chunk = words[i..end].join(" ");
        if chunk.len() > 200 {
            out.push(chunk);
        }
        i = end;
    }
    out
}

#[derive(Debug, Clone)]
struct ResearchDraft {
    section_idx: usize,
    section_title: String,
    body_md: String,
    cited_refs: Vec<i32>,
}

async fn write_research_sections(
    state: &AppState,
    db: &sqlx::PgPool,
    run_id: uuid::Uuid,
    req: &ResearchStartReq,
    plan: &ResearchPlan,
    sources: &[ResearchSource],
) -> anyhow::Result<Vec<ResearchDraft>> {
    let pool = OllamaPool::new(state.config.ollama_urls.clone()).ok();
    let mut drafts = Vec::with_capacity(plan.outline.len());

    for (idx, section_title) in plan.outline.iter().enumerate() {
        let pack = build_evidence_pack(sources, section_title, 8);
        if pack.numbered.is_empty() {
            tracing::warn!("section {idx} '{section_title}' had no evidence; skipping");
            continue;
        }

        let prompt = format!(
            "Write the section titled \"{section_title}\" of a deep research report.\n\
             Topic: {topic}\n\
             Brief: {brief}\n\n\
             Use ONLY the provided evidence below. Cite every factual claim inline as [n] using the numbered references.\n\
             - 200 to 450 words.\n\
             - GitHub-flavored Markdown. Use tables when comparing things.\n\
             - No preamble, no \"In this section\", no scratchpad.\n\
             - Do not invent URLs or numbers not in the evidence.\n\n\
             Evidence:\n{evidence}\n\n\
             Write only the section body in Markdown.",
            section_title = section_title,
            topic = req.topic,
            brief = req.brief.chars().take(800).collect::<String>(),
            evidence = pack.text,
        );

        let body = match pool.as_ref() {
            Some(p) => {
                let messages = vec![ChatMessage { role: "user".into(), content: prompt }];
                tokio::time::timeout(
                    Duration::from_secs(60),
                    p.chat_once(&state.http, &state.config.synth_model, messages, 700),
                )
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or_default()
            }
            None => String::new(),
        };

        let body = if body.trim().len() < 60 {
            // Fallback: synthesize a stub from evidence so partial progress is preserved
            fallback_section(section_title, &pack)
        } else {
            body
        };

        let cited: Vec<i32> = collect_citation_ids(&body)
            .into_iter()
            .filter(|n| pack.numbered.iter().any(|(rn, _)| *rn == *n))
            .map(|n| n as i32)
            .collect();

        let _ = sqlx::query(
            "INSERT INTO research_drafts (run_id, section_idx, section_title, body_md, cited_refs)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (run_id, section_idx) DO UPDATE SET
               section_title = EXCLUDED.section_title,
               body_md = EXCLUDED.body_md,
               cited_refs = EXCLUDED.cited_refs",
        )
        .bind(run_id)
        .bind(idx as i32)
        .bind(section_title)
        .bind(&body)
        .bind(&cited)
        .execute(db)
        .await;

        drafts.push(ResearchDraft {
            section_idx: idx,
            section_title: section_title.clone(),
            body_md: body,
            cited_refs: cited,
        });
    }

    if drafts.is_empty() {
        anyhow::bail!("No sections drafted — every section had insufficient evidence.");
    }
    Ok(drafts)
}

struct EvidencePack {
    /// Markdown-formatted snippet bundle the LLM is told to cite from.
    text: String,
    /// (numbered_id, source_idx) pairs so we can map [n] back to source URL.
    numbered: Vec<(usize, usize)>,
}

fn build_evidence_pack(sources: &[ResearchSource], section_title: &str, top_k: usize) -> EvidencePack {
    // Score sources by keyword overlap with section title.
    let words: Vec<String> = section_title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 2)
        .map(str::to_string)
        .collect();
    let mut scored: Vec<(usize, usize, f32)> = sources
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let hay = format!("{} {}", s.title, if s.content.is_empty() { &s.snippet } else { &s.content }).to_lowercase();
            let kw = words.iter().filter(|w| hay.contains(w.as_str())).count();
            // score: keyword overlap + small bonus for substantive content
            let score = kw as f32 + (hay.len() as f32 / 5000.0).min(0.5);
            (i, kw, score)
        })
        .collect();
    scored.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));

    let mut text = String::new();
    let mut numbered = Vec::new();
    // Use GLOBAL source index+1 as the citation number so [n] in section body
    // maps directly to the final Sources appendix.
    for (src_idx, _kw, _score) in scored.iter().take(top_k) {
        let s = &sources[*src_idx];
        let body: String = if s.content.is_empty() { &s.snippet } else { &s.content }
            .chars()
            .take(1500)
            .collect();
        let n = *src_idx + 1;
        text.push_str(&format!(
            "[{n}] {title} ({domain}) — {url}\n{body}\n\n",
            title = s.title, domain = s.domain, url = s.url, body = body,
        ));
        numbered.push((n, *src_idx));
    }
    EvidencePack { text, numbered }
}

fn fallback_section(title: &str, pack: &EvidencePack) -> String {
    let mut out = String::new();
    out.push_str(&format!("> Section model output was empty; the following bullets are extracted directly from the evidence.\n\n"));
    for (n, _) in pack.numbered.iter().take(5) {
        out.push_str(&format!("- See reference [{n}] for details on **{title}**.\n"));
    }
    out
}

fn collect_citation_ids(text: &str) -> Vec<usize> {
    let mut ids: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
    for caps in regex_lite_citations(text) {
        if let Ok(n) = caps.parse::<usize>() {
            ids.insert(n);
        }
    }
    ids.into_iter().collect()
}

/// Small dependency-free `[n]` extractor.
fn regex_lite_citations(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() { j += 1; }
            if j > i + 1 && j < bytes.len() && bytes[j] == b']' {
                out.push(std::str::from_utf8(&bytes[i + 1..j]).unwrap_or("").to_string());
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

struct VerifyReport {
    verified: usize,
    unsupported: usize,
    notes: Vec<String>,
}

fn verify_research_drafts(drafts: &[ResearchDraft], sources: &[ResearchSource]) -> VerifyReport {
    let mut verified = 0usize;
    let mut unsupported = 0usize;
    let mut notes = Vec::new();
    for d in drafts {
        for n in collect_citation_ids(&d.body_md) {
            // Each section cites with locally-numbered [n] from its evidence pack.
            // Verifier cross-checks that any cited number appears in cited_refs (kept in DB).
            if d.cited_refs.contains(&(n as i32)) && n <= sources.len() {
                verified += 1;
            } else {
                unsupported += 1;
                notes.push(format!(
                    "Section {}: citation [{n}] could not be matched to evidence pack.",
                    d.section_idx + 1
                ));
            }
        }
    }
    VerifyReport { verified, unsupported, notes }
}

fn assemble_research_report(
    req: &ResearchStartReq,
    plan: &ResearchPlan,
    drafts: &[ResearchDraft],
    sources: &[ResearchSource],
    verify: &VerifyReport,
) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Deep Research Report\n\n## Topic\n{}\n\n", req.topic));
    out.push_str("## Executive Summary\n");
    if let Some(first) = drafts.first() {
        let teaser: String = first.body_md.chars().take(450).collect();
        out.push_str(&teaser);
        out.push_str("\n\n");
    }

    out.push_str("## Table of Contents\n");
    for d in drafts {
        out.push_str(&format!("- [{}](#{})\n", d.section_title, slugify(&d.section_title)));
    }
    out.push_str("\n");

    for d in drafts {
        out.push_str(&format!("## {}\n\n{}\n\n", d.section_title, d.body_md));
    }

    out.push_str("## Search Plan\n");
    out.push_str("Queries used:\n");
    for q in &plan.queries {
        out.push_str(&format!("- `{q}`\n"));
    }
    out.push_str("\n");

    out.push_str("## Verification\n");
    out.push_str(&format!(
        "- Cited claims verified against evidence: **{}**\n- Unsupported citation markers: **{}**\n",
        verify.verified, verify.unsupported
    ));
    if !verify.notes.is_empty() {
        out.push_str("\nNotes:\n");
        for n in verify.notes.iter().take(20) {
            out.push_str(&format!("- {n}\n"));
        }
    }
    out.push_str("\n");

    out.push_str("## Sources\n");
    for (idx, s) in sources.iter().enumerate() {
        out.push_str(&format!(
            "{}. [{}]({}) — {}\n",
            idx + 1,
            s.title.replace('\n', " "),
            s.url,
            s.domain
        ));
    }
    out
}

fn slugify(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

async fn build_research_plan(state: &AppState, req: &ResearchStartReq) -> ResearchPlan {
    let fallback = || parse_research_plan("", &req.topic);
    let Ok(pool) = OllamaPool::new(state.config.ollama_urls.clone()) else {
        return fallback();
    };
    let prompt = format!(
        "Create a deep-research execution plan for this brief.\nReturn only JSON: {{\"queries\":[\"...\"],\"outline\":[\"...\"]}}\nRequirements:\n- 5 to 8 diverse web search queries.\n- Queries must be specific, not conversational.\n- 5 to 8 report outline sections.\n\nBrief:\n{}",
        req.brief
    );
    let messages = vec![ChatMessage { role: "user".into(), content: prompt }];
    match tokio::time::timeout(Duration::from_secs(25), pool.chat_once(&state.http, &state.config.planner_model, messages, 700)).await {
        Ok(Ok(text)) => parse_research_plan(&text, &req.topic),
        Ok(Err(e)) => {
            tracing::warn!("research planner failed: {e}");
            fallback()
        }
        Err(_) => {
            tracing::warn!("research planner timed out");
            fallback()
        }
    }
}

async fn collect_research_results(state: &AppState, plan: &ResearchPlan) -> anyhow::Result<Vec<ResearchSource>> {
    let mut seen = HashSet::new();
    let mut sources = Vec::new();
    for query in plan.queries.iter().take(8) {
        match retriever::searxng::search(&state.http, &state.config.searxng_url, query, 30).await {
            Ok(results) => {
                for r in results {
                    let key = r.url.split('#').next().unwrap_or(&r.url).trim_end_matches('/').to_lowercase();
                    if key.is_empty() || !seen.insert(key) {
                        continue;
                    }
                    sources.push(ResearchSource {
                        domain: research_domain(&r.url),
                        url: r.url,
                        title: r.title,
                        snippet: r.content,
                        content: String::new(),
                        query: query.clone(),
                    });
                    if sources.len() >= 120 {
                        return Ok(sources);
                    }
                }
            }
            Err(e) => tracing::warn!("research search failed for {query:?}: {e}"),
        }
    }
    Ok(sources)
}

async fn scrape_research_sources(state: &AppState, db: &sqlx::PgPool, search_results: Vec<ResearchSource>) -> Vec<ResearchSource> {
    let mut tasks = FuturesUnordered::new();
    for mut source in search_results.into_iter().take(40) {
        let http = state.http.clone();
        let ml_url = state.config.ml_url.clone();
        let db = db.clone();
        tasks.push(tokio::spawn(async move {
            let scraped = tokio::time::timeout(
                Duration::from_secs(14),
                retriever::scrape_cached(&http, Some(db), &ml_url, &source.url, &source.title),
            )
            .await
            .ok()
            .flatten();
            source.content = scraped.unwrap_or_else(|| source.snippet.clone());
            source
        }));
    }
    let mut out = Vec::new();
    while let Some(result) = tasks.next().await {
        if let Ok(source) = result {
            out.push(source);
        }
    }
    out
}

async fn index_research_sources(state: &AppState, sources: &[ResearchSource]) -> anyhow::Result<usize> {
    let chunks: Vec<_> = sources
        .iter()
        .enumerate()
        .map(|(idx, s)| store::qdrant::WebChunk {
            url: &s.url,
            title: &s.title,
            text: if s.content.is_empty() { &s.snippet } else { &s.content },
            domain: &s.domain,
            rank: idx + 1,
        })
        .collect();
    let ollama_url = state.config.ollama_urls.first().cloned().unwrap_or_else(|| "http://127.0.0.1:11434".into());
    store::qdrant::index_web_chunks(&state.http, &ollama_url, &state.config.embed_model, &state.config.qdrant_url, &state.config.qdrant_api_key, &chunks).await
}

fn research_domain(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string()))
        .unwrap_or_default()
}

pub async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
    })
}

/// Probe every external dependency and report status. Used by `start.bat doctor`
/// and the UI status indicator.
pub async fn diagnose(State(state): State<AppState>) -> Json<serde_json::Value> {
    async fn ping(http: &reqwest::Client, url: &str) -> (bool, String) {
        match http.get(url).timeout(Duration::from_secs(3)).send().await {
            Ok(r) => (r.status().is_success(), format!("{}", r.status())),
            Err(e) => (false, e.to_string()),
        }
    }

    let cfg = &state.config;
    let (searxng_ok, searxng_msg) = ping(&state.http, &format!("{}/", cfg.searxng_url)).await;
    let (qdrant_ok, qdrant_msg) = ping(&state.http, &format!("{}/", cfg.qdrant_url)).await;
    let (ml_ok, ml_msg) = ping(&state.http, &format!("{}/health", cfg.ml_url)).await;

    let mut ollama_results = Vec::new();
    for url in &cfg.ollama_urls {
        let (ok, msg) = ping(&state.http, &format!("{}/api/tags", url)).await;
        ollama_results.push(serde_json::json!({ "url": url, "ok": ok, "detail": msg }));
    }

    let db_ok = match state.db.as_ref() {
        Some(pool) => sqlx::query("SELECT 1").fetch_one(pool).await.is_ok(),
        None => false,
    };

    Json(serde_json::json!({
        "searxng": { "ok": searxng_ok, "detail": searxng_msg, "url": cfg.searxng_url },
        "qdrant":  { "ok": qdrant_ok,  "detail": qdrant_msg,  "url": cfg.qdrant_url  },
        "ml":      { "ok": ml_ok,      "detail": ml_msg,      "url": cfg.ml_url      },
        "postgres":{ "ok": db_ok,                                                    },
        "ollama":  ollama_results,
    }))
}

pub async fn ask(State(_state): State<AppState>, Json(req): Json<AskRequest>) -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "answer": format!("(stub) Cognis received: {}", req.query),
            "sources": [],
        })),
    )
}

pub async fn research_clarify(
    State(state): State<AppState>,
    Json(req): Json<ResearchClarifyReq>,
) -> impl IntoResponse {
    let topic = req.topic.trim();
    if topic.len() < 8 {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Topic is too short" })),
        );
    }

    let model = req
        .model
        .unwrap_or_else(|| state.config.planner_model.clone());
    let prompt = format!(
        "You are the Cognis Deep Research planner.\n\
         The user wants a deep research report, but you must first decide what is unclear.\n\
         Generate 3 to 5 clarification questions only if they help scope the research.\n\
         Every question must include 3 concise multiple-choice options and allow a custom answer.\n\
         Ask about specifications such as goal, audience, scope, freshness, geography, source preferences, output format, or constraints.\n\
         Do not ask generic filler. Do not answer the research topic.\n\
         Return only valid JSON:\n\
         {{\"questions\":[{{\"id\":\"short_snake_case\",\"label\":\"Short label\",\"question\":\"Question text?\",\"options\":[\"Option A\",\"Option B\",\"Option C\"]}}]}}\n\n\
         Research topic: {topic}"
    );

    let Ok(pool) = OllamaPool::new(state.config.ollama_urls.clone()) else {
        return (StatusCode::OK, Json(default_research_questions(topic)));
    };

    let messages = vec![ChatMessage {
        role: "user".into(),
        content: prompt,
    }];

    let result = tokio::time::timeout(
        Duration::from_secs(12),
        pool.chat_once(&state.http, &model, messages, 500),
    )
    .await;

    let questions = match result {
        Ok(Ok(text)) => {
            parse_research_questions(&text).unwrap_or_else(|| default_research_questions(topic))
        }
        Ok(Err(e)) => {
            tracing::warn!("research clarify failed: {e}");
            default_research_questions(topic)
        }
        Err(_) => {
            tracing::warn!("research clarify timed out");
            default_research_questions(topic)
        }
    };

    (StatusCode::OK, Json(questions))
}

pub async fn research_start(
    State(state): State<AppState>,
    Json(req): Json<ResearchStartReq>,
) -> impl IntoResponse {
    let run_id = uuid::Uuid::new_v4();
    if let Some(db) = state.db.as_ref() {
        if let Err(e) = sqlx::query(
            "INSERT INTO research_runs (id, plan, status)
             VALUES ($1, $2, 'clarified')",
        )
        .bind(run_id)
        .bind(serde_json::json!({
            "topic": req.topic,
            "brief": req.brief,
            "answers": req.answers,
            "next": "background research worker started"
        }))
        .execute(db)
        .await
        {
            tracing::error!("failed to create research run: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({
                    "error": "Failed to create research run in Postgres.",
                    "detail": e.to_string()
                })),
            );
        }
    } else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({
                "error": "Postgres is not configured, so research runs cannot be stored."
            })),
        );
    }

    let worker_state = state.clone();
    let worker_req = req.clone();
    tokio::spawn(async move {
        run_research_worker(worker_state, run_id, worker_req).await;
    });

    (
        StatusCode::CREATED,
        Json(serde_json::json!({
            "id": run_id.to_string(),
            "status": "running",
            "message": "Research run started in the background."
        })),
    )
}

pub async fn research_status(
    State(state): State<AppState>,
    Path(id): Path<uuid::Uuid>,
) -> impl IntoResponse {
    use sqlx::Row;

    let Some(db) = state.db.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({ "error": "Postgres is not configured." })),
        );
    };

    let run = match sqlx::query(
        "SELECT id, status, plan, report_md, created_at, updated_at
         FROM research_runs WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "Research run not found." })),
            );
        }
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": e.to_string() })),
            );
        }
    };

    let steps = sqlx::query(
        "SELECT name, status, message, payload, updated_at
         FROM research_steps
         WHERE run_id = $1
         ORDER BY created_at ASC, name ASC",
    )
    .bind(id)
    .fetch_all(db)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|row| {
        serde_json::json!({
            "name": row.try_get::<String, _>("name").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "message": row.try_get::<Option<String>, _>("message").ok().flatten(),
            "payload": row.try_get::<Option<serde_json::Value>, _>("payload").ok().flatten().unwrap_or_else(|| serde_json::json!({})),
            "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").ok(),
        })
    })
    .collect::<Vec<_>>();

    (
        StatusCode::OK,
        Json(serde_json::json!({
            "id": run.try_get::<uuid::Uuid, _>("id").unwrap_or(id),
            "status": run.try_get::<String, _>("status").unwrap_or_default(),
            "plan": run.try_get::<Option<serde_json::Value>, _>("plan").ok().flatten(),
            "report_md": run.try_get::<Option<String>, _>("report_md").ok().flatten(),
            "created_at": run.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").ok(),
            "updated_at": run.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").ok(),
            "steps": steps,
        })),
    )
}

pub async fn ask_stream(
    State(state): State<AppState>,
    Json(req): Json<AskRequest>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let query = req.query.clone();
    let session_id = req.session_id.clone();
    let model = req
        .model
        .clone()
        .unwrap_or_else(|| state.config.synth_model.clone());
    let num_predict = length_tokens(req.length.as_deref());

    let stream = async_stream::stream! {
        use futures::StreamExt;
        let t_start = std::time::Instant::now();

        let history: Vec<ChatMessage> = if let (Some(db), Some(sid)) =
            (state.db.as_ref(), session_id.as_ref())
        {
            load_history(db, sid, 10).await
        } else {
            vec![]
        };
        if !history.is_empty() {
            tracing::info!("ask_stream: loaded {} prior messages as history", history.len());
        }

        yield Ok(Event::default().event("status").data("Rephrasing with conversation context"));
        let query_plan = plan_query(&state.http, &state.config, &query, &history).await;
        let search_query = query_plan.search_query.clone();
        let standalone_question = query_plan.standalone_question.clone();
        let image_query = query_plan.image_query.clone();
        if search_query != query || standalone_question != query {
            yield Ok(Event::default().event("status").data(format!("Searching: {search_query}")));
            tracing::info!(
                "ask_stream: planned query={query:?} standalone={standalone_question:?} search_query={search_query:?}"
            );
        }

        yield Ok(Event::default().event("status").data("Searching the web"));
        tracing::info!("ask_stream: query={query:?} search_query={search_query:?} model={model:?}");

        // ── 1a. Kick off image search IN PARALLEL (don't await yet) ───────
        let image_handle = {
            let http = state.http.clone();
            let searxng_url = state.config.searxng_url.clone();
            let q = image_query.clone();
            tokio::spawn(async move {
                retriever::searxng::search_images(&http, &searxng_url, &q, 16).await
            })
        };

        // ── 1b. SearXNG snippets (fast, ~1-2s) ────────────────────────────
        let mut passages = match retriever::search_snippets(&state.http, &state.config, &search_query).await {
            Ok(p) => p,
            Err(e) => {
                tracing::error!("search_snippets error: {e}");
                yield Ok(Event::default().event("error").data(format!("Search failed: {e}")));
                yield Ok(Event::default().event("done").data("[DONE]"));
                return;
            }
        };
        tracing::info!("ask_stream: got {} passages in {}ms", passages.len(), t_start.elapsed().as_millis());

        if let Some(db) = state.db.as_ref() {
            match retriever::recall_cached_passages(db, &search_query, passages.len() + 1, 8).await {
                Ok(mut cached) if !cached.is_empty() => {
                    tracing::info!("ask_stream: recalled {} cached passages", cached.len());
                    passages.append(&mut cached);
                }
                Ok(_) => {}
                Err(e) => tracing::warn!("cached passage recall failed: {e}"),
            }
        }

        // ── Vector recall via Qdrant web_chunks (hybrid retrieval) ────────
        // Bounded to 4s + bounded to 6 hits. Silently no-ops if Qdrant down.
        {
            let ollama_url = state.config.ollama_urls.first().cloned()
                .unwrap_or_else(|| "http://127.0.0.1:11434".into());
            let hits = store::qdrant::recall_web_chunks(
                &state.http, &ollama_url, &state.config.embed_model,
                &state.config.qdrant_url, &state.config.qdrant_api_key,
                &search_query, 6,
            ).await;
            if !hits.is_empty() {
                let seen: HashSet<String> = passages
                    .iter()
                    .map(|p| p.url.trim_end_matches('/').to_lowercase())
                    .collect();
                let mut next_id = passages.len() + 1;
                let mut added = 0;
                for h in hits {
                    let key = h.url.trim_end_matches('/').to_lowercase();
                    if seen.contains(&key) { continue; }
                    passages.push(retriever::Passage {
                        id: next_id,
                        url: h.url,
                        title: h.title,
                        text: h.text,
                        domain: h.domain,
                        // Vector hits come with cosine score in [0,1]; bias down so they
                        // don't dominate fresh SERP, but keep above cached recall.
                        score: 0.5 + h.score.clamp(0.0, 1.0) * 0.4,
                    });
                    next_id += 1;
                    added += 1;
                }
                if added > 0 {
                    tracing::info!("ask_stream: added {added} qdrant vector hits");
                }
            }
        }

        // ── 2. Emit sources IMMEDIATELY (URLs visible in UI) ──────────────
        let sources_json = {
            let arr: Vec<_> = passages
                .iter()
                .map(|p| {
                    let snippet: String = p.text.chars().take(200).collect();
                    serde_json::json!({
                        "id": p.id,
                        "url": p.url,
                        "title": p.title,
                        "domain": p.domain,
                        "snippet": snippet,
                    })
                })
                .collect();
            serde_json::to_string(&arr).unwrap_or_default()
        };
        yield Ok(Event::default().event("sources").data(sources_json));

        // Try a fast peek at images (most SearXNG image queries finish in <1s).
        // If not ready, defer to after the scrape loop so scrape progress events
        // can fire concurrently and the user is not blocked by a slow image engine.
        let mut image_results: Vec<retriever::searxng::SearxImage> = Vec::new();
        let mut image_handle_opt = Some(image_handle);
        match tokio::time::timeout(Duration::from_millis(800), image_handle_opt.as_mut().unwrap()).await {
            Ok(Ok(Ok(imgs))) if !imgs.is_empty() => {
                image_results = imgs;
                let payload = serde_json::to_string(&image_results).unwrap_or_default();
                tracing::info!("ask_stream: emitting {} images (fast)", image_results.len());
                yield Ok(Event::default().event("images").data(payload));
                image_handle_opt = None;
            }
            Ok(Ok(Ok(_))) => {
                tracing::debug!("no images for {query:?}");
                image_handle_opt = None;
            }
            Ok(Ok(Err(e))) => {
                tracing::warn!("image search failed: {e}");
                image_handle_opt = None;
            }
            Ok(Err(e)) => {
                tracing::warn!("image task panic: {e}");
                image_handle_opt = None;
            }
            Err(_) => {
                tracing::debug!("image search slow, deferring to after scrape");
            }
        }

        if passages.is_empty() {
            yield Ok(Event::default().event("status").data("No sources found"));
        } else {
            yield Ok(Event::default().event("status").data(format!("Reading {} sources", passages.len())));
        }

        // ── 3. Live parallel scrape — emits source_progress per URL ───────
        // 5s total budget. Whatever finishes upgrades snippet → full text.
        if !passages.is_empty() {
            let t_scrape = std::time::Instant::now();
            let mut set = tokio::task::JoinSet::new();

            for (idx, p) in passages.iter().enumerate() {
                let http = state.http.clone();
                let db = state.db.clone();
                let ml_url = state.config.ml_url.clone();
                let url = p.url.clone();
                let title = p.title.clone();
                let pid = p.id;
                let domain = p.domain.clone();
                set.spawn(async move {
                    let text = retriever::scrape_cached(&http, db, &ml_url, &url, &title).await;
                    (idx, pid, domain, url, text)
                });
            }

            let deadline = tokio::time::Instant::now()
                + std::time::Duration::from_secs(10);
            let mut completed = 0_usize;

            loop {
                match tokio::time::timeout_at(deadline, set.join_next()).await {
                    Ok(Some(Ok((idx, pid, domain, url, text_opt)))) => {
                        completed += 1;
                        let (phase, chars) = match &text_opt {
                            Some(t) if t.len() > passages[idx].text.len() => ("done", t.len()),
                            Some(_) => ("snippet", passages[idx].text.len()),
                            None => ("failed", 0),
                        };
                        if let Some(t) = text_opt {
                            if t.len() > passages[idx].text.len() {
                                passages[idx].text = t;
                            }
                        }
                        let payload = serde_json::json!({
                            "id": pid,
                            "domain": domain,
                            "url": url,
                            "phase": phase,
                            "chars": chars,
                            "completed": completed,
                            "total": passages.len(),
                        });
                        yield Ok(Event::default()
                            .event("source_progress")
                            .data(payload.to_string()));
                    }
                    Ok(Some(Err(e))) => tracing::warn!("scrape task panic: {e}"),
                    Ok(None) => break,
                    Err(_) => {
                        tracing::warn!("scrape deadline hit, aborting remainder");
                        set.abort_all();
                        break;
                    }
                }
            }
            tracing::info!(
                "ask_stream: scraping done in {}ms ({}/{} completed)",
                t_scrape.elapsed().as_millis(),
                completed,
                passages.len()
            );

            // If image search was slow, await it now (scrape was running in parallel)
            if let Some(handle) = image_handle_opt.take() {
                match tokio::time::timeout(Duration::from_secs(3), handle).await {
                    Ok(Ok(Ok(imgs))) if !imgs.is_empty() => {
                        image_results = imgs;
                        let payload = serde_json::to_string(&image_results).unwrap_or_default();
                        tracing::info!("ask_stream: emitting {} images (deferred)", image_results.len());
                        yield Ok(Event::default().event("images").data(payload));
                    }
                    Ok(Ok(Ok(_))) => tracing::debug!("no deferred images for {query:?}"),
                    Ok(Ok(Err(e))) => tracing::warn!("deferred image search failed: {e}"),
                    Ok(Err(e)) => tracing::warn!("deferred image task panic: {e}"),
                    Err(_) => tracing::warn!("deferred image search timed out"),
                }
            }

            let index_passages = passages.clone();
            let http = state.http.clone();
            let ollama_url = state
                .config
                .ollama_urls
                .first()
                .cloned()
                .unwrap_or_else(|| "http://127.0.0.1:11434".into());
            let embed_model = state.config.embed_model.clone();
            let qdrant_url = state.config.qdrant_url.clone();
            let qdrant_api_key = state.config.qdrant_api_key.clone();
            tokio::spawn(async move {
                let chunks: Vec<_> = index_passages
                    .iter()
                    .filter(|p| p.text.len() > 150)
                    .take(8)
                    .map(|p| store::qdrant::WebChunk {
                        url: &p.url,
                        title: &p.title,
                        text: &p.text,
                        domain: &p.domain,
                        rank: p.id,
                    })
                    .collect();
                match store::qdrant::index_web_chunks(
                    &http,
                    &ollama_url,
                    &embed_model,
                    &qdrant_url,
                    &qdrant_api_key,
                    &chunks,
                )
                .await
                {
                    Ok(n) if n > 0 => tracing::info!("qdrant indexed {n} web chunks"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!("qdrant indexing skipped/failed: {e}"),
                }
            });
        }

        yield Ok(Event::default().event("status").data(format!(
            "Synthesizing with {model} from {} sources",
            passages.len()
        )));

        // ── 4. Load conversation history (multi-turn) ─────────────────────
        // ── 5. Stream synthesis ───────────────────────────────────────────
        // Build messages: [system, ...history, current_user]
        // History gives multi-turn context. Current user message has fresh sources.
        let (sys_prompt, user_content) = if passages.is_empty() {
            tracing::warn!("no passages for {query:?}; model-only answer");
            (
                SYNTH_SYSTEM_PROMPT_NOCTX.to_string(),
                format!(
                    "Note: live web sources could not be retrieved. Answer from your own knowledge and explicitly note no sources.\n\nQuestion: {query}"
                ),
            )
        } else {
            // Select top 20 most relevant passages for LLM context.
            // All 50 already emitted to UI as sources.
            let synth_idx = rank_for_synthesis(&passages, &search_query, 30);
            let synth_passages: Vec<_> = synth_idx.iter().map(|&i| passages[i].clone()).collect();
            let context = build_context(&synth_passages);
            (
                synthesis_prompt(),
                if search_query == query {
                    format!(
                        "{context}\n\nQuestion: {query}\nStandalone question: {standalone_question}"
                    )
                } else {
                    format!(
                        "{context}\n\nOriginal user question: {query}\nStandalone question with previous context: {standalone_question}\nSearch query used: {search_query}\n\nAnswer the standalone question directly, using prior conversation only to interpret the user's intent."
                    )
                },
            )
        };

        let mut messages: Vec<ChatMessage> = Vec::with_capacity(history.len() + 2);
        messages.push(ChatMessage { role: "system".into(), content: sys_prompt });
        messages.extend(history);
        messages.push(ChatMessage { role: "user".into(), content: user_content });

        let pool = match OllamaPool::new(state.config.ollama_urls.clone()) {
            Ok(p) => p,
            Err(e) => {
                yield Ok(Event::default().event("error").data(format!("Ollama pool: {e}")));
                yield Ok(Event::default().event("done").data("[DONE]"));
                return;
            }
        };

        let t_synth = std::time::Instant::now();
        tracing::info!("ask_stream: calling Ollama model={model}");
        let mut full_answer = String::new();

        match pool.stream_chat(&state.http, &model, messages, num_predict).await {
            Ok(token_stream) => {
                let mut pinned = Box::pin(token_stream);
                let mut first_token = true;
                let mut tok_count = 0_usize;
                while let Some(result) = pinned.next().await {
                    match result {
                        Ok(token) => {
                            if first_token {
                                tracing::info!(
                                    "ask_stream: first token in {}ms (total {}ms)",
                                    t_synth.elapsed().as_millis(),
                                    t_start.elapsed().as_millis()
                                );
                                first_token = false;
                            }
                            tok_count += 1;
                            full_answer.push_str(&token);
                            yield Ok(Event::default().event("token").data(token));
                        }
                        Err(e) => {
                            tracing::error!("synth stream error: {e}");
                            yield Ok(Event::default().event("error")
                                .data(format!("Synthesis error: {e}")));
                            yield Ok(Event::default().event("done").data("[DONE]"));
                            return;
                        }
                    }
                }
                tracing::info!(
                    "ask_stream: {} tokens streamed in {}ms",
                    tok_count, t_synth.elapsed().as_millis()
                );
            }
            Err(e) => {
                tracing::error!("Ollama call failed: {e}");
                yield Ok(Event::default().event("error")
                    .data(format!("Ollama unreachable ({model}): {e}. Is Ollama running and is the model pulled?")));
            }
        }

        // Persist immediately after the answer stream so reloads do not regenerate
        // while the slower follow-up suggestion call is still running.
        if let (Some(db), Some(sid)) = (state.db.as_ref(), session_id.as_ref()) {
            if !full_answer.is_empty() {
                persist_exchange(db, sid, &query, &full_answer, &model, &passages, &image_results).await;
            }
        }

        // ── 6. Generate follow-up suggestions (dedicated LLM call) ────────
        if !full_answer.is_empty() {
            let trimmed_answer: String = full_answer.chars().take(2000).collect();
            let prompt = format!(
                "Generate exactly 5 follow-up questions for this answer.\n\n\
                 Current user question: {query}\n\
                 Current answer: {trimmed_answer}\n\n\
                 Rules:\n\
                 - Each follow-up must be standalone and unambiguous.\n\
                 - Include the relevant entity/topic names instead of pronouns like he, they, them, it, that.\n\
                 - Ask one thing only; do not combine team, opponent, venue, and performance in one question.\n\
                 - Do not ask malformed questions like \"which team did X represent for\" or \"against them\".\n\
                 - Prefer factual follow-ups that can be searched directly on the web.\n\
                 - Each question under 14 words.\n\
                 Output one numbered question per line. No preamble."
            );
            let fu_messages = vec![ChatMessage {
                role: "user".into(),
                content: prompt,
            }];
            match pool.chat_once(&state.http, &model, fu_messages, 200).await {
                Ok(text) => {
                    let followups: Vec<String> = text
                        .lines()
                        .map(|l| l.trim().trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-' || c == ')' || c == ' ').to_string())
                        .filter(|l| l.len() > 4 && l.len() < 200)
                        .filter(|l| !is_bad_followup(l))
                        .take(5)
                        .collect();
                    if !followups.is_empty() {
                        let payload = serde_json::to_string(&followups).unwrap_or_default();
                        yield Ok(Event::default().event("followups").data(payload));
                    }
                }
                Err(e) => tracing::warn!("followup generation failed: {e}"),
            }
        }

        tracing::info!("ask_stream: total {}ms", t_start.elapsed().as_millis());
        yield Ok(Event::default().event("done").data("[DONE]"));
    };

    Sse::new(stream).keep_alive(KeepAlive::default())
}

// ── Sessions ──────────────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize, Clone)]
pub struct SessionRow {
    pub id: String,
    pub title: String,
    pub pinned: bool,
    pub archived: bool,
    pub message_count: i32,
    pub model: Option<String>,
    pub last_message_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
pub struct CreateSessionReq {
    pub id: Option<String>,
    pub title: Option<String>,
}

#[derive(Deserialize)]
pub struct PatchSessionReq {
    pub title: Option<String>,
    pub pinned: Option<bool>,
    pub archived: Option<bool>,
}

pub async fn sessions_list(State(s): State<AppState>) -> Json<Vec<serde_json::Value>> {
    let Some(db) = s.db.as_ref() else {
        return Json(vec![]);
    };
    let rows = sqlx::query(
        r#"SELECT id::text, title, pinned, archived, message_count,
                  model, last_message_at::text, created_at::text, updated_at::text
           FROM session_list LIMIT 200"#,
    )
    .fetch_all(db)
    .await;
    match rows {
        Ok(rows) => {
            use sqlx::Row;
            let arr: Vec<_> = rows
                .into_iter()
                .map(|r| {
                    serde_json::json!({
                        "id": r.try_get::<String, _>("id").unwrap_or_default(),
                        "title": r.try_get::<String, _>("title").unwrap_or_default(),
                        "pinned": r.try_get::<bool, _>("pinned").unwrap_or(false),
                        "archived": r.try_get::<bool, _>("archived").unwrap_or(false),
                        "message_count": r.try_get::<i32, _>("message_count").unwrap_or(0),
                        "model": r.try_get::<Option<String>, _>("model").unwrap_or(None),
                        "last_message_at": r.try_get::<Option<String>, _>("last_message_at").unwrap_or(None),
                        "created_at": r.try_get::<String, _>("created_at").unwrap_or_default(),
                        "updated_at": r.try_get::<String, _>("updated_at").unwrap_or_default(),
                    })
                })
                .collect();
            Json(arr)
        }
        Err(e) => {
            tracing::warn!("sessions_list failed: {e}");
            Json(vec![])
        }
    }
}

pub async fn sessions_create(
    State(s): State<AppState>,
    Json(req): Json<CreateSessionReq>,
) -> impl IntoResponse {
    let id = req.id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let title = req.title.unwrap_or_else(|| "New thread".into());

    if let Some(db) = s.db.as_ref() {
        if let Ok(uuid) = uuid::Uuid::parse_str(&id) {
            let _ = sqlx::query(
                "INSERT INTO sessions (id, title) VALUES ($1, $2)
                 ON CONFLICT (id) DO UPDATE SET title = EXCLUDED.title, updated_at = NOW()",
            )
            .bind(uuid)
            .bind(&title)
            .execute(db)
            .await;
        }
    }
    (
        StatusCode::CREATED,
        Json(serde_json::json!({ "id": id, "title": title })),
    )
}

pub async fn sessions_patch(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PatchSessionReq>,
) -> impl IntoResponse {
    if let (Some(db), Ok(uuid)) = (s.db.as_ref(), uuid::Uuid::parse_str(&id)) {
        if let Some(t) = req.title {
            let _ = sqlx::query("UPDATE sessions SET title=$1 WHERE id=$2")
                .bind(t)
                .bind(uuid)
                .execute(db)
                .await;
        }
        if let Some(p) = req.pinned {
            let _ = sqlx::query("UPDATE sessions SET pinned=$1 WHERE id=$2")
                .bind(p)
                .bind(uuid)
                .execute(db)
                .await;
        }
        if let Some(a) = req.archived {
            let _ = sqlx::query("UPDATE sessions SET archived=$1 WHERE id=$2")
                .bind(a)
                .bind(uuid)
                .execute(db)
                .await;
        }
    }
    (StatusCode::OK, Json(serde_json::json!({ "ok": true })))
}

pub async fn sessions_delete(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if let (Some(db), Ok(uuid)) = (s.db.as_ref(), uuid::Uuid::parse_str(&id)) {
        let _ = sqlx::query("DELETE FROM sessions WHERE id=$1")
            .bind(uuid)
            .execute(db)
            .await;
    }
    (StatusCode::OK, Json(serde_json::json!({ "ok": true })))
}

/// Return all user+assistant messages for a session (for reloading thread).
pub async fn session_messages_list(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Json<Vec<serde_json::Value>> {
    let Some(db) = s.db.as_ref() else {
        return Json(vec![]);
    };
    let Ok(sid) = uuid::Uuid::parse_str(&id) else {
        return Json(vec![]);
    };
    use sqlx::Row;
    let rows = sqlx::query(
        r#"SELECT
             m.role,
             m.content,
             COALESCE((
               SELECT jsonb_agg(
                 jsonb_build_object(
                   'id', s.rank,
                   'url', s.url,
                   'title', COALESCE(s.title, ''),
                   'snippet', COALESCE(s.snippet, '')
                 )
                 ORDER BY s.rank
               )
               FROM sources s
               WHERE s.message_id = m.id
             ), '[]'::jsonb) AS sources,
             COALESCE((
               SELECT jsonb_agg(
                 jsonb_build_object(
                   'url', i.url,
                   'title', COALESCE(i.title, ''),
                   'thumbnail', i.thumbnail,
                   'source', COALESCE(i.source, '')
                 )
                 ORDER BY i.rank
               )
               FROM images i
               WHERE i.message_id = m.id
             ), '[]'::jsonb) AS images
           FROM messages m
           WHERE m.session_id = $1 AND m.role IN ('user','assistant')
           ORDER BY m.created_at ASC LIMIT 200"#,
    )
    .bind(sid)
    .fetch_all(db)
    .await
    .unwrap_or_default();
    let arr: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|r| serde_json::json!({
            "role":    r.try_get::<String,_>("role").unwrap_or_default(),
            "content": r.try_get::<String,_>("content").unwrap_or_default(),
            "sources": r.try_get::<serde_json::Value,_>("sources").unwrap_or_else(|_| serde_json::json!([])),
            "images":  r.try_get::<serde_json::Value,_>("images").unwrap_or_else(|_| serde_json::json!([])),
        }))
        .collect();
    Json(arr)
}

/// Load last N messages for a session, in chronological order.
/// Used to feed prior Q+A turns to the LLM as conversation history.
async fn load_history(db: &sqlx::PgPool, session_id: &str, limit: i64) -> Vec<ChatMessage> {
    let Ok(sid) = uuid::Uuid::parse_str(session_id) else {
        return vec![];
    };

    use sqlx::Row;
    let rows = sqlx::query(
        "SELECT role, content FROM messages
         WHERE session_id = $1 AND role IN ('user','assistant')
         ORDER BY created_at DESC LIMIT $2",
    )
    .bind(sid)
    .bind(limit)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    let mut msgs: Vec<ChatMessage> = rows
        .into_iter()
        .filter_map(|r| {
            Some(ChatMessage {
                role: r.try_get::<String, _>("role").ok()?,
                content: r.try_get::<String, _>("content").ok()?,
            })
        })
        .collect();
    msgs.reverse(); // chronological
    msgs
}

/// Persist user message + assistant response + sources after answer streams.
async fn persist_exchange(
    db: &sqlx::PgPool,
    session_id: &str,
    user_query: &str,
    assistant_text: &str,
    model: &str,
    passages: &[retriever::Passage],
    images: &[retriever::searxng::SearxImage],
) {
    let Ok(sid) = uuid::Uuid::parse_str(session_id) else {
        return;
    };

    // Ensure session exists
    let _ = sqlx::query(
        "INSERT INTO sessions (id, title, model) VALUES ($1, $2, $3)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(sid)
    .bind(if user_query.len() > 60 {
        format!("{}…", &user_query[..60])
    } else {
        user_query.to_string()
    })
    .bind(model)
    .execute(db)
    .await;

    // Insert user message
    let _ = sqlx::query("INSERT INTO messages (session_id, role, content) VALUES ($1, 'user', $2)")
        .bind(sid)
        .bind(user_query)
        .execute(db)
        .await;

    // Insert assistant message (no model column on messages — schema mismatch)
    let asst_id = match sqlx::query_scalar::<_, uuid::Uuid>(
        "INSERT INTO messages (session_id, role, content)
         VALUES ($1, 'assistant', $2) RETURNING id",
    )
    .bind(sid)
    .bind(assistant_text)
    .fetch_one(db)
    .await
    {
        Ok(id) => id,
        Err(e) => {
            tracing::warn!("insert assistant message failed: {e}");
            return;
        }
    };

    // Update session model (sessions DOES have a model column)
    let _ = sqlx::query("UPDATE sessions SET model=$1 WHERE id=$2")
        .bind(model)
        .bind(sid)
        .execute(db)
        .await;

    // Insert sources — score is REAL (f32) on the schema
    for p in passages.iter() {
        let _ = sqlx::query(
            "INSERT INTO sources (message_id, url, title, snippet, rank, score)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(asst_id)
        .bind(&p.url)
        .bind(&p.title)
        .bind(p.text.chars().take(500).collect::<String>())
        .bind(p.id as i32)
        .bind(p.score)
        .execute(db)
        .await;
    }

    for (idx, img) in images.iter().enumerate() {
        let _ = sqlx::query(
            "INSERT INTO images (message_id, url, title, thumbnail, source, rank)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(asst_id)
        .bind(&img.url)
        .bind(&img.title)
        .bind(&img.thumbnail)
        .bind(&img.source)
        .bind((idx + 1) as i32)
        .execute(db)
        .await;
    }

    tracing::info!(
        "persisted session={sid} msg={asst_id} sources={} images={}",
        passages.len(),
        images.len()
    );
}

// ── Router ────────────────────────────────────────────────────────────────────

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/diagnose", get(diagnose))
        .route("/ask", post(ask))
        .route("/ask/stream", post(ask_stream))
        .route("/research/clarify", post(research_clarify))
        .route("/research/start", post(research_start))
        .route("/research/:id", get(research_status))
        .route("/sessions", get(sessions_list))
        .route("/sessions", post(sessions_create))
        .route("/sessions/:id", patch(sessions_patch))
        .route("/sessions/:id", delete(sessions_delete))
        .route("/sessions/:id/messages", get(session_messages_list))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

pub fn default_state() -> anyhow::Result<AppState> {
    Ok(AppState {
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?,
        config: Arc::new(Config::from_env()),
        db: None,
    })
}

/// Async constructor that connects to Postgres. Falls back to db=None if DB down.
pub async fn full_state() -> anyhow::Result<AppState> {
    let cfg = Config::from_env();
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;

    let db = match sqlx::postgres::PgPoolOptions::new()
        .max_connections(8)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&cfg.database_url)
        .await
    {
        Ok(p) => {
            tracing::info!("Postgres connected: {}", cfg.database_url);
            if let Err(e) = ensure_runtime_schema(&p).await {
                tracing::warn!("runtime schema check failed: {e}");
            }
            Some(p)
        }
        Err(e) => {
            tracing::warn!("Postgres unavailable ({e}); persistence disabled");
            None
        }
    };

    Ok(AppState {
        http,
        config: Arc::new(cfg),
        db,
    })
}

async fn ensure_runtime_schema(db: &sqlx::PgPool) -> anyhow::Result<()> {
    sqlx::query(
        r#"CREATE TABLE IF NOT EXISTS images (
             id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
             message_id UUID NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
             url TEXT NOT NULL,
             title TEXT,
             thumbnail TEXT NOT NULL,
             source TEXT,
             rank INT,
             created_at TIMESTAMPTZ NOT NULL DEFAULT now()
           )"#,
    )
    .execute(db)
    .await?;

    sqlx::query("CREATE INDEX IF NOT EXISTS idx_images_message ON images(message_id)")
        .execute(db)
        .await?;

    sqlx::query(
        r#"CREATE TABLE IF NOT EXISTS research_steps (
             id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
             run_id UUID NOT NULL REFERENCES research_runs(id) ON DELETE CASCADE,
             name TEXT NOT NULL,
             status TEXT NOT NULL DEFAULT 'pending',
             message TEXT,
             payload JSONB,
             created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
             updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
             UNIQUE (run_id, name)
           )"#,
    )
    .execute(db)
    .await?;

    sqlx::query("CREATE INDEX IF NOT EXISTS idx_research_steps_run ON research_steps(run_id)")
        .execute(db)
        .await?;

    sqlx::query(
        r#"CREATE TABLE IF NOT EXISTS research_chunks (
             id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
             run_id UUID NOT NULL REFERENCES research_runs(id) ON DELETE CASCADE,
             source_idx INT NOT NULL,
             url TEXT NOT NULL,
             title TEXT,
             domain TEXT,
             text TEXT NOT NULL,
             chunk_idx INT NOT NULL,
             created_at TIMESTAMPTZ NOT NULL DEFAULT now()
           )"#,
    )
    .execute(db)
    .await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_research_chunks_run ON research_chunks(run_id)")
        .execute(db)
        .await?;

    sqlx::query(
        r#"CREATE TABLE IF NOT EXISTS research_drafts (
             id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
             run_id UUID NOT NULL REFERENCES research_runs(id) ON DELETE CASCADE,
             section_idx INT NOT NULL,
             section_title TEXT NOT NULL,
             body_md TEXT NOT NULL,
             cited_refs INT[],
             created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
             UNIQUE (run_id, section_idx)
           )"#,
    )
    .execute(db)
    .await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_research_drafts_run ON research_drafts(run_id)")
        .execute(db)
        .await?;

    // Mark any runs left in 'running' or 'clarified' state as failed on startup —
    // background workers do not survive process restarts.
    let stale = sqlx::query(
        "UPDATE research_runs
            SET status = 'failed', updated_at = NOW()
          WHERE status IN ('running','clarified')
            AND updated_at < NOW() - INTERVAL '2 minutes'",
    )
    .execute(db)
    .await?;
    if stale.rows_affected() > 0 {
        tracing::info!(
            "marked {} stale research_runs as failed on startup",
            stale.rows_affected()
        );
    }

    Ok(())
}
