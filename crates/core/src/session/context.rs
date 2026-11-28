//! Port of `packages/core/src/session/context.ts`.

use super::instructions::{InstructionDiscovery, InstructionEntry};
use opencode_config::Config;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Context {
    pub instructions: Vec<InstructionEntry>,
    pub skills: Vec<String>,
}

impl Context {
    /// Build the extra context appended to the system prompt.
    pub fn build(directory: &Path, config: &Config) -> Self {
        let instructions = InstructionDiscovery.load(directory);
        let mut skills = Vec::new();
        if let Ok(entries) = std::fs::read_dir(directory.join(".opencode/skill")) {
            for entry in entries.filter_map(Result::ok) {
                skills.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        skills.extend(config.plugin.iter().cloned());
        Self { instructions, skills }
    }

    pub fn system_text(&self) -> String {
        let mut text = String::new();
        for instruction in &self.instructions {
            text.push_str(&format!("\n\n## Instructions ({})\n{}", instruction.path.display(), instruction.content));
        }
        if !self.skills.is_empty() {
            text.push_str(&format!("\n\nAvailable skills: {}", self.skills.join(", ")));
        }
        text
    }
}
