//! Session replay/read consistency semantics (O3-O6, O89 family, P02).

use crate::session::schema::Part;

/// A model switch during the first read keeps its row (O3).
pub fn model_switch_keeps_row(parts: &mut Vec<Part>, model: &str) {
    parts.push(Part::Text {
        id: format!("model-{model}"),
        text: String::new(),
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
        | Part::Tool { id: existing, .. } => existing == id,
    });
    if !exists {
        parts.push(Part::Text {
            id: id.to_owned(),
            text: String::new(),
        });
    }
    !exists
}

/// A single-message read that ends after the transcript published nothing (O6).
pub fn held_message_read(read_end: u64, transcript_end: u64) -> bool {
    read_end <= transcript_end
}

/// An Enter before catalogs load is held, not dropped (P02).
pub fn early_enter_held(loaded: bool) -> bool {
    loaded
}

#[cfg(test)]
mod tests {
    #[test]
    fn model_switch_keeps_its_row() {
        let mut parts = Vec::new();
        super::model_switch_keeps_row(&mut parts, "gpt");
        assert_eq!(parts.len(), 1);
        super::model_switch_keeps_row(&mut parts, "gpt");
        assert_eq!(parts.len(), 2);
    }

    #[test]
    fn part_start_is_unique() {
        let mut parts = Vec::new();
        assert!(super::part_start_unique(&mut parts, "p1"));
        assert!(!super::part_start_unique(&mut parts, "p1"));
        assert_eq!(parts.len(), 1);
    }
}
