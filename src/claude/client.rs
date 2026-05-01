use anyhow::{anyhow, Context, Result};
use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::mpsc;

use super::tools::{query_grid, query_grid_schema, QueryGridArgs};
use crate::data::model::Dataset;

const ANTHROPIC_VERSION: &str = "2023-06-01";
const API_URL: &str = "https://api.anthropic.com/v1/messages";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    pub content: Value,
}

impl ChatMessage {
    pub fn user_text(text: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: Value::String(text.into()),
        }
    }
}

#[derive(Debug, Clone)]
pub enum StreamEvent {
    Token(String),
    ToolUse {
        name: String,
        input: Value,
    },
    Done {
        stop_reason: String,
        history: Vec<ChatMessage>,
    },
    Error(String),
}

#[derive(Debug, Clone)]
pub struct ClaudeClient {
    api_key: String,
    model: String,
    base_url: String,
    http: reqwest::Client,
}

impl ClaudeClient {
    pub fn from_env(model: impl Into<String>) -> Result<Self> {
        let api_key = std::env::var("ANTHROPIC_API_KEY")
            .context("ANTHROPIC_API_KEY not set; export it to use the chat pane")?;
        Ok(Self::new(api_key, model, API_URL))
    }

    pub fn new(
        api_key: impl Into<String>,
        model: impl Into<String>,
        base_url: impl Into<String>,
    ) -> Self {
        Self {
            api_key: api_key.into(),
            model: model.into(),
            base_url: base_url.into(),
            http: reqwest::Client::builder()
                .user_agent(concat!("rgrid/", env!("CARGO_PKG_VERSION")))
                .build()
                .expect("reqwest client"),
        }
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub async fn converse(
        &self,
        system: &str,
        history: Vec<ChatMessage>,
        dataset: Arc<Dataset>,
        tx: mpsc::Sender<StreamEvent>,
    ) -> Result<Vec<ChatMessage>> {
        let mut messages = history;
        for _hop in 0..6 {
            let (assistant_msg, stop_reason, tool_calls) =
                self.stream_once(system, &messages, &tx).await?;
            messages.push(assistant_msg);
            if stop_reason != "tool_use" || tool_calls.is_empty() {
                let _ = tx
                    .send(StreamEvent::Done {
                        stop_reason,
                        history: messages.clone(),
                    })
                    .await;
                return Ok(messages);
            }
            let mut results = Vec::new();
            for (id, name, input) in tool_calls {
                let result = run_tool(&dataset, &name, &input);
                let _ = tx
                    .send(StreamEvent::ToolUse {
                        name: name.clone(),
                        input: input.clone(),
                    })
                    .await;
                results.push(json!({
                    "type": "tool_result",
                    "tool_use_id": id,
                    "content": result.to_string(),
                }));
            }
            messages.push(ChatMessage {
                role: Role::User,
                content: Value::Array(results),
            });
        }
        let _ = tx
            .send(StreamEvent::Error("tool loop exceeded 6 hops".into()))
            .await;
        Ok(messages)
    }

    async fn stream_once(
        &self,
        system: &str,
        messages: &[ChatMessage],
        tx: &mpsc::Sender<StreamEvent>,
    ) -> Result<(ChatMessage, String, Vec<(String, String, Value)>)> {
        let body = json!({
            "model": self.model,
            "max_tokens": 4096,
            "stream": true,
            "system": system,
            "tools": [query_grid_schema()],
            "messages": messages.iter().map(|m| json!({
                "role": match m.role { Role::User => "user", Role::Assistant => "assistant" },
                "content": m.content,
            })).collect::<Vec<_>>(),
        });

        let req = self
            .http
            .post(&self.base_url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .json(&body);

        let resp = req.send().await.context("posting to Anthropic API")?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(anyhow!("anthropic API {status}: {text}"));
        }

        let mut stream = resp.bytes_stream().eventsource();
        let mut blocks: Vec<Block> = Vec::new();
        let mut stop_reason = String::new();

        while let Some(ev) = stream.next().await {
            let ev = ev.context("SSE event")?;
            if ev.event == "ping" || ev.data.is_empty() {
                continue;
            }
            let data: Value = serde_json::from_str(&ev.data).context("parsing SSE data")?;
            let kind = data.get("type").and_then(Value::as_str).unwrap_or("");
            match kind {
                "message_start" => {}
                "content_block_start" => {
                    let idx = data["index"].as_u64().unwrap_or(0) as usize;
                    let cb = &data["content_block"];
                    let block_type = cb.get("type").and_then(Value::as_str).unwrap_or("");
                    while blocks.len() <= idx {
                        blocks.push(Block::default());
                    }
                    if block_type == "tool_use" {
                        blocks[idx] = Block::ToolUse {
                            id: cb["id"].as_str().unwrap_or_default().to_owned(),
                            name: cb["name"].as_str().unwrap_or_default().to_owned(),
                            input_json: String::new(),
                        };
                    } else if block_type == "text" {
                        blocks[idx] = Block::Text(String::new());
                    }
                }
                "content_block_delta" => {
                    let idx = data["index"].as_u64().unwrap_or(0) as usize;
                    let d = &data["delta"];
                    let dt = d.get("type").and_then(Value::as_str).unwrap_or("");
                    if idx >= blocks.len() {
                        continue;
                    }
                    match dt {
                        "text_delta" => {
                            if let Some(t) = d["text"].as_str() {
                                if let Block::Text(s) = &mut blocks[idx] {
                                    s.push_str(t);
                                }
                                let _ = tx.send(StreamEvent::Token(t.to_owned())).await;
                            }
                        }
                        "input_json_delta" => {
                            if let Some(t) = d["partial_json"].as_str() {
                                if let Block::ToolUse { input_json, .. } = &mut blocks[idx] {
                                    input_json.push_str(t);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                "content_block_stop" => {}
                "message_delta" => {
                    if let Some(s) = data["delta"]["stop_reason"].as_str() {
                        stop_reason = s.to_owned();
                    }
                }
                "message_stop" => break,
                "error" => {
                    let msg = data["error"]["message"].as_str().unwrap_or("unknown");
                    let _ = tx.send(StreamEvent::Error(msg.to_owned())).await;
                    return Err(anyhow!("API error: {msg}"));
                }
                _ => {}
            }
        }

        let mut content = Vec::new();
        let mut tool_calls = Vec::new();
        for b in &blocks {
            match b {
                Block::Text(s) => content.push(json!({"type": "text", "text": s})),
                Block::ToolUse {
                    id,
                    name,
                    input_json,
                } => {
                    let input: Value = if input_json.is_empty() {
                        json!({})
                    } else {
                        serde_json::from_str(input_json).unwrap_or(Value::Null)
                    };
                    content.push(json!({
                        "type": "tool_use",
                        "id": id,
                        "name": name,
                        "input": input,
                    }));
                    tool_calls.push((id.clone(), name.clone(), input));
                }
                Block::Empty => {}
            }
        }
        let assistant = ChatMessage {
            role: Role::Assistant,
            content: Value::Array(content),
        };
        Ok((assistant, stop_reason, tool_calls))
    }
}

#[derive(Debug, Default)]
enum Block {
    #[default]
    Empty,
    Text(String),
    ToolUse {
        id: String,
        name: String,
        input_json: String,
    },
}

fn run_tool(ds: &Dataset, name: &str, input: &Value) -> Value {
    if name == "query_grid" {
        match serde_json::from_value::<QueryGridArgs>(input.clone()) {
            Ok(args) => query_grid(ds, &args),
            Err(e) => json!({"error": format!("bad arguments: {e}")}),
        }
    } else {
        json!({"error": format!("unknown tool: {name}")})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_serializes_lowercase() {
        let v = serde_json::to_value(Role::User).unwrap();
        assert_eq!(v, Value::String("user".into()));
    }

    #[test]
    fn user_text_message_shape() {
        let m = ChatMessage::user_text("hi");
        assert_eq!(m.role, Role::User);
        assert_eq!(m.content, Value::String("hi".into()));
    }

    #[test]
    fn run_tool_unknown() {
        let ds = Dataset::default();
        let v = run_tool(&ds, "nope", &json!({}));
        assert!(v["error"].is_string());
    }
}
