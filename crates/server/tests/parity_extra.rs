//! Parity regressions for S01–S34: typed errors, session/permission/worktree
//! route shapes, pagination, and subscription metadata.

use opencode_config::Config;
use opencode_plugin::load_builtins;
use opencode_server::Server;
use serde_json::{json, Value};

fn server() -> Server {
    let host = load_builtins();
    Server::new(Config::default(), host.registry())
}

async fn create(server: &Server, id: &str) -> String {
    let reply = server
        .handle(
            "POST",
            "/api/session",
            Some(json!({ "id": id, "location": { "directory": "/tmp" } })),
        )
        .await;
    reply["data"]["id"].as_str().expect("session id").to_owned()
}

#[tokio::test]
async fn typed_error_envelope() {
    let server = server();
    let reply = server.route("GET", "/api/session/ses_does_not_exist", None).await;
    assert_eq!(reply.status, 404);
    let body = reply.body.unwrap();
    assert_eq!(body["_tag"], "SessionNotFoundError");
    assert_eq!(body["sessionID"], "ses_does_not_exist");
    assert!(body["message"].is_string());
    assert!(body.get("error").is_none());

    let reply = server.route("GET", "/api/session/ses_missing/message/msg_missing", None).await;
    assert_eq!(reply.status, 404);
    assert_eq!(reply.body.unwrap()["_tag"], "MessageNotFoundError");
}

#[tokio::test]
async fn session_create_honors_all_fields_and_is_idempotent() {
    let server = server();
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let parent_id = create(&server, &format!("ses_parity_parent_{suffix}")).await;
    let child_id = format!("ses_parity_child_{suffix}");
    let created = server
        .handle(
            "POST",
            "/api/session",
            Some(json!({
                "id": child_id,
                "parentID": parent_id,
                "title": "Child",
                "agent": "plan",
                "model": { "id": "mock", "providerID": "mock" },
                "metadata": { "origin": "parity" },
                "permissions": [{ "action": "read", "resource": "*", "effect": "allow" }],
                "location": { "directory": "/nonexistent" },
            })),
        )
        .await;
    let info = &created["data"];
    assert_eq!(info["id"], child_id);
    assert_eq!(info["parentID"], parent_id);
    assert_eq!(info["title"], "Child");
    assert_eq!(info["agent"], "plan");
    assert_eq!(info["model"]["id"], "mock");
    assert_eq!(info["model"]["providerID"], "mock");
    assert_eq!(info["metadata"]["origin"], "parity");
    assert_eq!(info["permissions"][0]["effect"], "allow");
    // parentID wins over the supplied location.
    assert_eq!(info["location"]["directory"], "/tmp");

    let repeated = server
        .handle("POST", "/api/session", Some(json!({ "id": child_id })))
        .await;
    assert_eq!(repeated["data"]["id"], child_id);

    let invalid = server.route("POST", "/api/session", Some(json!({ "id": "bad" }))).await;
    assert_eq!(invalid.status, 400);
    assert_eq!(invalid.body.unwrap()["_tag"], "InvalidRequestError");
}

#[tokio::test]
async fn prompt_fields_delivery_resume_and_conflicts() {
    let server = server();
    let first = create(&server, "ses_parity_prompt_1").await;
    let queued = server
        .handle(
            "POST",
            &format!("/api/session/{first}/prompt"),
            Some(json!({
                "id": "msg_parity_prompt",
                "text": "hello",
                "files": [{ "type": "inline", "data": "aGk=", "mime": "text/plain", "source": { "type": "inline" } }],
                "agents": [{ "name": "build" }],
                "skills": [{ "id": "skill", "name": "skill" }],
                "metadata": { "tag": "x" },
                "delivery": "queue",
            })),
        )
        .await;
    assert_eq!(queued["data"]["id"], "msg_parity_prompt");
    assert_eq!(queued["data"]["delivery"], "queue");
    assert_eq!(queued["data"]["payload"]["metadata"]["tag"], "x");
    assert!(queued["data"]["payload"]["files"].is_array());
    assert!(queued["data"]["payload"]["agents"].is_array());
    assert!(queued["data"]["payload"]["skills"].is_array());

    let retry = server
        .handle(
            "POST",
            &format!("/api/session/{first}/prompt"),
            Some(json!({ "id": "msg_parity_prompt", "text": "hello" })),
        )
        .await;
    assert_eq!(retry["data"]["id"], "msg_parity_prompt");

    let second = create(&server, "ses_parity_prompt_2").await;
    let conflict = server
        .route(
            "POST",
            &format!("/api/session/{second}/prompt"),
            Some(json!({ "id": "msg_parity_prompt", "text": "again" })),
        )
        .await;
    assert_eq!(conflict.status, 409);
    assert_eq!(conflict.body.unwrap()["_tag"], "ConflictError");

    let idle = create(&server, "ses_parity_prompt_3").await;
    let pending = server
        .handle(
            "POST",
            &format!("/api/session/{idle}/prompt"),
            Some(json!({ "id": "msg_parity_pending", "text": "later", "resume": false })),
        )
        .await;
    assert_eq!(pending["data"]["delivery"], "steer");
    let inbox = server.handle("GET", &format!("/api/session/{idle}/inbox"), None).await;
    assert!(inbox["data"].as_array().unwrap().iter().any(|item| item["id"] == "msg_parity_pending"));
    let active = server.handle("GET", "/api/session/active", None).await;
    assert!(active["data"].get(&idle).is_none());
}

#[tokio::test]
async fn session_list_filters_and_cursor() {
    let server = server();
    let id = create(&server, "ses_parity_list").await;
    server
        .handle(
            "PATCH",
            &format!("/api/session/{id}"),
            Some(json!({ "title": "Special Report", "metadata": { "k": 1 }, "archived": true })),
        )
        .await;
    let filtered = server.handle("GET", "/api/session?search=special%20report&archived=true", None).await;
    let items = filtered["data"].as_array().unwrap();
    assert!(items.iter().any(|item| item["id"] == id));
    assert_eq!(filtered["cursor"]["next"].as_str().unwrap().contains('='), false);

    let page = server.handle("GET", "/api/session?limit=1", None).await;
    assert_eq!(page["data"].as_array().unwrap().len(), 1);
    let encoded = page["cursor"]["next"].as_str().unwrap().to_owned();
    let decoded = opencode_server::wire::base64url_decode(&encoded).unwrap();
    let cursor: Value = serde_json::from_slice(&decoded).unwrap();
    assert!(cursor.get("anchor").is_none());
    assert!(cursor["id"].is_string());
    assert_eq!(cursor["direction"], "next");
    assert_eq!(cursor["order"], "desc");

    let second_page = server
        .handle("GET", &format!("/api/session?cursor={encoded}"), None)
        .await;
    assert!(second_page["data"].is_array(), "unexpected second page: {second_page}");

    let bad_cursor = server.route("GET", "/api/session?cursor=!!!", None).await;
    assert_eq!(bad_cursor.status, 400);
    assert_eq!(bad_cursor.body.unwrap()["_tag"], "InvalidCursorError");
}

#[tokio::test]
async fn message_list_validation_and_type_filter() {
    let server = server();
    let id = create(&server, "ses_parity_messages").await;
    let bad_limit = server.route("GET", &format!("/api/session/{id}/message?limit=0"), None).await;
    assert_eq!(bad_limit.status, 400);
    assert_eq!(bad_limit.body.unwrap()["_tag"], "InvalidRequestError");

    let bad_cursor = server
        .route(
            "GET",
            &format!("/api/session/{id}/message?cursor=abc&order=asc"),
            None,
        )
        .await;
    assert_eq!(bad_cursor.status, 400);
    assert_eq!(bad_cursor.body.unwrap()["_tag"], "InvalidCursorError");

    let page = server.handle("GET", &format!("/api/session/{id}/message?type=user"), None).await;
    assert!(page["data"].as_array().unwrap().iter().all(|m| m["type"] == "user"));

    server
        .handle(
            "POST",
            &format!("/api/session/{id}/prompt"),
            Some(json!({ "text": "typed filter" })),
        )
        .await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let users = server.handle("GET", &format!("/api/session/{id}/message?type=user"), None).await;
    assert!(users["data"].as_array().unwrap().iter().any(|m| m["text"] == "typed filter"));
}

#[tokio::test]
async fn session_remove_deletes_children_and_reports_404() {
    let server = server();
    let parent = create(&server, "ses_parity_remove_parent").await;
    let child = server
        .handle(
            "POST",
            "/api/session",
            Some(json!({ "parentID": parent, "location": { "directory": "/tmp" } })),
        )
        .await["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(server.handle("DELETE", &format!("/api/session/{parent}"), None).await.is_null());
    for id in [&parent, &child] {
        let reply = server.route("GET", &format!("/api/session/{id}"), None).await;
        assert_eq!(reply.status, 404);
        assert_eq!(reply.body.unwrap()["_tag"], "SessionNotFoundError");
    }
    let second = server.route("DELETE", &format!("/api/session/{parent}"), None).await;
    assert_eq!(second.status, 404);
}

#[tokio::test]
async fn session_subroutes() {
    let server = server();
    let id = create(&server, "ses_parity_subroutes").await;
    server
        .handle("POST", &format!("/api/session/{id}/prompt"), Some(json!({ "text": "fork me" })))
        .await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let forked = server
        .handle("POST", &format!("/api/session/{id}/fork"), Some(json!({})))
        .await;
    assert!(forked["data"]["id"].as_str().unwrap().starts_with("ses_"));
    assert_eq!(forked["data"]["parentID"], id);

    assert!(server
        .handle("POST", &format!("/api/session/{id}/view"), Some(json!({ "idle": 0 })))
        .await
        .is_null());
    assert!(server
        .handle("POST", &format!("/api/session/{id}/agent"), Some(json!({ "agent": "general" })))
        .await
        .is_null());
    let context = server.handle("GET", &format!("/api/session/{id}/context"), None).await;
    assert!(context["data"].is_array());
    let diff = server.handle("GET", &format!("/api/session/{id}/diff"), None).await;
    assert!(diff["data"].is_array());
    let stats = server.handle("GET", "/api/experimental/session/stats", None).await;
    assert!(stats["data"]["range"]["from"].is_i64());
    let exported = server
        .handle("GET", &format!("/api/experimental/session/{id}/export"), None)
        .await;
    assert_eq!(exported["data"]["info"]["id"], id);

    let form = server
        .handle(
            "POST",
            &format!("/api/session/{id}/form"),
            Some(json!({ "title": "Pick", "fields": [{ "key": "a", "type": "string" }] })),
        )
        .await;
    let form_id = form["data"]["id"].as_str().unwrap();
    assert!(form_id.starts_with("frm_"));
    let form_list = server.handle("GET", &format!("/api/session/{id}/form"), None).await;
    assert!(form_list["data"].as_array().unwrap().iter().any(|f| f["id"] == form_id));
    let reply = server
        .route(
            "POST",
            &format!("/api/session/{id}/form/{form_id}/reply"),
            Some(json!({ "answer": { "a": "yes" } })),
        )
        .await;
    assert_eq!(reply.status, 204);
    let conflict = server
        .route(
            "POST",
            &format!("/api/session/{id}/form/{form_id}/reply"),
            Some(json!({ "answer": {} })),
        )
        .await;
    assert_eq!(conflict.status, 409);
    assert_eq!(conflict.body.unwrap()["_tag"], "ConflictError");

    let history = server.handle("GET", &format!("/api/session/{id}/message"), None).await;
    let message_id = history["data"][0]["id"].as_str().unwrap().to_owned();
    let stage = server
        .handle(
            "POST",
            &format!("/api/session/{id}/revert/stage"),
            Some(json!({ "messageID": message_id, "files": false })),
        )
        .await;
    assert_eq!(stage["data"]["messageID"], message_id);
    assert!(server.handle("DELETE", &format!("/api/session/{id}/revert"), None).await.is_null());
    assert!(server
        .handle("POST", &format!("/api/session/{id}/revert/commit"), None)
        .await
        .is_null());

    let entry = server
        .route(
            "PUT",
            &format!("/api/experimental/session/{id}/instructions/entries/note"),
            Some(json!({ "value": "remember" })),
        )
        .await;
    assert_eq!(entry.status, 204);
    let entries = server
        .handle("GET", &format!("/api/experimental/session/{id}/instructions/entries"), None)
        .await;
    assert_eq!(entries["data"][0]["key"], "note");
}

#[tokio::test]
async fn permission_routes_and_ruleset_shape() {
    let server = server();
    let id = create(&server, "ses_parity_permission").await;
    let rules = server.handle("GET", "/api/permission", None).await;
    // Default rules are empty; after a PATCH the TS shape is action/resource/effect.
    assert!(rules["data"].is_array());
    server
        .handle(
            "PATCH",
            "/api/permission",
            Some(json!([{ "action": "read", "resource": "/tmp/*", "effect": "ask" }])),
        )
        .await;
    let rules = server.handle("GET", "/api/permission", None).await;
    assert_eq!(rules["data"][0]["action"], "read");
    assert_eq!(rules["data"][0]["resource"], "/tmp/*");
    assert_eq!(rules["data"][0]["effect"], "ask");

    let asked = server
        .handle(
            "POST",
            &format!("/api/session/{id}/permission"),
            Some(json!({
                "action": "read",
                "resources": ["/tmp/secret"],
                "save": ["read:/tmp/*"],
                "metadata": { "reason": "test" },
                "source": { "type": "tool", "messageID": "msg_1", "id": "read" },
            })),
        )
        .await;
    assert_eq!(asked["data"]["effect"], "ask");
    let request_id = asked["data"]["id"].as_str().unwrap();
    assert!(request_id.starts_with("per_"));

    let pending = server
        .handle("GET", &format!("/api/session/{id}/permission"), None)
        .await;
    assert!(pending["data"].as_array().unwrap().iter().any(|r| r["id"] == request_id));
    let one = server
        .handle("GET", &format!("/api/session/{id}/permission/{request_id}"), None)
        .await;
    assert_eq!(one["data"]["sessionID"], id);

    let invalid = server
        .route(
            "POST",
            &format!("/api/session/{id}/permission/{request_id}/reply"),
            Some(json!({ "decision": "maybe" })),
        )
        .await;
    assert_eq!(invalid.status, 400);
    let missing = server
        .route(
            "POST",
            &format!("/api/session/{id}/permission/per_missing/reply"),
            Some(json!({ "decision": "once" })),
        )
        .await;
    assert_eq!(missing.status, 404);
    assert_eq!(missing.body.unwrap()["_tag"], "PermissionNotFoundError");

    let replied = server
        .route(
            "POST",
            &format!("/api/session/{id}/permission/{request_id}/reply"),
            Some(json!({ "decision": "always", "message": "ok" })),
        )
        .await;
    assert_eq!(replied.status, 204);
    let saved = server.handle("GET", "/api/permission/saved", None).await;
    assert!(saved["data"].as_array().unwrap().iter().any(|s| s["action"] == "read"));
}

#[tokio::test]
async fn worktree_routes_and_typed_errors() {
    let server = server();
    let list = server.route("GET", "/api/worktree", None).await;
    assert_eq!(list.status, 200);
    assert!(list.body.unwrap().is_array());

    let invalid = server.route("POST", "/api/worktree", Some(json!({ "name": "" }))).await;
    assert_eq!(invalid.status, 400);
    let body = invalid.body.unwrap();
    assert_eq!(body["_tag"], "WorktreeError");
    assert_eq!(body["name"], "WorktreeError");
    assert!(body["data"]["message"].is_string());

    let refresh = server.route("POST", "/api/worktree/refresh", Some(json!({ "projectID": "global" }))).await;
    assert_eq!(refresh.status, 204);
}

#[tokio::test]
async fn location_wrappers_and_usage_limits() {
    let server = server();
    for path in [
        "/api/provider",
        "/api/agent",
        "/api/model",
        "/api/model/default",
        "/api/experimental/usage/limits",
    ] {
        let reply = server.handle("GET", path, None).await;
        assert!(reply["location"]["directory"].is_string(), "{path} missing location wrapper");
        assert!(reply.get("data").is_some(), "{path} missing data");
    }
    let default = server.handle("GET", "/api/model/default", None).await;
    assert!(default["data"].is_null() || default["data"]["modelID"].is_string());
    let agent = server.handle("GET", "/api/agent/build", None).await;
    assert_eq!(agent["data"]["id"], "build");
    assert_eq!(agent["data"]["permissions"][0]["effect"], "allow");
}

#[tokio::test]
async fn pair_and_path_decoding() {
    std::env::set_var("OPENCODE_SERVER_PASSWORD", "");
    let server = server();
    let pair = server.handle("POST", "/api/pair", None).await;
    let code = pair["code"].as_str().unwrap();
    assert!(!code.contains('-'));
    let connect = server.route("GET", &format!("/auth/connect/{code}"), None).await;
    // No password configured, so no session token can be issued.
    assert_eq!(connect.status, 401);
    assert_eq!(connect.body.unwrap()["_tag"], "UnauthorizedError");

    let decoded = server
        .route("GET", "/api/session/ses_parity%2Fdecoded", None)
        .await;
    assert_eq!(decoded.body.unwrap()["sessionID"], "ses_parity/decoded");
}
