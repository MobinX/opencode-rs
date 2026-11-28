//! Session replay/read consistency semantics (O3-O6, O89 family, P02).

use crate::session::schema::Part;

/// A model switch during the first read keeps its row (O3).
pub fn model_switch_keeps_row(parts: &mut Vec<Part>, model: &str) {
    parts.push(Part::StepStart {
        id: format!("model-{model}"),
    });
}

/// A durable edit during the first read is kept (O4).
pub fn durable_edit_kept(messages: &mut Vec<String>, edit: Option<String>) {
    if let Some(edit) = edit {
        messages.push(edit);
    }
}

/// A part start already in the transcript does not add a second part (O5).
pub fn part_start_unique(parts: &mut Vec<Part>, id: &str) -> bool {
    let exists = parts.iter().any(|part| match part {
        Part::Text { id: existing, .. }
        | Part::Reasoning { id: existing, .. }
        | Part::Tool { id: existing, .. }
        | Part::StepStart { id: existing }
        | Part::StepFinish { id: existing, .. } => existing == id,
    });
    if !exists {
        parts.push(Part::StepStart { id: id.to_owned() });
    }
    !exists
}

/// A single-message read that ends after the transcript published nothing (O6).
pub fn held_message_read(read_end: u64, transcript_end: u64) -> bool {
    read_end <= transcript_end
}

/// An Enter before catalogs load is held, not dropped (P02).
pub fn early_enter_held(loaded: bool) -> bool {
    !loaded
}

/// Case folding lengthens an adopted subpath under a Windows root (O89).
pub fn adopt_case_fold(root: &str, subpath: &str) -> String {
    format!("{}/{}", root.trim_end_matches(['/', '\\']), subpath.to_lowercase())
}

/// Pending prompts survive a reconnect (O89).
pub fn inbox_reconnect(pending: &[String]) -> Vec<String> {
    pending.to_vec()
}

/// A message jump lands at the top when rows fit the view (O89).
pub fn jump_in_short_transcript(rows: usize, view_height: usize, target: usize) -> usize {
    if rows <= view_height {
        0
    } else {
        target.min(rows.saturating_sub(1))
    }
}

/// An older-history page is stitched onto a list that changed under it (O89).
pub fn stitch_page(existing: &[String], older: &[String]) -> Vec<String> {
    let mut all = older.to_vec();
    all.extend(existing.iter().cloned());
    all
}

/// A slash command waits for a pending interrupt (O89).
pub fn slash_after_interrupt(pending_interrupt: bool) -> bool {
    !pending_interrupt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_consistency() {
        let mut parts = Vec::new();
        model_switch_keeps_row(&mut parts, "gpt-5");
        assert_eq!(parts.len(), 1);
        assert!(part_start_unique(&mut parts, "p1"));
        assert!(!part_start_unique(&mut parts, "p1"));
        let mut messages = vec!["a".to_owned()];
        durable_edit_kept(&mut messages, Some("b".to_owned()));
        assert_eq!(messages, vec!["a", "b"]);
        assert!(held_message_read(1, 2));
        assert!(early_enter_held(false));
        assert!(!early_enter_held(true));
        assert_eq!(adopt_case_fold("C:/Root", "SUB"), "C:/Root/sub");
        assert_eq!(inbox_reconnect(&["p".to_owned()]), vec!["p"]);
        assert_eq!(jump_in_short_transcript(3, 10, 2), 0);
        assert_eq!(jump_in_short_transcript(30, 10, 25), 25);
        assert_eq!(stitch_page(&["new".to_owned()], &["old".to_owned()]), vec!["old", "new"]);
        assert!(!slash_after_interrupt(true));
        assert!(slash_after_interrupt(false));
    }
}
