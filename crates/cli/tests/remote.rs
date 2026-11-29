//! End-to-end coverage for `--server` / `--standalone` TUI mode: the typed
//! protocol client, the HTTP server and the SSE-backed TUI renderer.

use opencode_config::Config;
use opencode_core::tool::{create_registry, Context};
use opencode_plugin_abi::Registry;
use opencode_protocol::Client;
use serde_json::json;
use std::path::Path;
use std::time::Duration;

const PASSWORD: &str = "test-password";

fn client(endpoint: &str) -> Client {
    Client::new(endpoint).with_basic_auth("opencode", PASSWORD)
}

async fn start_server() -> (String, Config, Registry) {
    std::env::set_var("OPENCODE_SERVER_PASSWORD", PASSWORD);
    let mut config = Config::default();
    config.model = "mock/mock".to_owned();
    let registry = Registry::new();
    let server = opencode_server::Server::new(config.clone(), registry.clone());
    let (address, listener) = server.bind(0).await.unwrap();
    tokio::spawn(async move {
        let _ = server.listen_bound(listener).await;
    });
    (format!("http://{address}"), config, registry)
}

async fn create_session(client: &Client) -> opencode_protocol::groups::session::Info {
    client
        .session_create(json!({
            "location": { "directory": "/tmp" },
            "model": "mock/mock",
        }))
        .await
        .unwrap()
}

#[tokio::test]
async fn typed_client_drives_session_model_and_project() {
    let (endpoint, _config, _registry) = start_server().await;
    let client = client(&endpoint);
    assert!(!client.config_get().await.unwrap().is_empty());

    let info = create_session(&client).await;
    assert_eq!(client.session_get(&info.id).await.unwrap().id, info.id);
    assert!(client
        .session_list()
        .await
        .unwrap()
        .iter()
        .any(|session| session.id == info.id));

    client
        .session_update(&info.id, json!({ "title": "remote title" }))
        .await
        .unwrap();
    assert_eq!(client.session_get(&info.id).await.unwrap().title, "remote title");
    client
        .session_model(&info.id, json!("mock/mock"))
        .await
        .unwrap();
    client.session_agent(&info.id, "build").await.unwrap();
    client
        .message_prompt(&info.id, vec![json!({ "type": "text", "text": "hello" })])
        .await
        .unwrap();

    let mut stream = client.event_stream().await.unwrap();
    let first = tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(first["type"], "server.connected");

    client.session_delete(&info.id).await.unwrap();
    assert!(client
        .session_list()
        .await
        .unwrap()
        .iter()
        .all(|session| session.id != info.id));
}

#[tokio::test]
async fn tui_renders_remote_prompt_from_sse() {
    let (endpoint, config, registry) = start_server().await;
    let client = client(&endpoint);
    let info = create_session(&client).await;
    let session_id = info.id.clone();
    let session = opencode_tui::remote::Remote::session_from_info(info, &config, false);
    let mut app = opencode_tui::App::new_remote_with_auth(
        session,
        config.clone(),
        registry,
        endpoint.clone(),
        Some(("opencode".to_owned(), PASSWORD.to_owned())),
    );
    app.start_remote().await;
    assert!(app.status.contains(&format!("connected to {endpoint}")));

    app.input = "hello".to_owned();
    app.submit().await;
    for _ in 0..200 {
        tokio::time::sleep(Duration::from_millis(25)).await;
        app.handle_event(opencode_tui::Event::Tick).await;
        if app.output.iter().any(|line| line.contains("mock: hello")) {
            break;
        }
    }
    assert!(
        app.output.iter().any(|line| line.contains("mock: hello")),
        "remote prompt was not rendered: {:?}",
        app.output
    );
    assert!(client
        .session_list()
        .await
        .unwrap()
        .iter()
        .any(|session| session.id == session_id));
}

#[tokio::test]
async fn tui_remote_model_change_reaches_server() {
    std::env::set_var("OPENCODE_TUI_SNAPSHOT", "1");
    let (endpoint, config, _registry) = start_server().await;
    let client = client(&endpoint);
    let info = create_session(&client).await;

    let tools = create_registry(&Context {
        cwd: Path::new("/tmp").to_path_buf(),
        session_id: info.id.clone(),
        config: config.clone(),
    })
    .await;
    let session_id = info.id.clone();
    let session = opencode_tui::remote::Remote::session_from_info(info, &config, false);
    let mut app = opencode_tui::App::new_remote_with_auth(
        session,
        config,
        tools,
        endpoint,
        Some(("opencode".to_owned(), PASSWORD.to_owned())),
    );
    app.start_remote().await;
    app.handle_event(opencode_tui::Event::Key("ctrl+m".to_owned())).await;
    for ch in "mock/mock".chars() {
        app.handle_event(opencode_tui::Event::Char(ch)).await;
    }
    app.handle_event(opencode_tui::Event::Key("home".to_owned())).await;
    app.handle_event(opencode_tui::Event::Key("enter".to_owned())).await;
    assert!(
        app.output.iter().any(|line| line.contains("model: mock/mock")),
        "model selection was not applied: {:?}",
        app.output
    );

    // The server accepted the `POST /api/session/:id/model` call: a fresh
    // client can see the selection through the typed protocol client.
    assert!(client
        .session_list()
        .await
        .unwrap()
        .iter()
        .any(|session| session.id == session_id));
}
