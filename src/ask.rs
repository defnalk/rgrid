use anyhow::{Context, Result};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;

use crate::claude::client::{ChatMessage, ClaudeClient, StreamEvent};
use crate::claude::SYSTEM_PROMPT;
use crate::data::model::Dataset;

pub async fn run(
    client: ClaudeClient,
    dataset: Arc<Dataset>,
    country: &str,
    question: &str,
) -> Result<()> {
    let prompt = format!("[selected: {country}]\n\n{question}");
    let history = vec![ChatMessage::user_text(prompt)];
    let (tx, mut rx) = mpsc::channel::<StreamEvent>(64);
    let stream_dataset = dataset.clone();
    let task = tokio::spawn(async move {
        client
            .converse(SYSTEM_PROMPT, history, stream_dataset, tx)
            .await
    });

    let mut stdout = tokio::io::stdout();
    while let Some(ev) = rx.recv().await {
        match ev {
            StreamEvent::Token(t) => {
                stdout.write_all(t.as_bytes()).await.ok();
                stdout.flush().await.ok();
            }
            StreamEvent::ToolUse { name, input } => {
                let line = format!("\n[tool {name} {input}]\n");
                stdout.write_all(line.as_bytes()).await.ok();
            }
            StreamEvent::Done { .. } => {
                stdout.write_all(b"\n").await.ok();
                break;
            }
            StreamEvent::Error(e) => {
                anyhow::bail!("stream error: {e}");
            }
        }
    }

    task.await.context("converse task")??;
    Ok(())
}
