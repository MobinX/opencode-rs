//! `effect/rpc.ts` domain: typed method definitions, handlers with an error
//! factory, and registration-scoped events.

use crate::error::Error;
use crate::registration::Registration;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RpcMethod {
    pub input: Value,
    pub output: Value,
    pub errors: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RpcEvent {
    pub schema: Value,
}

/// `Rpc.Definition` — errors starting with `rpc.` are reserved for the host.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RpcDefinition {
    pub id: String,
    pub methods: BTreeMap<String, RpcMethod>,
    pub events: BTreeMap<String, RpcEvent>,
}

impl RpcDefinition {
    pub fn define(
        id: impl Into<String>,
        methods: BTreeMap<String, RpcMethod>,
        events: BTreeMap<String, RpcEvent>,
    ) -> Result<Self, Error> {
        for (name, method) in &methods {
            if let Some(reserved) = method.errors.keys().find(|key| key.starts_with("rpc.")) {
                return Err(Error::InvalidInput(format!(
                    "RPC error names starting with \"rpc.\" are reserved: {reserved} (method {name})"
                )));
            }
        }
        Ok(Self {
            id: id.into(),
            methods,
            events,
        })
    }
}

/// `RpcCallContext.error` — a factory for handler errors.
#[derive(Clone, Debug)]
pub struct RpcErrorFactory {
    pub method: String,
}

impl RpcErrorFactory {
    pub fn error(&self, tag: impl Into<String>, message: impl Into<String>, data: Option<Value>) -> Error {
        Error::rpc(tag, message).with_data(data.unwrap_or(Value::Null))
    }

    pub fn unavailable(&self, message: impl Into<String>) -> Error {
        self.error("rpc.unavailable", message, None)
    }

    pub fn method_not_found(&self, message: impl Into<String>) -> Error {
        self.error("rpc.method_not_found", message, None)
    }

    pub fn invalid_input(&self, message: impl Into<String>) -> Error {
        self.error("rpc.invalid_input", message, None)
    }

    pub fn invalid_output(&self, message: impl Into<String>) -> Error {
        self.error("rpc.invalid_output", message, None)
    }

    pub fn internal(&self, message: impl Into<String>) -> Error {
        self.error("rpc.internal", message, None)
    }
}

#[derive(Clone, Debug)]
pub struct RpcCallContext {
    pub error: RpcErrorFactory,
}

pub type RpcHandler = Arc<dyn Fn(Value, RpcCallContext) -> Result<Value, Error> + Send + Sync>;
pub type RpcEventHandler = Arc<dyn Fn(Value) -> Result<(), Error> + Send + Sync>;

/// Event bus used by both the domain and each registration.
#[derive(Clone, Default)]
pub struct RpcEvents {
    next: Arc<AtomicU64>,
    handlers: Arc<std::sync::RwLock<BTreeMap<String, BTreeMap<u64, RpcEventHandler>>>>,
}

impl RpcEvents {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on<F>(&self, event: impl Into<String>, callback: F) -> Registration
    where
        F: Fn(Value) -> Result<(), Error> + Send + Sync + 'static,
    {
        let event = event.into();
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.handlers
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .entry(event.clone())
            .or_default()
            .insert(id, Arc::new(callback));
        let handlers = self.handlers.clone();
        Registration::from_fn(move || {
            if let Some(entries) = handlers.write().unwrap_or_else(|e| e.into_inner()).get_mut(&event) {
                entries.remove(&id);
            }
            Ok(())
        })
    }

    pub fn emit(&self, event: impl AsRef<str>, data: Value) -> Result<(), Error> {
        let handlers = self
            .handlers
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(event.as_ref())
            .cloned()
            .unwrap_or_default();
        for handler in handlers.values() {
            handler(data.clone())?;
        }
        Ok(())
    }

    pub fn len(&self, event: &str) -> usize {
        self.handlers
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(event)
            .map(BTreeMap::len)
            .unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.handlers.read().unwrap_or_else(|e| e.into_inner()).is_empty()
    }
}

impl std::fmt::Debug for RpcEvents {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RpcEvents").finish_non_exhaustive()
    }
}

/// `RpcRegistration` — disposal removes the methods and event listeners.
pub struct RpcRegistration {
    id: String,
    definition: RpcDefinition,
    events: RpcEvents,
    dispose: Registration,
}

impl RpcRegistration {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn definition(&self) -> &RpcDefinition {
        &self.definition
    }

    pub fn events(&self) -> &RpcEvents {
        &self.events
    }

    /// `registration.events.emit(...)`: the event name is namespaced as in TS
    /// (`rpc.<id>.<event>`).
    pub fn emit(&self, event: &str, data: Value) -> Result<(), Error> {
        self.events.emit(format!("rpc.{}.{}", self.definition.id, event), data)
    }

    pub async fn dispose(&self) -> Result<(), Error> {
        self.dispose.dispose().await
    }

    pub fn dispose_blocking(&self) -> Result<(), Error> {
        self.dispose.dispose_blocking()
    }
}

impl std::fmt::Debug for RpcRegistration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RpcRegistration").field("id", &self.id).finish()
    }
}

#[derive(Clone, Default)]
pub struct RpcDomain {
    next: Arc<AtomicU64>,
    definitions: Arc<std::sync::RwLock<BTreeMap<u64, (String, RpcDefinition)>>>,
    handlers: Arc<std::sync::RwLock<BTreeMap<String, RpcHandler>>>,
    events: RpcEvents,
}

impl RpcDomain {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn events(&self) -> &RpcEvents {
        &self.events
    }

    pub fn on<F>(&self, event: impl Into<String>, callback: F) -> Registration
    where
        F: Fn(Value) -> Result<(), Error> + Send + Sync + 'static,
    {
        self.events.on(event, callback)
    }

    pub fn emit(&self, event: impl AsRef<str>, data: Value) -> Result<(), Error> {
        self.events.emit(event, data)
    }

    /// `ctx.rpc.register(definition, handlers)`.
    pub fn register(
        &self,
        definition: RpcDefinition,
        handlers: BTreeMap<String, RpcHandler>,
    ) -> Result<RpcRegistration, Error> {
        for name in handlers.keys() {
            if !definition.methods.contains_key(name) {
                return Err(Error::InvalidInput(format!("unknown RPC method {name}")));
            }
        }
        let registration_id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut keys = Vec::new();
        {
            let mut registered = self.handlers.write().unwrap_or_else(|e| e.into_inner());
            for (name, handler) in handlers {
                let key = format!("{}.{}", definition.id, name);
                registered.insert(key.clone(), handler);
                keys.push(key);
            }
        }
        self.definitions.write().unwrap_or_else(|e| e.into_inner()).insert(
            registration_id,
            (definition.id.clone(), definition.clone()),
        );

        let handlers = self.handlers.clone();
        let definitions = self.definitions.clone();
        let dispose = Registration::from_fn(move || {
            let mut registered = handlers.write().unwrap_or_else(|e| e.into_inner());
            for key in &keys {
                registered.remove(key);
            }
            drop(registered);
            definitions.write().unwrap_or_else(|e| e.into_inner()).remove(&registration_id);
            Ok(())
        });
        Ok(RpcRegistration {
            id: definition.id.clone(),
            definition,
            events: self.events.clone(),
            dispose,
        })
    }

    /// Call a method by its full name (`id.method`) or by an unambiguous short
    /// name.
    pub fn call(&self, method: &str, input: Value) -> Result<Value, Error> {
        let handlers = self.handlers.read().unwrap_or_else(|e| e.into_inner());
        let handler = handlers.get(method).cloned().or_else(|| {
            let matches: Vec<_> = handlers
                .iter()
                .filter(|(key, _)| key.ends_with(&format!(".{method}")))
                .collect();
            match matches.as_slice() {
                [(_, handler)] => Some((*handler).clone()),
                _ => None,
            }
        });
        let handler = handler.ok_or_else(|| {
            Error::rpc(
                "rpc.method_not_found",
                format!("RPC method {method} is not registered"),
            )
        })?;
        handler(
            input,
            RpcCallContext {
                error: RpcErrorFactory {
                    method: method.to_owned(),
                },
            },
        )
    }

    pub fn definitions(&self) -> Vec<RpcDefinition> {
        self.definitions
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|(_, definition)| definition.clone())
            .collect()
    }
}

impl std::fmt::Debug for RpcDomain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RpcDomain")
            .field("definitions", &self.definitions().len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rpc_handlers_events_and_disposal() {
        let domain = RpcDomain::new();
        let methods = BTreeMap::from([(
            "shout".to_owned(),
            RpcMethod {
                input: json!({"type": "object"}),
                output: json!({"type": "string"}),
                errors: BTreeMap::new(),
            },
        )]);
        let events = BTreeMap::from([("changed".to_owned(), RpcEvent { schema: json!({}) })]);
        let definition = RpcDefinition::define("greeter", methods, events).unwrap();
        let handler: RpcHandler = Arc::new(|input, context| {
            let text = input.get("text").and_then(Value::as_str).ok_or_else(|| context.error.invalid_input("text"))?;
            Ok(Value::String(text.to_uppercase()))
        });
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let event_seen = seen.clone();
        let registration = domain.register(definition, BTreeMap::from([("shout".to_owned(), handler)])).unwrap();
        let _listener = registration.events().on("rpc.greeter.changed", move |data| {
            event_seen.lock().unwrap().push(data);
            Ok(())
        });
        assert_eq!(domain.call("greeter.shout", json!({"text": "hi"})).unwrap(), json!("HI"));
        registration.emit("changed", json!({"value": 1})).unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert!(domain.call("greeter.shout", json!({})).is_err());
        registration.dispose_blocking().unwrap();
        assert!(domain.call("greeter.shout", json!({"text": "x"})).is_err());
    }

    #[test]
    fn reserved_rpc_errors_are_rejected() {
        let mut method = RpcMethod::default();
        method.errors.insert("rpc.internal".into(), json!({}));
        let result = RpcDefinition::define("x", BTreeMap::from([("m".into(), method)]), BTreeMap::new());
        assert!(result.is_err());
    }
}
