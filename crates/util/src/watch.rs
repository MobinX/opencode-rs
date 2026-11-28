//! Port of `packages/util/src/watch.ts` (50 ms debounced directory watch).

use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher as NotifyWatcher};
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

pub const DEBOUNCE: Duration = Duration::from_millis(50);

#[allow(non_snake_case)]
pub fn OPENCODE_FILEWATCHER_DISABLED() -> bool {
    match std::env::var("OPENCODE_FILEWATCHER_DISABLE")
        .or_else(|_| std::env::var("OPENCODE_DISABLE_FILEWATCHER"))
    {
        Ok(value) => value == "1" || value.eq_ignore_ascii_case("true"),
        Err(_) => false,
    }
}

/// Watch a directory and invoke `handler` at most once per debounce window.
pub fn watch<F>(path: &Path, mut handler: F) -> notify::Result<RecommendedWatcher>
where
    F: FnMut(Event) + Send + 'static,
{
    let (tx, rx) = mpsc::channel::<Event>();
    let mut watcher = RecommendedWatcher::new(
        move |result: notify::Result<Event>| {
            if let Ok(event) = result {
                let _ = tx.send(event);
            }
        },
        Config::default(),
    )?;
    watcher.watch(path, RecursiveMode::Recursive)?;
    std::thread::spawn(move || {
        while let Ok(mut event) = rx.recv() {
            while let Ok(next) = rx.recv_timeout(DEBOUNCE) {
                event = next;
            }
            handler(event);
        }
    });
    Ok(watcher)
}
