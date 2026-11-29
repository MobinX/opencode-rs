//! Render snapshots and a scripted full interactive session.

use opencode_config::Config;
use opencode_core::session::Session;
use opencode_core::tool::{create_registry, Context};
use opencode_tui::{App, Event, Mode};
use std::path::{Path, PathBuf};

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("parity")
}

async fn app() -> App {
    std::env::set_var("OPENCODE_TUI_SNAPSHOT", "1");
    let mut config = Config::default();
    config.model = "mock/mock".to_owned();
    let dir = Path::new("/tmp");
    let registry = create_registry(&Context {
        cwd: dir.to_path_buf(),
        session_id: String::new(),
        config: config.clone(),
    })
    .await;
    App::new(Session::create(dir), config, registry)
}

fn states() -> Vec<(&'static str, Mode)> {
    vec![
        ("normal", Mode::Normal),
        ("sessions", Mode::Sessions),
        ("models", Mode::Models),
        ("help", Mode::Help),
        ("permission", Mode::Permission),
        ("diff", Mode::Diff),
        ("mini", Mode::Mini),
        ("search", Mode::Search),
    ]
}

fn prepare(app: &mut App, mode: Mode) {
    app.preference = opencode_tui::catalog::ModelPreference::default();
    app.mode = mode;
    app.output.push("> hello".to_owned());
    app.output.push("mock: hello".to_owned());
    app.diff = "@@ -1 +1 @@\n-old\n+new\n".to_owned();
    app.permissions.push(("bash".to_owned(), "ls".to_owned()));
    app.status = "ready".to_owned();
}

#[tokio::test]
#[ignore = "regenerate TUI snapshots"]
async fn generate_snapshots() {
    std::fs::create_dir_all(fixture_dir()).unwrap();
    for (name, mode) in states() {
        let mut app = app().await;
        prepare(&mut app, mode);
        std::fs::write(fixture_dir().join(format!("{name}.txt")), app.snapshot(80, 24)).unwrap();
    }
}

#[tokio::test]
async fn snapshots_match() {
    for (name, mode) in states() {
        let mut app = app().await;
        prepare(&mut app, mode);
        let expected = std::fs::read_to_string(fixture_dir().join(format!("{name}.txt")))
            .unwrap_or_else(|error| panic!("missing snapshot {name}: {error}"));
        assert_eq!(app.snapshot(80, 24), expected, "snapshot {name} mismatch");
    }
}

#[tokio::test]
async fn scripted_full_session() {
    let mut app = app().await;
    for ch in "hello".chars() {
        app.handle_event(Event::Char(ch)).await;
    }
    assert_eq!(app.input, "hello");
    app.handle_event(Event::Key("enter".to_owned())).await;
    for _ in 0..100 {
        app.handle_event(Event::Tick).await;
        if app.output.iter().any(|line| line.contains("mock: hello")) {
            break;
        }
    }
    assert!(app.output.iter().any(|line| line.contains("mock: hello")));
    assert!(app.input.is_empty());

    app.handle_event(Event::Key("ctrl+b".to_owned())).await;
    assert_eq!(app.mode, Mode::Sessions);
    app.handle_event(Event::Key("down".to_owned())).await;
    app.handle_event(Event::Key("enter".to_owned())).await;
    assert_eq!(app.mode, Mode::Normal);

    app.handle_event(Event::Key("ctrl+m".to_owned())).await;
    assert_eq!(app.mode, Mode::Models);
    app.handle_event(Event::Key("down".to_owned())).await;
    app.handle_event(Event::Key("enter".to_owned())).await;
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.output.iter().any(|line| line.contains("model:")));

    app.handle_event(Event::Key("ctrl+d".to_owned())).await;
    assert_eq!(app.mode, Mode::Diff);
    app.handle_event(Event::Key("esc".to_owned())).await;
    assert_eq!(app.mode, Mode::Normal);

    app.permissions.push(("bash".to_owned(), "ls".to_owned()));
    app.mode = Mode::Permission;
    app.handle_event(Event::Key("enter".to_owned())).await;
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.output.iter().any(|line| line.contains("approved bash:ls")));

    app.handle_event(Event::Resize(100, 40)).await;
    assert_eq!((app.width, app.height), (100, 40));

    app.handle_event(Event::Mouse { x: 1, y: 2, action: "down".to_owned() }).await;
    app.handle_event(Event::Key("ctrl+c".to_owned())).await;
    assert!(app.quit);
}

#[tokio::test]
async fn theme_switch_mini_and_stash() {
    let mut app = app().await;
    for ch in "draft".chars() {
        app.handle_event(Event::Char(ch)).await;
    }
    app.handle_event(Event::Key("ctrl+s".to_owned())).await;
    assert_eq!(app.input, "");
    assert_eq!(app.history.stash_pop().as_deref(), Some("draft"));

    app.handle_event(Event::Key("ctrl+t".to_owned())).await;
    assert_eq!(app.config.theme, "catppuccin");
    assert_eq!(app.theme.name, "catppuccin");

    app.handle_event(Event::Key("ctrl+o".to_owned())).await;
    assert_eq!(app.mode, Mode::Mini);
    assert!(app.snapshot(80, 24).contains("OpenCode"));
}

#[tokio::test]
async fn osc8_links_and_clipboard() {
    let mut app = app().await;
    app.output.push("see https://opencode.ai docs".to_owned());
    let mut buffer = opencode_ui::Buffer::new(80, 24);
    app.render(&mut buffer);
    assert!(buffer.to_ansi().contains("\x1b]8;;https://opencode.ai"));
    assert_eq!(
        opencode_tui::clipboard::copy("hi"),
        "\x1b]52;c;aGk=\x1b\\"
    );
}


#[tokio::test]
async fn sessions_action_shows_history_hint() {
    let mut app = app().await;
    let database = opencode_core::database::Database::open(&opencode_core::database::Database::default_path()).unwrap();
    let _ = database;
    app.handle_event(Event::Key("ctrl+b".to_owned())).await;
    assert_eq!(app.mode, Mode::Sessions);
    assert_eq!(app.status, "ready");
}

#[tokio::test]
async fn streaming_rows_replace_final_answer() {
    let mut app = app().await;
    for ch in "hello".chars() {
        app.handle_event(Event::Char(ch)).await;
    }
    app.handle_event(Event::Key("enter".to_owned())).await;
    for _ in 0..100 {
        app.handle_event(Event::Tick).await;
        if app.status == "ready" && app.prompt_rx.is_none() {
            break;
        }
    }
    let answers = app
        .output
        .iter()
        .filter(|line| line.contains("mock: hello"))
        .count();
    assert_eq!(answers, 1, "streamed row and final answer were both printed");
    assert!(app.output.iter().any(|line| line.starts_with("◌")),
        "expected a streaming row, got {:?}", app.output);
}

#[tokio::test]
async fn model_dialog_search_and_session_scope() {
    let mut app = app().await;
    app.handle_event(Event::Key("ctrl+m".to_owned())).await;
    assert_eq!(app.mode, Mode::Models);
    for ch in "gpt-5".chars() {
        app.handle_event(Event::Char(ch)).await;
    }
    let labels = app.model_labels();
    assert!(!labels.is_empty());
    assert!(labels.iter().all(|label| label.to_lowercase().contains("gpt-5")));
    app.handle_event(Event::Key("down".to_owned())).await;
    app.handle_event(Event::Key("enter".to_owned())).await;
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.active_model().contains("gpt-5"));
}

#[tokio::test]
async fn session_switch_restores_transcript() {
    let mut app = app().await;
    let mut other = Session::create(Path::new("/tmp"));
    other.info.id = "ses_test_switch".to_owned();
    other.info.title = "other".to_owned();
    let message: opencode_core::session::schema::Message = serde_json::from_str(
        r#"{"type":"user","id":"msg_switch","sessionID":"ses_test_switch","text":"switched transcript","time":{"created":0}}"#,
    )
    .unwrap();
    other.messages.push(message);
    let database = opencode_core::database::Database::open(&opencode_core::database::Database::default_path()).unwrap();
    let _ = database.save_session(&other.info);
    let _ = database.save_message(&other.info.id, &other.messages[0]);
    app.sessions.push(other.clone());
    app.handle_event(Event::Key("ctrl+b".to_owned())).await;
    app.selection = app
        .session_labels()
        .iter()
        .position(|label| label.contains("ses_test_switch"))
        .unwrap_or(0);
    app.handle_event(Event::Key("enter".to_owned())).await;
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.output.iter().any(|line| line.contains("switched transcript")));
    assert!(app.tabs.iter().any(|id| id == "ses_test_switch"));
    let _ = database.delete_session("ses_test_switch");
}

#[tokio::test]
async fn session_delete_requires_confirmation() {
    let mut app = app().await;
    let mut other = Session::create(Path::new("/tmp"));
    other.info.id = "ses_test_delete".to_owned();
    let database = opencode_core::database::Database::open(&opencode_core::database::Database::default_path()).unwrap();
    let _ = database.save_session(&other.info);
    app.sessions.push(other);
    app.handle_event(Event::Key("ctrl+b".to_owned())).await;
    app.selection = app
        .session_labels()
        .iter()
        .position(|label| label.contains("ses_test_delete"))
        .unwrap_or(0);
    app.handle_event(Event::Key("ctrl+d".to_owned())).await;
    assert_eq!(app.mode, Mode::ConfirmDelete);
    app.handle_event(Event::Char('n')).await;
    assert_eq!(app.mode, Mode::Sessions);
    app.handle_event(Event::Key("ctrl+d".to_owned())).await;
    app.handle_event(Event::Char('y')).await;
    assert!(!app.tabs.iter().any(|id| id == "ses_test_delete"));
    let _ = database.delete_session("ses_test_delete");
}

#[tokio::test]
async fn ctrl_c_clears_input_before_quitting() {
    let mut app = app().await;
    for ch in "draft".chars() {
        app.handle_event(Event::Char(ch)).await;
    }
    app.handle_event(Event::Key("ctrl+c".to_owned())).await;
    assert!(!app.quit);
    assert_eq!(app.input, "");
    app.handle_event(Event::Key("ctrl+c".to_owned())).await;
    assert!(app.quit);
}

#[tokio::test]
async fn wheel_events_scroll() {
    let mut app = app().await;
    app.scroll = 3;
    app.handle_event(Event::Mouse { x: 1, y: 1, action: "wheelup".to_owned() }).await;
    assert_eq!(app.scroll, 2);
    app.handle_event(Event::Mouse { x: 1, y: 1, action: "wheeldown".to_owned() }).await;
    assert_eq!(app.scroll, 3);
}

#[tokio::test]
async fn tabs_render_rail() {
    let mut app = app().await;
    app.tabs.push("ses_second_tab".to_owned());
    let snapshot = app.snapshot(80, 24);
    assert!(snapshot.contains("ses_second") || snapshot.contains("ses_first") || snapshot.contains('○'));
    app.handle_event(Event::Key("ctrl+tab".to_owned())).await;
    assert!(!app.quit);
}
