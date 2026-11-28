//! Port of `packages/protocol/src/groups/pty_socket.rs`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtySocket {
    pub connected: bool,
}
