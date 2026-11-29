//! Port of `packages/core/src/tool/plugin/video_generate.ts`.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct VideoGenerate;

#[async_trait]
impl Tool for VideoGenerate {
    fn name(&self) -> &str { "video_generate" }
    fn description(&self) -> String { "Generate video content via a configured endpoint, or record the request.".to_owned() }
    fn input(&self) -> Value {
        json!({ "type": "object", "properties": { "prompt": { "type": "string" } }, "required": ["prompt"] })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let prompt = args.get("prompt").and_then(Value::as_str).unwrap_or_default();
        if let Ok(url) = std::env::var("OPENCODE_VIDEO_URL") {
            let response = opencode_fetch::Client::new()
                .post(&url)
                .json(&json!({ "prompt": prompt }))
                .send().await
                .map_err(|e| Error::ToolFailure(e.to_string()))?;
            let text = response.text().await.map_err(|e| Error::ToolFailure(e.to_string()))?;
            return Ok(text);
        }
        Ok(json!({ "kind": "video", "prompt": prompt, "status": "requested" }).to_string())
    }
}
