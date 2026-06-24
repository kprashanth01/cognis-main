use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[derive(Default)]
struct ThinkingStripper {
    in_think: bool,
}

impl ThinkingStripper {
    fn strip_chunk(&mut self, input: &str) -> String {
        let mut rest = input;
        let mut out = String::new();

        while !rest.is_empty() {
            if self.in_think {
                if let Some(end) = rest.find("</think>") {
                    rest = &rest[end + "</think>".len()..];
                    self.in_think = false;
                } else {
                    return out;
                }
            } else if let Some(start) = rest.find("<think>") {
                out.push_str(&rest[..start]);
                rest = &rest[start + "<think>".len()..];
                self.in_think = true;
            } else {
                out.push_str(rest);
                break;
            }
        }

        out
    }
}

fn strip_thinking_text(input: &str) -> String {
    let mut stripper = ThinkingStripper::default();
    stripper.strip_chunk(input)
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OllamaChatChunk {
    pub message: Option<OllamaChatChunkMsg>,
    #[serde(default)]
    pub done: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OllamaChatChunkMsg {
    pub content: String,
}

pub struct OllamaPool {
    urls: Vec<String>,
    counter: AtomicUsize,
}

impl OllamaPool {
    pub fn new(urls: Vec<String>) -> anyhow::Result<Self> {
        let urls: Vec<_> = urls.into_iter().filter(|u| !u.is_empty()).collect();
        if urls.is_empty() {
            anyhow::bail!("OLLAMA_URLS must contain at least one non-empty URL");
        }
        Ok(Self {
            urls,
            counter: AtomicUsize::new(0),
        })
    }

    pub fn next_url(&self) -> &str {
        let idx = self.counter.fetch_add(1, Ordering::Relaxed) % self.urls.len();
        &self.urls[idx]
    }

    /// Non-streaming one-shot chat. Returns full response text.
    pub async fn chat_once(
        &self,
        http: &reqwest::Client,
        model: &str,
        messages: Vec<ChatMessage>,
        num_predict: i32,
    ) -> anyhow::Result<String> {
        let url = format!("{}/api/chat", self.next_url());
        let body = serde_json::json!({
            "model": model,
            "messages": messages,
            "stream": false,
            "think": false,
            "options": {
                "temperature": 0.4,
                "num_ctx": 8192,
                "num_predict": num_predict,
            },
        });

        let mut last_err: Option<reqwest::Error> = None;
        let mut resp_result = None;
        for attempt in 0..2u32 {
            match http
                .post(&url)
                .json(&body)
                .timeout(Duration::from_secs(60))
                .send()
                .await
            {
                Ok(r) => {
                    resp_result = Some(r);
                    break;
                }
                Err(e) => {
                    tracing::warn!("Ollama chat_once attempt {}: {e}", attempt + 1);
                    last_err = Some(e);
                    if attempt == 0 {
                        tokio::time::sleep(Duration::from_secs(3)).await;
                    }
                }
            }
        }
        let resp: serde_json::Value = match resp_result {
            Some(r) => r.error_for_status()?.json().await?,
            None => return Err(anyhow::anyhow!("{}", last_err.unwrap())),
        };

        let content = resp
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .to_string();
        Ok(strip_thinking_text(&content).trim().to_string())
    }

    /// Stream tokens from Ollama /api/chat.
    pub async fn stream_chat(
        &self,
        http: &reqwest::Client,
        model: &str,
        messages: Vec<ChatMessage>,
        num_predict: i32,
    ) -> anyhow::Result<impl futures::Stream<Item = anyhow::Result<String>>> {
        let url = format!("{}/api/chat", self.next_url());

        let body = serde_json::json!({
            "model": model,
            "messages": messages,
            "stream": true,
            "think": false,
            "options": {
                "temperature": 0.3,
                "num_ctx": 16384,
                "num_predict": num_predict,
            },
        });

        // Retry once on connection failure (Ollama may be loading a model).
        let response = {
            let mut last_err: Option<reqwest::Error> = None;
            let mut result = None;
            for attempt in 0..2u32 {
                match http
                    .post(&url)
                    .json(&body)
                    .timeout(Duration::from_secs(90))
                    .send()
                    .await
                {
                    Ok(r) => {
                        result = Some(r);
                        break;
                    }
                    Err(e) => {
                        tracing::warn!("Ollama attempt {}: {e}", attempt + 1);
                        last_err = Some(e);
                        if attempt == 0 {
                            tokio::time::sleep(Duration::from_secs(3)).await;
                        }
                    }
                }
            }
            match result {
                Some(r) => r.error_for_status()?,
                None => return Err(anyhow::anyhow!("{}", last_err.unwrap())),
            }
        };

        let stream = async_stream::try_stream! {
            use futures::StreamExt;
            let mut bytes_stream = response.bytes_stream();
            let mut buf = String::new();
            let mut thinking = ThinkingStripper::default();

            while let Some(chunk) = bytes_stream.next().await {
                let bytes = chunk.map_err(|e| anyhow::anyhow!("{e}"))?;
                let text = std::str::from_utf8(&bytes)
                    .map_err(|e| anyhow::anyhow!("UTF-8: {e}"))?;
                buf.push_str(text);

                while let Some(nl) = buf.find('\n') {
                    let line = buf[..nl].trim().to_string();
                    buf = buf[nl + 1..].to_string();
                    if line.is_empty() { continue; }

                    match serde_json::from_str::<OllamaChatChunk>(&line) {
                        Ok(chunk) => {
                            if let Some(msg) = chunk.message {
                                if !msg.content.is_empty() {
                                    // Strip Qwen3 <think>...</think> blocks if think:false is ignored.
                                    let cleaned = thinking.strip_chunk(&msg.content);
                                    if !cleaned.is_empty() {
                                        yield cleaned;
                                    }
                                }
                            }
                            if chunk.done { return; }
                        }
                        Err(e) => {
                            tracing::warn!("Ollama NDJSON parse: {e}");
                        }
                    }
                }
            }
        };

        Ok(stream)
    }
}
