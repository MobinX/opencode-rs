//! Port of `packages/core/src/permission/policy.ts` and `packages/core/src/util/wildcard.ts`.

use super::Policy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// Actions whose resources are file paths on macOS/Windows machines.
pub const PATH_ACTIONS: [&str; 3] = ["external_directory", "read", "edit"];

/// Actions renamed between V1 and V2. The Rust port's tool names use the V1
/// spelling, so treat both as equivalent when evaluating rules.
pub fn canonical_action(action: &str) -> &str {
    match action {
        "shell" => "bash",
        "write" | "patch" | "apply_patch" => "edit",
        "task" => "subagent",
        "generate_image" => "experimental_image_generate",
        "generate_video" => "experimental_video_generate",
        other => other,
    }
}

/// macOS volumes ignore case by default; Windows paths ignore case everywhere.
pub fn ignores_case(action: &str, resource: Option<&str>) -> bool {
    if !PATH_ACTIONS.iter().any(|item| *item == canonical_action(action)) {
        return false;
    }
    if cfg!(target_os = "macos") || cfg!(target_os = "windows") {
        return true;
    }
    resource.is_some_and(|value| {
        static WINDOWS_MACHINE_PATH: OnceLock<Regex> = OnceLock::new();
        WINDOWS_MACHINE_PATH
            .get_or_init(|| Regex::new(r"^[a-z][a-z0-9-]{1,62}:(?:[A-Za-z]:/|//)").expect("valid regex"))
            .is_match(value)
    })
}

/// TS `Wildcard.match(input, pattern, ignoreCase)`.
///
/// `*` and `?` are wildcards; a trailing `" *"` compiles to `( .*)?`, which
/// lets a rule cover both a directory and everything under it. Backslashes are
/// treated as path separators, and regex metacharacters are escaped literally.
pub fn match_input(input: &str, pattern: &str, ignore_case: bool) -> bool {
    let normalized = input.replace('\\', "/");
    let mut escaped = String::with_capacity(pattern.len() + 2);
    for ch in pattern.replace('\\', "/").chars() {
        match ch {
            '*' => escaped.push_str(".*"),
            '?' => escaped.push('.'),
            '.' | '+' | '^' | '$' | '{' | '}' | '(' | ')' | '|' | '[' | ']' | '\\' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            other => escaped.push(other),
        }
    }
    if let Some(prefix) = escaped.strip_suffix(" .*") {
        escaped = format!("{prefix}( .*)?");
    }
    let expression = format!("^(?:{escaped})$");
    let regex = if ignore_case || cfg!(target_os = "windows") {
        Regex::new(&format!("(?is){expression}"))
    } else {
        Regex::new(&format!("(?s){expression}"))
    };
    regex.map(|value| value.is_match(&normalized)).unwrap_or(false)
}

/// Legacy helper (pattern first) kept for callers of the original Rust API.
pub fn matches(pattern: &str, value: &str) -> bool {
    match_input(value, pattern, false)
}

/// True when `pattern` matches every possible string under `match_input`.
pub fn is_universal_pattern(pattern: &str) -> bool {
    static UNIVERSAL: OnceLock<Regex> = OnceLock::new();
    UNIVERSAL
        .get_or_init(|| Regex::new(r"^\*+(?: \*)?$").expect("valid regex"))
        .is_match(pattern)
}

fn match_action(input: &str, pattern: &str) -> bool {
    match_input(canonical_action(input), canonical_action(pattern), false)
}

/// A single ordered rule `{ action, resource, effect }`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub action: String,
    pub resource: String,
    pub effect: Policy,
}

impl Rule {
    pub fn new(action: impl AsRef<str>, resource: impl AsRef<str>, effect: Policy) -> Self {
        Self {
            action: action.as_ref().to_owned(),
            resource: resource.as_ref().to_owned(),
            effect,
        }
    }
}

/// A deny entry used by the monotone `restrict` layer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deny {
    pub action: String,
    pub resource: String,
}

/// Composable policy with the same three distinct semantics as TS:
/// `override` (ordered last-match-wins), `restrict` (deny wins, cannot be
/// undone by later layers), and `fallback` (settles only `ask`).
#[derive(Clone, Debug)]
pub enum PolicySet {
    Rules(Vec<Rule>),
    Override {
        base: Box<PolicySet>,
        next: Vec<Rule>,
    },
    Restrict {
        base: Box<PolicySet>,
        denies: Vec<Deny>,
    },
    Fallback {
        base: Box<PolicySet>,
        secondary: Box<PolicySet>,
    },
}

impl Default for PolicySet {
    fn default() -> Self {
        Self::Rules(Vec::new())
    }
}

impl PolicySet {
    pub fn from_rules(rules: Vec<Rule>) -> Self {
        Self::Rules(rules)
    }

    /// Last-match-wins layer on top of `base`; preserves inner `restrict` monotonicity.
    pub fn override_with(base: Self, next: Vec<Rule>) -> Self {
        if next.is_empty() {
            return base;
        }
        match base {
            Self::Rules(rules) => Self::Rules([rules, next].concat()),
            Self::Restrict { base, denies } => Self::Restrict {
                base: Box::new(Self::override_with(*base, next)),
                denies,
            },
            other => Self::Override {
                base: Box::new(other),
                next,
            },
        }
    }

    /// Monotone deny layer: matching denies always win and cannot be undone.
    pub fn restrict(base: Self, denies: Vec<Deny>) -> Self {
        if denies.is_empty() {
            return base;
        }
        match base {
            Self::Restrict {
                base: inner,
                denies: existing,
            } => Self::Restrict {
                base: inner,
                denies: [existing, denies].concat(),
            },
            other => Self::Restrict {
                base: Box::new(other),
                denies,
            },
        }
    }

    /// Settles `ask` results using `secondary`; `deny` and `allow` from `base` win.
    pub fn fallback(base: Self, secondary: Self) -> Self {
        if base.is_empty() {
            return secondary;
        }
        if secondary.is_empty() {
            return base;
        }
        if let Self::Restrict { base: inner, denies } = base {
            return Self::Restrict {
                base: Box::new(Self::fallback(*inner, secondary)),
                denies,
            };
        }
        Self::Fallback {
            base: Box::new(base),
            secondary: Box::new(secondary),
        }
    }

    fn is_empty(&self) -> bool {
        matches!(self, Self::Rules(rules) if rules.is_empty())
    }

    fn match_last(rules: &[Rule], action: &str, resource: &str) -> Option<Rule> {
        let ignore_case = ignores_case(action, Some(resource));
        rules
            .iter()
            .rev()
            .find(|rule| match_action(action, &rule.action) && match_input(resource, &rule.resource, ignore_case))
            .cloned()
    }

    fn evaluate_rule(&self, action: &str, resource: &str) -> Option<Rule> {
        match self {
            Self::Rules(rules) => Self::match_last(rules, action, resource),
            Self::Override { base, next } => {
                Self::match_last(next, action, resource).or_else(|| base.evaluate_rule(action, resource))
            }
            Self::Restrict { base, denies } => {
                let ignore_case = ignores_case(action, Some(resource));
                if let Some(denied) = denies.iter().rev().find(|rule| {
                    match_action(action, &rule.action) && match_input(resource, &rule.resource, ignore_case)
                }) {
                    return Some(Rule::new(&denied.action, &denied.resource, Policy::Deny));
                }
                base.evaluate_rule(action, resource)
            }
            Self::Fallback { base, secondary } => {
                let primary = base.evaluate_rule(action, resource);
                if primary.as_ref().is_some_and(|rule| rule.effect != Policy::Ask) {
                    return primary;
                }
                secondary
                    .evaluate_rule(action, resource)
                    .or(primary)
            }
        }
    }

    pub fn evaluate(&self, action: &str, resource: &str) -> Rule {
        self.evaluate_rule(action, resource)
            .unwrap_or_else(|| Rule::new(action, "*", Policy::Ask))
    }

    /// Combine resource evaluations under the effect lattice `deny > ask > allow`.
    pub fn evaluate_all(&self, action: &str, resources: &[String]) -> Policy {
        let effects: Vec<Policy> = resources
            .iter()
            .map(|resource| self.evaluate(action, resource).effect)
            .collect();
        if effects.contains(&Policy::Deny) {
            Policy::Deny
        } else if effects.contains(&Policy::Ask) {
            Policy::Ask
        } else {
            Policy::Allow
        }
    }

    fn fold_reachable(initial: BTreeSet<Policy>, rules: &[Rule], action: &str) -> BTreeSet<Policy> {
        let mut reachable = initial;
        for rule in rules {
            if !match_action(action, &rule.action) {
                continue;
            }
            if is_universal_pattern(&rule.resource) {
                reachable.clear();
                reachable.insert(rule.effect);
                continue;
            }
            reachable.insert(rule.effect);
        }
        reachable
    }

    /// Sound over-approximation of effects `evaluate` can return for any resource.
    pub fn reachable_effects(&self, action: &str) -> BTreeSet<Policy> {
        match self {
            Self::Rules(rules) => Self::fold_reachable(BTreeSet::from([Policy::Ask]), rules, action),
            Self::Override { base, next } => Self::fold_reachable(base.reachable_effects(action), next, action),
            Self::Restrict { base, denies } => {
                let matching: Vec<&Deny> = denies
                    .iter()
                    .filter(|rule| match_action(action, &rule.action))
                    .collect();
                if matching.is_empty() {
                    return base.reachable_effects(action);
                }
                if matching.iter().any(|rule| is_universal_pattern(&rule.resource)) {
                    return BTreeSet::from([Policy::Deny]);
                }
                let mut result = base.reachable_effects(action);
                result.insert(Policy::Deny);
                result
            }
            Self::Fallback { base, secondary } => {
                let base_effects = base.reachable_effects(action);
                if !base_effects.contains(&Policy::Ask) {
                    return base_effects;
                }
                let mut result = base_effects;
                result.remove(&Policy::Ask);
                result.extend(secondary.reachable_effects(action));
                result
            }
        }
    }

    /// True only when every resource for `action` is guaranteed `deny`.
    pub fn is_action_denied(&self, action: &str) -> bool {
        let effects = self.reachable_effects(action);
        effects.len() == 1 && effects.contains(&Policy::Deny)
    }

    /// Diagnostic rules matching `action` for error reporting.
    pub fn relevant(&self, action: &str) -> Vec<Rule> {
        match self {
            Self::Rules(rules) => rules
                .iter()
                .filter(|rule| match_action(action, &rule.action))
                .cloned()
                .collect(),
            Self::Override { base, next } => {
                let mut result = base.relevant(action);
                result.extend(
                    next.iter()
                        .filter(|rule| match_action(action, &rule.action))
                        .cloned(),
                );
                result
            }
            Self::Restrict { base, denies } => {
                let mut result = base.relevant(action);
                result.extend(
                    denies
                        .iter()
                        .filter(|rule| match_action(action, &rule.action))
                        .map(|rule| Rule::new(&rule.action, &rule.resource, Policy::Deny)),
                );
                result
            }
            Self::Fallback { base, secondary } => {
                let relevant = base.relevant(action);
                if !base.reachable_effects(action).contains(&Policy::Ask) {
                    return relevant;
                }
                let mut result = secondary.relevant(action);
                result.extend(relevant);
                result
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(action: &str, resource: &str, effect: Policy) -> Rule {
        Rule::new(action, resource, effect)
    }

    #[test]
    fn wildcard_matches_ts_semantics() {
        assert!(matches("edit:*", "edit:src/main.rs"));
        assert!(matches("read:/tmp/*", "read:/tmp/a.txt"));
        assert!(!matches("edit:*", "bash:ls"));
        assert!(matches("*", "anything"));
        assert!(match_input("docs", "docs *", false));
        assert!(match_input("docs a/b", "docs *", false));
        assert!(!match_input("docs/a/b", "docs *", false));
        assert!(!match_input("docstuff", "docs *", false));
        assert!(match_input("src\\main.rs", "src/*.rs", false));
        assert!(match_input("a+b", "a+b", false));
        assert!(!match_input("axb", "a+b", false));
        assert!(match_input("A.ENV", "*.env", true));
        assert!(!match_input("A.ENV", "*.env", false));
        assert!(is_universal_pattern("** *"));
        assert!(!is_universal_pattern("*@sha256:*"));
    }

    #[test]
    fn last_match_wins_and_default_is_ask() {
        let policy = PolicySet::from_rules(vec![
            rule("*", "*", Policy::Allow),
            rule("read", "*.env", Policy::Ask),
            rule("read", "*.env.example", Policy::Allow),
        ]);
        assert_eq!(policy.evaluate("bash", "ls"), rule("*", "*", Policy::Allow));
        assert_eq!(policy.evaluate("read", ".env").effect, Policy::Ask);
        assert_eq!(policy.evaluate("read", ".env.example").effect, Policy::Allow);
        assert_eq!(policy.evaluate("write", "a.txt").effect, Policy::Allow);
        assert_eq!(PolicySet::default().evaluate("read", "x").effect, Policy::Ask);
    }

    #[test]
    fn deny_is_monotone_across_override_and_fallback() {
        let base = PolicySet::from_rules(vec![rule("*", "*", Policy::Allow)]);
        let restricted = PolicySet::restrict(
            base,
            vec![Deny {
                action: "*".into(),
                resource: "prod/*".into(),
            }],
        );
        let overridden = PolicySet::override_with(restricted, vec![rule("*", "*", Policy::Allow)]);
        let settled = PolicySet::fallback(overridden, PolicySet::from_rules(vec![rule("*", "*", Policy::Allow)]));
        assert_eq!(settled.evaluate("bash", "prod/db").effect, Policy::Deny);
        assert_eq!(settled.evaluate("bash", "dev/db").effect, Policy::Allow);
        // A narrow deny leaves other resources reachable, so it is not a
        // whole-action denial.
        assert!(!settled.is_action_denied("bash"));
        assert!(settled.reachable_effects("bash").contains(&Policy::Deny));
        let universal = PolicySet::restrict(
            PolicySet::from_rules(vec![rule("*", "*", Policy::Allow)]),
            vec![Deny {
                action: "*".into(),
                resource: "*".into(),
            }],
        );
        assert!(universal.is_action_denied("bash"));
    }

    #[test]
    fn fallback_only_settles_ask() {
        let base = PolicySet::from_rules(vec![
            rule("*", "*", Policy::Ask),
            rule("read", "*.env", Policy::Deny),
        ]);
        let saved = PolicySet::from_rules(vec![rule("*", "*", Policy::Allow)]);
        let policy = PolicySet::fallback(base, saved);
        assert_eq!(policy.evaluate("bash", "ls").effect, Policy::Allow);
        assert_eq!(policy.evaluate("read", ".env").effect, Policy::Deny);
        assert_eq!(
            policy.evaluate_all("read", &["a.txt".into(), ".env".into()]),
            Policy::Deny
        );
    }

    #[test]
    fn action_aliases_match_both_spellings() {
        let policy = PolicySet::from_rules(vec![rule("shell", "*", Policy::Deny)]);
        assert_eq!(policy.evaluate("bash", "ls").effect, Policy::Deny);
    }
}
