//! Port of `packages/cli/src/config/config.ts`.

use crate::schema::ConfigSchema;
use serde::Serialize;
use opencode_util::{jsonc, paths};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize)]
pub struct Config {
    pub model: String,
    pub theme: String,
    pub autoupdate: bool,
    pub permission: std::collections::BTreeMap<String, String>,
    pub plugin: Vec<String>,
    pub mcp: std::collections::BTreeMap<String, serde_json::Value>,
    pub max_steps: usize,
    pub retry_attempts: usize,
    pub temperature: f64,
    pub path: Option<PathBuf>,
    /// `provider.<id>.options.baseURL` per provider id.
    pub provider_base_url: std::collections::BTreeMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            model: "anthropic/claude-sonnet-4-5".to_owned(),
            theme: "opencode".to_owned(),
            autoupdate: true,
            permission: std::collections::BTreeMap::new(),
            plugin: Vec::new(),
            mcp: std::collections::BTreeMap::new(),
            max_steps: 8,
            retry_attempts: 2,
            temperature: 0.0,
            path: None,
            provider_base_url: std::collections::BTreeMap::new(),
        }
    }
}

impl Config {
    /// `Config.load()` — global file first, then project file overrides it.
    pub fn load(directory: &Path) -> Self {
        let mut schema = ConfigSchema::default();
        let global = paths::config_file();
        if global.exists() {
            merge(&mut schema, &global);
        }
        let project = directory.join(".opencode").join("opencode.json");
        if project.exists() {
            merge(&mut schema, &project);
        }
        Config {
            model: schema
                .model
                .or(schema.small_model)
                .unwrap_or_else(|| "anthropic/claude-sonnet-4-5".to_owned()),
            theme: schema.theme.unwrap_or_else(|| "opencode".to_owned()),
            autoupdate: schema.autoupdate.unwrap_or(true),
            permission: schema.permission,
            plugin: schema.plugin,
            mcp: schema.mcp,
            max_steps: 8,
            retry_attempts: 2,
            temperature: 0.0,
            path: if project.exists() { Some(project) } else { None },
            provider_base_url: schema
                .provider
                .iter()
                .filter_map(|(id, pc)| {
                    pc.options
                        .get("baseURL")
                        .and_then(|v| v.as_str())
                        .map(|u| (id.clone(), u.to_owned()))
                })
                .collect(),
        }
    }

    /// `Config.model()` -> (provider id, model id).
    pub fn model(&self) -> (String, String) {
        let mut parts = self.model.splitn(2, '/');
        let provider = parts.next().unwrap_or("anthropic").to_owned();
        let model = parts
            .next()
            .unwrap_or("claude-sonnet-4-5")
            .to_owned();
        (provider, model)
    }
}

fn merge(schema: &mut ConfigSchema, path: &Path) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let stripped = jsonc::strip_comments(&text);
    let Ok(value) = serde_json::from_str::<Value>(&stripped) else {
        return;
    };
    if let Ok(next) = serde_json::from_value::<ConfigSchema>(value) {
        if next.model.is_some() {
            schema.model = next.model;
        }
        if next.small_model.is_some() {
            schema.small_model = next.small_model;
        }
        if next.theme.is_some() {
            schema.theme = next.theme;
        }
        if next.autoupdate.is_some() {
            schema.autoupdate = next.autoupdate;
        }
        schema.permission.extend(next.permission);
        schema.plugin.extend(next.plugin);
        for (key, value) in next.mcp {
            schema.mcp.insert(key, value);
        }
        for (key, value) in next.provider {
            schema.provider.insert(key, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Config;

    #[test]
    fn model_splits_provider_and_model() {
        let config = Config {
            model: "openai/gpt-5".to_owned(),
            ..Config::default()
        };
        assert_eq!(config.model(), ("openai".to_owned(), "gpt-5".to_owned()));
    }
}

#[cfg(test)]
mod load_tests {
    #[test]
    fn loads_project_model() {
        let dir = std::env::temp_dir().join(format!("cfg-{}", opencode_util::uid("t")));
        std::fs::create_dir_all(dir.join(".opencode")).unwrap();
        std::fs::write(dir.join(".opencode/opencode.json"), r#"{"model":"opencode/hy4-flash-free"}"#).unwrap();
        let config = crate::Config::load(&dir);
        println!("MODEL={}", config.model);
        assert_eq!(config.model, "opencode/hy4-flash-free");
    }
}
