//! Byte-for-byte golden fixtures for stable server responses.
//! Regenerate with: cargo test -p opencode-server --test fixtures -- --ignored

use opencode_config::Config;
use opencode_plugin::load_builtins;
use opencode_server::Server;
use std::path::PathBuf;

fn server() -> Server {
    let host = load_builtins();
    Server::new(Config::default(), host.registry())
}

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("parity/fixtures")
}

#[tokio::test]
#[ignore = "regenerate golden fixtures"]
async fn generate() {
    let server = server();
    std::fs::create_dir_all(fixture_dir()).unwrap();
    for (name, path) in [
        ("event", "/api/event"),
        ("flag", "/api/flag"),
        ("migration", "/api/migration"),
        ("usage", "/api/usage"),
        ("agent", "/api/agent"),
        ("plugin", "/api/plugin"),
        ("provider", "/api/provider"),
        ("model", "/api/model"),
    ] {
        let response = server.handle("GET", path, None).await;
        std::fs::write(fixture_dir().join(format!("{name}.json")), response.to_string()).unwrap();
    }
}

#[tokio::test]
async fn responses_match_fixtures_byte_for_byte() {
    let server = server();
    for (name, path) in [
        ("event", "/api/event"),
        ("flag", "/api/flag"),
        ("migration", "/api/migration"),
        ("usage", "/api/usage"),
        ("agent", "/api/agent"),
        ("plugin", "/api/plugin"),
        ("provider", "/api/provider"),
        ("model", "/api/model"),
    ] {
        let expected = std::fs::read_to_string(fixture_dir().join(format!("{name}.json")))
            .unwrap_or_else(|error| panic!("missing fixture {name}: {error}"));
        let actual = server.handle("GET", path, None).await.to_string();
        assert_eq!(actual, expected.trim_end(), "{name} byte-for-byte mismatch");
    }
}
