//! Port of `packages/cli/src/framework/flag.ts`.

#[derive(Clone, Debug)]
pub struct Flag {
    pub name: &'static str,
    pub alias: Option<&'static str>,
    pub description: &'static str,
    pub takes_value: bool,
}

impl Flag {
    pub const fn boolean(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            alias: None,
            description,
            takes_value: false,
        }
    }

    pub const fn string(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            alias: None,
            description,
            takes_value: true,
        }
    }

    pub const fn with_alias(mut self, alias: &'static str) -> Self {
        self.alias = Some(alias);
        self
    }
}
