//! Port of `packages/core/src/tool/plugin/question.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct Question;

#[async_trait]
impl Tool for Question {
    fn name(&self) -> &str { "question" }
    fn description(&self) -> String { "Ask the user a question and return the supplied answer.".to_owned() }
    fn input(&self) -> Value {
        json!({ "type": "object", "properties": {
            "question": { "type": "string" }, "answer": { "type": "string" }
        }, "required": ["question"] })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let question = args.get("question").and_then(Value::as_str)
            .ok_or_else(|| Error::ToolFailure("missing question".to_owned()))?;
        let answer = args.get("answer").and_then(Value::as_str).unwrap_or("(awaiting user)");
        Ok(format!("Q: {question}\nA: {answer}"))
    }
}
