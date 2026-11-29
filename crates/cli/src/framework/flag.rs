//! Port of `packages/cli/src/framework/flag.ts`.

#[derive(Clone, Debug)]
pub struct Flag {
    pub name: &'static str,
    pub alias: Option<&'static str>,
    pub description: &'static str,
    pub takes_value: bool,
    /// May be passed multiple times; occurrences land in `Parsed.multi`.
    pub repeatable: bool,
    /// Hidden from help/completions (TS `Flag.withHidden`).
    pub hidden: bool,
}

impl Flag {
    pub const fn boolean(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            alias: None,
            description,
            takes_value: false,
            repeatable: false,
            hidden: false,
        }
    }

    pub const fn string(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            alias: None,
            description,
            takes_value: true,
            repeatable: false,
            hidden: false,
        }
    }

    pub const fn repeatable_string(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            alias: None,
            description,
            takes_value: true,
            repeatable: true,
            hidden: false,
        }
    }

    pub const fn with_alias(mut self, alias: &'static str) -> Self {
        self.alias = Some(alias);
        self
    }

    /// TS `Flag.withHidden` — omit from help and completions.
    pub const fn hidden(mut self) -> Self {
        self.hidden = true;
        self
    }
}
