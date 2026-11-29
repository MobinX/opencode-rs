//! Port of `packages/core/src/form.ts` — the native form service used by the
//! `question` tool, the HTTP form routes and ACP elicitation.
//!
//! Forms carry the TS `Form.Info` / `Form.State` wire shapes. `ask` publishes
//! `form.created`, waits for a `reply` or `cancel`, and returns a terminal
//! state; all clients share the same process-global service so an HTTP reply
//! settles the form a tool is waiting on.

use crate::bus::Bus;
use crate::event;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::oneshot;

/// TS `Form.RETENTION` — the wait itself is bounded so a client that subscribes
/// but never answers cannot hold a tool turn open forever.
pub const RETENTION: Duration = Duration::from_secs(10 * 60);

/// Question-tool message used when no client can display the form (TS
/// `ACPElicitation.UnshownQuestionMessage`).
pub const UNSHOWN_MESSAGE: &str = "The question couldn't be shown to the user in this client. Continue without an answer: make reasonable assumptions and state them, or ask the user in your reply if you can't proceed.";

#[derive(Debug, Clone, PartialEq)]
pub enum TerminalState {
    Answered(Value),
    Cancelled(Option<String>),
}

impl TerminalState {
    pub fn to_value(&self) -> Value {
        match self {
            Self::Answered(answer) => json!({ "status": "answered", "answer": answer }),
            Self::Cancelled(message) => match message {
                Some(message) => json!({ "status": "cancelled", "message": message }),
                None => json!({ "status": "cancelled" }),
            },
        }
    }

    pub fn from_value(value: &Value) -> Option<Self> {
        match value.get("status").and_then(Value::as_str)? {
            "answered" => Some(Self::Answered(value.get("answer").cloned().unwrap_or_else(|| json!({})))),
            "cancelled" => Some(Self::Cancelled(
                value.get("message").and_then(Value::as_str).map(str::to_owned),
            )),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FormError {
    #[error("Form not found: {0}")]
    NotFound(String),
    #[error("Form already exists: {0}")]
    AlreadyExists(String),
    #[error("Form already settled: {0}")]
    AlreadySettled(String),
    #[error("Invalid answer for form {0}: {1}")]
    InvalidAnswer(String, String),
    #[error("Invalid form: {0}")]
    InvalidForm(String),
}

#[derive(Clone, Debug)]
pub struct CreateInput {
    pub id: Option<String>,
    pub session_id: String,
    pub title: String,
    pub metadata: Value,
    pub fields: Vec<Value>,
}

impl CreateInput {
    /// Normalize an untyped wire value (HTTP body or tool built form).
    pub fn from_value(input: &Value, default_session: &str) -> Result<Self, FormError> {
        let session_id = input
            .get("sessionID")
            .and_then(Value::as_str)
            .unwrap_or(default_session)
            .to_owned();
        let title = input
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("Form")
            .to_owned();
        let id = input
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let metadata = input.get("metadata").cloned().unwrap_or_else(|| json!({}));
        let fields = input
            .get("fields")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if let Some(invalid) = validate_fields(&fields) {
            return Err(FormError::InvalidForm(invalid));
        }
        Ok(Self {
            id,
            session_id,
            title,
            metadata,
            fields,
        })
    }

    pub fn info(&self) -> Value {
        let id = self.id.clone().unwrap_or_else(|| opencode_util::uid("frm"));
        let mut info = json!({
            "id": id,
            "sessionID": self.session_id,
            "title": self.title,
            "fields": self.fields,
        });
        if !self.metadata.is_null() {
            info["metadata"] = self.metadata.clone();
        }
        info
    }
}

struct Entry {
    form: Value,
    state: Option<TerminalState>,
    waiters: Vec<oneshot::Sender<TerminalState>>,
}

#[derive(Default)]
struct Inner {
    forms: HashMap<String, Entry>,
    buses: HashMap<String, Bus>,
}

/// Cloneable handle to a process-global form registry.
#[derive(Clone, Default)]
pub struct Service {
    inner: Arc<Mutex<Inner>>,
}

/// Process-global service shared by tools, HTTP handlers and ACP.
pub fn global() -> &'static Service {
    Service::global()
}

impl Service {
    pub fn new() -> Self {
        Self::default()
    }

    /// The service shared by the session runner, HTTP handlers and ACP bridge.
    pub fn global() -> &'static Self {
        static GLOBAL: OnceLock<Service> = OnceLock::new();
        GLOBAL.get_or_init(Self::new)
    }

    /// Point a session's forms at its event bus. The runner does this before
    /// executing tools so `form.created` reaches SSE / ACP subscribers.
    pub fn bind(&self, session_id: &str, bus: Bus) {
        self.inner
            .lock()
            .expect("form lock poisoned")
            .buses
            .insert(session_id.to_owned(), bus);
    }

    fn bus_for(&self, session_id: &str) -> Bus {
        self.inner
            .lock()
            .expect("form lock poisoned")
            .buses
            .get(session_id)
            .cloned()
            .unwrap_or_default()
    }

    fn insert(&self, input: &Value, waiter: Option<oneshot::Sender<TerminalState>>) -> Result<Value, FormError> {
        let input = CreateInput::from_value(input, "")?;
        let form = input.info();
        let id = form["id"].as_str().expect("form id").to_owned();
        let mut inner = self.inner.lock().expect("form lock poisoned");
        if inner.forms.contains_key(&id) {
            return Err(FormError::AlreadyExists(id));
        }
        inner.forms.insert(
            id,
            Entry {
                form: form.clone(),
                state: None,
                waiters: waiter.into_iter().collect(),
            },
        );
        drop(inner);
        self.bus_for(&input.session_id)
            .publish(event::form_created(form.clone()));
        Ok(form)
    }

    /// `Form.create` — publish `form.created` and return the form info.
    pub fn create(&self, input: &Value) -> Result<Value, FormError> {
        self.insert(input, None)
    }

    /// `Form.ask` — create a form and wait for its terminal state. A form with
    /// no listeners (no SSE/TUI/ACP subscriber) is cancelled immediately so a
    /// non-interactive turn cannot hang.
    pub async fn ask(&self, input: &Value) -> TerminalState {
        let (sender, receiver) = oneshot::channel();
        let form = match self.insert(input, Some(sender)) {
            Ok(form) => form,
            Err(error) => return TerminalState::Cancelled(Some(error.to_string())),
        };
        let id = form["id"].as_str().expect("form id").to_owned();
        let session_id = form["sessionID"].as_str().unwrap_or_default().to_owned();
        let bus = self.bus_for(&session_id);
        if bus.receiver_count() == 0 {
            let _ = self.cancel(&id, Some(UNSHOWN_MESSAGE));
        }
        match tokio::time::timeout(RETENTION, receiver).await {
            Ok(Ok(state)) => state,
            _ => {
                let _ = self.cancel(&id, None);
                TerminalState::Cancelled(None)
            }
        }
    }

    pub fn get(&self, id: &str) -> Result<Value, FormError> {
        let inner = self.inner.lock().expect("form lock poisoned");
        inner
            .forms
            .get(id)
            .map(|entry| entry.form.clone())
            .ok_or_else(|| FormError::NotFound(id.to_owned()))
    }

    /// Pending forms, optionally restricted to one session.
    pub fn list(&self, session_id: Option<&str>) -> Vec<Value> {
        let inner = self.inner.lock().expect("form lock poisoned");
        inner
            .forms
            .values()
            .filter(|entry| entry.state.is_none())
            .filter(|entry| {
                session_id.is_none()
                    || entry.form["sessionID"].as_str() == session_id
            })
            .map(|entry| entry.form.clone())
            .collect()
    }

    pub fn state(&self, id: &str) -> Result<Value, FormError> {
        let inner = self.inner.lock().expect("form lock poisoned");
        let entry = inner
            .forms
            .get(id)
            .ok_or_else(|| FormError::NotFound(id.to_owned()))?;
        Ok(entry
            .state
            .as_ref()
            .map(TerminalState::to_value)
            .unwrap_or_else(|| json!({ "status": "pending" })))
    }

    pub fn detail(&self, id: &str) -> Result<Value, FormError> {
        let inner = self.inner.lock().expect("form lock poisoned");
        let entry = inner
            .forms
            .get(id)
            .ok_or_else(|| FormError::NotFound(id.to_owned()))?;
        let mut form = entry.form.clone();
        form["state"] = entry
            .state
            .as_ref()
            .map(TerminalState::to_value)
            .unwrap_or_else(|| json!({ "status": "pending" }));
        Ok(form)
    }

    /// `Form.reply` — validate and publish `form.replied`, then wake the asker.
    pub fn reply(&self, id: &str, answer: &Value) -> Result<(), FormError> {
        let (session_id, waiters) = {
            let mut inner = self.inner.lock().expect("form lock poisoned");
            let entry = inner
                .forms
                .get_mut(id)
                .ok_or_else(|| FormError::NotFound(id.to_owned()))?;
            if entry.state.is_some() {
                return Err(FormError::AlreadySettled(id.to_owned()));
            }
            let fields = entry.form["fields"].as_array().cloned().unwrap_or_default();
            if let Some(invalid) = validate_answer(&fields, answer) {
                return Err(FormError::InvalidAnswer(id.to_owned(), invalid));
            }
            entry.state = Some(TerminalState::Answered(answer.clone()));
            (
                entry.form["sessionID"].as_str().unwrap_or_default().to_owned(),
                std::mem::take(&mut entry.waiters),
            )
        };
        self.bus_for(&session_id)
            .publish(event::form_replied(id, &session_id, answer.clone()));
        let state = TerminalState::Answered(answer.clone());
        for waiter in waiters {
            let _ = waiter.send(state.clone());
        }
        Ok(())
    }

    /// `Form.cancel` — publish `form.cancelled` and wake the asker.
    pub fn cancel(&self, id: &str, message: Option<&str>) -> Result<(), FormError> {
        let (session_id, waiters) = {
            let mut inner = self.inner.lock().expect("form lock poisoned");
            let entry = inner
                .forms
                .get_mut(id)
                .ok_or_else(|| FormError::NotFound(id.to_owned()))?;
            if entry.state.is_some() {
                return Err(FormError::AlreadySettled(id.to_owned()));
            }
            entry.state = Some(TerminalState::Cancelled(message.map(str::to_owned)));
            (
                entry.form["sessionID"].as_str().unwrap_or_default().to_owned(),
                std::mem::take(&mut entry.waiters),
            )
        };
        self.bus_for(&session_id)
            .publish(event::form_cancelled(id, &session_id));
        let state = TerminalState::Cancelled(message.map(str::to_owned));
        for waiter in waiters {
            let _ = waiter.send(state.clone());
        }
        Ok(())
    }
}

/// Port of TS `validateFields` — authoring mistakes fail at create time.
pub fn validate_fields(fields: &[Value]) -> Option<String> {
    if fields.is_empty() {
        return Some("Form must have at least one field".to_owned());
    }
    let mut earlier: HashMap<String, &Value> = HashMap::new();
    let mut keys = std::collections::HashSet::new();
    for field in fields {
        let key = field.get("key").and_then(Value::as_str).unwrap_or_default();
        if key.is_empty() || !keys.insert(key.to_owned()) {
            return Some(format!("Duplicate form field key: {key}"));
        }
        let kind = field.get("type").and_then(Value::as_str).unwrap_or_default();
        if kind == "external" {
            continue;
        }
        if !matches!(
            kind,
            "string" | "number" | "integer" | "boolean" | "multiselect"
        ) {
            return Some(format!("Unknown form field type: {kind}"));
        }
        for when in field.get("when").and_then(Value::as_array).into_iter().flatten() {
            let target_key = when.get("key").and_then(Value::as_str).unwrap_or_default();
            let Some(target) = earlier.get(target_key) else {
                return Some(format!(
                    "Form field condition must reference an earlier field: {key} -> {target_key}"
                ));
            };
            if let Some(invalid) = validate_when(when, target) {
                return Some(format!("{invalid}: {key} -> {target_key}"));
            }
        }
        earlier.insert(key.to_owned(), field);
    }
    None
}

fn validate_when(when: &Value, target: &Value) -> Option<String> {
    let value = when.get("value")?;
    let kind = target.get("type").and_then(Value::as_str).unwrap_or_default();
    let matches = match kind {
        "boolean" => value.is_boolean(),
        "number" | "integer" => value.is_number(),
        _ => value.is_string(),
    };
    if !matches {
        return Some("Form field condition value must match the referenced field type".to_owned());
    }
    let closed = if kind == "multiselect" {
        target.get("custom") != Some(&json!(true))
    } else {
        target.get("options").is_some() && target.get("custom") != Some(&json!(true))
    };
    if closed && value.is_string() {
        let options = target.get("options").and_then(Value::as_array);
        let found = options.is_some_and(|options| {
            options
                .iter()
                .any(|option| option.get("value").and_then(Value::as_str) == value.as_str())
        });
        if !found {
            return Some("Form field condition value must be one of the field's options".to_owned());
        }
    }
    None
}

/// Port of TS `validateAnswer`.
pub fn validate_answer(fields: &[Value], answer: &Value) -> Option<String> {
    let answer = answer.as_object()?;
    let by_key: HashMap<&str, &Value> = fields
        .iter()
        .filter_map(|field| Some((field.get("key")?.as_str()?, field)))
        .collect();
    for key in answer.keys() {
        if !by_key.contains_key(key.as_str()) {
            return Some(format!("Unknown form field: {key}"));
        }
    }
    for field in fields {
        let Some(key) = field.get("key").and_then(Value::as_str) else {
            continue;
        };
        let kind = field.get("type").and_then(Value::as_str).unwrap_or_default();
        let value = answer.get(key);
        if kind == "external" {
            if value != Some(&json!(true)) {
                return Some(format!("External form field must be acknowledged: {key}"));
            }
            continue;
        }
        let active = is_active(field, answer);
        if value.is_none() || value.is_some_and(Value::is_null) {
            if field.get("required") == Some(&json!(true)) && active {
                return Some(format!("Missing required form field: {key}"));
            }
            continue;
        }
        let value = value.expect("answer value");
        if !active {
            return Some(format!("Form field is not active: {key}"));
        }
        if let Some(invalid) = validate_field(field, value) {
            return Some(invalid);
        }
    }
    None
}

fn is_active(field: &Value, answer: &serde_json::Map<String, Value>) -> bool {
    let Some(when) = field.get("when").and_then(Value::as_array) else {
        return true;
    };
    when.iter().all(|condition| {
        let Some(key) = condition.get("key").and_then(Value::as_str) else {
            return false;
        };
        let Some(value) = answer.get(key) else {
            return false;
        };
        let Some(expected) = condition.get("value") else {
            return false;
        };
        let hit = match value {
            Value::Array(items) => items.iter().any(|item| item == expected),
            other => other == expected,
        };
        match condition.get("op").and_then(Value::as_str) {
            Some("neq") => !hit,
            _ => hit,
        }
    })
}

fn validate_field(field: &Value, value: &Value) -> Option<String> {
    let key = field.get("key").and_then(Value::as_str).unwrap_or("field");
    let required = field.get("required") == Some(&json!(true));
    let custom = field.get("custom") == Some(&json!(true));
    match field.get("type").and_then(Value::as_str).unwrap_or_default() {
        "string" => {
            let text = value.as_str()?;
            if required && text.is_empty() {
                return Some(format!("Missing required form field: {key}"));
            }
            if let Some(min) = field.get("minLength").and_then(Value::as_u64) {
                if (text.chars().count() as u64) < min {
                    return Some(format!("Form field is too short: {key}"));
                }
            }
            if let Some(max) = field.get("maxLength").and_then(Value::as_u64) {
                if (text.chars().count() as u64) > max {
                    return Some(format!("Form field is too long: {key}"));
                }
            }
            if let Some(pattern) = field.get("pattern").and_then(Value::as_str) {
                if regex::Regex::new(pattern)
                    .map(|regex| !regex.is_match(text))
                    .unwrap_or(true)
                {
                    return Some(format!("Form field does not match pattern: {key}"));
                }
            }
            match field.get("format").and_then(Value::as_str) {
                Some("email") if !text.contains('@') || text.contains(char::is_whitespace) => {
                    return Some(format!("Expected email for form field: {key}"));
                }
                Some("uri") if !text.contains("://") => {
                    return Some(format!("Expected URI for form field: {key}"));
                }
                _ => {}
            }
            if !custom {
                if let Some(options) = field.get("options").and_then(Value::as_array) {
                    if !options
                        .iter()
                        .any(|option| option.get("value").and_then(Value::as_str) == Some(text))
                    {
                        return Some(format!("Invalid option for form field: {key}"));
                    }
                }
            }
            None
        }
        "number" | "integer" => {
            let number = value.as_f64()?;
            if !number.is_finite() {
                return Some(format!("Expected number for form field: {key}"));
            }
            let kind = field.get("type").and_then(Value::as_str).unwrap_or_default();
            if kind == "integer" && value.as_i64().is_none() && value.as_u64().is_none() {
                return Some(format!("Expected integer for form field: {key}"));
            }
            if let Some(min) = field.get("minimum").and_then(Value::as_f64) {
                if number < min {
                    return Some(format!("Form field is too small: {key}"));
                }
            }
            if let Some(max) = field.get("maximum").and_then(Value::as_f64) {
                if number > max {
                    return Some(format!("Form field is too large: {key}"));
                }
            }
            None
        }
        "boolean" => {
            if !value.is_boolean() {
                return Some(format!("Expected boolean for form field: {key}"));
            }
            None
        }
        "multiselect" => {
            let items = value.as_array()?;
            if !items.iter().all(Value::is_string) {
                return Some(format!("Expected string array for form field: {key}"));
            }
            if required && items.is_empty() {
                return Some(format!("Missing required form field: {key}"));
            }
            if let Some(min) = field.get("minItems").and_then(Value::as_u64) {
                if (items.len() as u64) < min {
                    return Some(format!("Too few selections for form field: {key}"));
                }
            }
            if let Some(max) = field.get("maxItems").and_then(Value::as_u64) {
                if (items.len() as u64) > max {
                    return Some(format!("Too many selections for form field: {key}"));
                }
            }
            if !custom {
                let options = field
                    .get("options")
                    .and_then(Value::as_array)
                    .map_or(&[][..], Vec::as_slice);
                if items.iter().any(|item| {
                    !options
                        .iter()
                        .any(|option| option.get("value") == Some(item))
                }) {
                    return Some(format!("Invalid option for form field: {key}"));
                }
            }
            None
        }
        _ => Some(format!("Unknown form field type: {key}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn ask_publishes_created_and_wakes_on_reply() {
        let service = Service::new();
        let bus = Bus::new();
        let mut events = bus.subscribe();
        service.bind("ses_1", bus);
        let input = json!({
            "sessionID": "ses_1",
            "title": "Pick",
            "metadata": { "kind": "question" },
            "fields": [{ "key": "q0", "type": "string", "required": true }],
        });
        let ask_service = service.clone();
        let asker = tokio::spawn(async move { ask_service.ask(&input).await });
        let created = events.recv().await.unwrap();
        assert_eq!(created.r#type, event::Event::FormCreated);
        let id = created.data["form"]["id"].as_str().unwrap().to_owned();
        assert!(id.starts_with("frm_"));
        assert_eq!(created.data["form"]["fields"][0]["key"], "q0");

        service.reply(&id, &json!({ "q0": "yes" })).unwrap();
        let replied = events.recv().await.unwrap();
        assert_eq!(replied.r#type, event::Event::FormReplied);
        assert_eq!(replied.data["answer"]["q0"], "yes");
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), asker)
                .await
                .unwrap()
                .unwrap(),
            TerminalState::Answered(json!({ "q0": "yes" }))
        );
        assert_eq!(service.state(&id).unwrap()["status"], "answered");
    }

    #[tokio::test]
    async fn cancel_wakes_asker_and_second_reply_fails() {
        let service = Service::new();
        let bus = Bus::new();
        let mut events = bus.subscribe();
        service.bind("ses_2", bus);
        let input = json!({
            "sessionID": "ses_2",
            "fields": [{ "key": "q0", "type": "boolean" }],
        });
        let ask_service = service.clone();
        let asker = tokio::spawn(async move { ask_service.ask(&input).await });
        let created = events.recv().await.unwrap();
        let id = created.data["form"]["id"].as_str().unwrap();
        service.cancel(id, None).unwrap();
        let cancelled = events.recv().await.unwrap();
        assert_eq!(cancelled.r#type, event::Event::FormCancelled);
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), asker)
                .await
                .unwrap()
                .unwrap(),
            TerminalState::Cancelled(None)
        );
        assert_eq!(
            service.reply(id, &json!({ "q0": true })),
            Err(FormError::AlreadySettled(id.to_owned()))
        );
    }

    #[tokio::test]
    async fn answers_are_validated() {
        let service = Service::new();
        let fields = json!([{ "key": "q0", "type": "string", "required": true }]);
        assert!(validate_answer(fields.as_array().unwrap(), &json!({})).is_some());
        assert!(validate_answer(fields.as_array().unwrap(), &json!({ "q0": "ok" })).is_none());
        assert!(validate_answer(fields.as_array().unwrap(), &json!({ "other": "ok" })).is_some());
        assert!(service
            .create(&json!({ "sessionID": "s", "fields": [] }))
            .is_err());
    }
}
