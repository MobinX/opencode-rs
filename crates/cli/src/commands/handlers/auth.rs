//! Port of `packages/cli/src/commands/handlers/auth/**`.
use crate::run::Options;
use opencode_core::credential::Credential;
use opencode_core::Result;

pub async fn handler(options: &Options, subcommand: Option<&str>, args: &[String]) -> Result<()> {
    match subcommand.unwrap_or("list") {
        "list" => {
            for (id, credential) in options.credentials().list() {
                println!("{:<20} {:<10} {}", id, credential.r#type, credential.key);
            }
        }
        "login" => {
            let provider = args.first().map(String::as_str).unwrap_or("anthropic");
            let code = options.oauth().authorize(provider);
            println!("open {}", code.verification_uri);
            println!("code: {}", code.user_code);
            match options.oauth().wait(&code.device_code, std::time::Duration::from_secs(30)).await {
                Ok(_) => println!("logged in to {provider}"),
                Err(error) => println!("login pending: {error}"),
            }
        }
        "logout" => {
            let id = args.first().map(String::as_str).unwrap_or("anthropic");
            println!("removed: {}", options.credentials().remove(id)?);
        }
        "export" => {
            println!("{}", serde_json::to_string_pretty(&options.credentials().list())?);
        }
        "import" => {
            let path = args.first().map(String::as_str).unwrap_or("credentials.json");
            let text = tokio::fs::read_to_string(path).await?;
            let entries: Vec<(String, Credential)> = serde_json::from_str(&text)?;
            let mut credentials = options.credentials();
            for (id, credential) in entries {
                credentials.set(&id, credential)?;
            }
            println!("imported credentials");
        }
        "switch" => {
            println!("active provider: {}", args.first().map(String::as_str).unwrap_or("anthropic"));
        }
        other => println!("auth {other}: unknown subcommand"),
    }
    Ok(())
}
