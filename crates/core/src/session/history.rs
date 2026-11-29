//! Port of `packages/core/src/session/history.ts` and `search.ts`.

use super::schema::Message;

#[derive(Clone, Debug, Default)]
pub struct History {
    pub messages: Vec<Message>,
}

impl History {
    pub fn append(&mut self, message: Message) {
        self.messages.push(message);
    }

    /// `History.revert(index)` — remove every message from `index` onward.
    pub fn revert(&mut self, index: usize) -> usize {
        if index >= self.messages.len() {
            return 0;
        }
        let removed = self.messages.len() - index;
        self.messages.truncate(index);
        removed
    }

    pub fn last_user_text(&self) -> Option<String> {
        self.messages.iter().rev().find_map(|message| match message {
            Message::User { text, .. } => {
                if text.is_empty() { None } else { Some(text.clone()) }
            }
            Message::Assistant { parts, .. } => {
                let t = message::text_of(parts);
                if t.is_empty() { None } else { Some(t) }
            }
            _ => None,
        })
    }

    pub fn search(&self, query: &str) -> Vec<Message> {
        self.messages
            .iter()
            .filter(|message| message::text_of_parts(message).to_lowercase().contains(&query.to_lowercase()))
            .cloned()
            .collect()
    }
}

mod message {
    use super::super::schema::{Message, Part};

    pub fn text_of(parts: &[Part]) -> String {
        parts
            .iter()
            .filter_map(|part| match part {
                Part::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }

    pub fn text_of_parts(message: &Message) -> String {
        match message {
            Message::User { text, .. } => text.clone(),
            Message::Assistant { parts, .. } => text_of(parts),
            _ => String::new(),
        }
    }
}


#[cfg(test)]
mod tests {
    use super::History;
    use crate::session::message;

    #[test]
    fn revert_and_search() {
        let mut history = History::default();
        history.append(message::user("ses-test", "first message"));
        history.append(message::assistant("ses-test", opencode_protocol::types::Model { model_id: "mock".to_owned(), provider_id: "mock".to_owned() }));
        assert_eq!(history.search("FIRST").len(), 1);
        assert_eq!(history.revert(1), 1);
        assert_eq!(history.messages.len(), 1);
        assert_eq!(history.last_user_text().as_deref(), Some("first message"));
    }
}
