//! Port of `packages/core/src/permission.ts` — the permission engine.

pub mod rule;

use crate::bus::Bus;
use opencode_config::Config;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    Allow,
    Deny,
    Ask,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Permission {
    pub action: String,
    pub pattern: String,
    pub policy: Policy,
}

#[derive(Clone)]
pub struct Service {
    pub rules: Vec<Permission>,
    pub auto: bool,
    pub bus: Option<Bus>,
    responses: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
    remembered: Arc<Mutex<BTreeMap<String, Policy>>>,
    store_path: std::path::PathBuf,
}

/// A permission request awaiting a decision from the UI or API client.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub id: String,
    pub permission: String,
    pub pattern: String,
}

impl Service {
    /// `Permission.Service` from config plus CLI flags.
    pub fn new(config: &Config, auto: bool) -> Self {
        let mut rules = Vec::new();
        for (key, value) in &config.permission {
            let (action, pattern) = key.split_once(':').unwrap_or((key.as_str(), "*"));
            let policy = match value.as_str() {
                "allow" => Policy::Allow,
                "deny" => Policy::Deny,
                _ => Policy::Ask,
            };
            rules.push(Permission {
                action: action.to_owned(),
                pattern: pattern.to_owned(),
                policy,
            });
        }
        Self {
            rules,
            auto,
            bus: None,
            responses: Arc::new(Mutex::new(HashMap::new())),
            remembered: Arc::new(Mutex::new(Self::load_remembered())),
            store_path: opencode_util::paths::state_dir().join("permissions.json"),
        }
    }

    /// `Service.check(action, target)` — last matching rule wins, default `ask`.
    pub fn check(&self, action: &str, target: &str) -> Policy {
        let mut result = Policy::Ask;
        for rule in &self.rules {
            if rule.action == action && rule::matches(&rule.pattern, target) {
                result = rule.policy;
            }
        }
        if self.auto && result == Policy::Ask {
            Policy::Allow
        } else {
            result
        }
    }

    fn load_remembered() -> BTreeMap<String, Policy> {
        std::fs::read_to_string(opencode_util::paths::state_dir().join("permissions.json"))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn key(action: &str, target: &str) -> String {
        format!("{action}:{target}")
    }

    pub fn remember(&self, action: &str, target: &str, policy: Policy) {
        self.remembered
            .lock()
            .expect("permission lock poisoned")
            .insert(Self::key(action, target), policy);
        self.flush();
    }

    fn flush(&self) {
        if let Some(parent) = self.store_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&*self.remembered.lock().expect("permission lock poisoned")) {
            let _ = std::fs::write(&self.store_path, text);
        }
    }

    /// Raw policy from the rules, without applying `--auto`.
    pub fn policy(&self, action: &str, target: &str) -> Policy {
        if let Some(policy) = self
            .remembered
            .lock()
            .expect("permission lock poisoned")
            .get(&Self::key(action, target))
        {
            return *policy;
        }
        let mut result = Policy::Ask;
        for rule in &self.rules {
            if rule.action == action && rule::matches(&rule.pattern, target) {
                result = rule.policy;
            }
        }
        result
    }

    pub fn authorize(&self, action: &str, target: &str) -> Result<(), crate::error::Error> {
        match self.check(action, target) {
            Policy::Allow => Ok(()),
            Policy::Deny => Err(crate::error::Error::PermissionDenied(format!(
                "{action}:{target}"
            ))),
            Policy::Ask => Ok(()),
        }
    }

    /// Ask the host for approval. `Ask` blocks until `respond` is called (or times out).
    pub async fn authorize_async(
        &self,
        action: &str,
        target: &str,
    ) -> Result<(), crate::error::Error> {
        let policy = self.policy(action, target);
        match policy {
            Policy::Allow => Ok(()),
            Policy::Deny => Err(crate::error::Error::PermissionDenied(format!(
                "{action}:{target}"
            ))),
            Policy::Ask => {
                let id = opencode_util::uid("perm");
                let (sender, receiver) = oneshot::channel();
                self.responses
                    .lock()
                    .expect("permission lock poisoned")
                    .insert(id.clone(), sender);
                if let Some(bus) = &self.bus {
                    bus.publish(crate::event::Event::PermissionAsked {
                        id: id.clone(),
                        session_id: String::new(),
                        permission: action.to_owned(),
                        pattern: target.to_owned(),
                    });
                }
                if self.auto {
                    self.respond(&id, true);
                }
                let approved = tokio::time::timeout(Duration::from_secs(60), receiver)
                    .await
                    .ok()
                    .and_then(|result| result.ok())
                    .unwrap_or(false);
                if approved {
                    Ok(())
                } else {
                    Err(crate::error::Error::PermissionDenied(format!(
                        "{action}:{target}"
                    )))
                }
            }
        }
    }

    /// Resolve a pending request. Returns false when the id is unknown or already resolved.
    pub fn respond_target(&self, id: &str, action: &str, target: &str, approved: bool) -> bool {
        let resolved = self.respond(id, approved);
        if resolved {
            self.remember(
                action,
                target,
                if approved { Policy::Allow } else { Policy::Deny },
            );
        }
        resolved
    }

    pub fn respond(&self, id: &str, approved: bool) -> bool {
        let sender = self
            .responses
            .lock()
            .expect("permission lock poisoned")
            .remove(id);
        match sender {
            Some(sender) => sender.send(approved).is_ok(),
            None => false,
        }
    }

    pub fn pending(&self) -> Vec<Request> {
        self.responses
            .lock()
            .expect("permission lock poisoned")
            .keys()
            .map(|id| Request {
                id: id.clone(),
                permission: String::new(),
                pattern: String::new(),
            })
            .collect()
    }

    pub fn set(&mut self, permissions: BTreeMap<String, String>) {
        for (key, value) in permissions {
            let (action, pattern) = key.split_once(':').unwrap_or((key.as_str(), "*"));
            self.rules.retain(|rule| !(rule.action == action && rule.pattern == pattern));
            self.rules.push(Permission {
                action: action.to_owned(),
                pattern: pattern.to_owned(),
                policy: match value.as_str() {
                    "allow" => Policy::Allow,
                    "deny" => Policy::Deny,
                    _ => Policy::Ask,
                },
            });
        }
    }
}


#[cfg(test)]
mod tests {
    use super::{Policy, Service};
    use opencode_config::Config;
    use std::collections::BTreeMap;

    #[tokio::test]
    async fn gate_approves_denies_and_waits() {
        let mut config = Config::default();
        config.permission = BTreeMap::from([
            ("read:*".to_owned(), "allow".to_owned()),
            ("bash:rm*".to_owned(), "deny".to_owned()),
        ]);
        let service = Service::new(&config, false);
        assert_eq!(service.policy("read", "/tmp/a"), Policy::Allow);
        assert_eq!(service.policy("bash", "rm x"), Policy::Deny);
        assert_eq!(service.policy("write", "a.txt"), Policy::Ask);
        service.authorize_async("read", "/tmp/a").await.unwrap();
        assert!(service.authorize_async("bash", "rm x").await.is_err());

        let checker = service.clone();
        tokio::spawn(async move {
            tokio::task::yield_now().await;
            for _ in 0..50 {
                let pending = checker.pending();
                if !pending.is_empty() {
                    assert!(checker.respond(&pending[0].id, true));
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        });
        service.authorize_async("write", "a.txt").await.unwrap();
    }
}
