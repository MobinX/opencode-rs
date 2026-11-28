//! Port of `packages/core/src/session/runner/max-steps.ts`.

use opencode_config::Config;

pub fn limit(config: &Config) -> usize {
    config.max_steps.max(1).min(64)
}
