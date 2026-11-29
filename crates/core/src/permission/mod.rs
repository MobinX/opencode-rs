//! Port of `packages/core/src/permission.ts` — the permission engine.
//!
//! Requests follow the TS protocol: evaluate ordered `{action,resource,effect}`
//! rules (defaults -> config -> agent -> session), settle `ask` with saved
//! approvals / an evaluate hook / unattended context, publish `permission.asked`,
//! and resolve through `permission.replied`. The legacy `session.permissions`
//! event and id-only `respond` API stay available for older clients.

pub mod rule;
pub mod saved;

use crate::bus::Bus;
use crate::error::Error;
use crate::event;
use opencode_config::Config;
use rule::{Deny, PolicySet, Rule};
use saved::{SavedApproval, SavedError, SavedStore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    Allow,
    Deny,
    Ask,
}

impl Policy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Deny => "deny",
            Self::Ask => "ask",
        }
    }
}

/// Legacy flat rule kept for the existing public `Service.rules` field.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Permission {
    pub action: String,
    pub pattern: String,
    pub policy: Policy,
}

/// `Permission.Source` from `packages/schema/src/permission.ts`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "messageID")]
    pub message_id: String,
    pub id: String,
}

impl Source {
    pub fn tool(message_id: impl Into<String>, id: impl Into<String>) -> Self {
        Self {
            kind: "tool".to_owned(),
            message_id: message_id.into(),
            id: id.into(),
        }
    }
}

/// A permission request awaiting a decision (`Permission.Request` on the wire).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pending {
    /// `per_` prefixed, matching the TS branded id.
    pub id: String,
    #[serde(rename = "sessionID")]
    pub session_id: String,
    pub action: String,
    #[serde(default)]
    pub resources: Vec<String>,
    /// Tool-provided patterns saved by an "always" reply.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub save: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub metadata: Value,
    /// Internal routing pattern (TS keeps it off the wire).
    #[serde(skip)]
    pub pattern: Option<String>,
    /// Internal agent identity (TS keeps it off the request wire shape).
    #[serde(skip)]
    pub agent: Option<String>,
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

impl Reply {
    /// Parse the `decision` field of `POST /api/session/:id/permission/:id/reply`.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "once" => Some(Self::Once),
            "always" => Some(Self::Always),
            "reject" => Some(Self::Reject),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::Always => "always",
            Self::Reject => "reject",
        }
    }
}

/// Input to the TS-equivalent `Permission.ask` / `Permission.assert`.
#[derive(Clone, Debug, Default)]
pub struct AskInput {
    pub id: Option<String>,
    pub session_id: String,
    pub agent: Option<String>,
    pub action: String,
    pub resources: Vec<String>,
    /// Patterns an "always" reply persists instead of the requested resources.
    pub save: Vec<String>,
    pub metadata: Value,
    pub source: Option<Source>,
    pub message: Option<String>,
}

impl AskInput {
    pub fn new(session_id: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            session_id: session_id.into(),
            action: action.into(),
            resources: vec!["*".to_owned()],
            metadata: Value::Null,
            ..Default::default()
        }
    }
}

/// `Permission.ask` result: `{ id, effect }` returned immediately, like TS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskOutcome {
    pub id: String,
    pub effect: Policy,
    pub message: Option<String>,
}

/// Payload of the `permission.evaluate` plugin hook.
#[derive(Clone, Debug)]
pub struct EvaluateContext {
    pub session_id: String,
    pub agent: Option<String>,
    pub action: String,
    pub resources: Vec<String>,
    pub metadata: Value,
    pub source: Option<Source>,
    pub effect: Policy,
    pub message: Option<String>,
}

/// A hook may downgrade an effect or supply a denial message, but can never
/// upgrade away from a configured deny.
#[derive(Clone, Debug)]
pub struct EvaluateOutcome {
    pub effect: Policy,
    pub message: Option<String>,
}

impl Default for EvaluateOutcome {
    fn default() -> Self {
        Self {
            effect: Policy::Ask,
            message: None,
        }
    }
}

pub type EvaluateHook = Arc<dyn Fn(&EvaluateContext) -> EvaluateOutcome + Send + Sync>;

/// Input to the TS-equivalent `Permission.reply` API.
#[derive(Clone, Debug)]
pub struct ReplyInput {
    pub request_id: String,
    pub reply: Reply,
    pub message: Option<String>,
}

#[derive(Clone, Debug)]
struct Decision {
    approved: bool,
    reply: &'static str,
    message: Option<String>,
}

struct Entry {
    pending: Pending,
    sender: oneshot::Sender<Decision>,
    /// Retained for bare `ask_request` callers; `assert_request` takes it.
    receiver: Mutex<Option<oneshot::Receiver<Decision>>>,
}

#[derive(Clone)]
pub struct Service {
    /// Legacy flat view of configured rules (also used by server diagnostics).
    pub rules: Vec<Permission>,
    pub auto: bool,
    pub bus: Option<Bus>,
    state: Arc<Mutex<HashMap<String, Entry>>>,
    remembered: Arc<Mutex<BTreeMap<String, Policy>>>,
    store_path: PathBuf,
    /// Defaults + config rules in declaration order.
    base_rules: Arc<Mutex<Vec<Rule>>>,
    agent_rules: Arc<Mutex<Vec<Rule>>>,
    session_rules: Arc<Mutex<Vec<Rule>>>,
    denies: Arc<Mutex<Vec<Deny>>>,
    saved: Arc<Mutex<SavedStore>>,
    project_id: Arc<Mutex<String>>,
    unattended: Arc<Mutex<Option<Vec<Rule>>>>,
    hooks: Arc<Mutex<Vec<EvaluateHook>>>,
}

impl Service {
    /// `Permission.Service` from config plus CLI flags.
    pub fn new(config: &Config, auto: bool) -> Self {
        let mut rules = Self::default_rules();
        if config.permission_rules.is_empty() {
            for (key, value) in &config.permission {
                let (action, pattern) = key.split_once(':').unwrap_or((key.as_str(), "*"));
                rules.push(Rule::new(action, pattern, parse_policy(value)));
            }
        } else {
            rules.extend(config.permission_rules.iter().map(|rule| {
                Rule::new(
                    &rule.action,
                    &rule.resource,
                    match rule.effect {
                        opencode_config::schema::Effect::Allow => Policy::Allow,
                        opencode_config::schema::Effect::Deny => Policy::Deny,
                        opencode_config::schema::Effect::Ask => Policy::Ask,
                    },
                )
            }));
        }
        let flat = rules
            .iter()
            .map(|rule| Permission {
                action: rule.action.clone(),
                pattern: rule.resource.clone(),
                policy: rule.effect,
            })
            .collect();
        let project_id = std::env::current_dir()
            .map(|dir| crate::project::resolve(&dir))
            .unwrap_or_else(|_| "global".to_owned());
        Self {
            rules: flat,
            auto,
            bus: None,
            state: Arc::new(Mutex::new(HashMap::new())),
            remembered: Arc::new(Mutex::new(Self::load_remembered())),
            store_path: opencode_util::paths::state_dir().join("permissions.json"),
            base_rules: Arc::new(Mutex::new(rules)),
            agent_rules: Arc::new(Mutex::new(Vec::new())),
            session_rules: Arc::new(Mutex::new(Vec::new())),
            denies: Arc::new(Mutex::new(Vec::new())),
            saved: Arc::new(Mutex::new(SavedStore::load())),
            project_id: Arc::new(Mutex::new(project_id)),
            unattended: Arc::new(Mutex::new(None)),
            hooks: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Ordered agent defaults from `Agent.Info.default(id)` in TS.
    pub fn default_rules() -> Vec<Rule> {
        vec![
            Rule::new("*", "*", Policy::Allow),
            // A versioned skill is approved per version.
            Rule::new("skill", "*@sha256:*", Policy::Ask),
            Rule::new("read", "*.env", Policy::Ask),
            Rule::new("read", "*.env.*", Policy::Ask),
            Rule::new("read", "*.env.example", Policy::Allow),
        ]
    }

    /// Configured rules after the defaults, in declaration order.
    pub fn configured_rules(&self) -> Vec<Rule> {
        self.base_rules.lock().expect("permission lock poisoned").clone()
    }

    /// Replace the configured (post-default) ruleset, e.g. from a config reload.
    pub fn replace_rules(&mut self, rules: Vec<Rule>) {
        *self.base_rules.lock().expect("permission lock poisoned") = rules;
        self.refresh_flat();
    }

    /// Agent-level layer, applied after global config rules.
    pub fn set_agent_rules(&self, rules: Vec<Rule>) {
        *self.agent_rules.lock().expect("permission lock poisoned") = rules;
    }

    /// Session-level layer, applied last (highest precedence).
    pub fn set_session_rules(&self, rules: Vec<Rule>) {
        *self.session_rules.lock().expect("permission lock poisoned") = rules;
    }

    /// Monotone deny layer that neither `override` nor `fallback` can undo.
    pub fn add_deny(&self, action: &str, resource: &str) {
        self.denies.lock().expect("permission lock poisoned").push(Deny {
            action: action.to_owned(),
            resource: resource.to_owned(),
        });
    }

    /// Project scope for saved approvals (`location.project.id` in TS).
    pub fn set_project_id(&self, project_id: &str) {
        *self.project_id.lock().expect("permission lock poisoned") = project_id.to_owned();
    }

    pub fn project_id(&self) -> String {
        self.project_id.lock().expect("permission lock poisoned").clone()
    }

    /// `Permission.Unattended` — rules that settle asks when nobody is present.
    pub fn set_unattended(&self, rules: Option<Vec<Rule>>) {
        *self.unattended.lock().expect("permission lock poisoned") = rules;
    }

    /// Register a `permission.evaluate` hook. Hooks run in registration order.
    pub fn add_evaluate_hook(&self, hook: EvaluateHook) {
        self.hooks.lock().expect("permission lock poisoned").push(hook);
    }

    fn refresh_flat(&mut self) {
        self.rules = self
            .configured_rules()
            .into_iter()
            .map(|rule| Permission {
                action: rule.action,
                pattern: rule.resource,
                policy: rule.effect,
            })
            .collect();
    }

    /// Configured agent/session layers with deny-wins restriction applied.
    fn base_policy(&self) -> PolicySet {
        let base = PolicySet::from_rules(self.configured_rules());
        let base = PolicySet::override_with(
            base,
            self.agent_rules.lock().expect("permission lock poisoned").clone(),
        );
        let base = PolicySet::override_with(
            base,
            self.session_rules.lock().expect("permission lock poisoned").clone(),
        );
        PolicySet::restrict(base, self.denies.lock().expect("permission lock poisoned").clone())
    }

    /// Base policy plus saved approvals and legacy remembered grants as fallback.
    fn effective_policy(&self, base: PolicySet) -> PolicySet {
        let project = self.project_id();
        let mut saved_rules = self.saved.lock().expect("permission lock poisoned").rules(&project);
        for (key, effect) in self.remembered.lock().expect("permission lock poisoned").iter() {
            if *effect != Policy::Allow {
                continue;
            }
            let (action, resource) = key.split_once(':').unwrap_or((key.as_str(), "*"));
            saved_rules.push(Rule::new(action, resource, Policy::Allow));
        }
        PolicySet::fallback(base, PolicySet::from_rules(saved_rules))
    }

    /// TS `evaluateInput`: configured denies win, saved approvals settle asks,
    /// hooks may downgrade, and unattended rules settle asks with nobody present.
    fn evaluate_input(&self, input: &AskInput) -> EvalResult {
        let base = self.base_policy();
        if base.evaluate_all(&input.action, &input.resources) == Policy::Deny {
            return EvalResult {
                effect: Policy::Deny,
                message: None,
            };
        }
        let effective = self.effective_policy(base.clone());
        // `pre_effect` is the effect before hooks, as in TS `evaluateInput`.
        let pre_effect = effective.evaluate_all(&input.action, &input.resources);
        let mut effect = pre_effect;
        let mut message = (effect == Policy::Ask).then(|| {
            format!(
                "Permission {} needs approval, and nobody is present to give it",
                input.action
            )
        });

        let context = EvaluateContext {
            session_id: input.session_id.clone(),
            agent: input.agent.clone(),
            action: input.action.clone(),
            resources: input.resources.clone(),
            metadata: input.metadata.clone(),
            source: input.source.clone(),
            effect,
            message: message.clone(),
        };
        for hook in self.hooks.lock().expect("permission lock poisoned").iter() {
            let outcome = hook(&context);
            if outcome.effect == Policy::Deny || effect == Policy::Deny {
                effect = Policy::Deny;
            } else {
                effect = outcome.effect;
            }
            if let Some(value) = outcome.message {
                message = Some(value);
            }
        }
        if effect == Policy::Ask {
            if let Some(unattended) = self.unattended.lock().expect("permission lock poisoned").clone() {
                let settled = if pre_effect == Policy::Ask {
                    PolicySet::override_with(base, unattended)
                } else {
                    PolicySet::from_rules(unattended)
                };
                if (pre_effect == Policy::Ask || !input.resources.is_empty())
                    && settled.evaluate_all(&input.action, &input.resources) == Policy::Allow
                {
                    effect = Policy::Allow;
                    message = None;
                } else {
                    effect = Policy::Deny;
                    message = Some(format!(
                        "Permission {} needs approval, and nobody is present to give it",
                        input.action
                    ));
                }
            }
        }
        EvalResult { effect, message }
    }

    /// `Service.check(action, target)` — last matching rule wins; saved
    /// approvals settle asks; `--auto` only settles an unresolved ask.
    pub fn check(&self, action: &str, target: &str) -> Policy {
        let input = AskInput {
            session_id: "check".to_owned(),
            action: action.to_owned(),
            resources: vec![target.to_owned()],
            metadata: Value::Null,
            ..Default::default()
        };
        let effect = self.evaluate_input(&input).effect;
        if self.auto && effect == Policy::Ask {
            Policy::Allow
        } else {
            effect
        }
    }

    /// Raw policy from the rules, without `--auto`, hooks or unattended context.
    pub fn policy(&self, action: &str, target: &str) -> Policy {
        self.base_policy()
            .evaluate_all(action, &[target.to_owned()])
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

    /// Legacy exact-match grant, also folded into the saved-approval fallback.
    pub fn clear_remembered(&self) {
        self.remembered
            .lock()
            .expect("permission lock poisoned")
            .clear();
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

    /// Fail closed on `ask`: a caller without an interactive client must not
    /// execute the action (TS never lets an unattended `ask` through).
    pub fn authorize(&self, action: &str, target: &str) -> Result<(), Error> {
        match self.check(action, target) {
            Policy::Allow => Ok(()),
            Policy::Deny | Policy::Ask => Err(Error::PermissionDenied(format!("{action}:{target}"))),
        }
    }

    /// TS `assert`: an `ask` creates a pending request and waits for the reply.
    pub async fn authorize_async(&self, action: &str, target: &str) -> Result<(), Error> {
        self.assert_request(AskInput {
            session_id: "server".to_owned(),
            action: action.to_owned(),
            resources: vec![target.to_owned()],
            metadata: Value::Null,
            ..Default::default()
        })
        .await
    }

    /// TS `Permission.ask`: evaluate and, if needed, create a pending request.
    /// Returns immediately with `{id, effect}` (`AskOutcome`).
    pub fn ask_request(&self, input: AskInput) -> AskOutcome {
        let outcome = self.evaluate_input(&input);
        self.create_request(input, outcome)
    }

    fn create_request(&self, input: AskInput, evaluated: EvalResult) -> AskOutcome {
        let id = input
            .id
            .unwrap_or_else(|| opencode_util::uid("per"))
            .to_owned();
        if evaluated.effect == Policy::Ask {
            let pending = Pending {
                id: id.clone(),
                session_id: input.session_id.clone(),
                action: input.action.clone(),
                resources: if input.resources.is_empty() {
                    vec!["*".to_owned()]
                } else {
                    input.resources.clone()
                },
                save: input.save.clone(),
                message: evaluated.message.clone().or(input.message),
                source: input.source.clone(),
                metadata: input.metadata.clone(),
                pattern: input.resources.first().cloned(),
                agent: input.agent.clone(),
                time: Time {
                    created: opencode_util::now_ms().max(0) as u64,
                },
            };
            let (sender, receiver) = oneshot::channel();
            self.state.lock().expect("permission lock poisoned").insert(
                id.clone(),
                Entry {
                    pending: pending.clone(),
                    sender,
                    receiver: Mutex::new(Some(receiver)),
                },
            );
            if let Some(bus) = &self.bus {
                let value = serde_json::to_value(&pending).unwrap_or_default();
                // Real TS event names and payloads plus the legacy event so
                // existing native CLI/TUI subscribers keep working.
                bus.publish(event::permission_asked_event(value.clone()));
                bus.publish(event::permission_asked(value));
            }
        }
        AskOutcome {
            id,
            effect: evaluated.effect,
            message: evaluated.message,
        }
    }

    /// TS `Permission.assert`: evaluate, ask, and block until a reply arrives.
    pub async fn assert_request(&self, input: AskInput) -> Result<(), Error> {
        let evaluated = self.evaluate_input(&input);
        if evaluated.effect == Policy::Deny {
            return Err(Error::PermissionDenied(
                evaluated
                    .message
                    .unwrap_or_else(|| format!("Permission denied: {}", input.action)),
            ));
        }
        let outcome = self.create_request(input, evaluated);
        if outcome.effect == Policy::Allow {
            return Ok(());
        }
        let receiver = {
            let mut state = self.state.lock().expect("permission lock poisoned");
            state
                .get_mut(&outcome.id)
                .and_then(|entry| entry.receiver.lock().expect("permission lock poisoned").take())
        };
        let Some(receiver) = receiver else {
            return Ok(());
        };
        let decision = tokio::time::timeout(Duration::from_secs(3600), receiver)
            .await
            .ok()
            .and_then(|result| result.ok());
        match decision {
            Some(decision) if decision.approved => Ok(()),
            Some(decision) => Err(Error::PermissionDenied(
                decision
                    .message
                    .unwrap_or_else(|| format!("Permission denied: {}", outcome.id)),
            )),
            None => Err(Error::PermissionDenied(outcome.id)),
        }
    }

    /// Legacy blocking `ask`, kept for existing callers. The TS-equivalent
    /// non-blocking API is [`Service::ask_request`].
    pub async fn ask(
        &self,
        session_id: &str,
        action: &str,
        title: &str,
        pattern: Option<String>,
        metadata: Value,
    ) -> Result<(), Error> {
        self.assert_request(AskInput {
            session_id: session_id.to_owned(),
            action: action.to_owned(),
            resources: vec![pattern.clone().unwrap_or_else(|| "*".to_owned())],
            metadata,
            message: Some(title.to_owned()),
            ..Default::default()
        })
        .await
    }

    /// `Permission.allows`: true only when the rules already allow; never asks.
    pub fn allows(&self, input: &AskInput) -> bool {
        self.evaluate_input(input).effect == Policy::Allow
    }

    /// `Permission.assertNotDenied`: fails only on deny; never asks.
    pub fn assert_not_denied(&self, input: &AskInput) -> Result<(), Error> {
        if self.evaluate_input(input).effect == Policy::Deny {
            Err(Error::PermissionDenied(format!(
                "Permission denied: {}",
                input.action
            )))
        } else {
            Ok(())
        }
    }

    /// Unknown agents get a deny-all layer (`missingAgentPermissions` in TS).
    pub fn set_unknown_agent(&self) {
        self.set_agent_rules(Vec::new());
        self.add_deny("*", "*");
    }

    /// TS `Permission.reply` with the full `{ requestID, reply, message }` input.
    pub fn reply(&self, input: ReplyInput) -> bool {
        self.reply_request(&input.request_id, input.reply, input.message)
    }

    /// Resolve a pending request by id (legacy id-only form, used by the TUI).
    pub fn respond(&self, id: &str, approved: bool) -> bool {
        self.reply_request(id, if approved { Reply::Once } else { Reply::Reject }, None)
    }

    /// `Permission.reply` — resolve a session's pending request.
    pub fn respond_request(&self, session_id: &str, request_id: &str, reply: Reply) -> bool {
        if self
            .state
            .lock()
            .expect("permission lock poisoned")
            .get(request_id)
            .is_none_or(|entry| entry.pending.session_id != session_id)
        {
            return false;
        }
        self.reply_request(request_id, reply, None)
    }

    /// Full TS reply semantics, including `message` feedback and reject batching.
    pub fn reply_request(&self, request_id: &str, reply: Reply, message: Option<String>) -> bool {
        let entry = self
            .state
            .lock()
            .expect("permission lock poisoned")
            .remove(request_id);
        let Some(entry) = entry else {
            return false;
        };
        let decision = Decision {
            approved: reply != Reply::Reject,
            reply: reply.as_str(),
            message: message.clone(),
        };
        self.publish_replied(&entry.pending, decision.reply);

        if reply == Reply::Reject {
            // Feedback applies to the whole batch so parallel asks do not end
            // the step; every sibling request with the same source.messageID
            // is rejected too (TS `permission.ts:345`).
            let siblings: Vec<(String, Pending)> = {
                let state = self.state.lock().expect("permission lock poisoned");
                state
                    .iter()
                    .filter(|(_, item)| {
                        item.pending.session_id == entry.pending.session_id
                            && item
                                .pending
                                .source
                                .as_ref()
                                .map(|source| source.message_id.clone())
                                .unwrap_or_default()
                            == entry
                                .pending
                                .source
                                .as_ref()
                                .map(|source| source.message_id.clone())
                                .unwrap_or_default()
                    })
                    .map(|(id, item)| (id.clone(), item.pending.clone()))
                    .collect()
            };
            for (sibling_id, pending) in siblings {
                if let Some(item) = self
                    .state
                    .lock()
                    .expect("permission lock poisoned")
                    .remove(&sibling_id)
                {
                    self.publish_replied(&pending, "reject");
                    let _ = item.sender.send(Decision {
                        approved: false,
                        reply: "reject",
                        message: message.clone(),
                    });
                }
            }
        }

        let _ = entry.sender.send(decision);

        if reply == Reply::Always && !entry.pending.save.is_empty() {
            let project = self.project_id();
            let action = entry.pending.action.clone();
            self.saved
                .lock()
                .expect("permission lock poisoned")
                .add(&project, &action, &entry.pending.save);
            self.remember(&action, entry.pending.save.first().map(String::as_str).unwrap_or("*"), Policy::Allow);
            let approved_ids: Vec<String> = {
                let state = self.state.lock().expect("permission lock poisoned");
                state
                    .iter()
                    .filter_map(|(id, item)| {
                        let input = AskInput {
                            session_id: item.pending.session_id.clone(),
                            agent: item.pending.agent.clone(),
                            action: item.pending.action.clone(),
                            resources: item.pending.resources.clone(),
                            ..Default::default()
                        };
                        (self.evaluate_input(&input).effect == Policy::Allow).then(|| id.clone())
                    })
                    .collect()
            };
            for id in approved_ids {
                if let Some(item) = self
                    .state
                    .lock()
                    .expect("permission lock poisoned")
                    .remove(&id)
                {
                    self.publish_replied(&item.pending, "always");
                    let _ = item.sender.send(Decision {
                        approved: true,
                        reply: "always",
                        message: None,
                    });
                }
            }
        }
        true
    }

    fn publish_replied(&self, pending: &Pending, reply: &str) {
        if let Some(bus) = &self.bus {
            bus.publish(event::permission_replied_event(
                &pending.session_id,
                &pending.id,
                reply,
            ));
            bus.publish(event::permission_replied(&pending.session_id, &pending.id, reply));
        }
    }

    /// Pending requests for a session (`Permission.forSession`).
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

    /// `Permission.get(id)`.
    pub fn get_pending(&self, id: &str) -> Option<Pending> {
        self.state
            .lock()
            .expect("permission lock poisoned")
            .get(id)
            .map(|e| e.pending.clone())
    }

    /// Project-scoped saved approval CRUD (`PermissionSaved`).
    pub fn saved_list(&self, project_id: Option<&str>) -> Vec<SavedApproval> {
        self.saved
            .lock()
            .expect("permission lock poisoned")
            .list(project_id)
    }

    pub fn saved_add(&self, project_id: &str, action: &str, resources: &[String]) {
        self.saved
            .lock()
            .expect("permission lock poisoned")
            .add(project_id, action, resources);
    }

    pub fn saved_update(
        &self,
        id: &str,
        action: Option<String>,
        resource: Option<String>,
    ) -> Result<SavedApproval, SavedError> {
        self.saved
            .lock()
            .expect("permission lock poisoned")
            .update(id, action, resource)
    }

    pub fn saved_remove(&self, id: &str) -> bool {
        self.saved.lock().expect("permission lock poisoned").remove(id)
    }

    /// Drop all in-memory saved approvals (useful for isolated tests/reloads).
    pub fn clear_saved(&self) {
        *self.saved.lock().expect("permission lock poisoned") = SavedStore::ephemeral();
    }

    /// Legacy flat permission map setter (v1 `action:pattern` keys).
    pub fn set(&mut self, permissions: BTreeMap<String, String>) {
        let mut rules = Self::default_rules();
        for (key, value) in permissions {
            let (action, pattern) = key.split_once(':').unwrap_or((key.as_str(), "*"));
            rules.push(Rule::new(action, pattern, parse_policy(&value)));
        }
        *self.base_rules.lock().expect("permission lock poisoned") = rules;
        self.refresh_flat();
    }
}

struct EvalResult {
    effect: Policy,
    message: Option<String>,
}

fn parse_policy(value: &str) -> Policy {
    match value {
        "allow" => Policy::Allow,
        "deny" => Policy::Deny,
        _ => Policy::Ask,
    }
}

/// What "Always allow" saves for a web URL: its site, so approving one page
/// does not allow every URL. Port of TS `Permission.site`.
pub fn site(url: &str) -> Vec<String> {
    let lower = url.to_ascii_lowercase();
    let scheme = if lower.starts_with("https://") {
        Some("https://".len())
    } else if lower.starts_with("http://") {
        Some("http://".len())
    } else {
        None
    };
    if let Some(start) = scheme {
        let rest = &url[start..];
        let end = rest.find(|ch: char| {
            matches!(ch, '/' | '\\' | '?' | '#' | '@' | '*') || ch.is_whitespace()
        });
        let (host, delimiter) = match end {
            Some(index) => (&rest[..index], rest[index..].chars().next()),
            None => (rest, None),
        };
        // A `@` or wildcard in the site makes URL parsing ambiguous, so TS
        // saves no pattern for it.
        if !host.is_empty() && !matches!(delimiter, Some('@') | Some('*')) {
            let origin = format!("{}{}", &url[..start], host);
            return vec![origin.clone(), format!("{origin}/*")];
        }
    }
    if url.contains('*') || url.contains('?') {
        Vec::new()
    } else {
        vec![url.to_owned()]
    }
}

#[cfg(test)]
mod site_tests {
    use super::site;

    #[test]
    fn saves_origin_for_web_urls() {
        assert_eq!(
            site("https://example.com/docs/a"),
            vec!["https://example.com".to_owned(), "https://example.com/*".to_owned()]
        );
        assert_eq!(site("https://opencode.ai@evil.com"), vec!["https://opencode.ai@evil.com".to_owned()]);
        assert!(site("https://*").is_empty());
        assert_eq!(site("custom://tool"), vec!["custom://tool".to_owned()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_action(tag: &str) -> String {
        format!("{}_{}", tag, opencode_util::uid("t"))
    }

    #[tokio::test]
    async fn ask_publishes_and_resolves() {
        let mut config = Config::default();
        config.permission_rules = vec![opencode_config::schema::PermissionRule {
            action: "bash".into(),
            resource: "*".into(),
            effect: opencode_config::schema::Effect::Ask,
        }];
        let mut service = Service::new(&config, false);
        service.clear_saved();
        service.clear_remembered();
        let bus = crate::bus::Bus::new();
        let mut receiver = bus.subscribe();
        service.bus = Some(bus);
        let input = AskInput {
            session_id: "ses_test".to_owned(),
            action: "bash".to_owned(),
            resources: vec![unique_action("ls")],
            message: Some("run ls".into()),
            ..Default::default()
        };
        let svc = service.clone();
        let handle = tokio::spawn(async move {
            for _ in 0..100 {
                if let Some(pending) = svc.pending().first() {
                    assert!(svc.reply_request(&pending.id, Reply::Once, None));
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            panic!("no pending request");
        });
        service.assert_request(input).await.unwrap();
        handle.await.unwrap();
        let mut names = Vec::new();
        while let Ok(payload) = receiver.try_recv() {
            names.push(payload.r#type.name().to_owned());
        }
        assert!(names.contains(&"permission.asked".to_owned()));
        assert!(names.contains(&"permission.replied".to_owned()));
        assert!(names.contains(&"session.permissions".to_owned()));
        assert!(service.pending().is_empty());
    }

    #[tokio::test]
    async fn configured_ask_blocks_until_replied() {
        let mut config = Config::default();
        config.permission_rules = vec![opencode_config::schema::PermissionRule {
            action: "read".into(),
            resource: "notes/*".into(),
            effect: opencode_config::schema::Effect::Ask,
        }];
        let mut service = Service::new(&config, false);
        service.clear_saved();
        service.clear_remembered();
        service.bus = Some(crate::bus::Bus::new());
        let svc = service.clone();
        tokio::spawn(async move {
            for _ in 0..100 {
                if let Some(pending) = svc.pending().first() {
                    assert!(svc.reply_request(&pending.id, Reply::Once, None));
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        });
        service
            .assert_request(AskInput {
                session_id: "ses_ask".into(),
                action: "read".into(),
                resources: vec!["notes/a.md".into()],
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(service.pending().is_empty());
    }

    #[tokio::test]
    async fn auto_flag_short_circuits_asks_but_not_denies() {
        let mut config = Config::default();
        config.permission = BTreeMap::from([("bash:rm*".to_owned(), "deny".to_owned())]);
        let service = Service::new(&config, true);
        assert_eq!(service.check("bash", "ls"), Policy::Allow);
        assert_eq!(service.check("bash", "rm x"), Policy::Deny);
        service
            .ask("ses_test", "bash", "run ls", Some("ls".into()), serde_json::json!({}))
            .await
            .unwrap();
        assert!(service.pending().is_empty());
    }

    #[test]
    fn default_policy_allows_everything_except_env_and_versioned_skills() {
        let service = Service::new(&Config::default(), false);
        service.clear_saved();
        service.clear_remembered();
        assert_eq!(service.check("bash", "ls"), Policy::Allow);
        assert_eq!(service.check("read", "src/main.rs"), Policy::Allow);
        assert_eq!(service.check("read", ".env"), Policy::Ask);
        assert_eq!(service.check("read", "config.env.local"), Policy::Ask);
        assert_eq!(service.check("read", ".env.example"), Policy::Allow);
        assert_eq!(service.check("skill", "opencode@sha256:abc"), Policy::Ask);
    }

    #[test]
    fn gates_approves_denies_and_reports_unknown_action() {
        let mut config = Config::default();
        config.permission = BTreeMap::from([
            ("read:*".to_owned(), "allow".to_owned()),
            ("bash:rm*".to_owned(), "deny".to_owned()),
        ]);
        let service = Service::new(&config, false);
        service.clear_saved();
        service.clear_remembered();
        assert_eq!(service.policy("read", "/tmp/a"), Policy::Allow);
        assert_eq!(service.policy("bash", "rm x"), Policy::Deny);
        assert_eq!(service.policy("write", "a.txt"), Policy::Allow);
        assert!(service.authorize("bash", "rm x").is_err());
        assert!(service.authorize("bash", "ls").is_ok());
    }

    #[test]
    fn config_rules_override_defaults_in_order() {
        let mut config = Config::default();
        config.permission_rules = vec![
            opencode_config::schema::PermissionRule {
                action: "read".into(),
                resource: "*.env".into(),
                effect: opencode_config::schema::Effect::Allow,
            },
            opencode_config::schema::PermissionRule {
                action: "read".into(),
                resource: "secret.env".into(),
                effect: opencode_config::schema::Effect::Deny,
            },
        ];
        let service = Service::new(&config, false);
        service.clear_saved();
        service.clear_remembered();
        assert_eq!(service.check("read", ".env"), Policy::Allow);
        assert_eq!(service.check("read", "secret.env"), Policy::Deny);
    }

    #[test]
    fn saved_approval_settles_ask_but_not_configured_deny() {
        let mut config = Config::default();
        config.permission_rules = vec![
            opencode_config::schema::PermissionRule {
                action: "read".into(),
                resource: "notes/*".into(),
                effect: opencode_config::schema::Effect::Ask,
            },
            opencode_config::schema::PermissionRule {
                action: "read".into(),
                resource: "notes/private/*".into(),
                effect: opencode_config::schema::Effect::Deny,
            },
        ];
        let service = Service::new(&config, false);
        service.clear_saved();
        service.clear_remembered();
        assert_eq!(service.check("read", "notes/a.md"), Policy::Ask);
        service.saved_add(&service.project_id(), "read", &["notes/*".into()]);
        assert_eq!(service.check("read", "notes/a.md"), Policy::Allow);
        assert_eq!(service.check("read", "notes/private/key"), Policy::Deny);
    }

    #[tokio::test]
    async fn reject_batches_siblings_with_same_message_id() {
        let mut config = Config::default();
        config.permission_rules = vec![opencode_config::schema::PermissionRule {
            action: "webfetch".into(),
            resource: "*".into(),
            effect: opencode_config::schema::Effect::Ask,
        }];
        let mut service = Service::new(&config, false);
        service.clear_saved();
        service.clear_remembered();
        service.bus = Some(crate::bus::Bus::new());
        for i in 0..2 {
            let pending = service.ask_request(AskInput {
                id: Some(format!("per_batch_{i}")),
                session_id: "ses_batch".into(),
                action: "webfetch".into(),
                resources: vec![format!("https://example.com/{i}")],
                source: Some(Source::tool("msg_1", format!("call_{i}"))),
                ..Default::default()
            });
            assert_eq!(pending.effect, Policy::Ask);
        }
        assert!(service.reply_request("per_batch_0", Reply::Reject, Some("nope".into())));
        assert!(service.pending().is_empty());
    }

    #[tokio::test]
    async fn always_saves_tool_patterns_and_settles_siblings() {
        let mut config = Config::default();
        config.permission_rules = vec![opencode_config::schema::PermissionRule {
            action: "webfetch".into(),
            resource: "https://example.com/*".into(),
            effect: opencode_config::schema::Effect::Ask,
        }];
        let mut service = Service::new(&config, false);
        service.clear_saved();
        service.clear_remembered();
        service.bus = Some(crate::bus::Bus::new());
        let first = service.ask_request(AskInput {
            id: Some("per_save_0".into()),
            session_id: "ses_save".into(),
            action: "webfetch".into(),
            resources: vec!["https://example.com/a".into()],
            save: vec!["https://example.com/*".into()],
            ..Default::default()
        });
        let second = service.ask_request(AskInput {
            id: Some("per_save_1".into()),
            session_id: "ses_save".into(),
            action: "webfetch".into(),
            resources: vec!["https://example.com/b".into()],
            ..Default::default()
        });
        assert_eq!(first.effect, Policy::Ask);
        assert_eq!(second.effect, Policy::Ask);
        assert!(service.reply_request(&first.id, Reply::Always, None));
        assert!(service.pending().is_empty());
        let saved = service.saved_list(Some(&service.project_id()));
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].resource, "https://example.com/*");
    }

    #[test]
    fn pending_wire_shape_uses_ts_field_names() {
        let mut config = Config::default();
        config.permission_rules = vec![opencode_config::schema::PermissionRule {
            action: "webfetch".into(),
            resource: "*".into(),
            effect: opencode_config::schema::Effect::Ask,
        }];
        let service = Service::new(&config, false);
        service.clear_saved();
        service.clear_remembered();
        let outcome = service.ask_request(AskInput {
            session_id: "ses_wire".into(),
            action: "webfetch".into(),
            resources: vec!["https://example.com/a".into()],
            save: vec!["https://example.com/*".into()],
            source: Some(Source::tool("msg_1", "call_1")),
            metadata: serde_json::json!({ "tool": "webfetch" }),
            ..Default::default()
        });
        let pending = service.get_pending(&outcome.id).unwrap();
        let value = serde_json::to_value(&pending).unwrap();
        assert!(pending.id.starts_with("per_"));
        assert_eq!(value["sessionID"], "ses_wire");
        assert_eq!(value["resources"][0], "https://example.com/a");
        assert_eq!(value["save"][0], "https://example.com/*");
        assert_eq!(value["source"]["type"], "tool");
        assert_eq!(value["source"]["messageID"], "msg_1");
        assert_eq!(value["metadata"]["tool"], "webfetch");
        assert!(value.get("time").is_none());
        assert!(value.get("pattern").is_none());
    }

    #[test]
    fn evaluate_hook_can_downgrade_but_not_override_deny() {
        let mut config = Config::default();
        config.permission_rules = vec![opencode_config::schema::PermissionRule {
            action: "bash".into(),
            resource: "rm*".into(),
            effect: opencode_config::schema::Effect::Deny,
        }];
        let service = Service::new(&config, false);
        service.clear_saved();
        service.clear_remembered();
        service.add_evaluate_hook(Arc::new(|context: &EvaluateContext| EvaluateOutcome {
            effect: if context.action == "bash" {
                Policy::Allow
            } else {
                context.effect
            },
            message: None,
        }));
        assert_eq!(service.check("bash", "rm x"), Policy::Deny);
        assert_eq!(service.check("read", "a.txt"), Policy::Allow);
    }

    #[test]
    fn unattended_rules_must_explicitly_allow_a_hook_downgrade() {
        let service = Service::new(&Config::default(), false);
        service.clear_saved();
        service.clear_remembered();
        service.add_evaluate_hook(Arc::new(|context: &EvaluateContext| EvaluateOutcome {
            effect: Policy::Ask,
            message: Some("hook asked".into()),
        }));
        let outcome = service.ask_request(AskInput {
            session_id: "ses_hook".into(),
            action: "bash".into(),
            resources: vec!["ls".into()],
            ..Default::default()
        });
        assert_eq!(outcome.effect, Policy::Ask);
        assert!(service.reply_request(&outcome.id, Reply::Reject, None));

        // Empty unattended rules deny the downgraded ask.
        service.set_unattended(Some(Vec::new()));
        let outcome = service.ask_request(AskInput {
            session_id: "ses_hook".into(),
            action: "bash".into(),
            resources: vec!["ls".into()],
            ..Default::default()
        });
        assert_eq!(outcome.effect, Policy::Deny);

        // An explicit allow rule settles it.
        service.set_unattended(Some(vec![Rule::new("*", "*", Policy::Allow)]));
        let outcome = service.ask_request(AskInput {
            session_id: "ses_hook".into(),
            action: "bash".into(),
            resources: vec!["ls".into()],
            ..Default::default()
        });
        assert_eq!(outcome.effect, Policy::Allow);
    }

    #[test]
    fn unattended_context_settles_asks_without_a_client() {
        let mut config = Config::default();
        config.permission_rules = vec![opencode_config::schema::PermissionRule {
            action: "webfetch".into(),
            resource: "*".into(),
            effect: opencode_config::schema::Effect::Ask,
        }];
        let service = Service::new(&config, false);
        service.clear_saved();
        service.clear_remembered();
        let outcome = service.ask_request(AskInput {
            session_id: "ses_unattended".into(),
            action: "webfetch".into(),
            resources: vec!["https://example.com".into()],
            ..Default::default()
        });
        assert_eq!(outcome.effect, Policy::Ask);
        assert!(service.reply_request(&outcome.id, Reply::Reject, None));
        service.set_unattended(Some(vec![Rule::new("*", "*", Policy::Allow)]));
        let outcome = service.ask_request(AskInput {
            session_id: "ses_unattended".into(),
            action: "webfetch".into(),
            resources: vec!["https://example.com".into()],
            ..Default::default()
        });
        assert_eq!(outcome.effect, Policy::Allow);
        assert!(service.pending().is_empty());
    }
}
