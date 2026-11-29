//! Port of `packages/core/src/permission.ts` — the permission engine.
//!
//! Requests are session-aware: each `ask` mints a pending request with a
//! stable id, publishes `permission.asked`, and blocks until the client
//! replies via `Permission.respond` (`permission.replied`).

pub mod rule;

use crate::bus::Bus;
use crate::error::Error;
use crate::event;
use opencode_config::Config;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;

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

/// A permission request awaiting a decision (`Permission.Pending`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pending {
    pub id: String,
    #[serde(rename = "sessionID")]
    pub session_id: String,
    pub action: String,
    #[serde(default)]
    pub resources: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Internal routing pattern (TS keeps it off the wire).
    #[serde(skip)]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub metadata: serde_json::Value,
    /// Internal timestamp (TS keeps it off the wire).
    #[serde(skip)]
    pub time: Time,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Time {
    pub created: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Once,
    Always,
    Reject,
}

struct Entry {
    pending: Pending,
    sender: oneshot::Sender<bool>,
}

#[derive(Clone)]
pub struct Service {
    pub rules: Vec<Permission>,
    pub auto: bool,
    pub bus: Option<Bus>,
    state: Arc<Mutex<HashMap<String, Entry>>>,
    remembered: Arc<Mutex<BTreeMap<String, Policy>>>,
    store_path: std::path::PathBuf,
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
            state: Arc::new(Mutex::new(HashMap::new())),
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
        if let Ok(text) = serde_json::to_string_pretty(
            &*self.remembered.lock().expect("permission lock poisoned"),
        ) {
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

    pub fn authorize(&self, action: &str, target: &str) -> Result<(), Error> {
        match self.check(action, target) {
            Policy::Allow => Ok(()),
            Policy::Deny => Err(Error::PermissionDenied(format!("{action}:{target}"))),
            Policy::Ask => Ok(()),
        }
    }

    /// Ask the host for approval. `Ask` blocks until `respond` is called.
    pub async fn authorize_async(
        &self,
        action: &str,
        target: &str,
    ) -> Result<(), Error> {
        match self.check(action, target) {
            Policy::Allow => Ok(()),
            Policy::Deny => Err(Error::PermissionDenied(format!("{action}:{target}"))),
            Policy::Ask => Ok(()),
        }
    }

    /// `Permission.ask` — publish a pending request and wait for the reply.
    pub async fn ask(
        &self,
        session_id: &str,
        action: &str,
        title: &str,
        pattern: Option<String>,
        metadata: serde_json::Value,
    ) -> Result<(), Error> {
        if self.policy(action, pattern.as_deref().unwrap_or("*")) == Policy::Allow {
            return Ok(());
        }
        if self.auto {
            return Ok(());
        }
        let id = opencode_util::uid("perm");
        let (sender, receiver) = oneshot::channel();
        let pending = Pending {
            id: id.clone(),
            session_id: session_id.to_owned(),
            action: action.to_owned(),
            resources: vec![pattern.clone().unwrap_or_else(|| "*".to_owned())],
            message: Some(title.to_owned()),
            pattern,
            metadata,
            time: Time {
                created: opencode_util::now_ms() as u64,
            },
        };
        self.state.lock().expect("permission lock poisoned").insert(
            id.clone(),
            Entry {
                pending: pending.clone(),
                sender,
            },
        );
        if let Some(bus) = &self.bus {
            // Wire shape: { id, sessionID, action, resources, message?, ... }
            let value = serde_json::to_value(&pending).unwrap_or_default();
            bus.publish(event::permission_asked(value));
        }
        // The client may answer before we start waiting; `respond` always
        // resolves through the state map, so no race here.
        let approved = tokio::time::timeout(Duration::from_secs(3600), receiver)
            .await
            .ok()
            .and_then(|result| result.ok())
            .unwrap_or(false);
        self.state
            .lock()
            .expect("permission lock poisoned")
            .remove(&id);
        if approved {
            Ok(())
        } else {
            Err(Error::PermissionDenied(format!("{action}")))
        }
    }

    /// Resolve a pending request by id (legacy id-only form, used by the TUI).
    pub fn respond(&self, id: &str, approved: bool) -> bool {
        let entry = self
            .state
            .lock()
            .expect("permission lock poisoned")
            .remove(id);
        match entry {
            Some(entry) => entry.sender.send(approved).is_ok(),
            None => false,
        }
    }

    /// `Permission.respond` — resolve a session's pending request.
    pub fn respond_request(&self, session_id: &str, request_id: &str, reply: Reply) -> bool {
        let entry = {
            let mut state = self.state.lock().expect("permission lock poisoned");
            let entry = state.get(request_id);
            if entry.is_none_or(|e| e.pending.session_id != session_id) {
                return false;
            }
            state.remove(request_id).unwrap()
        };
        let approved = reply != Reply::Reject;
        let delivered = entry.sender.send(approved).is_ok();
        if delivered && self.bus.is_some() {
            if let Some(bus) = &self.bus {
                bus.publish(event::permission_replied(
                    session_id,
                    request_id,
                    match reply {
                        Reply::Once => "once",
                        Reply::Always => "always",
                        Reply::Reject => "reject",
                    },
                ));
            }
        }
        if delivered && reply == Reply::Always {
            self.remember(
                &entry.pending.action,
                entry.pending.pattern.as_deref().unwrap_or("*"),
                Policy::Allow,
            );
        }
        delivered
    }

    /// Pending requests for a session (`Permission.list`).
    pub fn pending_for(&self, session_id: &str) -> Vec<Pending> {
        self.state
            .lock()
            .expect("permission lock poisoned")
            .values()
            .filter(|e| e.pending.session_id == session_id)
            .map(|e| e.pending.clone())
            .collect()
    }

    pub fn pending(&self) -> Vec<Pending> {
        self.state
            .lock()
            .expect("permission lock poisoned")
            .values()
            .map(|e| e.pending.clone())
            .collect()
    }

    pub fn set(&mut self, permissions: BTreeMap<String, String>) {
        for (key, value) in permissions {
            let (action, pattern) = key.split_once(':').unwrap_or((key.as_str(), "*"));
            self.rules
                .retain(|rule| !(rule.action == action && rule.pattern == pattern));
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
    use super::{Policy, Reply, Service};
    use opencode_config::Config;
    use std::collections::BTreeMap;

    #[tokio::test]
    async fn ask_publishes_and_resolves() {
        let config = Config::default();
        let mut service = Service::new(&config, false);
        service.bus = Some(crate::bus::Bus::new());
        let action = format!("bash_{}", opencode_util::uid("t"));
        let action2 = action.clone();
        let svc = service.clone();
        let handle = tokio::spawn(async move {
            for _ in 0..100 {
                let pending = svc.pending();
                if let Some(p) = pending.first() {
                    assert!(svc.respond_request(&p.session_id, &p.id, Reply::Always));
                    return Some(action2);
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            std::process::exit(1)
        });
        service
            .ask("ses_test", &action, "run ls", Some("ls".into()), serde_json::json!({}))
            .await
            .unwrap();
        assert_eq!(handle.await.unwrap().unwrap(), action.clone());
        // remembered "always"
        assert_eq!(service.policy(&action, "ls"), Policy::Allow);
    }

    #[tokio::test]
    async fn auto_flag_short_circuits_asks_but_not_denies() {
        let mut config = Config::default();
        config.permission = BTreeMap::from([("bash:rm*".to_owned(), "deny".to_owned())]);
        let service = Service::new(&config, true);
        assert_eq!(service.check("bash", "ls"), Policy::Allow);
        assert_eq!(service.check("bash", "rm x"), Policy::Deny);
        // TS: auto-approve never waits for a client when the rule says ask.
        service
            .ask("ses_test", "bash", "run ls", Some("ls".into()), serde_json::json!({}))
            .await
            .unwrap();
        assert!(service.pending().is_empty());
    }

    #[test]
    fn gate_approves_denies() {
        let mut config = Config::default();
        config.permission = BTreeMap::from([
            ("read:*".to_owned(), "allow".to_owned()),
            ("bash:rm*".to_owned(), "deny".to_owned()),
        ]);
        let service = Service::new(&config, false);
        assert_eq!(service.policy("read", "/tmp/a"), Policy::Allow);
        assert_eq!(service.policy("bash", "rm x"), Policy::Deny);
        assert_eq!(service.policy("write", "a.txt"), Policy::Ask);
    }
}
