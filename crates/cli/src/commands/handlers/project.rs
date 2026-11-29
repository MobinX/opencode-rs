//! Project update/rename support (TS `server/handlers/project.ts` project.update).

use crate::run::Options;
use opencode_core::Result;
use serde_json::json;

pub async fn handler(options: &Options, subcommand: Option<&str>, args: &[String]) -> Result<()> {
    match subcommand.unwrap_or("list") {
        "list" => {
            let id = opencode_core::project::resolve(&options.directory);
            let name = args
                .first()
                .cloned()
                .unwrap_or_else(|| project_name(&options.directory));
            println!("{id}\t{}\t{name}", options.directory.display());
        }
        "rename" => {
            let name = args
                .first()
                .cloned()
                .or_else(|| options.flags.get("name").cloned())
                .unwrap_or_default();
            if name.is_empty() {
                return Err(opencode_core::Error::Usage("project rename requires a name".to_owned()));
            }
            rename(options, &name)?;
            println!("project renamed: {name}");
        }
        other => println!("project {other}: unknown subcommand"),
    }
    Ok(())
}

/// Persist the display name locally and ask a running server to update its
/// project row when one is reachable.
pub fn rename(options: &Options, name: &str) -> Result<()> {
    let id = opencode_core::project::resolve(&options.directory);
    let database = opencode_core::database::Database::open(
        &opencode_core::database::Database::default_path(),
    )?;
    database.put_entity("project", &id, &json!({ "id": id, "name": name }))?;
    let body = json!({ "name": name, "worktree": options.directory.to_string_lossy() });
    let client = opencode_protocol::Client::new(
        options
            .flags
            .get("server")
            .cloned()
            .unwrap_or_else(|| "http://127.0.0.1:4096".to_owned()),
    );
    let path = format!("/api/project/{id}");
    let _ = futures_exec(&client, &path, &body);
    Ok(())
}

/// Best-effort synchronous fire of the update request without blocking the
/// caller's runtime: the local entity is authoritative when no server runs.
fn futures_exec(client: &opencode_protocol::Client, path: &str, body: &serde_json::Value) {
    let client = client.clone();
    let path = path.to_owned();
    let body = body.clone();
    tokio::spawn(async move {
        let _ = client.call("PATCH", &path, Some(body)).await;
    });
}

fn project_name(directory: &std::path::Path) -> String {
    directory
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}
