//! Port of `packages/core/src/session/revert.ts`.

use super::session::Session;

/// Revert a session to the state before message `index` and return the number
/// of removed messages.
pub fn to_message(session: &mut Session, index: usize) -> usize {
    if index >= session.messages.len() {
        return 0;
    }
    let removed = session.messages.len() - index;
    session.messages.truncate(index);
    session.info.updated_at = opencode_util::now_ms();
    session.bus.publish(crate::event::Event::SessionUpdated {
        session_id: session.info.id.clone(),
    });
    removed
}
