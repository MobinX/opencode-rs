//! Setup cleanup (`Cleanup`) and hook/component disposal (`Registration`).
//!
//! `promise/plugin.ts` lets `setup` return a synchronous or asynchronous
//! cleanup function, and `promise/registration.ts` exposes
//! `Registration { dispose: () => Promise<void> }`. Both are represented here
//! as boxed futures so a native plugin keeps the same lifetime semantics.

use crate::error::Error;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Wake, Waker};
use std::thread::{self, Thread};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
pub type CleanupFuture = BoxFuture<'static, Result<(), Error>>;

/// Run a future to completion without pulling in a runtime. Hosts that already
/// have one should call the `async` APIs instead.
pub fn block_on<F: Future>(future: F) -> F::Output {
    struct ThreadWaker(Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = TaskContext::from_waker(&waker);
    let mut future = Box::pin(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

/// The cleanup a plugin `setup` returns. `Cleanup::none()` is the equivalent
/// of returning `void` from TS.
pub struct Cleanup(Option<Box<dyn FnOnce() -> CleanupFuture + Send>>);

impl Cleanup {
    pub fn none() -> Self {
        Self(None)
    }

    pub fn is_none(&self) -> bool {
        self.0.is_none()
    }

    pub fn into_future(self) -> CleanupFuture {
        match self.0 {
            Some(dispose) => dispose(),
            None => Box::pin(async { Ok(()) }),
        }
    }

    pub async fn call(self) -> Result<(), Error> {
        self.into_future().await
    }

    pub fn call_blocking(self) -> Result<(), Error> {
        block_on(self.call())
    }
}

impl Default for Cleanup {
    fn default() -> Self {
        Self::none()
    }
}

impl<F, Fut> From<F> for Cleanup
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = Result<(), Error>> + Send + 'static,
{
    fn from(dispose: F) -> Self {
        Self(Some(Box::new(move || Box::pin(dispose()))))
    }
}

impl std::fmt::Debug for Cleanup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cleanup").field("present", &self.0.is_some()).finish()
    }
}

static NEXT_REGISTRATION: AtomicU64 = AtomicU64::new(1);

struct RegistrationState {
    id: u64,
    dispose: Mutex<Option<Box<dyn FnOnce() -> CleanupFuture + Send>>>,
    disposed: AtomicBool,
}

/// Live registrations, so a host can dispose everything a plugin created during
/// its setup without each domain exposing its hooks. A registration stays here
/// until it is disposed, like a scope finalizer that outlives a local value.
static LIVE_REGISTRATIONS: Mutex<std::collections::BTreeMap<u64, Arc<RegistrationState>>> =
    Mutex::new(std::collections::BTreeMap::new());

/// A disposable registration. Disposing more than once is a no-op, mirroring
/// the idempotent scope finalizers of an Effect `Registration`.
pub struct Registration {
    state: Arc<RegistrationState>,
}

impl Registration {
    /// A registration whose disposal runs an async function once.
    pub fn new<F, Fut>(dispose: F) -> Self
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        let id = NEXT_REGISTRATION.fetch_add(1, Ordering::Relaxed);
        let state = Arc::new(RegistrationState {
            id,
            dispose: Mutex::new(Some(Box::new(move || Box::pin(dispose())))),
            disposed: AtomicBool::new(false),
        });
        LIVE_REGISTRATIONS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, state.clone());
        Self { state }
    }

    /// The id of the next registration; use with `live_since` to find what a
    /// plugin setup created.
    pub fn next_id() -> u64 {
        NEXT_REGISTRATION.load(Ordering::Relaxed)
    }

    /// Live registrations created after `id` (exclusive), in creation order.
    pub fn live_since(id: u64) -> Vec<Self> {
        let live = LIVE_REGISTRATIONS.lock().unwrap_or_else(|e| e.into_inner());
        live.iter()
            .filter(|(registration_id, _)| **registration_id >= id)
            .map(|(_, state)| Self {
                state: state.clone(),
            })
            .collect()
    }

    /// A registration whose disposal is synchronous.
    pub fn from_fn<F>(dispose: F) -> Self
    where
        F: FnOnce() -> Result<(), Error> + Send + 'static,
    {
        Self::new(move || async move { dispose() })
    }

    /// A no-op registration, useful for domains with no native effect.
    pub fn noop() -> Self {
        Self::from_fn(|| Ok(()))
    }

    pub fn id(&self) -> u64 {
        self.state.id
    }

    pub fn disposed(&self) -> bool {
        self.state.disposed.load(Ordering::Acquire)
    }

    pub async fn dispose(&self) -> Result<(), Error> {
        if self.state.disposed.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let task = self.state.dispose.lock().unwrap_or_else(|e| e.into_inner()).take();
        LIVE_REGISTRATIONS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.state.id);
        match task {
            Some(task) => task().await,
            None => Ok(()),
        }
    }

    pub fn dispose_blocking(&self) -> Result<(), Error> {
        block_on(self.dispose())
    }
}

impl Clone for Registration {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
        }
    }
}

impl std::fmt::Debug for Registration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registration")
            .field("id", &self.id())
            .field("disposed", &self.disposed())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_disposes_exactly_once() {
        let calls = Arc::new(AtomicU64::new(0));
        let counter = calls.clone();
        let registration = Registration::new(move || {
            let counter = counter.clone();
            async move {
                counter.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
        });
        assert!(!registration.disposed());
        registration.dispose_blocking().unwrap();
        registration.dispose_blocking().unwrap();
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(registration.disposed());
    }

    #[test]
    fn cleanup_none_is_a_no_op() {
        let cleanup = Cleanup::from(|| async { Ok(()) });
        cleanup.call_blocking().unwrap();
        Cleanup::none().call_blocking().unwrap();
    }
}
