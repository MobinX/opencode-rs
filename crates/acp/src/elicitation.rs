//! Port of `packages/cli/src/acp/elicitation.ts`.
//!
//! Form elicitation is agent→client: a core `form.created` event from the
//! session runner is converted into an ACP JSON schema, asked via
//! `elicitation/create`, and the accepted content is mapped back into a core
//! form reply (or a cancel).

use crate::channel::Channel;
use crate::error::RequestError;
use opencode_core::form::Service as FormService;
use serde_json::{json, Value};

/// TS `Credential` regex: a form that could collect a secret is never elicited.
fn is_credential(text: &str) -> bool {
    let lowered = text.to_ascii_lowercase();
    [
        "password",
        "passphrase",
        "secret",
        "token",
        "api key",
        "api_key",
        "api-key",
        "credential",
        "private key",
        "private_key",
        "private-key",
    ]
    .iter()
    .any(|word| lowered.contains(word))
}

fn string_value(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str)
}

fn select_field(field: &Value) -> bool {
    matches!(
        field.get("type").and_then(Value::as_str),
        Some("string") | Some("multiselect")
    ) && (field.get("type").and_then(Value::as_str) == Some("multiselect")
        || field.get("options").is_some())
}

/// Convert a core form to a credential-free ACP `ElicitationSchema`.
pub fn requested_schema(form: &Value, form_capability: bool) -> Option<Value> {
    if !form_capability {
        return None;
    }
    let kind = form
        .get("metadata")
        .and_then(|metadata| metadata.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    if kind != "question" && kind != "websearch.provider" {
        return None;
    }
    let fields = form.get("fields")?.as_array()?;
    let mut properties = serde_json::Map::new();
    let mut required = Vec::new();
    for field in fields {
        if field.get("type").and_then(Value::as_str) == Some("external") {
            return None;
        }
        let labels: Vec<&str> = field
            .get("options")
            .and_then(Value::as_array)
            .map(|options| {
                options
                    .iter()
                    .filter_map(|option| string_value(option.get("label")))
                    .collect()
            })
            .unwrap_or_default();
        let text = [
            string_value(field.get("key")),
            string_value(field.get("title")),
            string_value(field.get("description")),
        ]
        .into_iter()
        .flatten()
        .chain(labels)
        .collect::<Vec<_>>()
        .join(" ");
        if is_credential(&text) && !(select_field(field) && field.get("custom") == Some(&json!(false))) {
            return None;
        }
        if field.get("when").is_some() {
            return None;
        }
        let key = string_value(field.get("key"))?;
        let mut schema = json!({
            "title": field.get("title").cloned().unwrap_or(Value::Null),
            "description": field.get("description").cloned().unwrap_or(Value::Null),
            "default": field.get("default").cloned().unwrap_or(Value::Null),
        });
        match field.get("type").and_then(Value::as_str) {
            Some("string") => {
                schema["type"] = json!("string");
                if let Some(options) = field.get("options").and_then(Value::as_array) {
                    schema["oneOf"] = json!(options
                        .iter()
                        .map(|option| {
                            json!({
                                "const": option.get("value").cloned().unwrap_or(Value::Null),
                                "title": option.get("label").cloned().unwrap_or(Value::Null),
                                "description": option.get("description").cloned().unwrap_or(Value::Null),
                            })
                        })
                        .collect::<Vec<_>>());
                }
            }
            Some("multiselect") => {
                schema["type"] = json!("array");
                let values: Vec<Value> = field
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|options| {
                        options
                            .iter()
                            .map(|option| {
                                json!({
                                    "const": option.get("value").cloned().unwrap_or(Value::Null),
                                    "title": option.get("label").cloned().unwrap_or(Value::Null),
                                    "description": option.get("description").cloned().unwrap_or(Value::Null),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                schema["items"] = json!({ "anyOf": values });
            }
            Some("number") | Some("integer") => {
                schema["type"] = field.get("type").cloned().unwrap_or(Value::Null);
                schema["minimum"] = field.get("minimum").cloned().unwrap_or(Value::Null);
                schema["maximum"] = field.get("maximum").cloned().unwrap_or(Value::Null);
            }
            Some("boolean") => schema["type"] = json!("boolean"),
            _ => return None,
        }
        properties.insert(key.to_owned(), schema);
        // TS exposes a free-form companion property for select fields that
        // allow custom answers; without it a client cannot type its own text.
        if let Some((custom_key, custom_schema)) = custom_property(field) {
            properties.insert(custom_key, custom_schema);
        }
        if field.get("required") == Some(&json!(true)) {
            required.push(key.to_owned());
        }
    }
    Some(json!({ "type": "object", "properties": properties, "required": required }))
}

fn custom_property(field: &Value) -> Option<(String, Value)> {
    let key = field.get("key")?.as_str()?;
    let kind = field.get("type")?.as_str()?;
    if !matches!(kind, "string" | "multiselect") || field.get("custom") != Some(&json!(true)) {
        return None;
    }
    if kind == "string" && field.get("options").is_none() {
        return None;
    }
    let title = field.get("title").and_then(Value::as_str).unwrap_or(key);
    let mut schema = json!({
        "type": "string",
        "title": format!("{title} (other)"),
        "description": if kind == "string" { "Type your own answer" } else { "Add your own answer" },
    });
    if kind == "string" {
        for name in ["format", "minLength", "maxLength", "pattern"] {
            if let Some(value) = field.get(name) {
                schema[name] = value.clone();
            }
        }
    }
    Some((format!("{key}_custom"), schema))
}

/// `answer` — only an `accept` outcome with the requested keys becomes a form
/// answer; anything else cancels the form.
pub fn answer(form: &Value, response: &Value) -> Option<Value> {
    if response.get("action").and_then(Value::as_str) != Some("accept") {
        return None;
    }
    let content = response.get("content")?;
    let mut result = serde_json::Map::new();
    for field in form.get("fields")?.as_array()? {
        let Some(key) = field.get("key").and_then(Value::as_str) else {
            continue;
        };
        if field.get("hidden") == Some(&json!(true)) {
            if let Some(default) = field.get("default") {
                result.insert(key.to_owned(), default.clone());
            }
            continue;
        }
        if let Some(value) = content.get(key) {
            result.insert(key.to_owned(), value.clone());
        }
        if let Some((custom_key, _)) = custom_property(field) {
            let custom = content.get(&custom_key).and_then(Value::as_str).unwrap_or_default();
            if !custom.trim().is_empty() {
                match field.get("type").and_then(Value::as_str) {
                    Some("string") => {
                        result.insert(key.to_owned(), json!(custom));
                    }
                    Some("multiselect") => {
                        let mut items = result
                            .get(key)
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        items.push(json!(custom));
                        result.insert(key.to_owned(), Value::Array(items));
                    }
                    _ => {}
                }
            }
        }
    }
    Some(Value::Object(result))
}

/// Bridge one core form event to `elicitation/create` and back into the form
/// service. Forms that cannot be represented (secret collection, conditional
/// fields, no client capability) are left to other clients instead of being
/// answered on their behalf.
pub async fn bridge_form(
    service: &FormService,
    channel: &Channel,
    session_id: &str,
    form_capability: bool,
    form: &Value,
) {
    let Some(schema) = requested_schema(form, form_capability) else {
        return;
    };
    let (Some(id), Some(title)) = (
        form.get("id").and_then(Value::as_str),
        form.get("title").and_then(Value::as_str),
    ) else {
        return;
    };
    let tool_call_id = form
        .get("metadata")
        .and_then(|metadata| metadata.get("tool"))
        .and_then(|tool| tool.get("id"))
        .and_then(Value::as_str);
    let response = ask(channel, session_id, tool_call_id, title, schema).await;
    let settled = match response {
        Ok(response) => match answer(form, &response) {
            Some(answer) => service.reply(id, &answer),
            None => service.cancel(id, None),
        },
        Err(_) => service.cancel(id, None),
    };
    if let Err(error) = settled {
        // Another client may have settled the form first; that is not fatal.
        let _ = error;
    }
}

/// Send `elicitation/create` to the client and wait for its response.
pub async fn ask(
    channel: &Channel,
    session_id: &str,
    tool_call_id: Option<&str>,
    message: &str,
    schema: Value,
) -> Result<Value, RequestError> {
    let mut params = json!({
        "mode": "form",
        "sessionId": session_id,
        "message": message,
        "requestedSchema": schema,
    });
    if let Some(id) = tool_call_id {
        params["toolCallId"] = json!(id);
    }
    let receiver = channel.request("elicitation/create", params);
    receiver.await.unwrap_or_else(|_| {
        Err(RequestError::service_failure("elicitation request cancelled", None))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_question_form_and_answer() {
        let form = json!({
            "metadata": { "kind": "question" },
            "title": "Pick one",
            "fields": [
                { "key": "choice", "type": "string", "title": "Choice", "required": true,
                  "options": [ { "value": "a", "label": "A" }, { "value": "b", "label": "B" } ] }
            ]
        });
        let schema = requested_schema(&form, true).unwrap();
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["properties"]["choice"]["oneOf"][0]["const"], "a");
        assert_eq!(schema["required"][0], "choice");

        let accepted = answer(&form, &json!({ "action": "accept", "content": { "choice": "a" } })).unwrap();
        assert_eq!(accepted["choice"], "a");
        assert!(answer(&form, &json!({ "action": "decline" })).is_none());
    }

    #[test]
    fn refuses_credential_forms() {
        let form = json!({
            "metadata": { "kind": "question" },
            "fields": [ { "key": "api_key", "type": "string", "title": "Token" } ]
        });
        assert!(requested_schema(&form, true).is_none());
        assert!(requested_schema(&form, false).is_none());
    }

    #[test]
    fn custom_answer_is_mapped_back() {
        let form = json!({
            "metadata": { "kind": "question" },
            "fields": [{ "key": "choice", "type": "string", "custom": true,
                "options": [{ "value": "a", "label": "A" }] }],
        });
        let schema = requested_schema(&form, true).unwrap();
        assert_eq!(schema["properties"]["choice_custom"]["type"], "string");
        let accepted = answer(
            &form,
            &json!({ "action": "accept", "content": { "choice": "a", "choice_custom": "my text" } }),
        )
        .unwrap();
        assert_eq!(accepted["choice"], "my text");
    }

    #[tokio::test]
    async fn bridge_settles_form_from_client_answer() {
        let service = FormService::new();
        let bus = opencode_core::bus::Bus::new();
        let mut events = bus.subscribe();
        service.bind("ses_acp", bus);
        let form = service
            .create(&json!({
                "sessionID": "ses_acp",
                "title": "Pick one",
                "metadata": { "kind": "question", "tool": { "id": "call_7" } },
                "fields": [{ "key": "choice", "type": "string", "title": "Choice", "required": true,
                    "options": [{ "value": "a", "label": "A" }, { "value": "b", "label": "B" }] }],
            }))
            .unwrap();
        let created = events.recv().await.unwrap();
        assert_eq!(created.r#type, opencode_core::event::Event::FormCreated);

        let (channel, mut outbound) = Channel::new();
        let bridge_channel = channel.clone();
        let bridge_service = service.clone();
        let form_value = form.clone();
        let bridge = tokio::spawn(async move {
            bridge_form(&bridge_service, &bridge_channel, "ses_acp", true, &form_value).await;
        });
        let request = serde_json::to_value(outbound.recv().await.unwrap()).unwrap();
        assert_eq!(request["method"], "elicitation/create");
        assert_eq!(request["params"]["sessionId"], "ses_acp");
        assert_eq!(request["params"]["toolCallId"], "call_7");
        assert_eq!(request["params"]["requestedSchema"]["properties"]["choice"]["oneOf"][0]["const"], "a");
        assert!(channel.resolve(
            &request["id"],
            Some(json!({ "action": "accept", "content": { "choice": "b" } })),
            None,
        ));
        bridge.await.unwrap();
        let id = form["id"].as_str().unwrap();
        assert_eq!(service.state(id).unwrap()["status"], "answered");
        assert_eq!(service.state(id).unwrap()["answer"]["choice"], "b");
    }

    #[tokio::test]
    async fn bridge_cancels_form_when_client_declines() {
        let service = FormService::new();
        let form = service
            .create(&json!({
                "sessionID": "ses_acp_decline",
                "title": "Pick one",
                "metadata": { "kind": "question" },
                "fields": [{ "key": "choice", "type": "string", "options": [{ "value": "a", "label": "A" }] }],
            }))
            .unwrap();
        let (channel, mut outbound) = Channel::new();
        let bridge_channel = channel.clone();
        let bridge_service = service.clone();
        let form_value = form.clone();
        let bridge = tokio::spawn(async move {
            bridge_form(&bridge_service, &bridge_channel, "ses_acp_decline", true, &form_value).await;
        });
        let request = serde_json::to_value(outbound.recv().await.unwrap()).unwrap();
        assert!(channel.resolve(&request["id"], Some(json!({ "action": "decline" })), None));
        bridge.await.unwrap();
        assert_eq!(
            service.state(form["id"].as_str().unwrap()).unwrap()["status"],
            "cancelled"
        );
    }
}
