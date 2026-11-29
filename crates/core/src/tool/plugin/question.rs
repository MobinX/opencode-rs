//! Port of `packages/core/src/tool/plugin/question.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};
use std::sync::{Arc, RwLock};

#[derive(Clone, Default)]
pub struct Question {
    /// Last asked questions, kept for the TUI form surface.
    pub questions: Arc<RwLock<Vec<Value>>>,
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
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let questions = args
            .get("questions")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| Error::ToolFailure("missing questions".to_owned()))?;
        if questions.is_empty() {
            return Err(Error::ToolFailure("questions must not be empty".to_owned()));
        }
        *self.questions.write().expect("question lock poisoned") = questions.clone();
        // TS asks through the Form service. The native port records the form
        // and returns the same `{ answers }` shape; a client reply fills it in.
        let answers = args
            .get("answers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(json!({ "answers": answers }).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn uses_ts_questions_and_answers_shape() {
        let tool = Question::default();
        let output = tool
            .execute(json!({ "questions": [
                { "question": "Which?", "header": "Choice", "options": [
                    { "label": "A", "description": "first" }
                ] }
            ] }))
            .await
            .unwrap();
        let parsed: Value = serde_json::from_str(&output).unwrap();
        assert!(parsed.get("answers").and_then(Value::as_array).is_some());
        assert_eq!(tool.questions.read().unwrap().len(), 1);
    }
}
