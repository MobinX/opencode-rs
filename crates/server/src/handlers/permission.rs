//! Port of `packages/server/src/handlers/permission.ts`.

use crate::store::{PermissionRequest, Shared};
use crate::wire::ApiReply;
use opencode_core::permission::Reply;
use serde_json::{json, Value};

fn directory(store: &crate::store::Store) -> String {
    store
        .workspace
        .as_ref()
        .map(|w| w.root.to_string_lossy().into_owned())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default().to_string_lossy().into_owned())
}

fn session_exists(store: &crate::store::Store, session_id: &str) -> bool {
    store.sessions.iter().any(|session| session.info.id == session_id)
}

/// TS `Permission.Rule` uses `{ action, resource, effect }`.
pub fn wire_rule(rule: &opencode_core::permission::rule::Rule) -> Value {
    use opencode_core::permission::Policy;
    json!({
        "action": rule.action,
        "resource": rule.resource,
        "effect": match rule.effect {
            Policy::Allow => "allow",
            Policy::Deny => "deny",
            Policy::Ask => "ask",
        },
    })
}

/// Normalize a core pending request onto the TS `Permission.Request` shape.
fn wire_pending(pending: &opencode_core::permission::Pending) -> Value {
    let id = if pending.id.starts_with("perm_") {
        format!("per_{}", &pending.id[5..])
    } else {
        pending.id.clone()
    };
    let mut value = json!({
        "id": id,
        "sessionID": pending.session_id,
        "action": pending.action,
        "resources": pending.resources,
    });
    if !pending.metadata.is_null() {
        value["metadata"] = pending.metadata.clone();
    }
    if let Some(message) = &pending.message {
        value["message"] = json!(message);
    }
    value
}

/// `GET /api/permission` — TS ruleset shape.
pub fn list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    json!(store
        .permission
        .configured_rules()
        .iter()
        .map(wire_rule)
        .collect::<Vec<_>>())
}

/// `GET /api/permission/request` — `{ location: { directory }, data: [...] }`.
pub fn pending_list(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    let mut items: Vec<Value> = store.permission.pending().iter().map(wire_pending).collect();
    for request in store.permission_requests.values() {
        if request.session_id != "*" {
            items.push(request.to_wire());
        }
    }
    json!({
        "location": { "directory": directory(&store) },
        "data": items,
    })
}

/// `POST /api/session/:sessionID/permission` — evaluate and, when approval is
/// required, mint a pending request. Returns `{ id, effect }` immediately.
pub fn ask(store: &Shared, session_id: &str, body: &Value) -> ApiReply {
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| opencode_util::uid("per"));
    let action = body.get("action").and_then(Value::as_str).unwrap_or_default().to_owned();
    let resources: Vec<String> = body
        .get("resources")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    if action.is_empty() {
        return crate::wire::invalid_request_field("Permission action is required", "action");
    }
    let (found_session, effect) = {
        let store = store.lock().expect("store lock poisoned");
        if !session_exists(&store, session_id) {
            return crate::wire::session_not_found(session_id);
        }
        let policy = store
            .permission
            .policy(&action, resources.first().map(String::as_str).unwrap_or("*"));
        (true, policy)
    };
    let _ = found_session;
    let effect_name = match effect {
        opencode_core::permission::Policy::Allow => "allow",
        opencode_core::permission::Policy::Deny => "deny",
        opencode_core::permission::Policy::Ask => "ask",
    };
    if effect != opencode_core::permission::Policy::Ask {
        return crate::wire::data(json!({ "id": id, "effect": effect_name }));
    }

    let request = PermissionRequest {
        id: id.clone(),
        session_id: session_id.to_owned(),
        action,
        resources,
        save: body.get("save").cloned().and_then(|value| serde_json::from_value(value).ok()),
        metadata: body.get("metadata").cloned(),
        source: body.get("source").cloned(),
        message: body.get("message").and_then(Value::as_str).map(str::to_owned),
        created: opencode_util::now_ms(),
    };
    let wire = request.to_wire();
    {
        let mut store = store.lock().expect("store lock poisoned");
        store.permission_requests.insert(id.clone(), request);
        store.bus.publish(opencode_core::event::permission_asked(wire));
    }
    crate::wire::data(json!({ "id": id, "effect": "ask" }))
}

/// `GET /api/session/:sessionID/permission` and `/:requestID`.
pub fn session_pending(store: &Shared, session_id: &str, request_id: Option<&str>) -> ApiReply {
    let store = store.lock().expect("store lock poisoned");
    if !session_exists(&store, session_id) {
        return crate::wire::session_not_found(session_id);
    }
    match request_id {
        Some(request_id) => {
            if let Some(request) = store.permission_requests.get(request_id) {
                if request.session_id == session_id {
                    return crate::wire::data(request.to_wire());
                }
            }
            if let Some(pending) = store
                .permission
                .pending_for(session_id)
                .into_iter()
                .find(|pending| wire_pending(pending)["id"] == json!(request_id))
            {
                return crate::wire::data(wire_pending(&pending));
            }
            crate::wire::permission_not_found(request_id)
        }
        None => {
            let mut items: Vec<Value> = store
                .permission
                .pending_for(session_id)
                .iter()
                .map(wire_pending)
                .collect();
            items.extend(
                store
                    .permission_requests
                    .values()
                    .filter(|request| request.session_id == session_id)
                    .map(PermissionRequest::to_wire),
            );
            crate::wire::data(json!(items))
        }
    }
}

/// `POST /api/session/:sessionID/permission/:requestID/reply`.
pub fn reply(store: &Shared, session_id: &str, request_id: &str, body: &Value) -> ApiReply {
    let decision = body.get("decision").or_else(|| body.get("response")).and_then(Value::as_str);
    let Some(decision) = decision else {
        return crate::wire::invalid_request_field("Decision is required", "decision");
    };
    let reply = match decision {
        "once" => Reply::Once,
        "always" => Reply::Always,
        "reject" => Reply::Reject,
        _ => return crate::wire::invalid_request_field("Invalid permission decision", "decision"),
    };
    if let Some(message) = body.get("message") {
        if !message.is_null() && !message.is_string() {
            return crate::wire::invalid_request_field("Invalid permission message", "message");
        }
    }
    let mut store = store.lock().expect("store lock poisoned");
    if !session_exists(&store, session_id) {
        return crate::wire::session_not_found(session_id);
    }
    let server_request = store.permission_requests.get(request_id).cloned();
    let core_pending = store
        .permission
        .pending_for(session_id)
        .into_iter()
        .find(|pending| wire_pending(pending)["id"] == json!(request_id));
    let (action, resource, found) = match &server_request {
        Some(request) if request.session_id == session_id => (
            request.action.clone(),
            request.resources.first().cloned().unwrap_or_else(|| "*".to_owned()),
            true,
        ),
        _ => match &core_pending {
            Some(pending) => (
                pending.action.clone(),
                pending.resources.first().cloned().unwrap_or_else(|| "*".to_owned()),
                true,
            ),
            None => (String::new(), String::new(), false),
        },
    };
    if !found {
        return crate::wire::permission_not_found(request_id);
    }
    store.permission_requests.remove(request_id);
    let resolved = if let Some(pending) = &core_pending {
        store.permission.respond_request(session_id, &pending.id, reply)
    } else {
        true
    };
    if reply == Reply::Always {
        let id = opencode_util::uid("ps");
        store.saved_permissions.insert(
            id.clone(),
            json!({
                "id": id,
                "action": action,
                "resource": resource,
                "effect": "allow",
            }),
        );
    }
    store
        .bus
        .publish(opencode_core::event::permission_replied(session_id, request_id, decision));
    if !resolved {
        return crate::wire::permission_not_found(request_id);
    }
    crate::wire::empty()
}

/// Legacy id-only respond (TUI/`--auto` flows).
pub fn respond(store: &Shared, id: &str, approved: bool) -> Value {
    let store = store.lock().expect("store lock poisoned");
    json!({ "resolved": store.permission.respond(id, approved) })
}

/// `PATCH /api/permission` — TS `[{ action, resource, effect }]` ruleset (and
/// the legacy `{ "action:resource": "policy" }` map).
pub fn set(store: &Shared, rules: Value) -> Value {
    use opencode_core::permission::rule::Rule;
    use opencode_core::permission::Policy;
    let mut parsed = Vec::new();
    if let Some(items) = rules.as_array() {
        for rule in items {
            let action = rule.get("action").and_then(Value::as_str).unwrap_or_default();
            let resource = rule
                .get("resource")
                .or_else(|| rule.get("pattern"))
                .and_then(Value::as_str)
                .unwrap_or("*");
            let effect = match rule
                .get("effect")
                .or_else(|| rule.get("policy"))
                .and_then(Value::as_str)
                .unwrap_or("ask")
            {
                "allow" => Policy::Allow,
                "deny" => Policy::Deny,
                _ => Policy::Ask,
            };
            parsed.push(Rule::new(action, resource, effect));
        }
    } else if let Some(entries) = rules.as_object() {
        for (key, value) in entries {
            let (action, resource) = key.split_once(':').unwrap_or((key.as_str(), "*"));
            let effect = match value.as_str().unwrap_or("ask") {
                "allow" => Policy::Allow,
                "deny" => Policy::Deny,
                _ => Policy::Ask,
            };
            parsed.push(Rule::new(action, resource, effect));
        }
    }
    let mut store = store.lock().expect("store lock poisoned");
    store.permission.replace_rules(parsed);
    json!(store
        .permission
        .configured_rules()
        .iter()
        .map(wire_rule)
        .collect::<Vec<_>>())
}

/// Saved permissions (`/api/permission/saved`).
pub fn saved_list(store: &Shared, project_id: Option<&str>) -> Value {
    let store = store.lock().expect("store lock poisoned");
    let _ = project_id;
    json!(store.saved_permissions.values().collect::<Vec<_>>())
}

pub fn saved_update(store: &Shared, id: &str, body: &Value) -> Option<Value> {
    let mut store = store.lock().expect("store lock poisoned");
    let entry = store.saved_permissions.get_mut(id)?;
    if let Some(action) = body.get("action").and_then(Value::as_str) {
        entry["action"] = json!(action);
    }
    if let Some(resource) = body.get("resource").and_then(Value::as_str) {
        entry["resource"] = json!(resource);
    }
    Some(entry.clone())
}

pub fn saved_remove(store: &Shared, id: &str) -> bool {
    let mut store = store.lock().expect("store lock poisoned");
    store.saved_permissions.remove(id).is_some()
}
