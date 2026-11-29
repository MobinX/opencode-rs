//! Port of `packages/cli/src/commands/handlers/auth/**`.
use crate::run::Options;
use opencode_core::credential::Credential;
use opencode_core::Result;
use std::path::PathBuf;

fn active_path() -> PathBuf {
    opencode_util::paths::state_dir().join("auth-active.json")
}

pub fn active_provider() -> String {
    std::fs::read_to_string(active_path())
        .ok()
        .and_then(|text| serde_json::from_str::<String>(&text).ok())
        .unwrap_or_else(|| "anthropic".to_owned())
}

pub fn set_active_provider(provider: &str) -> Result<()> {
    let path = active_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_string(provider)?)?;
    Ok(())
}

pub async fn handler(options: &Options, subcommand: Option<&str>, args: &[String]) -> Result<()> {
    let json_output = options.flags.get("format").map(String::as_str) == Some("json");
    match subcommand.unwrap_or("list") {
        "list" => {
            let credentials = options.credentials();
            let active = active_provider();
            if json_output {
                let rows: Vec<_> = credentials
                    .list()
                    .into_iter()
                    .map(|(id, credential)| serde_json::json!({
                        "id": id,
                        "type": credential.r#type,
                        "key": credential.key,
                        "active": id == active,
                    }))
                    .collect();
                println!("{}", serde_json::to_string_pretty(&rows)?);
            } else {
                for (id, credential) in credentials.list() {
                    let marker = if id == active { "*" } else { " " };
                    println!("{marker} {:<20} {:<10} {}", id, credential.r#type, credential.key);
                }
            }
        }
        "login" => {
            let provider = args
                .first()
                .cloned()
                .unwrap_or_else(|| active_provider());
            let code = options.oauth().authorize(&provider);
            println!("open {}", code.verification_uri);
            println!("code: {}", code.user_code);
            match options.oauth().wait(&code.device_code, std::time::Duration::from_secs(30)).await {
                Ok(_) => {
                    set_active_provider(&provider)?;
                    println!("logged in to {provider}");
                }
                Err(error) => println!("login pending: {error}"),
            }
        }
        "logout" => {
            let id = args.first().cloned().unwrap_or_else(|| active_provider());
            println!("removed: {}", options.credentials().remove(&id)?);
        }
        "export" => {
            println!("{}", serde_json::to_string_pretty(&options.credentials().list())?);
        }
        "import" => {
            let path = args
                .first()
                .cloned()
                .or_else(|| options.flags.get("file").cloned())
                .unwrap_or_else(|| "credentials.json".to_owned());
            let text = tokio::fs::read_to_string(path).await?;
            let entries: Vec<(String, Credential)> = serde_json::from_str(&text)?;
            let mut credentials = options.credentials();
            for (id, credential) in entries {
                credentials.set(&id, credential)?;
            }
            println!("imported credentials");
        }
        "switch" => {
            let provider = args
                .first()
                .cloned()
                .unwrap_or_else(|| active_provider());
            set_active_provider(&provider)?;
            if json_output {
                println!("{}", serde_json::json!({"active": provider}));
            } else {
                println!("active provider: {provider}");
            }
        }
        other => println!("auth {other}: unknown subcommand"),
    }
    Ok(())
}
