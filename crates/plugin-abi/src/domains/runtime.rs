//! Permission, storage, event and session domains.

use crate::domains::common::HookDomain;
use crate::error::Error;
use crate::hooks::HookStoreMut;
use crate::registration::Registration;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Permission

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PermissionEffect {
    Allow,
    #[default]
    Ask,
    Deny,
}

impl PermissionEffect {
    pub fn as_str(self) -> &'static str {
        match self {
            PermissionEffect::Allow => "allow",
            PermissionEffect::Ask => "ask",
            PermissionEffect::Deny => "deny",
        }
    }
}

/// `AssertInput` from `permission.ts`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AssertInput {
    pub session_id: String,
    pub agent: Option<String>,
    pub action: String,
    pub resources: Vec<String>,
    pub metadata: Option<Value>,
    pub source: Option<Value>,
    pub save: Option<Value>,
}

/// `PermissionEvaluation` from `effect/permission.ts`: hooks may change
/// `effect` and `message`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PermissionEvaluation {
    pub session_id: String,
    pub agent: Option<String>,
    pub action: String,
    pub resources: Vec<String>,
    pub metadata: Option<Value>,
    pub source: Option<Value>,
    pub effect: PermissionEffect,
    pub message: Option<String>,
}

impl From<AssertInput> for PermissionEvaluation {
    fn from(input: AssertInput) -> Self {
        Self {
            session_id: input.session_id,
            agent: input.agent,
            action: input.action,
            resources: input.resources,
            metadata: input.metadata,
            source: input.source,
            effect: PermissionEffect::Ask,
            message: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PermissionRequest {
    pub id: String,
    pub input: AssertInput,
    pub effect: PermissionEffect,
    pub message: Option<String>,
}

#[derive(Clone, Default)]
pub struct PermissionDomain {
    hooks: HookStoreMut<PermissionEvaluation>,
    requests: Arc<std::sync::RwLock<BTreeMap<String, PermissionRequest>>>,
    next_id: Arc<AtomicU64>,
}

impl PermissionDomain {
    pub fn new() -> Self {
        Self::default()
    }

    /// `ctx.permission.hook("evaluate", callback)`.
    pub fn hook<F>(&self, name: &str, callback: F) -> Result<Registration, Error>
    where
        F: Fn(&mut PermissionEvaluation) -> Result<(), Error> + Send + Sync + 'static,
    {
        match name {
            "evaluate" => Ok(self.hooks.add(callback)),
            other => Err(Error::Unsupported(format!("permission hook {other}"))),
        }
    }

    /// Evaluate hooks. A deny rule (or rejection with feedback) fails with a
    /// `Tool.Error`-shaped `PermissionDenied`; an ask is reported as such
    /// because the native host has no permission dialog.
    pub fn assert(&self, input: AssertInput) -> Result<(), Error> {
        let mut evaluation = PermissionEvaluation::from(input);
        self.hooks.invoke(&mut evaluation)?;
        match evaluation.effect {
            PermissionEffect::Allow => Ok(()),
            PermissionEffect::Deny => Err(Error::PermissionDenied(
                evaluation.message.unwrap_or_else(|| "denied".into()),
            )),
            PermissionEffect::Ask => Err(Error::PermissionDenied(
                evaluation
                    .message
                    .unwrap_or_else(|| "approval required (no interactive native host)".into()),
            )),
        }
    }

    /// The client `permission.list/get/reply` surface, backed by local requests.
    pub fn ask(&self, input: AssertInput) -> PermissionRequest {
        let request = PermissionRequest {
            id: format!("per_{}", self.next_id.fetch_add(1, Ordering::Relaxed)),
            input,
            effect: PermissionEffect::Ask,
            message: None,
        };
        self.requests
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(request.id.clone(), request.clone());
        request
    }

    pub fn list(&self) -> Vec<PermissionRequest> {
        self.requests.read().unwrap_or_else(|e| e.into_inner()).values().cloned().collect()
    }

    pub fn get(&self, id: &str) -> Option<PermissionRequest> {
        self.requests.read().unwrap_or_else(|e| e.into_inner()).get(id).cloned()
    }

    pub fn reply(&self, id: &str, effect: PermissionEffect, message: Option<String>) -> Result<(), Error> {
        let mut requests = self.requests.write().unwrap_or_else(|e| e.into_inner());
        let request = requests.get_mut(id).ok_or_else(|| Error::NotFound(format!("permission {id}")))?;
        request.effect = effect;
        request.message = message;
        Ok(())
    }
}

impl std::fmt::Debug for PermissionDomain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PermissionDomain").field("hooks", &self.hooks.len()).finish()
    }
}

// ---------------------------------------------------------------------------
// Storage

#[derive(Clone, Debug, PartialEq)]
pub struct StorageEntry {
    pub key: String,
    pub value: Value,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StorageScanOptions {
    pub prefix: String,
    pub after: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StorageScanResult {
    pub entries: Vec<StorageEntry>,
    pub next: Option<String>,
}

/// `ctx.storage.get/set/remove/scan`. Keys are arbitrary strings (PL27);
/// `declare` is available for hosts that want to constrain them.
#[derive(Clone, Default)]
pub struct StorageDomain {
    values: Arc<std::sync::RwLock<BTreeMap<String, Value>>>,
    path: Option<Arc<std::sync::Mutex<PathBuf>>>,
    declared: Arc<std::sync::RwLock<std::collections::BTreeSet<String>>>,
}

impl StorageDomain {
    pub fn new() -> Self {
        Self::default()
    }

    /// Load durable JSON state from a file (TS persists plugin storage to disk).
    pub fn with_path(path: PathBuf) -> Result<Self, Error> {
        let mut values = BTreeMap::new();
        if path.exists() {
            let contents = std::fs::read_to_string(&path).map_err(|e| Error::Storage(e.to_string()))?;
            if !contents.trim().is_empty() {
                let parsed: Value = serde_json::from_str(&contents).map_err(Error::from)?;
                if let Some(object) = parsed.as_object() {
                    values.extend(object.iter().map(|(key, value)| (key.clone(), value.clone())));
                }
            }
        }
        Ok(Self {
            values: Arc::new(std::sync::RwLock::new(values)),
            path: Some(Arc::new(std::sync::Mutex::new(path))),
            declared: Arc::new(std::sync::RwLock::new(std::collections::BTreeSet::new())),
        })
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        self.values.read().unwrap_or_else(|e| e.into_inner()).get(key).cloned()
    }

    pub fn set(&self, key: impl Into<String>, value: Value) -> Result<(), Error> {
        let key = key.into();
        let declared = self.declared.read().unwrap_or_else(|e| e.into_inner());
        if !declared.is_empty() && !declared.contains(&key) {
            return Err(Error::PermissionDenied(format!("storage key {key} is not declared")));
        }
        drop(declared);
        self.values
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, value);
        self.flush()
    }

    pub fn remove(&self, key: &str) -> Result<(), Error> {
        self.values.write().unwrap_or_else(|e| e.into_inner()).remove(key);
        self.flush()
    }

    pub fn scan(&self, options: StorageScanOptions) -> Result<StorageScanResult, Error> {
        let values = self.values.read().unwrap_or_else(|e| e.into_inner());
        let mut entries: Vec<StorageEntry> = Vec::new();
        let mut next = None;
        for (key, value) in values.iter() {
            if !key.starts_with(&options.prefix) {
                continue;
            }
            if options.after.as_ref().is_some_and(|after| key <= after) {
                continue;
            }
            if options.limit.is_some_and(|limit| entries.len() >= limit) {
                next = entries.last().map(|entry| entry.key.clone());
                break;
            }
            entries.push(StorageEntry {
                key: key.clone(),
                value: value.clone(),
            });
        }
        Ok(StorageScanResult { entries, next })
    }

    pub fn keys(&self) -> Vec<String> {
        self.values.read().unwrap_or_else(|e| e.into_inner()).keys().cloned().collect()
    }

    /// Declare a key a plugin owns; disposal removes the declaration. Keys are
    /// arbitrary unless a host chooses to declare them (PL27).
    pub fn declare(&self, key: impl Into<String>) -> Registration {
        let key = key.into();
        self.declared
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone());
        let declared = self.declared.clone();
        Registration::from_fn(move || {
            declared.write().unwrap_or_else(|e| e.into_inner()).remove(&key);
            Ok(())
        })
    }

    pub fn flush(&self) -> Result<(), Error> {
        let Some(path) = &self.path else { return Ok(()) };
        let path = path.lock().unwrap_or_else(|e| e.into_inner());
        let values = self.values.read().unwrap_or_else(|e| e.into_inner());
        let json = serde_json::to_string_pretty(&*values).map_err(Error::from)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| Error::Storage(e.to_string()))?;
        }
        std::fs::write(&*path, json).map_err(|e| Error::Storage(e.to_string()))
    }
}

impl std::fmt::Debug for StorageDomain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageDomain").field("keys", &self.keys()).finish()
    }
}

// ---------------------------------------------------------------------------
// Events

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// `event.type`, e.g. `session.updated`.
    pub event_type: String,
    pub properties: Value,
}

impl Event {
    pub fn new(event_type: impl Into<String>, properties: Value) -> Self {
        Self {
            event_type: event_type.into(),
            properties,
        }
    }
}

#[derive(Clone)]
pub struct Subscription {
    id: u64,
    types: Vec<String>,
    queue: Arc<std::sync::Mutex<BTreeMap<u64, Vec<Event>>>>,
    registration: Registration,
}

impl Subscription {
    pub fn types(&self) -> &[String] {
        &self.types
    }

    pub fn try_recv(&self) -> Option<Event> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&self.id)?.first().cloned()
    }

    /// Pop every event received since the last drain, in order.
    pub fn drain(&self) -> Vec<Event> {
        self.queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(&self.id)
            .map(std::mem::take)
            .unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&self.id)
            .map(Vec::len)
            .unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn disposed(&self) -> bool {
        self.registration.disposed()
    }

    pub async fn dispose(&self) -> Result<(), Error> {
        self.registration.dispose().await
    }

    pub fn dispose_blocking(&self) -> Result<(), Error> {
        self.registration.dispose_blocking()
    }
}

impl std::fmt::Debug for Subscription {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Subscription")
            .field("id", &self.id)
            .field("types", &self.types)
            .field("disposed", &self.disposed())
            .finish()
    }
}

#[derive(Clone, Default)]
pub struct EventDomain {
    next: Arc<AtomicU64>,
    subscribers: Arc<std::sync::RwLock<BTreeMap<u64, Vec<String>>>>,
    queues: Arc<std::sync::Mutex<BTreeMap<u64, Vec<Event>>>>,
}

impl EventDomain {
    pub fn new() -> Self {
        Self::default()
    }

    /// `ctx.event.subscribe({ types })`; an empty slice subscribes to all types.
    pub fn subscribe(&self, types: &[&str]) -> Subscription {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let names: Vec<String> = types.iter().map(|value| (*value).to_owned()).collect();
        self.subscribers
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, names.clone());
        self.queues
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, Vec::new());

        let subscribers = self.subscribers.clone();
        let queues = self.queues.clone();
        let registration = Registration::from_fn(move || {
            subscribers.write().unwrap_or_else(|e| e.into_inner()).remove(&id);
            queues.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
            Ok(())
        });
        Subscription {
            id,
            types: names,
            queue: self.queues.clone(),
            registration,
        }
    }

    /// `ctx.event.subscribe()` with no filter.
    pub fn subscribe_all(&self) -> Subscription {
        self.subscribe(&[])
    }

    /// Deliver an event to every matching subscription.
    pub fn publish(&self, event: Event) {
        let matching: Vec<u64> = self
            .subscribers
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(_, types)| types.is_empty() || types.iter().any(|value| value == &event.event_type))
            .map(|(id, _)| *id)
            .collect();
        let mut queues = self.queues.lock().unwrap_or_else(|e| e.into_inner());
        for id in matching {
            if let Some(queue) = queues.get_mut(&id) {
                queue.push(event.clone());
            }
        }
    }

    pub fn subscriber_count(&self) -> usize {
        self.subscribers.read().unwrap_or_else(|e| e.into_inner()).len()
    }
}

impl std::fmt::Debug for EventDomain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventDomain")
            .field("subscribers", &self.subscriber_count())
            .finish()
    }
}

// ---------------------------------------------------------------------------
// Session, shell, credential, aisdk and generate hooks

#[derive(Clone, Default)]
pub struct SessionDomain {
    hooks: HookDomain,
}

impl SessionDomain {
    /// `ctx.session.hook("context" | "retry" | "experimental.idle", cb)`.
    pub fn hook<F>(&self, name: &str, callback: F) -> Result<Registration, Error>
    where
        F: Fn(&Value) -> Result<(), Error> + Send + Sync + 'static,
    {
        self.hooks.hook(name, callback)
    }

    /// Run the hooks registered for one session event.
    pub fn invoke(&self, hook_name: &str, input: Value) -> Result<(), Error> {
        let mut event = input;
        if !event.is_object() {
            event = serde_json::json!({});
        }
        if let Some(object) = event.as_object_mut() {
            object.insert("hook".into(), Value::String(hook_name.to_owned()));
        }
        self.hooks.invoke(event)
    }

    /// No server is linked into the plugin ABI, so synthetic prompts cannot be
    /// delivered natively; the hook surface still works.
    pub fn synthetic(&self, _input: Value) -> Result<(), Error> {
        Err(Error::Unsupported("ctx.session.synthetic requires a server host".into()))
    }
}

impl std::fmt::Debug for SessionDomain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionDomain").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn permission_evaluate_hook_can_deny() {
        let domain = PermissionDomain::new();
        let registration = domain
            .hook("evaluate", |evaluation: &mut PermissionEvaluation| {
                if evaluation.action == "shell" {
                    evaluation.effect = PermissionEffect::Deny;
                    evaluation.message = Some("no shell".into());
                }
                Ok(())
            })
            .unwrap();
        let input = AssertInput {
            session_id: "s".into(),
            action: "shell".into(),
            resources: vec!["*".into()],
            ..AssertInput::default()
        };
        assert_eq!(
            domain.assert(input.clone()),
            Err(Error::PermissionDenied("no shell".into()))
        );
        registration.dispose_blocking().unwrap();
        assert_eq!(domain.assert(input), Err(Error::PermissionDenied(
            "approval required (no interactive native host)".into()
        )));
    }

    #[test]
    fn storage_scan_is_ordered_and_paginated() {
        let storage = StorageDomain::new();
        storage.set("plugin.a", json!(1)).unwrap();
        storage.set("plugin.b", json!(2)).unwrap();
        storage.set("other", json!(3)).unwrap();
        let first = storage.scan(StorageScanOptions {
            prefix: "plugin.".into(),
            after: None,
            limit: Some(1),
        }).unwrap();
        assert_eq!(first.entries.len(), 1);
        assert_eq!(first.entries[0].key, "plugin.a");
        let second = storage.scan(StorageScanOptions {
            prefix: "plugin.".into(),
            after: first.next,
            limit: None,
        }).unwrap();
        assert_eq!(second.entries[0].key, "plugin.b");
        assert!(second.next.is_none());
    }

    #[test]
    fn event_subscription_filters_and_disposes() {
        let events = EventDomain::new();
        let subscription = events.subscribe(&["session.updated"]);
        events.publish(Event::new("session.updated", json!({"id": "s"})));
        events.publish(Event::new("file.edited", json!({})));
        assert_eq!(subscription.drain().len(), 1);
        subscription.dispose_blocking().unwrap();
        events.publish(Event::new("session.updated", json!({})));
        assert_eq!(events.subscriber_count(), 0);
        assert!(subscription.is_empty());
    }
}
