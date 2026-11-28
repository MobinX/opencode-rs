//! Port of `packages/core/src/workspace/**`.

use opencode_config::Config;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Workspace {
    pub root: PathBuf,
    pub config: Config,
}

impl Workspace {
    pub fn discover(directory: &Path) -> Self {
        let mut current = directory.to_path_buf();
        loop {
            if current.join(".git").exists() || current.join(".opencode").exists() {
                break;
            }
            if !current.pop() {
                current = directory.to_path_buf();
                break;
            }
        }
        Self {
            root: current,
            config: Config::load(directory),
        }
    }
}
