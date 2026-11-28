//! Port of `packages/core/src/shell/**` (process execution).

use std::path::Path;
use std::process::Output;

/// Run a command with an explicit working directory, mirroring `Shell.run`.
pub fn run(command: &str, workdir: &Path) -> std::io::Result<Output> {
    let mut child = std::process::Command::new("sh");
    child.arg("-c").arg(command).current_dir(workdir);
    child.output()
}

/// `Shell.select` helper: pick the user's shell from the environment.
pub fn select() -> String {
    std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned())
}
