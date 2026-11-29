//! Port of `packages/cli/src/commands/handlers/serve.ts`.

use crate::run::Options;
use opencode_core::Result;
use opencode_server::Server;
use serde_json::json;

pub async fn handler(options: &Options) -> Result<()> {
    let mut config = options.config.clone();
    if options.flags.get("mock").map(String::as_str) == Some("true") {
        config.model = "mock/mock".to_owned();
    }
    let server = Server::new(config, options.registry.clone());
    let requested_port = options
        .flags
        .get("port")
        .and_then(|value| value.parse::<u16>().ok());
    let hostname = options
        .flags
        .get("hostname")
        .map(String::as_str)
        .unwrap_or("127.0.0.1");
    // TS `serve --service` binds a random free port when --port is absent.
    let service_mode = options.flags.get("service").map(String::as_str) == Some("true");

    let (port, bound) = match requested_port {
        Some(port) => {
            let (addr, listener) = server.bind(port).await?;
            (addr.port(), Some(listener))
        }
        None if service_mode => {
            let (addr, listener) = server.bind(0).await?;
            (addr.port(), Some(listener))
        }
        None => (4096, None),
    };

    // Service discovery contract: { id, version, url, pid, password } in
    // XDG_STATE_HOME/opencode/service.json, probed by clients via /api/info.
    let url = format!("http://{hostname}:{port}");
    let password = std::env::var("OPENCODE_SERVER_PASSWORD").ok().filter(|p| !p.is_empty());
    match write_service_json(&url, password.as_deref()) {
        Ok(Some(state_path)) => eprintln!("service: {state_path}"),
        Ok(None) => eprintln!("service: another live opencode service owns service.json; not overwritten"),
        Err(error) => eprintln!("service: {error}"),
    }

    // Clients (and `msgctrl`) pick the endpoint out of stdout.
    println!("{url}");
    eprintln!("opencode serve: {url}");
    match bound {
        Some(listener) => server.listen_bound(listener).await?,
        None => server.listen(port).await?,
    }
    Ok(())
}

fn write_service_json(url: &str, password: Option<&str>) -> std::io::Result<Option<String>> {
    let path = opencode_util::paths::state_dir().join("service.json");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Never steal discovery from another live opencode service.
    if let Ok(existing) = std::fs::read_to_string(&path) {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&existing) {
            if let Some(pid) = value.get("pid").and_then(|p| p.as_u64()) {
                if pid != std::process::id() as u64
                    && std::path::Path::new(&format!("/proc/{pid}")).exists()
                    && std::env::var("OPENCODE_SERVICE_TAKEOVER").ok().as_deref() != Some("1")
                {
                    return Ok(None);
                }
            }
        }
    }
    let mut service = json!({
        "id": opencode_util::uid("svc"),
        // Must match the /api/info probe response byte-for-byte; the SDK
        // rejects a registration whose version differs from the live probe.
        "version": opencode_core::event::SERVER_VERSION,
        "url": url,
        "pid": std::process::id(),
    });
    if let Some(password) = password {
        service["password"] = json!(password);
    } else if let Ok(existing) = std::fs::read_to_string(&path) {
        // Keep the existing password so already-connected clients stay valid.
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&existing) {
            if let Some(password) = value.get("password") {
                service["password"] = password.clone();
            }
        }
    }
    std::fs::write(&path, serde_json::to_string_pretty(&service)?)?;
    Ok(Some(path.to_string_lossy().to_string()))
}
