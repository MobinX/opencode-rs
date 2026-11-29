//! Port of `packages/cli/src/framework/flag.ts`.

#[derive(Clone, Debug)]
pub struct Flag {
    pub name: &'static str,
    pub alias: Option<&'static str>,
    pub description: &'static str,
    pub takes_value: bool,
    /// May be passed multiple times; occurrences land in `Parsed.multi`.
    pub repeatable: bool,
}

impl Flag {
    pub const fn boolean(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            alias: None,
            description,
            takes_value: false,
            repeatable: false,
        }
    }

    pub const fn string(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            alias: None,
            description,
            takes_value: true,
            repeatable: false,
        }
    }

    pub const fn repeatable_string(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            alias: None,
            description,
            takes_value: true,
            repeatable: true,
        }
    }

    pub const fn with_alias(mut self, alias: &'static str) -> Self {
        self.alias = Some(alias);
        self
    }
}
