//! Port of `packages/cli/src/index.ts`.

mod commands;
mod compat;
mod framework;
mod run;

use commands::handlers;
use framework::spec::parse;
use run::Options;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let spec = commands::commands::Commands();
    let parsed = match parse(&spec, &args) {
        Ok(parsed) => parsed,
        Err(message) => {
            println!("{message}");
            return;
        }
    };
    let options = Options::from_parsed(&parsed).await;
    let command = parsed.command.first().map(String::as_str).unwrap_or("$");
    let subcommand = parsed.positional.first().map(String::as_str);
    let result = match command {
        "$" | "" => handlers::default::handler(&options).await,
        "run" => handlers::run::handler(&options).await,
        "serve" => handlers::serve::handler(&options).await,
        "session" => handlers::session::handler(&options, subcommand, &parsed.positional[1..]).await,
        "project" => handlers::project::handler(&options, subcommand, &parsed.positional[1..]).await,
        "plugin" => handlers::plugin::handler(&options, subcommand).await,
        "api" => handlers::api::handler(&options, &parsed.positional, None).await,
        "models" => handlers::models::handler(&options).await,
        "help" => {
            println!("{}", spec.help());
            Ok(())
        }
        "acp" => {
            // TS sets this before starting the standalone server so clients
            // are identified as ACP clients in server telemetry/headers.
            std::env::set_var("OPENCODE_CLIENT", "acp");
            let acp = opencode_acp::Agent::new(options.config.clone(), options.registry.clone())
                .with_auto(options.auto);
            if let Err(error) = opencode_acp::run_stdio_with(acp).await {
                eprintln!("acp error: {error}");
            }
            Ok(())
        }
        "auth" => handlers::auth::handler(&options, subcommand, &parsed.positional[1..]).await,
        "service" => handlers::service::handler(&options, subcommand, &parsed.positional[1..]).await,
        "mcp" => handlers::mcp::handler(&options, subcommand, &parsed.positional[1..]).await,
        "machine" => handlers::machine::handler(&options, subcommand, &parsed.positional[1..]).await,
        "debug" => handlers::debug::handler(&options, subcommand).await,
        "stats" => handlers::stats::handler(&options).await,
        "mini" => handlers::mini::handler(&options).await,
        "upgrade" | "update" => handlers::upgrade::handler(&options).await,
        "uninstall" => handlers::uninstall::handler(&options, subcommand).await,
        "pair" => handlers::pair::handler(&options).await,
        "reload" => handlers::reload::handler(&options).await,
        "import-ts-db" => {
            let source = parsed
                .positional
                .first()
                .cloned()
                .unwrap_or_else(|| {
                    opencode_importer::ts_database_path(
                        &opencode_util::paths::data_dir(),
                        "latest",
                    )
                    .to_string_lossy()
                    .into_owned()
                });
            match opencode_importer::import(
                std::path::Path::new(&source),
                &opencode_core::database::Database::default_path(),
            ) {
                Ok(report) => println!(
                    "imported {} sessions, {} messages, {} parts ({} skipped)",
                    report.sessions, report.messages, report.parts, report.skipped
                ),
                Err(error) => eprintln!("import failed: {error}"),
            }
            Ok(())
        }
        "agent" => {
            println!("agents: build, plan, general");
            Ok(())
        }
        other => {
            println!("Unknown command: {other}\n\n{}", spec.help());
            Ok(())
        }
    };
    if let Err(error) = result {
        run::ui::print_error(&error);
        std::process::exit(1);
    }
}
