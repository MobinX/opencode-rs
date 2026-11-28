//! Port of `packages/core/src/effect/**`.
//! The Effect runtime is replaced by `async`/`Result`; the module keeps the TS name.

pub type Runtime = ();

/// `Effect.runPromise` equivalent used by the CLI.
pub async fn run_promise<F, T>(future: F) -> T
where
    F: std::future::Future<Output = T>,
{
    future.await
}
