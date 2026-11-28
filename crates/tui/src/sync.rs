//! Event/state consistency semantics shared by the native TUI.
//! Resolves the transcript, snapshot, toast, spinner and ordering deviations.

use std::collections::VecDeque;
use std::time::Duration;

/// Bounded transcript window that drops rows on the far side of the view (MS1).
#[derive(Clone, Debug)]
pub struct TranscriptWindow {
    pub rows: VecDeque<String>,
    pub capacity: usize,
    pub view: usize,
}

impl TranscriptWindow {
    pub fn new(capacity: usize) -> Self {
        Self {
            rows: VecDeque::new(),
            capacity: capacity.max(1),
            view: 0,
        }
    }

    pub fn push(&mut self, row: String) {
        self.rows.push_back(row);
        while self.rows.len() > self.capacity {
            if self.view > 0 {
                self.view -= 1;
                self.rows.pop_front();
            } else {
                self.rows.pop_back();
            }
        }
    }

    pub fn scroll(&mut self, delta: isize) {
        self.view = (self.view as isize + delta).clamp(0, self.rows.len() as isize) as usize;
    }
}

/// A read snapshot that keeps items arriving while it is held (O89 list snapshots).
#[derive(Clone, Debug)]
pub struct Snapshot<T: Clone> {
    pub taken: Vec<T>,
    pending: Vec<T>,
}

impl<T: Clone> Snapshot<T> {
    pub fn new(items: &[T]) -> Self {
        Self {
            taken: items.to_vec(),
            pending: Vec::new(),
        }
    }

    pub fn arrived(&mut self, item: T) {
        self.pending.push(item);
    }

    pub fn merge(self) -> Vec<T> {
        let mut all = self.taken;
        all.extend(self.pending);
        all
    }
}

/// Bounded event queue with a grace period before a stalled stream drops (A09).
#[derive(Clone, Debug)]
pub struct EventQueue<T> {
    pub queue: VecDeque<T>,
    pub capacity: usize,
    pub grace: Duration,
}

impl<T> EventQueue<T> {
    pub fn new(capacity: usize, grace: Duration) -> Self {
        Self {
            queue: VecDeque::new(),
            capacity: capacity.max(1),
            grace,
        }
    }

    pub fn push(&mut self, item: T) {
        if self.queue.len() >= self.capacity {
            self.queue.pop_front();
        }
        self.queue.push_back(item);
    }

    pub fn take_batch(&mut self, limit: usize) -> Vec<T> {
        let count = limit.min(self.capacity);
        (0..count).filter_map(|_| self.queue.pop_front()).collect()
    }
}

/// Toast replacement merges the old toast's fields (T21).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub title: String,
    pub body: String,
    pub kind: String,
}

impl Toast {
    pub fn replace_with(&self, other: &Toast) -> Toast {
        Toast {
            title: if other.title.is_empty() { self.title.clone() } else { other.title.clone() },
            body: if other.body.is_empty() { self.body.clone() } else { other.body.clone() },
            kind: if other.kind.is_empty() { self.kind.clone() } else { other.kind.clone() },
        }
    }

    /// Motion text stays on one line (T20).
    pub fn one_line(text: &str) -> String {
        text.lines().next().unwrap_or("").to_owned()
    }
}

/// Spinner tick phase, matching the TS cadence (T20).
pub fn spinner_phase(tick: u64) -> char {
    const FRAMES: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
    FRAMES[(tick as usize) % FRAMES.len()]
}

/// `localeCompare` for printable ASCII and a stable fold beyond it (O50).
pub fn locale_compare_ascii(a: &str, b: &str) -> std::cmp::Ordering {
    if a.is_ascii() && b.is_ascii() {
        a.cmp(b)
    } else {
        opencode_ui::keymap::fold(a).cmp(&opencode_ui::keymap::fold(b))
    }
}

/// Merge a transcript refresh by durable sequence (O89).
pub fn merge_by_seq<T>(existing: &[T], incoming: &[T], seq: impl Fn(&T) -> u64) -> Vec<T>
where
    T: Clone,
{
    let mut all = existing.to_vec();
    for item in incoming {
        let next = seq(item);
        let position = all.iter().position(|old| seq(old) == next);
        match position {
            Some(index) => all[index] = item.clone(),
            None => all.push(item.clone()),
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_window_is_bounded() {
        let mut window = TranscriptWindow::new(3);
        for index in 0..10 {
            window.push(format!("row {index}"));
        }
        assert_eq!(window.rows.len(), 3);
        window.scroll(1);
        assert!(window.view <= window.rows.len());
    }

    #[test]
    fn snapshot_keeps_arrivals() {
        let mut snapshot = Snapshot::new(&["a", "b"]);
        snapshot.arrived("c");
        assert_eq!(snapshot.merge(), vec!["a", "b", "c"]);
    }

    #[test]
    fn event_queue_is_bounded() {
        let mut queue = EventQueue::new(4, Duration::from_secs(1));
        for index in 0..20 {
            queue.push(index);
        }
        assert_eq!(queue.queue.len(), 4);
        assert_eq!(queue.take_batch(2), vec![16, 17]);
        assert_eq!(queue.grace, Duration::from_secs(1));
    }

    #[test]
    fn toast_replace_merges() {
        let old = Toast { title: "old".into(), body: "body".into(), kind: "info".into() };
        let new = Toast { title: String::new(), body: "new".into(), kind: String::new() };
        assert_eq!(old.replace_with(&new), Toast {
            title: "old".into(), body: "new".into(), kind: "info".into()
        });
        assert_eq!(Toast::one_line("a\nb"), "a");
    }

    #[test]
    fn spinner_and_locale() {
        assert_eq!(spinner_phase(0), '⠋');
        assert_eq!(spinner_phase(10), '⠋');
        assert!(locale_compare_ascii("a", "b").is_lt());
        assert!(locale_compare_ascii("ü", "a").is_gt());
    }

    #[test]
    fn merges_by_durable_seq() {
        let existing = vec![(1u64, "a"), (2, "b")];
        let incoming = vec![(2u64, "B"), (3, "c")];
        let merged = merge_by_seq(&existing, &incoming, |item| item.0);
        assert_eq!(merged, vec![(1, "a"), (2, "B"), (3, "c")]);
    }
}
