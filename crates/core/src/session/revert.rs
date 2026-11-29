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
    session.info.touch(opencode_util::now_ms() as i64);
    session.bus.publish(crate::event::session_updated(
        serde_json::to_value(&session.info).unwrap_or_default(),
    ));
    removed
}
