//! Port of `packages/cli/src/config/schema.ts` (Zod -> serde).

use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub options: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Allow,
    Deny,
    Ask,
}

impl Effect {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "allow" => Some(Self::Allow),
            "deny" => Some(Self::Deny),
            "ask" => Some(Self::Ask),
            _ => None,
        }
    }
}

/// Ordered `{ action, resource, effect }` rule — the current TS `Permission.Rule`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRule {
    pub action: String,
    pub resource: String,
    pub effect: Effect,
}

/// A legacy action's value: either a single effect or a `resource -> effect` map.
/// Object entries are kept in source order: TS treats key order as policy because
/// permission rules are last-match-wins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum LegacyRule {
    Effect(Effect),
    Resources(Vec<(String, Effect)>),
}

/// Both config spellings:
/// - `permission`: scalar effect, legacy `action: effect` / `action: { resource: effect }`,
///   and the current ordered `{ action, resource, effect }[]`.
/// - `permissions`: the current ordered ruleset.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum PermissionConfig {
    #[default]
    Empty,
    Entries(Vec<(String, LegacyRule)>),
    Rules(Vec<PermissionRule>),
}

impl<'de> Deserialize<'de> for PermissionConfig {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        match value {
            Value::Null => Ok(Self::Empty),
            Value::String(effect) => Ok(Self::Entries(vec![(
                "*".to_owned(),
                LegacyRule::Effect(
                    Effect::parse(&effect).ok_or_else(|| de::Error::custom(format!("invalid effect {effect:?}")))?,
                ),
            )])),
            Value::Object(entries) => {
                let mut out = Vec::with_capacity(entries.len());
                for (action, rule) in entries {
                    let legacy = match rule {
                        Value::String(effect) => LegacyRule::Effect(
                            Effect::parse(&effect)
                                .ok_or_else(|| de::Error::custom(format!("invalid effect {effect:?}")))?,
                        ),
                        Value::Object(resources) => {
                            let mut rules = Vec::with_capacity(resources.len());
                            for (resource, effect) in resources {
                                let effect = effect.as_str().ok_or_else(|| {
                                    de::Error::custom(format!("invalid effect for {action}:{resource}"))
                                })?;
                                rules.push((
                                    resource,
                                    Effect::parse(effect).ok_or_else(|| {
                                        de::Error::custom(format!("invalid effect {effect:?}"))
                                    })?,
                                ));
                            }
                            LegacyRule::Resources(rules)
                        }
                        _ => return Err(de::Error::custom("permission rule must be a string or an object")),
                    };
                    out.push((action, legacy));
                }
                Ok(Self::Entries(out))
            }
            Value::Array(items) => {
                let rules = items
                    .into_iter()
                    .map(|item| serde_json::from_value::<PermissionRule>(item).map_err(de::Error::custom))
                    .collect::<Result<Vec<_>, D::Error>>()?;
                Ok(Self::Rules(rules))
            }
            _ => Err(de::Error::custom("permission must be a string, object, or array")),
        }
    }
}

impl<'de> Deserialize<'de> for LegacyRule {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct LegacyRuleVisitor;

        impl<'de> Visitor<'de> for LegacyRuleVisitor {
            type Value = LegacyRule;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("an effect or a resource-to-effect object")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<LegacyRule, E> {
                Effect::parse(value)
                    .map(LegacyRule::Effect)
                    .ok_or_else(|| E::custom(format!("invalid effect {value:?}")))
            }

            fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<LegacyRule, M::Error> {
                let mut resources = Vec::new();
                while let Some((resource, effect)) = map.next_entry::<String, String>()? {
                    let effect = Effect::parse(&effect)
                        .ok_or_else(|| de::Error::custom(format!("invalid effect {effect:?}")))?;
                    resources.push((resource, effect));
                }
                Ok(LegacyRule::Resources(resources))
            }
        }

        deserializer.deserialize_any(LegacyRuleVisitor)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConfigSchema {
    pub model: Option<String>,
    pub small_model: Option<String>,
    pub theme: Option<String>,
    pub autoupdate: Option<bool>,
    pub share: Option<String>,
    /// Legacy (v1) `permission` key.
    pub permission: PermissionConfig,
    /// Current `permissions` key: an ordered ruleset.
    pub permissions: PermissionConfig,
    /// Deprecated v1 `tools: { tool: boolean }` toggle map.
    pub tools: BTreeMap<String, bool>,
    /// Normalized rules from deprecated `tools` (lowest precedence).
    #[serde(skip)]
    pub normalized_tools: Vec<PermissionRule>,
    /// Normalized ordered rules from both permission spellings.
    #[serde(skip)]
    pub normalized_permissions: Vec<PermissionRule>,
    pub plugin: Vec<String>,
    pub mcp: BTreeMap<String, serde_json::Value>,
    pub provider: BTreeMap<String, ProviderConfig>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_config_accepts_scalar_object_and_array() {
        let scalar: PermissionConfig = serde_json::from_str("\"deny\"").unwrap();
        assert_eq!(
            scalar,
            PermissionConfig::Entries(vec![("*".into(), LegacyRule::Effect(Effect::Deny))])
        );

        let legacy: PermissionConfig =
            serde_json::from_str(r#"{"read":{"*.env":"ask","*.env.example":"allow"},"bash":"deny"}"#).unwrap();
        match &legacy {
            PermissionConfig::Entries(entries) => {
                assert_eq!(entries[0].0, "read");
                assert_eq!(
                    entries[0].1,
                    LegacyRule::Resources(vec![
                        ("*.env".into(), Effect::Ask),
                        ("*.env.example".into(), Effect::Allow),
                    ])
                );
                assert_eq!(entries[1], ("bash".into(), LegacyRule::Effect(Effect::Deny)));
            }
            other => panic!("unexpected {other:?}"),
        }

        let native: PermissionConfig =
            serde_json::from_str(r#"[{"action":"read","resource":"*.env","effect":"ask"}]"#).unwrap();
        assert_eq!(
            native,
            PermissionConfig::Rules(vec![PermissionRule {
                action: "read".into(),
                resource: "*.env".into(),
                effect: Effect::Ask,
            }])
        );
    }
}
