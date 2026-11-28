//! Port of `packages/cli/src/commands/handlers/models.ts` with cached-first dynamic refresh.
use crate::run::Options;
use opencode_core::Result;

fn print_models(models: &[opencode_ai::ModelInfo], label: &str) {
    println!("{label}");
    println!("{:<44} {:<8} {}", "PROVIDER/MODEL", "TOOLS", "REASONING");
    for model in models {
        println!(
            "{:<44} {:<8} {}",
            format!("{}/{}", model.provider_id, model.id),
            model.tool_call,
            model.reasoning
        );
    }
}

pub async fn handler(options: &Options) -> Result<()> {
    let cached = opencode_ai::dynamic::load_cached();
    print_models(&cached, "cached models:");

    match opencode_ai::dynamic::refresh().await {
        Ok(updated) => {
            print_models(&updated, "updated models:");
            println!("cached {} models to {}", updated.len(), opencode_ai::dynamic::cache_path().display());
        }
        Err(error) => println!("refresh failed (showing cache): {error}"),
    }
    println!("current: {}", options.config.model);
    Ok(())
}
