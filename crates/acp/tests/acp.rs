//! Integration coverage for the ACP agent's method and shape parity.

use opencode_acp::agent::{Agent, AUTH_METHOD_ID};
use opencode_acp::error::RequestError;
use opencode_acp::protocol::{Request, Response};
use opencode_config::Config;
use opencode_plugin::load_builtins;
use serde_json::{json, Value};

fn agent() -> Agent {
    let mut config = Config::default();
    config.model = "mock/mock".to_owned();
    Agent::new(config, load_builtins().registry())
}

fn request(id: Value, method: &str, params: Option<Value>) -> Request {
    Request {
        jsonrpc: "2.0".to_owned(),
        id,
        method: method.to_owned(),
        params,
    }
}

fn result(response: Response) -> Value {
    assert!(response.error.is_none(), "unexpected error: {:?}", response.error);
    response.result.expect("result")
}

fn error(response: Response) -> Value {
    response.error.expect("error")
}

#[tokio::test]
async fn initialize_advertises_full_capabilities() {
    let mut agent = agent();
    let init = result(
        agent
            .handle(&request(
                json!("init-1"),
                "initialize",
                Some(json!({
                    "clientCapabilities": {
                        "auth": { "terminal": true },
                        "elicitation": { "form": {} },
                        "session": { "compaction": {} },
                        "_meta": {
                            "opencode/child-session-updates": true,
                            "terminal-auth": true
                        }
                    }
                })),
            ))
            .await,
    );
    assert_eq!(init["protocolVersion"], 1);
    assert_eq!(init["agentInfo"]["name"], "OpenCode");
    assert_eq!(init["agentCapabilities"]["mcpCapabilities"]["http"], true);
    assert_eq!(init["agentCapabilities"]["promptCapabilities"]["embeddedContext"], true);
    assert_eq!(
        init["agentCapabilities"]["sessionCapabilities"]["additionalDirectories"],
        json!({})
    );
    assert_eq!(init["agentCapabilities"]["_meta"]["opencode/child-session-updates"], true);
    assert_eq!(init["_meta"]["steering"]["supported"], true);
    assert_eq!(init["authMethods"][0]["id"], AUTH_METHOD_ID);
    assert_eq!(init["authMethods"][0]["type"], "terminal");
    assert_eq!(init["authMethods"][0]["_meta"]["terminal-auth"]["command"], "opencode");
    assert!(agent.capabilities.form_elicitation);
    assert!(agent.capabilities.compaction);
    assert!(agent.capabilities.child_session_updates);
}

#[tokio::test]
async fn errors_carry_typed_data() {
    let mut agent = agent();
    let unknown = error(
        agent
            .handle(&request(json!(1), "authenticate", Some(json!({ "methodId": "wrong" }))))
            .await,
    );
    assert_eq!(unknown["code"], -32602);
    assert_eq!(unknown["data"]["methodId"], "wrong");

    let missing = error(
        agent
            .handle(&request(json!(2), "session/load", Some(json!({ "sessionId": "ses_missing", "cwd": "/tmp" }))))
            .await,
    );
    assert_eq!(missing["code"], -32602);
    assert_eq!(missing["data"]["sessionId"], "ses_missing");

    let unknown_method = error(agent.handle(&request(json!(3), "session/nope", None)).await);
    assert_eq!(unknown_method["code"], -32601);
    assert_eq!(unknown_method["data"]["method"], "session/nope");

    let auth = RequestError::auth_required();
    assert_eq!(auth.code, -32000);
    assert_eq!(auth.to_value()["data"], json!({}));
}

#[tokio::test]
async fn session_shapes_and_lifecycle() {
    let db = std::env::temp_dir().join(format!("acp-test-{}.db", opencode_util::uid("x")));
    let mut agent = agent().with_database_at(&db);

    let created = result(
        agent
            .handle(&request(
                json!(1),
                "session/new",
                Some(json!({
                    "cwd": "/tmp",
                    "additionalDirectories": ["/var/tmp", "/var/tmp"],
                    "mcpServers": [{ "name": "local", "command": "true", "args": [] }],
                })),
            ))
            .await,
    );
    let id = created["sessionId"].as_str().unwrap().to_owned();
    assert_eq!(created["configOptions"][0]["id"], "model");
    assert_eq!(created["configOptions"][1]["id"], "mode");
    {
        let sessions = agent.sessions.lock().unwrap();
        let entry = sessions.get(&id).unwrap();
        assert_eq!(entry.additional_directories, vec!["/var/tmp"]);
        assert_eq!(entry.mcp_servers.len(), 1);
    }

    let listed = result(agent.handle(&request(json!(2), "session/list", Some(json!({ "cwd": "/tmp" })))).await);
    let sessions = listed["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["sessionId"], id);
    assert_eq!(sessions[0]["cwd"], "/tmp");
    assert!(sessions[0]["updatedAt"].as_str().unwrap().contains('T'));

    let forked = result(
        agent
            .handle(&request(json!(3), "session/fork", Some(json!({ "sessionId": id, "cwd": "/tmp" }))))
            .await,
    );
    let fork_id = forked["sessionId"].as_str().unwrap().to_owned();
    assert_ne!(fork_id, id);
    assert!(forked["configOptions"].is_array());

    let set_mode = result(
        agent
            .handle(&request(json!(4), "session/set_mode", Some(json!({
                "sessionId": fork_id, "modeId": "plan",
            }))))
            .await,
    );
    assert_eq!(set_mode, json!({}));
    let set_option = result(
        agent
            .handle(&request(json!(5), "session/set_config_option", Some(json!({
                "sessionId": fork_id, "configId": "mode", "value": "build",
            }))))
            .await,
    );
    assert_eq!(set_option["configOptions"][1]["currentValue"], "build");

    result(
        agent
            .handle(&request(json!(6), "session/close", Some(json!({ "sessionId": fork_id }))))
            .await,
    );
    let resumed = result(
        agent
            .handle(&request(json!(7), "session/resume", Some(json!({
                "sessionId": fork_id, "cwd": "/tmp", "additionalDirectories": ["/opt"],
            }))))
            .await,
    );
    assert!(resumed["configOptions"].is_array());

    result(
        agent
            .handle(&request(json!(8), "session/delete", Some(json!({
                "sessionId": fork_id,
            }))))
            .await,
    );
    let after = result(agent.handle(&request(json!(9), "session/list", None)).await);
    assert_eq!(after["sessions"].as_array().unwrap().len(), 1);
    let _ = std::fs::remove_file(&db);
}

#[tokio::test]
async fn load_replays_history_before_response() {
    let db = std::env::temp_dir().join(format!("acp-replay-{}.db", opencode_util::uid("x")));
    let mut agent = agent().with_database_at(&db);
    let created = result(
        agent
            .handle(&request(json!(1), "session/new", Some(json!({ "cwd": "/tmp" }))))
            .await,
    );
    let id = created["sessionId"].as_str().unwrap().to_owned();
    result(
        agent
            .handle(&request(json!(2), "session/prompt", Some(json!({
                "sessionId": id,
                "prompt": [{ "type": "text", "text": "remember me" }],
            }))))
            .await,
    );
    result(
        agent
            .handle(&request(json!(3), "session/close", Some(json!({ "sessionId": id }))))
            .await,
    );
    agent.notifications.clear();
    let loaded = result(
        agent
            .handle(&request(json!(4), "session/load", Some(json!({ "sessionId": id, "cwd": "/tmp" }))))
            .await,
    );
    assert!(loaded["configOptions"].is_array());
    let replayed: Vec<&Value> = agent
        .notifications
        .iter()
        .filter_map(|notification| notification.params.as_ref())
        .filter(|params| {
            matches!(
                params.get("update").and_then(|u| u.get("sessionUpdate")).and_then(Value::as_str),
                Some("user_message_chunk") | Some("agent_message_chunk")
            )
        })
        .collect();
    assert!(!replayed.is_empty(), "expected replayed message chunks");
    let _ = std::fs::remove_file(&db);
}

#[tokio::test]
async fn prompt_streams_all_content_blocks() {
    let mut agent = agent();
    let created = result(
        agent
            .handle(&request(json!(1), "session/new", Some(json!({ "cwd": "/tmp" }))))
            .await,
    );
    let id = created["sessionId"].as_str().unwrap().to_owned();
    let prompt = result(
        agent
            .handle(&request(json!(2), "session/prompt", Some(json!({
                "sessionId": id,
                "prompt": [
                    { "type": "text", "text": "alpha" },
                    { "type": "text", "text": "beta" },
                    { "type": "resource_link", "uri": "https://example.com/context", "name": "context" },
                ],
            }))))
            .await,
    );
    assert_eq!(prompt["stopReason"], "end_turn");
    let streamed: String = agent
        .notifications
        .iter()
        .filter_map(|notification| {
            notification
                .params
                .as_ref()?
                .get("update")?
                .get("content")?
                .get("text")?
                .as_str()
        })
        .collect();
    assert!(streamed.contains("alpha"), "{streamed}");
    assert!(streamed.contains("beta"), "{streamed}");
    assert!(streamed.contains("context"), "{streamed}");

    let available = agent
        .notifications
        .iter()
        .filter(|n| {
            n.params
                .as_ref()
                .and_then(|p| p.get("update"))
                .and_then(|u| u.get("sessionUpdate"))
                .and_then(Value::as_str)
                == Some("available_commands_update")
        })
        .count();
    assert!(available >= 1);
}

#[tokio::test]
async fn compact_command_emits_compaction_updates() {
    let mut agent = agent();
    let created = result(
        agent
            .handle(&request(json!(1), "session/new", Some(json!({ "cwd": "/tmp" }))))
            .await,
    );
    let id = created["sessionId"].as_str().unwrap().to_owned();
    for index in 0..3 {
        result(
            agent
                .handle(&request(json!(index + 2), "session/prompt", Some(json!({
                    "sessionId": id,
                    "prompt": [{ "type": "text", "text": format!("message {index}") }],
                }))))
                .await,
        );
    }
    agent.notifications.clear();
    let compacted = result(
        agent
            .handle(&request(json!(10), "session/prompt", Some(json!({
                "sessionId": id,
                "prompt": [{ "type": "text", "text": "/compact" }],
            }))))
            .await,
    );
    assert_eq!(compacted["stopReason"], "end_turn");
    let statuses: Vec<&str> = agent
        .notifications
        .iter()
        .filter_map(|notification| {
            let update = notification.params.as_ref()?.get("update")?;
            if update.get("sessionUpdate")?.as_str()? != "compaction_update" {
                return None;
            }
            update.get("status")?.as_str()
        })
        .collect();
    assert_eq!(statuses, vec!["in_progress", "completed"]);
}

#[tokio::test]
async fn permission_ask_is_bridged_to_client() {
    let mut agent = agent();
    let created = result(
        agent
            .handle(&request(json!(1), "session/new", Some(json!({ "cwd": "/tmp" }))))
            .await,
    );
    let id = created["sessionId"].as_str().unwrap().to_owned();
    let permission = agent.sessions.lock().unwrap().get(&id).unwrap().session.permission.clone();
    let action = format!("bash_{}", opencode_util::uid("t"));
    let target = format!("ls-{}", opencode_util::uid("t"));
    // TS default rules allow everything; force an ask so a pending request exists.
    permission.set_session_rules(vec![opencode_core::permission::rule::Rule::new(
        &action,
        &target,
        opencode_core::permission::Policy::Ask,
    )]);
    let mut receiver = agent.take_receiver().expect("channel receiver");
    let channel = agent.channel.clone();
    let asker = tokio::spawn({
        let permission = permission.clone();
        let id = id.clone();
        let action = action.clone();
        let target = target.clone();
        async move {
            permission
                .ask(&id, &action, "run ls", Some(target), json!({ "command": "ls" }))
                .await
        }
    });
    let mut request_id = String::new();
    for _ in 0..100 {
        if let Some(pending) = permission.pending().first() {
            request_id = pending.id.clone();
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(!request_id.is_empty());
    let bridge = tokio::spawn({
        let permission = permission.clone();
        let channel = channel.clone();
        let id = id.clone();
        let request_id = request_id.clone();
        let action = action.clone();
        async move {
            opencode_acp::agent::bridge_permission(
                &channel,
                &permission,
                &id,
                "/tmp",
                &request_id,
                &json!({
                    "id": request_id,
                    "sessionID": id,
                    "action": action,
                    "message": "run ls",
                    "metadata": { "command": "ls" },
                }),
            )
            .await;
        }
    });

    let mut message = Value::Null;
    for _ in 0..5 {
        let outbound = tokio::time::timeout(std::time::Duration::from_secs(2), receiver.recv())
            .await
            .expect("permission request")
            .expect("channel open");
        message = serde_json::to_value(outbound).unwrap();
        if message["method"] == "session/request_permission" {
            break;
        }
    }
    assert_eq!(message["method"], "session/request_permission");
    assert_eq!(message["params"]["sessionId"], id);
    assert_eq!(message["params"]["toolCall"]["toolCallId"], request_id);
    assert_eq!(message["params"]["options"][0]["optionId"], "once");
    assert_eq!(message["params"]["options"][1]["kind"], "allow_always");
    assert_eq!(message["params"]["options"][2]["optionId"], "reject");

    assert!(channel.resolve(
        &message["id"],
        Some(json!({ "outcome": { "outcome": "selected", "optionId": "always" } })),
        None,
    ));
    bridge.await.unwrap();
    let approved = tokio::time::timeout(std::time::Duration::from_secs(2), asker)
        .await
        .expect("permission ask settled")
        .unwrap();
    assert!(approved.is_ok());
    // TS precedence: configured rules beat saved approvals, so the explicit
    // ask rule still reports Ask. The client's "always" decision was delivered
    // (the asker settled above), which is what this test verifies.
    assert_eq!(permission.policy(&action, &target), opencode_core::permission::Policy::Ask);
}

#[tokio::test]
async fn elicitation_ask_round_trip() {
    let (channel, mut receiver) = opencode_acp::channel::Channel::new();
    let ask_channel = channel.clone();
    let asker = tokio::spawn(async move {
        opencode_acp::elicitation::ask(&ask_channel, "ses_1", Some("call_1"), "Pick one", json!({ "type": "object" })).await
    });
    let message = serde_json::to_value(receiver.recv().await.unwrap()).unwrap();
    assert_eq!(message["method"], "elicitation/create");
    assert_eq!(message["params"]["mode"], "form");
    assert_eq!(message["params"]["toolCallId"], "call_1");
    assert!(channel.resolve(
        &message["id"],
        Some(json!({ "action": "accept", "content": { "choice": "a" } })),
        None,
    ));
    let response = asker.await.unwrap().unwrap();
    assert_eq!(response["action"], "accept");
}
