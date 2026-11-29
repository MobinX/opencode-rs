//! Port of `packages/core/src/session/prompt.ts` and `runner/llm.ts` (the agent loop).
//!
//! Mirrors the TS runner's event flow:
//! session.execution.started → (session.step.started → streaming deltas →
//! session.step.finished)* → session.execution.succeeded | failed.

use super::schema::{Message, Part, ToolState};
use serde_json::Value;
use super::Session;
use crate::error::{Error, Result};
use crate::event;
use opencode_ai::{ChatMessage, Event as ProviderEvent, Request, ToolDefinition};
use opencode_config::Config;
use serde_json::json;
use opencode_plugin_abi::Registry;
use opencode_protocol::types::{Model, MsgTime, Snapshot, TokenUsage};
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
    prompt_as(session, config, registry, on_text, "build").await
}

/// Same loop, but the created assistant messages record `agent`.
pub async fn prompt_as(
    session: &mut Session,
    config: &Config,
    registry: &Registry,
    on_text: Option<TextSink>,
    agent: &str,
) -> Result<Message> {
    let (provider_id, model_id) = config.model();    let session_id = session.info.id.clone();
    let model = Model {
        provider_id: provider_id.clone(),
        model_id: model_id.clone(),
    };

    session
        .bus
        .publish(event::execution_started(&session_id));

    let provider = opencode_ai::provider::create(&provider_id);
    let max_steps = super::runner::max_steps::limit(config);
    let mut last = None;
    let mut usage = TokenUsage::default();
    let snapshot = git_head(session.info.directory());

    for _step in 0..max_steps {
        let assistant_id = opencode_util::uid("msg");
        let step_started_ms = opencode_util::now_ms() as i64;
        session
            .bus
            .publish(event::step_started(
                &session_id,
                &assistant_id,
                "build",
                serde_json::to_value(&model).unwrap_or_default(),
                &snapshot,
            ));

        let request = build_request(session, config, registry, model_id.clone(), &provider_id);
        let (tx, mut rx) = mpsc::channel(256);
        let task_provider = provider.clone();
        // Offline fallback (tests / no-network environments); disable with OPENCODE_NO_FALLBACK=1.
        let fallback_provider: Arc<dyn opencode_ai::Provider> =
            if std::env::var("OPENCODE_NO_FALLBACK").map(|v| v == "1").unwrap_or(false) {
                task_provider.clone()
            } else {
                opencode_ai::provider::create("mock")
            };
        let task_request = request.clone();
        let attempts = config.retry_attempts;
        let retry_bus = session.bus.clone();
        let retry_session = session_id.clone();
        let retry_assistant = assistant_id.clone();
        let on_retry: Option<super::runner::retry::RetryHook> = Some(Arc::new(
            move |attempt, at, error| {
                retry_bus.publish(event::retry_scheduled(
                    &retry_session,
                    &retry_assistant,
                    attempt,
                    at,
                    error,
                ));
            },
        ));
        tokio::spawn(async move {
            if let Err(error) = super::runner::retry::stream_with_retry(
                task_provider, fallback_provider, &task_request, tx.clone(), attempts, on_retry,
            )
            .await
            {
                // TextDelta must precede Finish — the consumer breaks on Finish.
                let _ = tx.try_send(ProviderEvent::TextDelta(format!(
                    "[provider error: {error}]"
                )));
                let _ = tx.try_send(ProviderEvent::Finish {
                    reason: "error".to_owned(),
                });
            }
        });

        let mut text = String::new();
        let mut reasoning = String::new();
        let mut parts: Vec<Part> = Vec::new();
        let mut calls: BTreeMap<String, (String, String)> = BTreeMap::new();
        let mut text_started = false;
        let mut reasoning_started = false;
        let mut input_started: std::collections::HashSet<String> = std::collections::HashSet::new();

        while let Some(event) = rx.recv().await {
            match event {
                ProviderEvent::TextDelta(delta) => {
                    if !text_started {
                        text_started = true;
                        session
                            .bus
                            .publish(event::text_started(&session_id, &assistant_id, 0));
                        session
                            .bus
                            .publish(event::step_first_token(&session_id, &assistant_id));
                    }
                    text.push_str(&delta);
                    session
                        .bus
                        .publish(event::text_delta(&session_id, &assistant_id, 0, &delta));
                    if let Some(sink) = &on_text {
                        sink(&delta);
                    }
                }
                ProviderEvent::ReasoningDelta(delta) => {
                    if !reasoning_started {
                        reasoning_started = true;
                        session.bus.publish(event::reasoning_started(
                            &session_id,
                            &assistant_id,
                            0,
                            None,
                        ));
                    }
                    reasoning.push_str(&delta);
                    session.bus.publish(event::reasoning_delta(
                        &session_id,
                        &assistant_id,
                        0,
                        &delta,
                    ));
                }
                ProviderEvent::ToolCall { id, name, arguments } => {
                    if input_started.insert(id.clone()) {
                        session
                            .bus
                            .publish(event::tool_input_started(&session_id, &assistant_id, &id, &name));
                    }
                    let entry = calls.entry(id.clone()).or_insert((name, String::new()));
                    entry.1.push_str(&arguments);
                    session.bus.publish(event::tool_input_delta(
                        &session_id,
                        &assistant_id,
                        &id,
                        &arguments,
                    ));
                }
                ProviderEvent::Usage { input, output } => {
                    usage.input += input as i64;
                    usage.output += output as i64;
                }
                ProviderEvent::Finish { reason } => {
                    // Close any open tool input streams, then end the step.
                    for (id, (name, arguments)) in &calls {
                        if input_started.contains(id) {
                            session.bus.publish(event::tool_input_ended(&session_id, &assistant_id, id, arguments));
                        }
                        let _ = name;
                    }
                    let (finish, raw_finish) = match reason.as_str() {
                        "tool_calls" => ("tool-calls", "tool_calls"),
                        other => (other, other),
                    };
                    session
                        .bus
                        .publish(event::step_streamed(&session_id, &assistant_id));
                    session
                        .bus
                        .publish(event::step_ended(
                            &session_id,
                            &assistant_id,
                            finish,
                            raw_finish,
                            serde_json::to_value(&usage).unwrap_or_default(),
                            0.0,
                            &snapshot,
                        ));
                    session
                        .bus
                        .publish(event::usage_updated(
                            &session_id,
                            0.0,
                            serde_json::to_value(&usage).unwrap_or_default(),
                        ));
                    break;
                }
            }
        }

        if !text_started && !text.is_empty() {
            session
                .bus
                .publish(event::text_started(&session_id, &assistant_id, 0));
        }

        if !reasoning.is_empty() {
            parts.push(Part::Reasoning {
                id: opencode_util::uid("prt"),
                text: reasoning.clone(),
                time: None,
            });
            session
                .bus
                .publish(event::text_ended(&session_id, &assistant_id, 0, &reasoning));
            session.bus.publish(event::reasoning_ended(
                &session_id,
                &assistant_id,
                0,
                &reasoning,
                None,
            ));
        }
        if !text.is_empty() {
            if !text_started {
                session
                    .bus
                    .publish(event::text_started(&session_id, &assistant_id, 0));
            }
            parts.push(Part::Text {
                id: opencode_util::uid("prt"),
                text: text.clone(),
            });
            session
                .bus
                .publish(event::text_ended(&session_id, &assistant_id, 0, &text));
        }

        if calls.is_empty() {
            let message = Message::Assistant {
                id: assistant_id,
                session_id: session_id.clone(),
                time: MsgTime {
                    created: step_started_ms,
                    streamed: Some(opencode_util::now_ms() as i64),
                    completed: Some(opencode_util::now_ms() as i64),
                },
                agent: agent.to_owned(),
                model: model.clone(),
                parts,
                snapshot: Some(Snapshot { start: snapshot.clone(), end: Some(snapshot.clone()), files: Vec::new() }),
                finish: Some("stop".to_owned()),
                raw_finish: Some("stop".to_owned()),
                tokens: usage,
                cost: 0.0,
                error: None,
                retry: None,
            };
            session.messages.push(message.clone());
            session.bus.publish(event::execution_succeeded(&session_id));
            // Synthetic idle row TS appends after every turn.
            let idle = super::message::idle(&session_id, "succeeded");
            session.messages.push(idle);
            last = Some(message);
            break;
        }

        let tool_calls: Vec<(String, String, String)> = calls
            .into_iter()
            .map(|(id, (name, arguments))| {
                // session.tool.called fires once per completed call input.
                if let Ok(input) = serde_json::from_str::<Value>(&arguments) {
                    session
                        .bus
                        .publish(event::tool_called(&session_id, &assistant_id, &id, input));
                }
                (id, name, arguments)
            })
            .collect();
        let outcomes =
            super::runner::step::execute_tools(tool_calls, registry, &session.permission, &session_id)
                .await;
        for outcome in outcomes {
            if let Part::Tool { call_id, state, .. } = &outcome.part {
                match state {
                    ToolState::Completed { content, metadata, .. } => {
                        session
                            .bus
                            .publish(event::tool_success(
                                &session_id,
                                &assistant_id,
                                call_id,
                                serde_json::to_value(content).unwrap_or_default(),
                                metadata.clone(),
                            ));
                    }
                    ToolState::Error { error, .. } => {
                        session
                            .bus
                            .publish(event::tool_failed(
                                &session_id,
                                &assistant_id,
                                call_id,
                                serde_json::to_value(error).unwrap_or_default(),
                            ));
                    }
                    _ => {}
                }
            }
            parts.push(outcome.part);
        }

        let message = Message::Assistant {
            id: assistant_id,
            session_id: session_id.clone(),
            time: MsgTime {
                created: step_started_ms,
                streamed: Some(opencode_util::now_ms() as i64),
                completed: None,
            },
            agent: agent.to_owned(),
            model: model.clone(),
            parts,
            snapshot: Some(Snapshot { start: snapshot.clone(), end: None, files: Vec::new() }),
            finish: Some("tool-calls".to_owned()),
            raw_finish: Some("tool_calls".to_owned()),
            tokens: usage,
            cost: 0.0,
            error: None,
            retry: None,
        };
        session.messages.push(message.clone());
        last = Some(message);
    }

    match last {
        Some(message) => Ok(message),
        None => Err(Error::MaxSteps),
    }
}

fn build_request(
    session: &Session,
    config: &Config,
    registry: &Registry,
    model: String,
    provider_id: &str,
) -> Request {
    let definitions = registry.definitions();
    let tool_names: Vec<String> = definitions.iter().map(|(name, _, _)| name.clone()).collect();
    // Model display name + output limit from the dynamic catalog (models.dev /
    // /models cache); TS reads the same registry for `# Your Model` and sends
    // the model's output limit as `max_completion_tokens`.
    let model_info = opencode_ai::dynamic::load_cached().into_iter().find(|info| {
        info.provider_id == provider_id && info.id == model
    });
    let (model_name, output_limit) = match &model_info {
        Some(info) => (info.name.clone(), info.output),
        None => (model.clone(), 0),
    };
    let system = super::context::build(
        std::path::Path::new(session.info.directory()),
        &provider_id,
        &model,
        &model_name,
        &tool_names,
    );
    let mut messages = Vec::new();
    for message in &session.messages {
        match message {
            Message::Idle { .. } => {}
            Message::User { text, .. } => {
                if !text.is_empty() {
                    messages.push(ChatMessage {
                        role: "user".to_owned(),
                        content: text.clone(),
                        tool_calls: None,
                        tool_call_id: None,
                    });
                }
            }
            Message::Assistant { parts, .. } => {
                // OpenAI wire protocol: the assistant turn carries its tool
                // calls, then each result arrives as a `role: "tool"` message.
                let text = parts
                    .iter()
                    .filter_map(|part| match part {
                        Part::Text { text, .. } => Some(text.clone()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let calls = parts
                    .iter()
                    .filter_map(|part| match part {
                        Part::Tool { call_id, tool, state, .. } => Some((call_id.clone(), tool.clone(), state)),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                if !calls.is_empty() {
                    let tool_calls = calls
                        .iter()
                        .map(|(call_id, tool, state)| {
                            let input = match state {
                                ToolState::Completed { input, .. }
                                | ToolState::Running { input, .. }
                                | ToolState::Pending { input }
                                | ToolState::Error { input, .. } => input.clone(),
                            };
                            json!({
                                "id": call_id,
                                "type": "function",
                                "function": {
                                    "name": tool,
                                    "arguments": serde_json::to_string(&input).unwrap_or_default(),
                                },
                            })
                        })
                        .collect::<Vec<_>>();
                    messages.push(ChatMessage {
                        role: "assistant".to_owned(),
                        content: text,
                        tool_calls: Some(tool_calls),
                        tool_call_id: None,
                    });
                    for (call_id, _, state) in &calls {
                        let output = state.output();
                        messages.push(ChatMessage {
                            role: "tool".to_owned(),
                            content: output,
                            tool_calls: None,
                            tool_call_id: Some(call_id.clone()),
                        });
                    }
                } else if !text.is_empty() {
                    messages.push(ChatMessage {
                        role: "assistant".to_owned(),
                        content: text,
                        tool_calls: None,
                        tool_call_id: None,
                    });
                }
            }
        }
    }
    let tools = definitions
        .into_iter()
        .map(|(name, description, input)| ToolDefinition {
            name,
            description,
            input,
        })
        .collect();
    Request {
        model,
        system,
        messages,
        tools,
        max_tokens: if output_limit > 0 && output_limit <= u32::MAX as u64 {
            output_limit as u32
        } else {
            4096
        },
        session_id: session.info.id.clone(),
        project_id: session.info.project_id.clone(),
        base_url: config.provider_base_url.get(provider_id).cloned().unwrap_or_default(),
    }
}

/// Current git HEAD hash for the session directory (TS `snapshot`); "" when unavailable.
fn git_head(directory: &str) -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(directory)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default()
}
