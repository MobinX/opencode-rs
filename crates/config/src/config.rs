//! Port of `packages/cli/src/config/config.ts`.

use crate::schema::{ConfigSchema, Effect, LegacyRule, PermissionConfig, PermissionRule};
use serde::Serialize;
use opencode_util::{jsonc, paths};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize)]
pub struct Config {
    pub model: String,
    pub theme: String,
    pub autoupdate: bool,
    /// Legacy flat view (`action:resource` -> effect), kept for existing callers.
    pub permission: std::collections::BTreeMap<String, String>,
    /// Ordered normalized rules from both `permission` (v1) and `permissions` (current).
    /// Current rules come last so they win under last-match-wins, as in TS.
    pub permission_rules: Vec<PermissionRule>,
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
            permission_rules: Vec::new(),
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
            permission: flattened(&schema.permission, &schema.permissions),
            permission_rules: [schema.normalized_tools, schema.normalized_permissions].concat(),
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
        schema.normalized_tools.extend(normalize_tools(&next.tools));
        schema.tools.extend(next.tools);
        let next_permission = if matches!(next.permission, PermissionConfig::Empty) {
            None
        } else {
            Some(normalize(&next.permission))
        };
        let next_permissions = if matches!(next.permissions, PermissionConfig::Empty) {
            None
        } else {
            Some(normalize(&next.permissions))
        };
        if let Some(rules) = next_permission {
            schema.permission = next.permission;
            schema.normalized_permissions.extend(rules);
        }
        if let Some(rules) = next_permissions {
            schema.permissions = next.permissions;
            schema.normalized_permissions.extend(rules);
        }
        schema.plugin.extend(next.plugin);
        for (key, value) in next.mcp {
            schema.mcp.insert(key, value);
        }
        for (key, value) in next.provider {
            schema.provider.insert(key, value);
        }
    }
}

/// Convert either config spelling into ordered `{action, resource, effect}` rules.
/// V1 `permission` entries come first; current `permissions` rules come last so
/// they take precedence under TS's last-match-wins policy.
fn normalize(config: &PermissionConfig) -> Vec<PermissionRule> {
    let mut rules = Vec::new();
    match config {
        PermissionConfig::Empty => {}
        PermissionConfig::Rules(entries) => rules.extend(entries.iter().cloned()),
        PermissionConfig::Entries(entries) => {
            for (action, value) in entries {
                match value {
                    LegacyRule::Effect(effect) => rules.push(PermissionRule {
                        action: action.clone(),
                        resource: "*".to_owned(),
                        effect: *effect,
                    }),
                    LegacyRule::Resources(resources) => {
                        for (resource, effect) in resources {
                            rules.push(PermissionRule {
                                action: action.clone(),
                                resource: resource.clone(),
                                effect: *effect,
                            });
                        }
                    }
                }
            }
        }
    }
    rules
}

/// V1 `tools: { tool: boolean }` becomes an ordered allow/deny ruleset.
fn normalize_tools(tools: &std::collections::BTreeMap<String, bool>) -> Vec<PermissionRule> {
    tools
        .iter()
        .map(|(tool, enabled)| PermissionRule {
            action: match tool.as_str() {
                "write" | "patch" | "apply_patch" => "edit".to_owned(),
                "bash" => "bash".to_owned(),
                other => other.to_owned(),
            },
            resource: "*".to_owned(),
            effect: if *enabled { Effect::Allow } else { Effect::Deny },
        })
        .collect()
}

/// Keep the historical `action:resource -> effect` map in sync for callers that
/// still use `Config.permission` directly.
fn flattened(legacy: &PermissionConfig, native: &PermissionConfig) -> std::collections::BTreeMap<String, String> {
    let mut map = std::collections::BTreeMap::new();
    for rule in normalize(legacy).into_iter().chain(normalize(native)) {
        map.insert(format!("{}:{}", rule.action, rule.resource), effect_name(rule.effect).to_owned());
    }
    map
}

pub(crate) fn effect_name(effect: Effect) -> &'static str {
    match effect {
        Effect::Allow => "allow",
        Effect::Deny => "deny",
        Effect::Ask => "ask",
    }
}

#[cfg(test)]
mod tests {
    use super::Config;

    #[test]
    fn permission_syntax_is_normalized_in_order() {
        let dir = std::env::temp_dir().join(format!("cfg-perm-{}", opencode_util::uid("t")));
        std::fs::create_dir_all(dir.join(".opencode")).unwrap();
        std::fs::write(
            dir.join(".opencode/opencode.json"),
            r#"{
              "permission": {"read": {"*.env": "ask", "*.env.example": "allow"}, "bash": "deny"},
              "permissions": [
                {"action": "read", "resource": "notes/*", "effect": "allow"},
                {"action": "webfetch", "resource": "*", "effect": "deny"}
              ]
            }"#,
        )
        .unwrap();
        let config = crate::Config::load(&dir);
        let rules: Vec<(String, String, String)> = config
            .permission_rules
            .iter()
            .map(|rule| (rule.action.clone(), rule.resource.clone(), super::effect_name(rule.effect).to_owned()))
            .collect();
        assert_eq!(
            rules,
            vec![
                ("read".into(), "*.env".into(), "ask".into()),
                ("read".into(), "*.env.example".into(), "allow".into()),
                ("bash".into(), "*".into(), "deny".into()),
                ("read".into(), "notes/*".into(), "allow".into()),
                ("webfetch".into(), "*".into(), "deny".into()),
            ]
        );
        assert_eq!(config.permission.get("bash:*").map(String::as_str), Some("deny"));
    }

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
