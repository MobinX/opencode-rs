//! Port of `packages/core/src/bus.ts`.

use crate::event::Payload;
use tokio::sync::broadcast;

#[derive(Clone)]
pub struct Bus {
    tx: broadcast::Sender<Payload>,
}

impl Default for Bus {
    fn default() -> Self {
        let (tx, _) = broadcast::channel(256);
        Self { tx }
    }
}

impl Bus {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn publish(&self, event: Payload) {
        let _ = self.tx.send(event);
    }

    pub fn try_recv(&self) -> Option<Payload> {
        self.tx.subscribe().try_recv().ok()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Payload> {
        self.tx.subscribe()
    }

    /// Number of live subscribers — used by the form service to detect that no
    /// client can display a question (TS `cancelUnshown`).
    pub fn receiver_count(&self) -> usize {
        self.tx.receiver_count()
    }
}


#[cfg(test)]
mod tests {
    use super::Bus;
    use crate::event::Payload;

    #[test]
    fn queue_is_bounded() {
        let bus = Bus::new();
        for _ in 0..1000 {
            bus.publish(Payload {
                r#type: crate::event::Event::SessionExecutionSucceeded,
                data: serde_json::json!({ "sessionID": "ses_test" }),
            });
        }
        let receiver = bus.subscribe();
        assert!(receiver.len() <= 256);
    }
}
