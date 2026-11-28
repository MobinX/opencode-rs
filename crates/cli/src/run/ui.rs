//! Port of `packages/cli/src/run/ui.ts` — shared terminal output helpers.

pub fn print_error(error: &dyn std::fmt::Display) {
    eprintln!("error: {error}");
}
