//! Port of `packages/core/src/bus.ts`.

use crate::event::Event;
use tokio::sync::broadcast;

#[derive(Clone)]
pub struct Bus {
    tx: broadcast::Sender<Event>,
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

    pub fn publish(&self, event: Event) {
        let _ = self.tx.send(event);
    }

    pub fn try_recv(&self) -> Option<Event> {
        self.tx.subscribe().try_recv().ok()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.tx.subscribe()
    }
}


#[cfg(test)]
mod tests {
    use super::Bus;
    use crate::event::Event;

    #[test]
    fn queue_is_bounded() {
        let bus = Bus::new();
        for _ in 0..1000 {
            bus.publish(Event::PtyStarted { id: "pty".to_owned() });
        }
        let receiver = bus.subscribe();
        assert!(receiver.len() <= 256);
    }
}
