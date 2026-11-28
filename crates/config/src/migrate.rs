//! Port of `packages/cli/src/config/migrate.ts`.
//! The Rust client reads the same JSONC document; no schema migration is needed yet.

/// Keep the document byte-for-byte when no migration applies.
pub fn migrate(text: &str) -> String {
    text.to_owned()
}
