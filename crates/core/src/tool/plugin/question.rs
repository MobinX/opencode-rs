//! Port of `packages/core/src/tool/plugin/question.ts`.
//!
//! Questions become native forms: `Form.ask` publishes `form.created`, a client
//! (HTTP/TUI/ACP elicitation) replies, and the tool returns the TS
//! `{ answers: string[][] }` output. The legacy `answers` input shortcut is
//! kept for fixtures and direct callers.
use async_trait::async_trait;
use opencode_plugin_abi::{
    tool::{ToolContext, ToolResult},
    Error, Tool,
};
use serde_json::{json, Value};
use std::sync::{Arc, RwLock};

#[derive(Clone, Default)]
pub struct Question {
    /// Last asked questions, kept for the TUI form surface.
    pub questions: Arc<RwLock<Vec<Value>>>,
}

impl Question {
    async fn ask(&self, args: Value, context: &ToolContext) -> Result<String, Error> {
        let questions = args
            .get("questions")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| Error::ToolFailure("missing questions".to_owned()))?;
        if questions.is_empty() {
            return Err(Error::ToolFailure("questions must not be empty".to_owned()));
        }
        *self.questions.write().expect("question lock poisoned") = questions.clone();

        // Fixtures and legacy direct callers supply the answers inline.
        if let Some(answers) = args.get("answers") {
            return Ok(json!({ "answers": answers }).to_string());
        }

        let fields: Vec<Value> = questions
            .iter()
            .enumerate()
            .map(|(index, question)| {
                let options = question
                    .get("options")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|option| {
                        json!({
                            "value": option.get("label").cloned().unwrap_or_else(|| json!("")),
                            "label": option.get("label").cloned().unwrap_or_else(|| json!("")),
                            "description": option.get("description").cloned().unwrap_or_else(|| json!("")),
                        })
                    })
                    .collect::<Vec<_>>();
                json!({
                    "key": format!("q{index}"),
                    "title": question.get("header").cloned().unwrap_or_else(|| json!("Question")),
                    "description": question.get("question").cloned().unwrap_or_else(|| json!("")),
                    "type": if question.get("multiple") == Some(&json!(true)) { "multiselect" } else { "string" },
                    "options": options,
                    "custom": true,
                })
            })
            .collect();

        let form = json!({
            "sessionID": context.session_id,
            "title": "Questions",
            "metadata": {
                "kind": "question",
                "tool": { "messageID": context.message_id, "id": context.id },
            },
            "fields": fields,
        });
        let service = crate::form::global();
        match service.ask(&form).await {
            crate::form::TerminalState::Answered(answer) => {
                let answers = questions
                    .iter()
                    .enumerate()
                    .map(|(index, _)| {
                        let key = format!("q{index}");
                        match answer.get(&key) {
                            Some(Value::Array(items)) => Value::Array(items.clone()),
                            Some(value) => json!([value]),
                            None => json!([]),
                        }
                    })
                    .collect::<Vec<_>>();
                Ok(json!({ "answers": answers }).to_string())
            }
            // A dismissal has no model-facing tool output (TS `CancelledError`);
            // a client-supplied reason is ordinary model-facing feedback.
            crate::form::TerminalState::Cancelled(message) => Err(Error::ToolFailure(
                message.unwrap_or_else(|| "The user dismissed this question".to_owned()),
            )),
        }
    }
}

#[async_trait]
impl Tool for Question {
    fn name(&self) -> &str {
        "question"
    }
    fn description(&self) -> String {
        "Use this tool when you need to ask the user questions during execution: gather preferences, clarify ambiguous instructions, or offer choices about the direction to take. A free-form answer option is added automatically; do not include one yourself. Set multiple: true to allow more than one option. If you recommend an option, put it first and add (Recommended) to its label."
            .to_owned()
    }
    fn input(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "questions": {
                    "type": "array",
                    "minItems": 1,
                    "description": "Questions to ask",
                    "items": {
                        "type": "object",
                        "properties": {
                            "question": { "type": "string", "description": "Complete question" },
                            "header": { "type": "string", "description": "Very short label (max 30 chars)" },
                            "options": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "label": { "type": "string", "description": "Display text (1-5 words, concise)" },
                                        "description": { "type": "string", "description": "Explanation of choice" }
                                    },
                                    "required": ["label", "description"]
                                }
                            },
                            "multiple": { "type": "boolean", "description": "Allow selecting multiple choices" }
                        },
                        "required": ["question", "header", "options"]
                    }
                }
            },
            "required": ["questions"]
        })
    }
    fn output(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "answers": {
                    "type": "array",
                    "items": { "type": "array", "items": { "type": "string" } },
                }
            },
            "required": ["answers"]
        }))
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        if let Some(questions) = args.get("questions").and_then(Value::as_array) {
            *self.questions.write().expect("question lock poisoned") = questions.clone();
        }
        // Legacy entry point has no session/client to answer through. The
        // session runner uses `execute_with_context`, which creates a real form.
        if args.get("answers").is_none() {
            return Ok(json!({ "answers": [] }).to_string());
        }
        self.ask(args, &ToolContext::default()).await
    }
    async fn execute_with_context(&self, args: Value, context: ToolContext) -> Result<ToolResult, Error> {
        self.ask(args, &context).await.map(ToolResult::text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::Bus;
    use crate::event::Event;
    use std::time::Duration;

    fn args() -> Value {
        json!({ "questions": [
            { "question": "Which?", "header": "Choice", "options": [
                { "label": "A", "description": "first" }
            ] }
        ] })
    }

    #[tokio::test]
    async fn uses_ts_questions_and_answers_shape() {
        let tool = Question::default();
        let output = tool.execute(json!({ "questions": [
            { "question": "Which?", "header": "Choice", "options": [
                { "label": "A", "description": "first" }
            ] }
        ] })).await.unwrap();
        let parsed: Value = serde_json::from_str(&output).unwrap();
        assert!(parsed.get("answers").and_then(Value::as_array).is_some());
        assert_eq!(tool.questions.read().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn form_reply_becomes_tool_answers() {
        let tool = Question::default();
        let bus = Bus::new();
        let mut events = bus.subscribe();
        crate::form::global().bind("ses_form_tool", bus);
        let context = ToolContext {
            session_id: "ses_form_tool".to_owned(),
            message_id: "msg_1".to_owned(),
            id: "call_1".to_owned(),
            ..ToolContext::default()
        };
        let handle = tokio::spawn(async move { tool.execute_with_context(args(), context).await });
        let created = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(created.r#type, Event::FormCreated);
        assert_eq!(created.data["form"]["metadata"]["tool"]["id"], "call_1");
        let id = created.data["form"]["id"].as_str().unwrap();
        crate::form::global()
            .reply(id, &json!({ "q0": ["A"] }))
            .unwrap();
        let result = tokio::time::timeout(Duration::from_secs(2), handle)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let parsed: Value = serde_json::from_str(&result.into_text()).unwrap();
        assert_eq!(parsed["answers"], json!([["A"]]));
    }
}
