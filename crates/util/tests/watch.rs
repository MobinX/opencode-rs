//! Debounced file watcher parity (50 ms).

use opencode_util::watch;
use std::sync::mpsc;
use std::time::Duration;

#[test]
fn watches_directory_changes() {
    let dir = std::env::temp_dir().join(format!("opencode-watch-{}", opencode_util::uid("t")));
    std::fs::create_dir_all(&dir).unwrap();
    let (tx, rx) = mpsc::channel();
    let _watcher = watch::watch(&dir, move |event| {
        let _ = tx.send(event);
    })
    .unwrap();

    std::thread::sleep(Duration::from_millis(100));
    std::fs::write(dir.join("changed.txt"), "hello").unwrap();

    let received = rx.recv_timeout(Duration::from_secs(3));
    std::fs::remove_dir_all(dir).unwrap();
    assert!(received.is_ok(), "file watcher did not fire");
}

#[test]
fn honors_disable_environment() {
    std::env::set_var("OPENCODE_FILEWATCHER_DISABLE", "1");
    assert!(watch::OPENCODE_FILEWATCHER_DISABLED());
    std::env::set_var("OPENCODE_FILEWATCHER_DISABLE", "false");
    assert!(!watch::OPENCODE_FILEWATCHER_DISABLED());
    std::env::remove_var("OPENCODE_FILEWATCHER_DISABLE");
}
