//! Port of `packages/cli/src/framework/spec.ts` (`Spec.make`) and Effect CLI parsing.

use super::flag::Flag;
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Spec {
    pub name: String,
    pub description: &'static str,
    pub aliases: Vec<&'static str>,
    pub flags: Vec<Flag>,
    pub commands: Vec<Spec>,
}

impl Spec {
    pub fn make(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: "",
            aliases: Vec::new(),
            flags: Vec::new(),
            commands: Vec::new(),
        }
    }

    pub fn describe(mut self, description: &'static str) -> Self {
        self.description = description;
        self
    }

    pub fn alias(mut self, alias: &'static str) -> Self {
        self.aliases.push(alias);
        self
    }

    pub fn flags(mut self, flags: Vec<Flag>) -> Self {
        self.flags = flags;
        self
    }

    pub fn commands(mut self, commands: Vec<Spec>) -> Self {
        self.commands = commands;
        self
    }

    /// The spec reached by walking `path` from this one (root itself for an
    /// empty path).
    pub fn walk<'a>(&'a self, path: &[String]) -> Option<&'a Spec> {
        let mut current = self;
        for name in path {
            current = current
                .commands
                .iter()
                .find(|c| &c.name == name || c.aliases.contains(&name.as_str()))?;
        }
        Some(current)
    }

    pub fn help(&self) -> String {
        let mut out = format!("{}\n\n{}\n\nCommands:\n", self.name, self.description);
        for command in &self.commands {
            out.push_str(&format!("  {:<18} {}\n", command.name, command.description));
        }
        if !self.flags.is_empty() {
            out.push_str("\nGlobal flags:\n");
            for flag in self.flags.iter().filter(|flag| !flag.hidden) {
                out.push_str(&format!("  --{:<24} {}\n", flag.name, flag.description));
            }
        }
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct Parsed {
    pub command: Vec<String>,
    pub flags: BTreeMap<String, String>,
    /// All occurrences of repeatable value flags, in order.
    pub multi: BTreeMap<String, Vec<String>>,
    pub positional: Vec<String>,
}

/// `parseServerURL` equivalent: only HTTP(S) URLs without credentials or fragments.
#[allow(non_snake_case)]
pub fn parseServerURL(value: &str) -> Result<url::Url, String> {
    let authority = value.split_once("://").map(|(_, rest)| rest).unwrap_or(value);
    let authority = authority.split(['/', '?', '#']).next().unwrap_or("");
    let host_part = authority.rsplit('@').next().unwrap_or("");
    if !host_part.is_ascii() {
        return Err("Expected an HTTP(S) server URL without credentials, query parameters, or a fragment".to_owned());
    }
    let url = url::Url::parse(value).map_err(|error| error.to_string())?;
    let host = url.host_str().unwrap_or("");
    if !matches!(url.scheme(), "http" | "https")
        || url.username() != ""
        || url.fragment().is_some()
        || !host.is_ascii()
        || host.contains('%')
    {
        return Err("Expected an HTTP(S) server URL without credentials, query parameters, or a fragment".to_owned());
    }
    Ok(url)
}

/// A small port of Effect CLI's parser, preserving the flag and alias names.
pub fn parse(spec: &Spec, args: &[String]) -> Result<Parsed, String> {
    let mut parsed = Parsed::default();
    let mut index = 0;
    // Flags resolve against the deepest command entered so far, falling back
    // to the root spec (so global flags work after the subcommand, mirroring
    // the TS CLI's "opencode <subcommand> [flags]" usage).
    let mut current = spec;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--help" || arg == "-h" {
            return Err(current.help());
        }
        if arg == "--version" || arg == "-v" {
            // TS prints `opencode v2.2.0`; the wire-facing version constant is
            // the same one /api/info reports.
            return Err(format!("opencode v{}", opencode_core::event::SERVER_VERSION));
        }
        if let Some(flag) = arg.strip_prefix("--") {
            let (name, inline) = flag.split_once('=').map_or((flag, None), |(name, value)| (name, Some(value.to_owned())));
            let definition = current
                .flags
                .iter()
                .find(|f| f.name == name || f.alias == Some(name))
                .or_else(|| spec.flags.iter().find(|f| f.name == name || f.alias == Some(name)));
            let Some(definition) = definition else {
                return Err(format!("Unknown option: --{name}"));
            };
            if definition.takes_value {
                let value = inline.unwrap_or_else(|| {
                    index += 1;
                    args.get(index).cloned().unwrap_or_default()
                });
                if definition.repeatable {
                    parsed.multi.entry(definition.name.to_owned()).or_default().push(value);
                } else {
                    parsed.flags.insert(definition.name.to_owned(), value);
                }
            } else {
                parsed.flags.insert(definition.name.to_owned(), "true".to_owned());
            }
        } else if arg.starts_with('-') && arg.len() > 1 {
            let alias = &arg[1..];
            let definition = current
                .flags
                .iter()
                .find(|f| f.alias == Some(alias))
                .or_else(|| spec.flags.iter().find(|f| f.alias == Some(alias)));
            let Some(definition) = definition else {
                return Err(format!("Unknown option: -{alias}"));
            };
            if definition.takes_value {
                index += 1;
                let value = args.get(index).cloned().unwrap_or_default();
                if definition.repeatable {
                    parsed.multi.entry(definition.name.to_owned()).or_default().push(value);
                } else {
                    parsed.flags.insert(definition.name.to_owned(), value);
                }
            } else {
                parsed.flags.insert(definition.name.to_owned(), "true".to_owned());
            }
        } else if spec.walk(&parsed.command).and_then(|s| s.commands.iter().find(|c| c.name == *arg || c.aliases.contains(&arg.as_str()))).is_some() {
            parsed.command.push(arg.clone());
            // Descend so the subcommand's own flags become resolvable.
            current = spec.walk(&parsed.command).expect("just matched");
        } else {
            parsed.positional.push(arg.clone());
        }
        index += 1;
    }
    if let Some(url) = parsed.flags.get("server") {
        parseServerURL(url).map_err(|error| format!("Expected an HTTP(S) server URL: {error}"))?;
    }
    Ok(parsed)
}


#[cfg(test)]
mod tests {
    use super::parseServerURL;

    #[test]
    fn rejects_non_ascii_hosts() {
        assert!(parseServerURL("http://127.0.0.1:4096").is_ok());
        assert!(parseServerURL("http://bücher.example").is_err());
        assert!(parseServerURL("http://user:pass@example.com").is_err());
        assert!(parseServerURL("http://example.com/#fragment").is_err());
    }
}
