//! Port of `packages/core/src/tool/plugin/patch.ts` (unified diff apply).
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::{json, Value};

pub struct Patch;

#[async_trait]
impl Tool for Patch {
    fn name(&self) -> &str { "patch" }
    fn description(&self) -> String { "Apply a unified diff with multiple hunks and files.".to_owned() }
    fn input(&self) -> Value {
        json!({ "type": "object", "properties": { "patch": { "type": "string" } }, "required": ["patch"] })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let patch = args.get("patch").and_then(Value::as_str)
            .ok_or_else(|| Error::ToolFailure("missing patch".to_owned()))?;
        let mut files: Vec<(String, Vec<Hunk>)> = Vec::new();
        let mut current_path = String::new();
        let mut hunk: Option<Hunk> = None;
        for line in patch.lines() {
            if let Some(path) = line.strip_prefix("--- ") {
                if let Some(h) = hunk.take() { push_hunk(&mut files, &current_path, h); }
                current_path = path.trim_start_matches("a/").to_owned();
            } else if line.starts_with("+++ ") || line.starts_with("@@") || line.starts_with("diff ") {
                if let Some(h) = hunk.take() { push_hunk(&mut files, &current_path, h); }
                if let Some(header) = line.strip_prefix("@@") {
                    let start = header
                        .split_whitespace()
                        .next()
                        .and_then(|part| part.strip_prefix('-'))
                        .and_then(|part| part.split(',').next())
                        .and_then(|part| part.parse::<usize>().ok())
                        .unwrap_or(1);
                    hunk = Some(Hunk { start: start.saturating_sub(1), lines: Vec::new() });
                }
            } else if let Some(h) = hunk.as_mut() {
                if let Some(text) = line.strip_prefix('-') { h.lines.push(Change::Remove(text.to_owned())); }
                else if let Some(text) = line.strip_prefix('+') { h.lines.push(Change::Add(text.to_owned())); }
                else if let Some(text) = line.strip_prefix(' ') { h.lines.push(Change::Context(text.to_owned())); }
            }
        }
        if let Some(h) = hunk.take() { push_hunk(&mut files, &current_path, h); }

        let mut patched = Vec::new();
        for (path, hunks) in files {
            let content = tokio::fs::read_to_string(&path).await.map_err(|e| Error::ToolFailure(e.to_string()))?;
            let mut lines: Vec<String> = content.lines().map(str::to_owned).collect();
            let trailing_newline = content.ends_with('\n');
            for h in hunks {
                let mut index = h.start.min(lines.len());
                // locate the hunk by its first context line
                if let Some(Change::Context(first)) = h.lines.first() {
                    if let Some(found) = lines[index..].iter().position(|line| line == first) {
                        index += found;
                    }
                }
                for change in &h.lines {
                    match change {
                        Change::Context(text) => {
                            if lines.get(index).map(String::as_str) != Some(text.as_str()) {
                                return Err(Error::ToolFailure(format!("patch context mismatch in {path} at {index}")));
                            }
                            index += 1;
                        }
                        Change::Remove(text) => {
                            if lines.get(index).map(String::as_str) != Some(text.as_str()) {
                                return Err(Error::ToolFailure(format!("patch remove mismatch in {path} at {index}")));
                            }
                            lines.remove(index);
                        }
                        Change::Add(text) => {
                            lines.insert(index, text.clone());
                            index += 1;
                        }
                    }
                }
            }
            let mut output = lines.join("\n");
            if trailing_newline { output.push('\n'); }
            let temp = format!("{path}.tmp");
            tokio::fs::write(&temp, &output).await.map_err(|e| Error::ToolFailure(e.to_string()))?;
            tokio::fs::rename(&temp, &path).await.map_err(|e| Error::ToolFailure(e.to_string()))?;
            patched.push(path);
        }
        Ok(format!("Patched {}", patched.join(", ")))
    }
}

enum Change { Context(String), Remove(String), Add(String) }
struct Hunk { start: usize, lines: Vec<Change> }

fn push_hunk(files: &mut Vec<(String, Vec<Hunk>)>, path: &str, hunk: Hunk) {
    if path.is_empty() { return; }
    if let Some((_, hunks)) = files.iter_mut().find(|(p, _)| p == path) { hunks.push(hunk); }
    else { files.push((path.to_owned(), vec![hunk])); }
}

#[cfg(test)]
mod tests {
    use super::Patch;
    use opencode_plugin_abi::Tool;

    #[tokio::test]
    async fn applies_two_hunks() {
        let path = std::env::temp_dir().join(format!("patch-{}", opencode_util::uid("t")));
        tokio::fs::write(&path, "one\ntwo\nthree\nfour\nfive\n").await.unwrap();
        let patch = format!("--- a/{}\n+++ b/{}\n@@ -1,2 +1,2 @@\n one\n-two\n+TWO\n@@ -4,2 +4,2 @@\n four\n-five\n+FIVE\n", path.display(), path.display());
        Patch.execute(serde_json::json!({ "patch": patch })).await.unwrap();
        assert_eq!(tokio::fs::read_to_string(&path).await.unwrap(), "one\nTWO\nthree\nfour\nFIVE\n");
        tokio::fs::remove_file(path).await.unwrap();
    }
}
