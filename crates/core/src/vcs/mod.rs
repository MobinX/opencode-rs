//! Port of `packages/core/src/vcs/**` (git inspection).

use std::path::Path;
use std::process::Command;

#[derive(Clone, Debug, Default)]
pub struct Vcs {
    pub branch: String,
    pub root: String,
}

impl Vcs {
    pub fn detect(directory: &Path) -> Self {
        let output = Command::new("git")
            .args(["rev-parse", "--show-toplevel"])
            .current_dir(directory)
            .output();
        let Ok(output) = output else {
            return Self::default();
        };
        if !output.status.success() {
            return Self::default();
        }
        let root = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let branch = Command::new("git")
            .args(["rev-parse", "--abbrev-ref", "HEAD"])
            .current_dir(directory)
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
            .unwrap_or_default();
        Self { branch, root }
    }

    pub fn diff(&self, directory: &Path) -> String {
        Command::new("git")
            .arg("status")
            .arg("--short")
            .current_dir(directory)
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default()
    }
}
