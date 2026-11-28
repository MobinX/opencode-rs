//! Byte-for-byte comparison with request recordings from the TypeScript client
//! (`packages/cli-rs/parity/fixtures/F.2/requests.json` in the upstream repo).

use opencode_protocol::query::{encode_uri, encode_uri_component, search};
use serde_json::{json, Value};

fn fixture() -> Value {
    serde_json::from_str(include_str!("../parity/ts-requests.json")).unwrap()
}

#[test]
fn query_serialization_matches_typescript() {
    let fixture = fixture();
    for case in fixture["query"].as_array().unwrap() {
        let expected = case["search"].as_str().unwrap();
        let actual = search("location", &case["value"]);
        assert_eq!(actual, expected, "value {}", case["value"]);
    }
}

#[test]
fn path_encoding_matches_typescript() {
    assert_eq!(encode_uri_component("ses_1 /?#%"), "ses_1%20%2F%3F%23%25");
    assert_eq!(encode_uri_component("dir/a b/c#?.txt"), "dir%2Fa%20b%2Fc%23%3F.txt");
}

#[test]
fn request_urls_match_typescript() {
    let fixture = fixture();
    let base = "http://127.0.0.1:4096/prefix";
    let expected: std::collections::BTreeMap<&str, String> = fixture["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|record| {
            (
                record["name"].as_str().unwrap(),
                record["url"].as_str().unwrap().to_owned(),
            )
        })
        .collect();

    let cases: Vec<(&str, String)> = vec![
        (
            "config.get",
            format!(
                "{base}/api/config?{}",
                search("location", &json!({ "directory": "/tmp/a b&c=d" }))
            ),
        ),
        (
            "session.list",
            format!(
                "{base}/api/session?{}",
                [
                    search("limit", &json!(5)),
                    search("order", &json!("desc")),
                    search("search", &json!("héllo wörld+?")),
                    search("parentID", &Value::Null),
                    search("archived", &json!(false)),
                ]
                .join("&")
            ),
        ),
        (
            "session.get",
            format!("{base}/api/session/{}", encode_uri_component("ses_1 /?#%")),
        ),
        (
            "file.read",
            format!(
                "{base}/api/fs/read/{}?{}",
                encode_uri("dir/a b/c#?.txt"),
                search("location", &json!({ "directory": "/w" }))
            ),
        ),
        (
            "session.prompt",
            format!("{base}/api/session/ses_1/prompt"),
        ),
        (
            "event.subscribe",
            format!("{base}/api/event?{}", search("types", &json!(["session.created", "rpc.x"]))),
        ),
        ("session.remove", format!("{base}/api/session/ses_2")),
    ];

    for (name, actual) in cases {
        assert_eq!(actual, expected[name], "{name} URL mismatch");
    }
}


fn request_spec(name: &str, base: &str) -> (&'static str, String, Option<String>) {
    match name {
        "config.get" => (
            "GET",
            format!(
                "{base}/api/config?{}",
                search("location", &json!({ "directory": "/tmp/a b&c=d" }))
            ),
            None,
        ),
        "session.list" => (
            "GET",
            format!(
                "{base}/api/session?{}",
                [
                    search("limit", &json!(5)),
                    search("order", &json!("desc")),
                    search("search", &json!("héllo wörld+?")),
                    search("parentID", &Value::Null),
                    search("archived", &json!(false)),
                ]
                .join("&")
            ),
            None,
        ),
        "session.get" => (
            "GET",
            format!("{base}/api/session/{}", encode_uri_component("ses_1 /?#%")),
            None,
        ),
        "file.read" => (
            "GET",
            format!(
                "{base}/api/fs/read/{}?{}",
                encode_uri("dir/a b/c#?.txt"),
                search("location", &json!({ "directory": "/w" }))
            ),
            None,
        ),
        "session.prompt" => (
            "POST",
            format!("{base}/api/session/ses_1/prompt"),
            Some(
                json!({ "text": "hi", "metadata": { "k": 1 }, "resume": Value::Null }).to_string(),
            ),
        ),
        "experimental.file.write" => (
            "POST",
            format!("{base}/api/experimental/fs/write?path=a.txt"),
            None,
        ),
        "event.subscribe" => (
            "GET",
            format!(
                "{base}/api/event?{}",
                search("types", &json!(["session.created", "rpc.x"]))
            ),
            None,
        ),
        "session.remove" => ("DELETE", format!("{base}/api/session/ses_2"), None),
        "session.prompt numbers" => (
            "POST",
            format!("{base}/api/session/ses_1/prompt"),
            Some(
                json!({
                    "text": "@build x",
                    "agents": [
                        { "name": "build", "mention": { "start": 0, "end": 6, "text": "@build" } },
                        { "name": "plan", "mention": { "start": 1.5, "end": 0, "text": "@plan" } },
                    ],
                })
                .to_string(),
            ),
        ),
        "session.form.reply numbers" => (
            "POST",
            format!("{base}/api/session/ses_1/form/frm_1/reply"),
            Some(
                json!({ "answer": {
                    "count": 3, "ratio": 2.5, "big": 123456789012_i64, "tiny": 0.25, "name": "x",
                } })
                .to_string(),
            ),
        ),
        _ => ("", String::new(), None),
    }
}

#[test]
fn all_ten_recorded_requests_match_typescript() {
    let fixture = fixture();
    let base = "http://127.0.0.1:4096/prefix";
    let records = fixture["requests"].as_array().unwrap();
    assert_eq!(records.len(), 10);
    for record in records {
        let name = record["name"].as_str().unwrap();
        let (method, url, body) = request_spec(name, base);
        assert_eq!(record["method"].as_str().unwrap(), method, "{name} method");
        assert_eq!(record["url"].as_str().unwrap(), url, "{name} url");
        if let Some(expected) = body {
            assert_eq!(record["body"].as_str().unwrap(), expected, "{name} body");
        }
    }
}
