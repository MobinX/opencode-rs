//! Port of `packages/ai/src/model.ts`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input: Value,
}

#[derive(Clone, Debug, Default)]
pub struct Request {
    pub model: String,
    pub system: String,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolDefinition>,
    pub max_tokens: u32,
    /// Real session id — sent as `x-opencode-session` on the opencode provider.
    pub session_id: String,
    /// sha1 project id for the opencode provider's `x-opencode-project`.
    pub project_id: String,
    /// Per-provider endpoint override (`provider.<id>.options.baseURL` in config).
    pub base_url: String,
}


/// Model metadata mirroring `packages/ai/src/model.ts` model catalog entries.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub provider_id: String,
    pub name: String,
    pub context: u64,
    pub output: u64,
    pub tool_call: bool,
    pub reasoning: bool,
    pub input_cost: f64,
    pub output_cost: f64,
}

/// A compact catalog covering the models exposed by the TypeScript providers.
pub fn catalog() -> Vec<ModelInfo> {
    let mut models = Vec::new();
    for (provider, name, context, output, tools, reasoning, cost_in, cost_out) in [
        ("anthropic", "claude-sonnet-4-5", 200000, 64000, true, true, 3.0, 15.0),
        ("anthropic", "claude-opus-4-1", 200000, 32000, true, true, 15.0, 75.0),
        ("anthropic", "claude-haiku-4-5", 200000, 32000, true, false, 1.0, 5.0),
        ("anthropic", "claude-3-7-sonnet", 200000, 64000, true, true, 3.0, 15.0),
        ("anthropic", "claude-3-5-haiku", 200000, 8192, true, false, 0.8, 4.0),
        ("openai", "gpt-5", 400000, 128000, true, true, 1.25, 10.0),
        ("openai", "gpt-5-mini", 400000, 128000, true, false, 0.25, 2.0),
        ("openai", "gpt-5-nano", 400000, 128000, true, false, 0.05, 0.4),
        ("openai", "gpt-4.1", 1000000, 32000, true, false, 2.0, 8.0),
        ("openai", "gpt-4.1-mini", 1000000, 32000, true, false, 0.4, 1.6),
        ("openai", "gpt-4o", 128000, 16384, true, false, 2.5, 10.0),
        ("openai", "o3", 200000, 100000, true, true, 10.0, 40.0),
        ("openai", "o4-mini", 200000, 100000, true, true, 1.1, 4.4),
        ("openrouter", "anthropic/claude-sonnet-4.5", 200000, 64000, true, true, 3.0, 15.0),
        ("openrouter", "openai/gpt-5", 400000, 128000, true, true, 1.25, 10.0),
        ("openrouter", "google/gemini-2.5-pro", 1000000, 64000, true, true, 1.25, 10.0),
        ("openrouter", "meta-llama/llama-3.3-70b", 128000, 32000, true, false, 0.6, 0.8),
        ("openrouter", "deepseek/deepseek-r1", 160000, 64000, true, true, 0.55, 2.19),
        ("openrouter", "qwen/qwen3-235b", 128000, 32000, true, true, 0.22, 0.88),
        ("gemini", "gemini-2.5-pro", 1000000, 64000, true, true, 1.25, 10.0),
        ("gemini", "gemini-2.5-flash", 1000000, 64000, true, false, 0.3, 2.5),
        ("gemini", "gemini-2.5-flash-lite", 1000000, 64000, true, false, 0.1, 0.4),
        ("gemini", "gemini-2.0-flash", 1000000, 8192, true, false, 0.1, 0.4),
        ("groq", "llama-3.3-70b-versatile", 128000, 32768, true, false, 0.59, 0.79),
        ("groq", "llama-3.1-8b-instant", 128000, 8192, true, false, 0.05, 0.08),
        ("groq", "mixtral-8x7b-32768", 32768, 8192, true, false, 0.24, 0.24),
        ("groq", "gemma2-9b-it", 8192, 8192, true, false, 0.2, 0.2),
        ("bedrock", "anthropic.claude-sonnet-4-5-20250929-v1:0", 200000, 64000, true, true, 3.0, 15.0),
        ("bedrock", "anthropic.claude-opus-4-1-20250805-v1:0", 200000, 32000, true, true, 15.0, 75.0),
        ("bedrock", "meta.llama3-3-70b-instruct-v1:0", 128000, 32000, true, false, 0.72, 0.72),
        ("bedrock", "amazon.titan-text-premier-v1:0", 32000, 8192, true, false, 0.5, 1.5),
        ("azure", "gpt-5", 400000, 128000, true, true, 1.25, 10.0),
        ("azure", "gpt-4.1", 1000000, 32000, true, false, 2.0, 8.0),
        ("azure", "o3", 200000, 100000, true, true, 10.0, 40.0),
        ("github-copilot", "gpt-5", 128000, 32000, true, false, 0.0, 0.0),
        ("github-copilot", "claude-sonnet-4-5", 200000, 64000, true, true, 0.0, 0.0),
        ("google-copilot", "gemini-2.5-pro", 1000000, 64000, true, true, 0.0, 0.0),
        ("opencode", "beam-free", 1048576, 131072, true, true, 0.0, 0.0),
        ("opencode", "hy4-flash-free", 1048576, 131072, true, false, 0.0, 0.0),
        ("opencode", "seaglass-alpha-free", 1048576, 131072, true, true, 0.0, 0.0),
        ("opencode", "tidepool-alpha-free", 1048576, 131072, true, false, 0.0, 0.0),
        ("opencode", "iceman-free", 1048576, 131072, true, false, 0.0, 0.0),
        ("opencode", "flint-40b-free", 1048576, 131072, true, false, 0.0, 0.0),
        ("opencode", "deepseek-v4.1-flash-free", 1048576, 131072, true, true, 0.0, 0.0),
        ("opencode", "nemotron-3.5-super-vl-free", 1048576, 131072, true, false, 0.0, 0.0),
        ("opencode", "mimo-v2.6-flash-free", 1048576, 131072, true, false, 0.0, 0.0),
        ("opencode", "nemotron-3.5-lightning-free", 1048576, 131072, true, false, 0.0, 0.0),
        ("mock", "mock", 8192, 4096, true, false, 0.0, 0.0),
    ] {
        models.push(ModelInfo {
            id: name.to_owned(),
            provider_id: provider.to_owned(),
            name: name.to_owned(),
            context,
            output,
            tool_call: tools,
            reasoning,
            input_cost: cost_in,
            output_cost: cost_out,
        });
    }
    models
}

pub fn find(provider: &str, model: &str) -> Option<ModelInfo> {
    catalog()
        .into_iter()
        .find(|info| info.provider_id == provider && info.id == model)
}
