//! Port of `packages/core/src/session/prompt.ts` and `runner/llm.ts` (the agent loop).

use super::schema::{Message, Part, ToolState};
use super::Session;
use opencode_ai::{ChatMessage, Event as ProviderEvent, Request, ToolDefinition};
use crate::error::{Error, Result};
use opencode_util::uid;
use opencode_config::Config;
use opencode_plugin_abi::Registry;
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::mpsc;

pub type TextSink = Arc<dyn Fn(&str) + Send + Sync>;


/// `prompt(session, config, registry)` in Rust.
pub async fn prompt(
    session: &mut Session,
    config: &Config,
    registry: &Registry,
    on_text: Option<TextSink>,
) -> Result<Message> {
    let (provider_id, model_id) = config.model();

    // Compaction: mirror the TS session runner when history grows beyond the threshold.
    if session.messages.len() > 40 {
        let history = super::history::History {
            messages: session.messages.clone(),
        };
        let compacted = super::compaction::compact(&history, 20);
        session.messages = compacted.messages;
        session.bus.publish(crate::event::Event::Compaction {
            session_id: session.info.id.clone(),
            summary: compacted.summary,
        });
    }

    let provider = opencode_ai::provider::create_with_layers(&provider_id, config.retry_attempts);
    let fallback = opencode_ai::provider::create("mock");
    let max_steps = super::runner::max_steps::limit(config);
    let mut last = None;
    let mut tokens: u64 = 0;

    for _step in 0..max_steps {
        let request = build_request(session, config, registry, model_id.clone());
        let (tx, mut rx) = mpsc::channel(256);
        let task_provider = provider.clone();
        let task_fallback = fallback.clone();
        let task_request = request.clone();
        let attempts = config.retry_attempts;
        tokio::spawn(async move {
            if let Err(error) = super::runner::retry::stream_with_retry(
                task_provider, task_fallback, &task_request, tx.clone(), attempts,
            ).await {
                let _ = tx.try_send(ProviderEvent::TextDelta(format!("\n[provider error: {error}]")));
                let _ = tx.try_send(ProviderEvent::Finish { reason: "error".to_owned() });
            }
        });

        let mut text = String::new();
        let mut parts = Vec::new();
        let mut calls: BTreeMap<String, (String, String)> = BTreeMap::new();

        while let Some(event) = rx.recv().await {
            match event {
                ProviderEvent::TextDelta(delta) => {
                    text.push_str(&delta);
                    if let Some(sink) = &on_text {
                        sink(&delta);
                    }
                }
                ProviderEvent::ToolCall { id, name, arguments } => {
                    let entry = calls.entry(id).or_insert((name, String::new()));
                    entry.1.push_str(&arguments);
                }
                ProviderEvent::ReasoningDelta(delta) => {
                    parts.push(Part::Reasoning {
                        id: uid("prt"),
                        text: delta,
                    });
                }
                ProviderEvent::Usage { input, output } => {
                    tokens += input + output;
                }
                ProviderEvent::Finish { .. } => break,
            }
        }

        if !text.is_empty() {
            parts.push(Part::Text {
                id: uid("prt"),
                text: text.clone(),
            });
        }

        if calls.is_empty() {
            let message = Message::Assistant {
                id: uid("msg"),
                session_id: session.info.id.clone(),
                parts,
                model: opencode_protocol::types::Model {
                    provider_id: provider_id.clone(),
                    model_id: model_id.clone(),
                },
                provider_id: provider.id().to_owned(),
                tokens: tokens as i64,
                cost: 0.0,
                finish_reason: "stop".to_owned(),
                created_at: opencode_util::now_ms(),
            };
            session.messages.push(message.clone());
            session.bus.publish(crate::event::Event::MessageUpdated {
                session_id: session.info.id.clone(),
                message_id: message.id().to_owned(),
            });
            last = Some(message);
            break;
        }

        let tool_calls: Vec<(String, String, String)> = calls
            .into_iter()
            .map(|(id, (name, arguments))| (id, name, arguments))
            .collect();
        let outcomes = super::runner::step::execute_tools(tool_calls, registry, &session.permission).await;
        for outcome in outcomes {
            session.bus.publish(crate::event::Event::ToolUpdated {
                session_id: session.info.id.clone(),
                tool: "tool".to_owned(),
                title: opencode_util::truncate(
                    outcome.output.lines().next().unwrap_or_default(),
                    80,
                ),
            });
            parts.push(outcome.part);
        }

        let message = Message::Assistant {
            id: uid("msg"),
            session_id: session.info.id.clone(),
            parts,
            model: opencode_protocol::types::Model {
                provider_id: provider_id.clone(),
                model_id: model_id.clone(),
            },
            provider_id: provider.id().to_owned(),
            tokens: 0,
            cost: 0.0,
            finish_reason: "tool-use".to_owned(),
            created_at: opencode_util::now_ms(),
        };
        session.messages.push(message.clone());
        session.bus.publish(crate::event::Event::MessageUpdated {
            session_id: session.info.id.clone(),
            message_id: message.id().to_owned(),
        });
        last = Some(message);
    }

    last.ok_or(Error::MaxSteps)
}

fn build_request(session: &Session, config: &Config, registry: &Registry, model: String) -> Request {
    let extra = super::context::Context::build(std::path::Path::new(&session.info.directory), config).system_text();
    let system = format!(
        "You are OpenCode, an AI coding assistant working in {}. Use the available tools to inspect and change files. Keep answers concise.{extra}",
        session.info.directory
    );
    let mut messages = Vec::new();
    for message in &session.messages {
        let content = match message {
            Message::User { parts, .. } => parts
                .iter()
                .filter_map(|part| match part {
                    Part::Text { text, .. } => Some(text.clone()),
                    Part::Tool { tool, state, .. } => match state {
                        ToolState::Completed { output, .. } => Some(format!("tool {tool}: {output}")),
                        ToolState::Error { error, .. } => Some(format!("tool {tool} error: {error}")),
                        _ => None,
                    },
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Message::Assistant { parts, .. } => parts
                .iter()
                .filter_map(|part| match part {
                    Part::Text { text, .. } => Some(text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n"),
        };
        let role = match message {
            Message::User { .. } => "user",
            Message::Assistant { .. } => "assistant",
        };
        if !content.is_empty() {
            messages.push(ChatMessage {
                role: role.to_owned(),
                content,
                tool_calls: None,
                tool_call_id: None,
            });
        }
    }
    let tools = registry
        .definitions()
        .into_iter()
        .map(|(name, description, input)| ToolDefinition {
            name,
            description,
            input,
        })
        .collect();
    let _ = config;
    Request {
        model,
        system,
        messages,
        tools,
        max_tokens: 4096,
    }
}
