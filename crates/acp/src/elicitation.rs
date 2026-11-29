//! Port of `packages/cli/src/acp/elicitation.ts`.
//!
//! Form elicitation is agent→client: the agent converts a core form into an
//! ACP JSON schema, asks the client via `elicitation/create`, and maps the
//! accepted content back to a form answer. The native core has no form tool
//! yet, but the full wire path is implemented and tested.

use crate::channel::Channel;
use crate::error::RequestError;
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
        if field.get("required") == Some(&json!(true)) {
            required.push(key.to_owned());
        }
    }
    Some(json!({ "type": "object", "properties": properties, "required": required }))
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
    }
    Some(Value::Object(result))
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
}
