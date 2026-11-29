//! Runtime hooks and stateful transforms with scoped disposal.
//!
//! `promise/registration.ts` defines `Hooks<Spec>` and `Transform<Input>`:
//! both return a `Registration` whose `dispose` removes the contribution.

use crate::error::Error;
use crate::registration::Registration;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

static NEXT_HOOK: AtomicU64 = AtomicU64::new(1);

/// Ordered runtime hooks. Disposing a registration removes exactly that hook.
#[derive(Clone)]
pub struct HookStore<S> {
    hooks: Arc<std::sync::RwLock<BTreeMap<u64, Arc<dyn Fn(&S) -> Result<(), Error> + Send + Sync>>>>,
}

impl<S> Default for HookStore<S> {
    fn default() -> Self {
        Self {
            hooks: Arc::new(std::sync::RwLock::new(BTreeMap::new())),
        }
    }
}

impl<S: 'static> HookStore<S> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add<F>(&self, callback: F) -> Registration
    where
        F: Fn(&S) -> Result<(), Error> + Send + Sync + 'static,
    {
        let id = NEXT_HOOK.fetch_add(1, Ordering::Relaxed);
        self.hooks
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, Arc::new(callback));
        let hooks = self.hooks.clone();
        Registration::from_fn(move || {
            hooks.write().unwrap_or_else(|e| e.into_inner()).remove(&id);
            Ok(())
        })
    }

    /// Invoke hooks in registration order; the first failure stops the chain.
    pub fn invoke(&self, input: &S) -> Result<(), Error> {
        let snapshot: Vec<_> = self
            .hooks
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        for hook in snapshot {
            hook(input)?;
        }
        Ok(())
    }

    pub fn invoke_all(&self, input: &S) -> Vec<Error> {
        let snapshot: Vec<_> = self
            .hooks
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        snapshot.iter().filter_map(|hook| hook(input).err()).collect()
    }

    pub fn len(&self) -> usize {
        self.hooks.read().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&self) {
        self.hooks.write().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

impl<S: 'static> std::fmt::Debug for HookStore<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HookStore").field("len", &self.len()).finish()
    }
}

/// Mutable hooks, used by permission evaluation where a callback edits the
/// evaluation it receives (`effect` and `message`).
#[derive(Clone)]
pub struct HookStoreMut<S> {
    hooks: Arc<std::sync::RwLock<BTreeMap<u64, Arc<dyn Fn(&mut S) -> Result<(), Error> + Send + Sync>>>>,
}

impl<S> Default for HookStoreMut<S> {
    fn default() -> Self {
        Self {
            hooks: Arc::new(std::sync::RwLock::new(BTreeMap::new())),
        }
    }
}

impl<S: 'static> HookStoreMut<S> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add<F>(&self, callback: F) -> Registration
    where
        F: Fn(&mut S) -> Result<(), Error> + Send + Sync + 'static,
    {
        let id = NEXT_HOOK.fetch_add(1, Ordering::Relaxed);
        self.hooks
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, Arc::new(callback));
        let hooks = self.hooks.clone();
        Registration::from_fn(move || {
            hooks.write().unwrap_or_else(|e| e.into_inner()).remove(&id);
            Ok(())
        })
    }

    pub fn invoke(&self, input: &mut S) -> Result<(), Error> {
        let snapshot: Vec<_> = self
            .hooks
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        for hook in snapshot {
            hook(input)?;
        }
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.hooks.read().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<S: 'static> std::fmt::Debug for HookStoreMut<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HookStoreMut").field("len", &self.len()).finish()
    }
}

/// Stateful transforms, applied in registration order on every `reload`.
#[derive(Clone)]
pub struct TransformStore<E> {
    transforms: Arc<std::sync::RwLock<BTreeMap<u64, Arc<dyn Fn(&mut E) + Send + Sync>>>>,
}

impl<E> Default for TransformStore<E> {
    fn default() -> Self {
        Self {
            transforms: Arc::new(std::sync::RwLock::new(BTreeMap::new())),
        }
    }
}

impl<E: 'static> TransformStore<E> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add<F>(&self, callback: F) -> Registration
    where
        F: Fn(&mut E) + Send + Sync + 'static,
    {
        let id = NEXT_HOOK.fetch_add(1, Ordering::Relaxed);
        self.transforms
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, Arc::new(callback));
        let transforms = self.transforms.clone();
        Registration::from_fn(move || {
            transforms.write().unwrap_or_else(|e| e.into_inner()).remove(&id);
            Ok(())
        })
    }

    pub fn apply_all(&self, editor: &mut E) {
        let snapshot: Vec<_> = self
            .transforms
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        for transform in snapshot {
            transform(editor);
        }
    }

    pub fn len(&self) -> usize {
        self.transforms.read().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&self) {
        self.transforms.write().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

impl<E: 'static> std::fmt::Debug for TransformStore<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TransformStore").field("len", &self.len()).finish()
    }
}

/// A reloadable domain: a source snapshot plus ordered transforms.
pub struct TransformDomain<E>
where
    E: Clone + Default + Send + Sync + 'static,
{
    source: std::sync::RwLock<Arc<dyn Fn() -> E + Send + Sync>>,
    transforms: TransformStore<E>,
    current: std::sync::RwLock<E>,
    generation: AtomicU64,
}

impl<E> Default for TransformDomain<E>
where
    E: Clone + Default + Send + Sync + 'static,
{
    fn default() -> Self {
        Self::with_source(|| E::default())
    }
}

impl<E> Clone for TransformDomain<E>
where
    E: Clone + Default + Send + Sync + 'static,
{
    fn clone(&self) -> Self {
        Self {
            source: std::sync::RwLock::new(
                self.source.read().unwrap_or_else(|e| e.into_inner()).clone(),
            ),
            transforms: self.transforms.clone(),
            current: std::sync::RwLock::new(
                self.current.read().unwrap_or_else(|e| e.into_inner()).clone(),
            ),
            generation: AtomicU64::new(self.generation.load(Ordering::Acquire)),
        }
    }
}

impl<E> TransformDomain<E>
where
    E: Clone + Default + Send + Sync + 'static,
{
    /// Replace the base snapshot provider (used by the host to supply live
    /// tools, providers, agents, ...). Existing transforms survive.
    pub fn with_source<F>(source: F) -> Self
    where
        F: Fn() -> E + Send + Sync + 'static,
    {
        Self {
            source: std::sync::RwLock::new(Arc::new(source)),
            transforms: TransformStore::new(),
            current: std::sync::RwLock::new(E::default()),
            generation: AtomicU64::new(0),
        }
    }

    pub fn set_source<F>(&self, source: F)
    where
        F: Fn() -> E + Send + Sync + 'static,
    {
        *self.source.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(source);
    }

    /// `ctx.<domain>.transform(editor)` — adding a transform also rebuilds the
    /// domain, as TS runs transforms immediately when registered.
    pub fn transform<F>(&self, callback: F) -> Registration
    where
        F: Fn(&mut E) + Send + Sync + 'static,
    {
        let registration = self.transforms.add(callback);
        let _ = self.reload();
        registration
    }

    /// Rerun every transform from a fresh source snapshot.
    pub fn reload(&self) -> Result<(), Error> {
        let source = self.source.read().unwrap_or_else(|e| e.into_inner()).clone();
        let mut editor = source();
        self.transforms.apply_all(&mut editor);
        *self.current.write().unwrap_or_else(|e| e.into_inner()) = editor;
        self.generation.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }

    /// Effect hosts can await a native reload; transforms themselves are
    /// synchronous in the native ABI.
    pub async fn reload_async(&self) -> Result<(), Error> {
        self.reload()
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub fn snapshot(&self) -> E {
        self.current.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn with_editor<R>(&self, callback: impl FnOnce(&E) -> R) -> R {
        callback(&self.current.read().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn transforms(&self) -> &TransformStore<E> {
        &self.transforms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooks_dispose_and_preserve_order() {
        let store: HookStore<String> = HookStore::new();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let first = seen.clone();
        let one = store.add(move |input: &String| {
            first.lock().unwrap().push(format!("one:{input}"));
            Ok(())
        });
        let second = seen.clone();
        let two = store.add(move |input: &String| {
            second.lock().unwrap().push(format!("two:{input}"));
            Ok(())
        });
        store.invoke(&"x".to_owned()).unwrap();
        assert_eq!(*seen.lock().unwrap(), vec!["one:x", "two:x"]);
        one.dispose_blocking().unwrap();
        store.invoke(&"y".to_owned()).unwrap();
        assert_eq!(*seen.lock().unwrap(), vec!["one:x", "two:x", "two:y"]);
        two.dispose_blocking().unwrap();
        assert!(store.is_empty());
    }

    #[test]
    fn reload_reruns_transforms_after_disposal() {
        let domain: TransformDomain<Vec<String>> = TransformDomain::with_source(|| vec!["base".into()]);
        let registration = domain.transform(|editor: &mut Vec<String>| editor.push("extra".into()));
        assert_eq!(domain.snapshot(), vec!["base", "extra"]);
        registration.dispose_blocking().unwrap();
        domain.reload().unwrap();
        assert_eq!(domain.snapshot(), vec!["base"]);
    }
}
