//! Port of `packages/server/src/handlers/session.ts`.

use crate::store::{SessionMeta, Shared, Store};
use crate::wire::ApiReply;
use opencode_core::event;
use opencode_core::session::Session;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

fn id_field(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn session_index(store: &Store, id: &str) -> Option<usize> {
    store.sessions.iter().position(|session| session.info.id == id)
}

/// Serialize `Session.Info` with the extra fields TS puts on the wire. The
/// core struct is shared with other crates, so the server layers these on.
pub fn info_value(store: &Store, info: &opencode_protocol::groups::session::Info) -> Value {
    let mut value = serde_json::to_value(info).unwrap_or_default();
    let meta = store.session_meta.get(&info.id);
    if let Some(agent) = meta.and_then(|meta| meta.agent.as_ref()) {
        value["agent"] = json!(agent);
    }
    if let Some(model) = meta.and_then(|meta| meta.model.as_ref()) {
        value["model"] = model.clone();
    }
    if let Some(metadata) = meta.and_then(|meta| meta.metadata.as_ref()) {
        value["metadata"] = metadata.clone();
    }
    if let Some(permissions) = meta.and_then(|meta| meta.permissions.as_ref()) {
        value["permissions"] = permissions.clone();
    }
    if let Some(subpath) = meta.and_then(|meta| meta.subpath.as_ref()) {
        value["subpath"] = json!(subpath);
    }
    if let Some(fork) = meta.and_then(|meta| meta.fork.as_ref()) {
        value["fork"] = fork.clone();
    }
    if let Some(revert) = meta.and_then(|meta| meta.revert.as_ref()) {
        value["revert"] = revert.clone();
    }
    if let Some(object) = value.get_mut("time").and_then(Value::as_object_mut) {
        if let Some(busy) = meta.and_then(|meta| meta.busy) {
            object.insert("busy".to_owned(), json!(busy));
        }
        if let Some(viewed) = meta.and_then(|meta| meta.viewed) {
            object.insert("viewed".to_owned(), json!(viewed));
        }
        if let Some(archived) = meta.and_then(|meta| meta.archived) {
            object.insert("archived".to_owned(), json!(archived));
        }
    }
    value
}

pub fn get(store: &Shared, id: &str) -> Option<Value> {
    let store = store.lock().expect("store lock poisoned");
    if let Some(index) = session_index(&store, id) {
        return Some(info_value(&store, &store.sessions[index].info));
    }
    if let Some(database) = &store.database {
        if let Ok(Some(info)) = database.get_session(id) {
            return Some(info_value(&store, &info));
        }
    }
    None
}

/// GLOB-style match used by TS `session.list` search (`%` / `_` wildcards).
fn search_matches(pattern: &str, title: &str) -> bool {
    let pattern = pattern.to_lowercase();
    let title = title.to_lowercase();
    let pattern: Vec<char> = pattern.chars().collect();
    let title: Vec<char> = title.chars().collect();
    let mut memo = vec![vec![false; title.len() + 1]; pattern.len() + 1];
    memo[0][0] = true;
    for i in 1..=pattern.len() {
        if pattern[i - 1] == '%' {
            memo[i][0] = memo[i - 1][0];
        }
        for j in 1..=title.len() {
            memo[i][j] = match pattern[i - 1] {
                '%' => memo[i - 1][j] || memo[i][j - 1],
                '_' => memo[i - 1][j - 1],
                ch => memo[i - 1][j - 1] && ch == title[j - 1],
            };
        }
    }
    // TS GLOB uses `*` / `?`, but the documented HTTP filter uses `%` / `_`.
    if !pattern.contains(&'%') && !pattern.contains(&'_') && !memo[pattern.len()][title.len()] {
        return title.iter().collect::<String>().contains(&pattern.iter().collect::<String>());
    }
    memo[pattern.len()][title.len()]
}

/// `GET /api/session` — TS filters, ordering and base64url cursor pagination.
pub fn list(store: &Shared, params: &BTreeMap<String, String>) -> ApiReply {
    let store = store.lock().expect("store lock poisoned");
    let mut infos: Vec<Value> = store
        .sessions
        .iter()
        .map(|session| info_value(&store, &session.info))
        .collect();
    if let Some(database) = &store.database {
        if let Ok(persisted) = database.list_sessions() {
            for info in persisted {
                if !infos.iter().any(|value| value["id"] == info.id) {
                    infos.push(info_value(&store, &info));
                }
            }
        }
    }

    let raw_cursor = params.get("cursor").map(String::as_str);
    let cursor_json = raw_cursor.and_then(|raw| wire_cursor(raw));
    if raw_cursor.is_some() && cursor_json.is_none() {
        return crate::wire::invalid_cursor("Invalid cursor");
    }

    let (order, filters) = match &cursor_json {
        Some(cursor) => {
            let order = cursor
                .get("order")
                .and_then(Value::as_str)
                .unwrap_or("desc")
                .to_owned();
            let mut filters = cursor.clone();
            filters.as_object_mut().map(|object| {
                object.remove("id");
                object.remove("time");
                object.remove("direction");
            });
            (order, filters)
        }
        None => {
            let order = params.get("order").map(String::as_str).unwrap_or("desc");
            if order != "asc" && order != "desc" {
                return crate::wire::invalid_request("Invalid session order");
            }
            let mut filters = json!({ "order": order });
            for key in ["search", "parentID", "archived", "directory", "project", "subpath"] {
                if let Some(value) = params.get(key) {
                    filters[key] = json!(value);
                }
            }
            (order.to_owned(), filters)
        }
    };

    let direction = cursor_json
        .as_ref()
        .and_then(|cursor| cursor.get("direction").and_then(Value::as_str))
        .unwrap_or("next");
    let effective_order = if direction == "previous" {
        if order == "asc" { "desc" } else { "asc" }
    } else {
        order.as_str()
    };

    if cursor_json.is_none() {
        if let Some(search) = params.get("search") {
            infos.retain(|info| search_matches(search, info["title"].as_str().unwrap_or_default()));
        }
        if let Some(parent) = params.get("parentID") {
            if parent == "null" {
                infos.retain(|info| info.get("parentID").map_or(true, Value::is_null));
            } else {
                infos.retain(|info| info["parentID"] == json!(parent));
            }
        }
        if let Some(archived) = params.get("archived") {
            match archived.as_str() {
                "true" => infos.retain(|info| !info["time"]["archived"].is_null()),
                "false" => infos.retain(|info| info["time"]["archived"].is_null()),
                _ => return crate::wire::invalid_request("Invalid archived filter"),
            }
        }
        if let Some(directory) = params.get("directory") {
            infos.retain(|info| info["location"]["directory"] == json!(directory));
        }
        if let Some(project) = params.get("project") {
            infos.retain(|info| info["projectID"] == json!(project));
        }
        if let Some(subpath) = params.get("subpath") {
            infos.retain(|info| info["subpath"] == json!(subpath));
        }
    }

    let anchor = cursor_json.as_ref().and_then(|cursor| {
        let id = cursor.get("id")?.as_str()?;
        let time = cursor.get("time")?.as_i64().unwrap_or_default();
        Some((id.to_owned(), time))
    });
    if let Some((anchor_id, anchor_time)) = &anchor {
        infos.retain(|info| {
            let time = info["time"]["updated"].as_i64().unwrap_or_default();
            let id = info["id"].as_str().unwrap_or_default();
            if effective_order == "asc" {
                time > *anchor_time || (time == *anchor_time && id > anchor_id.as_str())
            } else {
                time < *anchor_time || (time == *anchor_time && id < anchor_id.as_str())
            }
        });
    }

    infos.sort_by(|a, b| {
        let a_time = a["time"]["updated"].as_i64().unwrap_or_default();
        let b_time = b["time"]["updated"].as_i64().unwrap_or_default();
        let a_id = a["id"].as_str().unwrap_or_default();
        let b_id = b["id"].as_str().unwrap_or_default();
        let ordering = if effective_order == "asc" {
            a_time.cmp(&b_time).then_with(|| a_id.cmp(b_id))
        } else {
            b_time.cmp(&a_time).then_with(|| b_id.cmp(a_id))
        };
        ordering
    });
    if direction == "previous" {
        infos.reverse();
    }

    let limit = match params.get("limit") {
        Some(raw) => match raw.parse::<usize>() {
            Ok(limit) if limit > 0 => limit,
            _ => return crate::wire::invalid_request("Invalid limit"),
        },
        None => 50,
    };
    infos.truncate(limit);
    crate::wire::page_cursors_filtered(json!(infos), &order, &filters)
}

fn wire_cursor(raw: &str) -> Option<Value> {
    let bytes = crate::wire::base64url_decode(raw)?;
    serde_json::from_slice(&bytes).ok()
}

fn model_ref(body: &Value) -> Option<Value> {
    if let Some(model) = body.get("model") {
        if model.is_object() {
            let mut value = json!({
                "id": model.get("id").or_else(|| model.get("modelID")).and_then(Value::as_str).unwrap_or_default(),
                "providerID": model.get("providerID").and_then(Value::as_str).unwrap_or_default(),
            });
            if let Some(variant) = model.get("variant").and_then(Value::as_str) {
                value["variant"] = json!(variant);
            }
            return Some(value);
        }
        if let Some(text) = model.as_str() {
            return parse_model_ref(text);
        }
    }
    body.get("modelID")
        .and_then(Value::as_str)
        .zip(body.get("providerID").and_then(Value::as_str))
        .map(|(id, provider)| json!({ "id": id, "providerID": provider }))
}

fn parse_model_ref(text: &str) -> Option<Value> {
    let (provider, rest) = text.split_once('/')?;
    let (id, variant) = rest.split_once('#').unwrap_or((rest, ""));
    if provider.is_empty() || id.is_empty() {
        return None;
    }
    let mut value = json!({ "id": id, "providerID": provider });
    if !variant.is_empty() {
        value["variant"] = json!(variant);
    }
    Some(value)
}

/// `POST /api/session` — honors `id`, `parentID`, `agent`, `model`, `metadata`,
/// `permissions`, and defaults the directory to the server's working directory.
pub async fn create(store: &Shared, body: Option<Value>) -> ApiReply {
    let body = body.unwrap_or(Value::Null);
    let requested_id = id_field(&body, "id");
    if let Some(id) = &requested_id {
        if let Some(existing) = get(store, id) {
            return crate::wire::data(existing);
        }
    }

    let parent_id = id_field(&body, "parentID");
    let mut inherited_meta = SessionMeta::default();
    let directory = if let Some(parent) = &parent_id {
        let store_guard = store.lock().expect("store lock poisoned");
        let parent_dir = session_index(&store_guard, parent)
            .map(|index| store_guard.sessions[index].info.location.directory.clone())
            .or_else(|| {
                store_guard
                    .database
                    .as_ref()
                    .and_then(|database| database.get_session(parent).ok().flatten())
                    .map(|info| info.location.directory.clone())
            });
        let Some(parent_dir) = parent_dir else {
            return crate::wire::session_not_found(parent);
        };
        if let Some(meta) = store_guard.session_meta.get(parent) {
            inherited_meta = meta.clone();
        }
        parent_dir
    } else {
        body.get("location")
            .and_then(|location| location.get("directory"))
            .and_then(Value::as_str)
            .or_else(|| body.get("directory").and_then(Value::as_str))
            .map(str::to_owned)
            .unwrap_or_else(|| crate::api::default_directory().to_string_lossy().into_owned())
    };

    let title = body.get("title").and_then(Value::as_str).map(str::to_owned);
    let mut session = Session::create(Path::new(&directory));
    if let Some(id) = requested_id {
        if !id.starts_with("ses_") {
            return crate::wire::invalid_request_field("Invalid session ID", "id");
        }
        session.info.id = id;
    }
    if let Some(parent) = &parent_id {
        session.info.parent_id = Some(parent.clone());
    }
    if let Some(title) = &title {
        session.info.title = title.clone();
    }

    let agent = id_field(&body, "agent").or(inherited_meta.agent.clone());
    let model = model_ref(&body).or(inherited_meta.model.clone());
    let metadata = body.get("metadata").cloned().or(inherited_meta.metadata.clone());
    let permissions = body
        .get("permissions")
        .cloned()
        .or(inherited_meta.permissions.clone());
    let meta = SessionMeta {
        agent: agent.clone(),
        model: model.clone(),
        metadata: metadata.clone(),
        permissions: permissions.clone(),
        ..SessionMeta::default()
    };
    let created_value;
    let session_id = session.info.id.clone();
    let session_title = session.info.title.clone();
    {
        let mut store = store.lock().expect("store lock poisoned");
        session.permission = store.permission.clone();
        session.bus = store.bus.clone();
        if let Some(database) = &store.database {
            if let Err(error) = session.persist(database) {
                return crate::wire::error(500, &error.to_string());
            }
        }
        let project_id = session.info.project_id.clone();
        store.session_meta.insert(session_id.clone(), meta);
        created_value = info_value(&store, &session.info);
        if let (_model, Some((provider, id))) = (&model, model.as_ref().and_then(|model| model.as_object()).and_then(|m| {
            Some((
                m.get("providerID")?.as_str()?.to_owned(),
                m.get("id")?.as_str()?.to_owned(),
            ))
        })) {
            store.session_models.insert(session_id.clone(), (provider, id));
        }
        store.sessions.push(session);
        store.bus.publish(event::session_created(
            &session_id,
            &directory,
            &project_id,
            &session_title,
        ));
        store.bus.publish(event::project_updated(&project_id, &directory));
        store.publish_event("session.created", json!({ "sessionID": session_id }));
    }
    crate::wire::data(created_value)
}

pub fn delete(store: &Shared, id: &str) -> bool {
    let children: Vec<String> = {
        let store = store.lock().expect("store lock poisoned");
        store
            .sessions
            .iter()
            .filter(|session| session.info.parent_id.as_deref() == Some(id))
            .map(|session| session.info.id.clone())
            .collect()
    };
    for child in children {
        delete(store, &child);
    }
    let mut store = store.lock().expect("store lock poisoned");
    let removed = session_index(&store, id).is_some();
    if let Some(database) = &store.database {
        let _ = database.delete_session(id);
    }
    store.sessions.retain(|session| session.info.id != id);
    store.session_meta.remove(id);
    store.inbox.remove(id);
    store.session_models.remove(id);
    store.instructions.remove(id);
    store.environments.remove(id);
    store.background.remove(id);
    if removed {
        store.bus.publish(event::session_deleted(id));
    }
    removed
}

/// `PATCH /api/session/:sessionID` — title, metadata, permissions, archived.
pub fn update(store: &Shared, id: &str, body: &Value) -> bool {
    let mut store = store.lock().expect("store lock poisoned");
    let Some(index) = session_index(&store, id) else {
        return false;
    };
    let title = body.get("title").and_then(Value::as_str).map(str::to_owned);
    if let Some(title) = title {
        if title.is_empty() {
            let generated = store.sessions[index]
                .messages()
                .iter()
                .find_map(|message| match message {
                    opencode_protocol::types::Message::User { text, .. } if !text.is_empty() => {
                        Some(text.chars().take(48).collect::<String>())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| "New session".to_owned());
            store.sessions[index].info.title = generated.clone();
            store.bus.publish(event::session_renamed(id, &generated));
        } else {
            store.sessions[index].info.title = title.clone();
            store.sessions[index].info.title_fixed = Some(true);
            store.bus.publish(event::session_renamed(id, &title));
        }
    }
    {
        let meta = store.session_meta.entry(id.to_owned()).or_default();
        if let Some(metadata) = body.get("metadata") {
            meta.metadata = Some(metadata.clone());
        }
        if let Some(permissions) = body.get("permissions") {
            meta.permissions = Some(permissions.clone());
        }
        if let Some(archived) = body.get("archived").and_then(Value::as_bool) {
            meta.archived = archived.then(opencode_util::now_ms);
        }
    }
    if let Some(metadata) = body.get("metadata") {
        store.publish_event("session.metadata.updated", json!({ "sessionID": id, "metadata": metadata }));
    }
    if let Some(archived) = body.get("archived").and_then(Value::as_bool) {
        let event = if archived { "session.archived" } else { "session.unarchived" };
        store.publish_event(event, json!({ "sessionID": id }));
    }
    store.sessions[index].info.touch(opencode_util::now_ms() as i64);
    let info = info_value(&store, &store.sessions[index].info);
    store.bus.publish(event::session_updated(info));
    true
}

pub fn rename(store: &Shared, id: &str, title: &str) -> bool {
    update(store, id, &json!({ "title": title }))
}

pub fn switch_agent(store: &Shared, id: &str, agent: &str) -> bool {
    let mut store = store.lock().expect("store lock poisoned");
    if session_index(&store, id).is_none() {
        return false;
    }
    store.session_meta.entry(id.to_owned()).or_default().agent = Some(agent.to_owned());
    store.publish_event("session.agent.selected", json!({ "sessionID": id, "agent": agent }));
    true
}

pub fn switch_model(store: &Shared, id: &str, body: &Value) -> bool {
    let Some(model) = model_ref(body) else {
        return false;
    };
    let mut store = store.lock().expect("store lock poisoned");
    if session_index(&store, id).is_none() {
        return false;
    }
    let provider = model.get("providerID").and_then(Value::as_str).unwrap_or_default().to_owned();
    let model_id = model.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
    store.session_meta.entry(id.to_owned()).or_default().model = Some(model.clone());
    store.session_models.insert(id.to_owned(), (provider, model_id));
    store.publish_event("session.model.selected", json!({ "sessionID": id, "model": model }));
    true
}

/// `POST /api/session/:id/fork` — child session with history before `before`.
pub fn fork(store: &Shared, id: &str, before: Option<&str>) -> Option<ApiReply> {
    let mut store = store.lock().expect("store lock poisoned");
    let index = session_index(&store, id)?;
    let source = store.sessions[index].clone();
    let cutoff = match before {
        Some(before) => source
            .messages
            .iter()
            .position(|message| message.id() == before)
            .unwrap_or(source.messages.len()),
        None => source.messages.len(),
    };
    if cutoff == 0 {
        return None;
    }
    let mut child = Session::create(Path::new(source.info.directory()));
    child.info.parent_id = Some(id.to_owned());
    child.info.title = source.info.title.clone();
    child.messages = source.messages[..cutoff].to_vec();
    child.permission = store.permission.clone();
    child.bus = store.bus.clone();
    if let Some(database) = &store.database {
        let _ = child.persist(database);
    }
    let info = info_value(&store, &child.info);
    let child_id = child.info.id.clone();
    if let Some(meta) = store.session_meta.get(id).cloned() {
        store.session_meta.insert(child_id.clone(), meta);
    }
    store.session_meta.entry(child_id.clone()).or_default().fork = Some(json!({
        "sessionID": id,
        "boundary": { "messageID": before.unwrap_or_default() },
    }));
    let directory = source.info.directory().to_owned();
    let project_id = child.info.project_id.clone();
    store.sessions.push(child);
    store.bus.publish(event::session_created(&child_id, &directory, &project_id, &title_of(&info)));
    store.publish_event("session.forked", json!({ "sessionID": child_id, "parentID": id }));
    Some(crate::wire::data(info))
}

fn title_of(info: &Value) -> String {
    info.get("title").and_then(Value::as_str).unwrap_or("New session").to_owned()
}

pub fn move_session(store: &Shared, id: &str, directory: &str, delivery: Option<&str>) -> bool {
    if !Path::new(directory).is_dir() {
        return false;
    }
    let mut store = store.lock().expect("store lock poisoned");
    let Some(index) = session_index(&store, id) else {
        return false;
    };
    store.sessions[index].info.location.directory = directory.to_owned();
    store.sessions[index].info.project_id = opencode_core::project::resolve(Path::new(directory));
    store.session_meta.entry(id.to_owned()).or_default().subpath = None;
    let _ = delivery;
    let info = info_value(&store, &store.sessions[index].info);
    store.bus.publish(event::session_updated(info));
    store.publish_event("session.moved", json!({ "sessionID": id, "directory": directory }));
    true
}

pub fn view(store: &Shared, id: &str, idle: i64) -> bool {
    let mut store = store.lock().expect("store lock poisoned");
    if session_index(&store, id).is_none() {
        return false;
    }
    let now = opencode_util::now_ms();
    let meta = store.session_meta.entry(id.to_owned()).or_default();
    meta.viewed = Some(now);
    meta.archived = None;
    let _ = idle;
    store.publish_event("session.viewed", json!({ "sessionID": id, "time": now }));
    true
}

/// `POST /api/session/:id/interrupt` — mark interrupted; `resume=true`
/// re-enqueues pending inbox items once the current turn settles.
pub fn interrupt(store: &Shared, id: &str, resume: bool) -> bool {
    let mut store = store.lock().expect("store lock poisoned");
    if session_index(&store, id).is_none() {
        return false;
    }
    let interrupted = store.active.contains(id);
    store.interrupted.insert(id.to_owned());
    if resume {
        if let Some(items) = store.inbox.remove(id) {
            store.inbox.entry(id.to_owned()).or_default().extend(items);
        }
    }
    interrupted
}

pub fn active(store: &Shared) -> Value {
    let store = store.lock().expect("store lock poisoned");
    Value::Object(
        store
            .active
            .iter()
            .map(|id| (id.clone(), json!({ "type": "running" })))
            .collect(),
    )
}

pub fn set_background(store: &Shared, id: &str) -> bool {
    let mut store = store.lock().expect("store lock poisoned");
    if session_index(&store, id).is_none() {
        return false;
    }
    store.background.insert(id.to_owned());
    true
}

/// `POST /api/experimental/session/:id/wait` — resolve when the turn ends.
pub async fn wait(store: &Shared, id: &str) -> Option<ApiReply> {
    if get(store, id).is_none() {
        return None;
    }
    for _ in 0..1200 {
        let busy = store.lock().expect("store lock poisoned").active.contains(id);
        if !busy {
            return Some(crate::wire::empty());
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    Some(crate::wire::service_unavailable("Timed out waiting for session", "session"))
}

pub fn context(store: &Shared, id: &str) -> Option<Value> {
    let store = store.lock().expect("store lock poisoned");
    let index = session_index(&store, id)?;
    Some(json!(store.sessions[index].messages()))
}

pub fn diff(store: &Shared, id: &str) -> Option<Value> {
    let store = store.lock().expect("store lock poisoned");
    let index = session_index(&store, id)?;
    let directory = store.sessions[index].info.directory().to_owned();
    drop(store);
    let output = std::process::Command::new("git")
        .args(["diff", "--no-color", "--no-ext-diff"])
        .current_dir(directory)
        .output()
        .ok();
    let mut result = Vec::new();
    if let Some(output) = output.filter(|output| output.status.success()) {
        let text = String::from_utf8_lossy(&output.stdout);
        for chunk in text.split("diff --git ").skip(1) {
            let mut additions = 0usize;
            let mut deletions = 0usize;
            let mut file = String::new();
            for line in chunk.lines() {
                if let Some(path) = line.strip_prefix("+++ b/") {
                    file = path.trim().to_owned();
                }
                if line.starts_with('+') && !line.starts_with("+++") {
                    additions += 1;
                }
                if line.starts_with('-') && !line.starts_with("---") {
                    deletions += 1;
                }
            }
            if file.is_empty() {
                continue;
            }
            let status = if chunk.contains("new file mode") {
                "added"
            } else if chunk.contains("deleted file mode") {
                "deleted"
            } else {
                "modified"
            };
            result.push(json!({
                "file": file,
                "patch": format!("diff --git {chunk}"),
                "additions": additions,
                "deletions": deletions,
                "status": status,
            }));
        }
    }
    Some(json!(result))
}

pub fn inbox_list(store: &Shared, id: &str) -> Option<Value> {
    let store = store.lock().expect("store lock poisoned");
    if session_index(&store, id).is_none() {
        return None;
    }
    Some(Value::Array(store.inbox.get(id).cloned().unwrap_or_default()))
}

pub fn inbox_cancel(store: &Shared, id: &str, inbox_id: &str) -> bool {
    let mut store = store.lock().expect("store lock poisoned");
    if session_index(&store, id).is_none() {
        return false;
    }
    if let Some(items) = store.inbox.get_mut(id) {
        let before = items.len();
        items.retain(|item| item["id"].as_str() != Some(inbox_id));
        let removed = items.len() != before;
        if removed {
            store.publish_event("session.inbox.cancelled", json!({ "sessionID": id, "inboxID": inbox_id }));
        }
        return removed;
    }
    false
}

pub fn inbox_update(store: &Shared, id: &str, inbox_id: &str, delivery: &str) -> bool {
    let mut store = store.lock().expect("store lock poisoned");
    if session_index(&store, id).is_none() {
        return false;
    }
    let mut found = false;
    if let Some(items) = store.inbox.get_mut(id) {
        for item in items.iter_mut() {
            if item["id"].as_str() == Some(inbox_id) {
                item["delivery"] = json!(delivery);
                found = true;
            }
        }
    }
    if found {
        store.publish_event("session.inbox.delivery.changed", json!({ "sessionID": id, "inboxID": inbox_id, "delivery": delivery }));
    }
    found
}

pub fn environment(store: &Shared, id: &str, variables: &Value) -> bool {
    let mut store = store.lock().expect("store lock poisoned");
    if session_index(&store, id).is_none() {
        return false;
    }
    let Some(entries) = variables.as_object() else {
        return false;
    };
    let target = store.environments.entry(id.to_owned()).or_default();
    for (key, value) in entries {
        target.insert(key.clone(), value.as_str().unwrap_or_default().to_owned());
    }
    true
}

pub fn instruction_list(store: &Shared, id: &str) -> Option<Value> {
    let store = store.lock().expect("store lock poisoned");
    if session_index(&store, id).is_none() {
        return None;
    }
    Some(json!(store
        .instructions
        .get(id)
        .map(|entries| entries.values().cloned().collect::<Vec<_>>())
        .unwrap_or_default()))
}

pub fn instruction_put(store: &Shared, id: &str, key: &str, value: &Value) -> bool {
    let mut store = store.lock().expect("store lock poisoned");
    if session_index(&store, id).is_none() {
        return false;
    }
    let entry = json!({ "key": key, "value": value });
    store.instructions.entry(id.to_owned()).or_default().insert(key.to_owned(), entry);
    store.publish_event("session.instructions.updated", json!({ "sessionID": id, "key": key }));
    true
}

pub fn instruction_remove(store: &Shared, id: &str, key: &str) -> bool {
    let mut store = store.lock().expect("store lock poisoned");
    if session_index(&store, id).is_none() {
        return false;
    }
    store
        .instructions
        .get_mut(id)
        .map(|entries| entries.remove(key).is_some())
        .unwrap_or(false)
}

pub fn stats(store: &Shared, params: &BTreeMap<String, String>) -> Value {
    let store = store.lock().expect("store lock poisoned");
    let now = opencode_util::now_ms();
    let from = params.get("from").and_then(|raw| raw.parse::<i64>().ok()).unwrap_or(0);
    let sessions = store.sessions.len();
    let prompts: usize = store.sessions.iter().map(|session| session.messages.len()).sum();
    json!({
        "range": { "from": from, "to": now },
        "sessions": sessions,
        "subagents": 0,
        "prompts": prompts,
        "steps": 0,
        "tokens": { "input": 0, "output": 0, "reasoning": 0, "cache": { "read": 0, "write": 0 } },
        "cost": 0.0,
        "tools": { "mode": "none" },
        "activeDays": 0,
        "streak": 0,
        "activity": [],
        "models": [],
    })
}

pub fn export(store: &Shared, id: &str) -> Option<Value> {
    let store = store.lock().expect("store lock poisoned");
    let index = session_index(&store, id)?;
    Some(json!({
        "info": info_value(&store, &store.sessions[index].info),
        "messages": store.sessions[index].messages(),
    }))
}

pub fn import(store: &Shared, body: &Value) -> Option<ApiReply> {
    let info = body.get("info")?;
    let id = id_field(info, "id")?;
    if get(store, &id).is_some() {
        return None;
    }
    let directory = info
        .get("location")
        .and_then(|location| location.get("directory"))
        .and_then(Value::as_str)
        .or_else(|| body.get("location").and_then(|l| l.get("directory")).and_then(Value::as_str))
        .unwrap_or(".")
        .to_owned();
    let mut session = Session::create(Path::new(&directory));
    session.info.id = id;
    session.info.title = info.get("title").and_then(Value::as_str).unwrap_or("New session").to_owned();
    session.info.parent_id = id_field(info, "parentID");
    if let Ok(messages) = serde_json::from_value::<Vec<opencode_protocol::types::Message>>(
        body.get("messages").cloned().unwrap_or_else(|| json!([])),
    ) {
        session.messages = messages;
    }
    let session_id = session.info.id.clone();
    let mut store = store.lock().expect("store lock poisoned");
    session.permission = store.permission.clone();
    session.bus = store.bus.clone();
    if let Some(database) = &store.database {
        let _ = session.persist(database);
    }
    let value = info_value(&store, &session.info);
    store.sessions.push(session);
    let _ = session_id;
    Some(crate::wire::data(value))
}

/// `POST /api/session/:id/revert/stage` and its clear/commit siblings.
pub fn revert_stage(store: &Shared, id: &str, message_id: &str, files: bool) -> Option<Value> {
    let mut store = store.lock().expect("store lock poisoned");
    let index = session_index(&store, id)?;
    if !store.sessions[index].messages.iter().any(|m| m.id() == message_id) {
        return None;
    }
    let revert = json!({ "messageID": message_id, "files": files });
    store.session_meta.entry(id.to_owned()).or_default().revert = Some(revert.clone());
    store.publish_event("session.revert.staged", json!({ "sessionID": id, "messageID": message_id, "files": files }));
    Some(revert)
}

pub fn revert_clear(store: &Shared, id: &str) -> bool {
    let mut store = store.lock().expect("store lock poisoned");
    if session_index(&store, id).is_none() {
        return false;
    }
    store.session_meta.entry(id.to_owned()).or_default().revert = None;
    store.publish_event("session.revert.cleared", json!({ "sessionID": id }));
    true
}

pub fn revert_commit(store: &Shared, id: &str) -> bool {
    let mut store = store.lock().expect("store lock poisoned");
    if session_index(&store, id).is_none() {
        return false;
    }
    store.session_meta.entry(id.to_owned()).or_default().revert = None;
    store.publish_event("session.revert.committed", json!({ "sessionID": id }));
    true
}

pub fn revert(store: &Shared, id: &str, index: usize) -> Result<Value, ApiReply> {
    let mut store = store.lock().expect("store lock poisoned");
    let Some(session) = store.sessions.iter_mut().find(|session| session.info.id == id) else {
        return Err(crate::wire::session_not_found(id));
    };
    let removed = opencode_core::session::revert::to_message(session, index);
    if store.active.contains(id) {
        return Err(crate::wire::session_busy(id));
    }
    Ok(json!({ "removed": removed }))
}
