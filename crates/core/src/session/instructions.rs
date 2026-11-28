//! Port of `packages/core/src/session/instructions.ts` and `instruction-entry.ts`.

use opencode_util::paths;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstructionEntry {
    pub id: String,
    pub path: PathBuf,
    pub content: String,
}

#[derive(Clone, Debug, Default)]
pub struct InstructionDiscovery;

impl InstructionDiscovery {
    /// `InstructionDiscovery.load(directory)` — walk up for `AGENTS.md` and
    /// read project/global `.opencode/instructions/*.md`.
    pub fn load(&self, directory: &Path) -> Vec<InstructionEntry> {
        let mut entries = Vec::new();
        let mut current = Some(directory);
        while let Some(dir) = current {
            let file = dir.join("AGENTS.md");
            if let Ok(content) = std::fs::read_to_string(&file) {
                entries.push(InstructionEntry {
                    id: file.to_string_lossy().into_owned(),
                    path: file,
                    content,
                });
            }
            let instructions = dir.join(".opencode/instructions");
            if let Ok(files) = std::fs::read_dir(instructions) {
                for file in files.filter_map(Result::ok) {
                    let path = file.path();
                    if path.extension().and_then(|e| e.to_str()) == Some("md") {
                        if let Ok(content) = std::fs::read_to_string(&path) {
                            entries.push(InstructionEntry {
                                id: path.to_string_lossy().into_owned(),
                                path,
                                content,
                            });
                        }
                    }
                }
            }
            current = dir.parent();
        }
        let global = paths::config_dir().join("AGENTS.md");
        if let Ok(content) = std::fs::read_to_string(&global) {
            entries.push(InstructionEntry {
                id: global.to_string_lossy().into_owned(),
                path: global,
                content,
            });
        }
        entries
    }
}


#[cfg(test)]
mod tests {
    use super::InstructionDiscovery;
    use std::path::Path;

    #[test]
    fn discovers_agents_md() {
        let dir = std::env::temp_dir().join(format!("opencode-instructions-{}", opencode_util::uid("t")));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("AGENTS.md"), "# Rules\nBe concise.").unwrap();
        let entries = InstructionDiscovery.load(Path::new(&dir));
        assert!(entries.iter().any(|entry| entry.content.contains("Be concise")));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
