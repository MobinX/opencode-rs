//! Native runtime identity, module versioning, plugin manifests and
//! digest-style source tracking for hot reload.

use crate::abi::Abi;
use crate::error::Error;
use crate::registration::Registration;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

/// Native counterpart of `host.ts` manifest resolution: `plugin.json`
/// (or a `package.json` name/exports) names the plugin and its entrypoints.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    /// Shared library loaded by the native host.
    pub library: String,
    /// Named entrypoints, mirroring TS `exports` (`server`, `tui`, `rpc`, `gui`).
    pub entrypoints: BTreeMap<String, String>,
    pub options: Value,
}

impl Manifest {
    pub fn from_json(value: &Value) -> Self {
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| value.get("name").and_then(Value::as_str))
            .unwrap_or_default()
            .to_owned();
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&id)
            .to_owned();
        let library = value
            .get("library")
            .or_else(|| value.get("main"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let mut entrypoints = BTreeMap::new();
        if let Some(exports) = value.get("exports").or_else(|| value.get("entrypoints")) {
            match exports {
                Value::Object(object) => {
                    for (key, entry) in object {
                        if let Some(path) = entry.as_str() {
                            entrypoints.insert(key.clone(), path.to_owned());
                        }
                    }
                }
                Value::String(path) => {
                    entrypoints.insert("server".into(), path.clone());
                }
                _ => {}
            }
        }
        Self {
            id,
            name,
            library,
            entrypoints,
            options: value.get("options").cloned().unwrap_or_else(|| json!({})),
        }
    }

    /// Read `plugin.json`, falling back to `package.json` for a TS-shaped
    /// local directory.
    pub fn load(directory: &Path) -> Result<Self, Error> {
        for filename in ["plugin.json", "package.json"] {
            let path = directory.join(filename);
            if !path.exists() {
                continue;
            }
            let contents = std::fs::read_to_string(&path).map_err(|e| Error::Storage(e.to_string()))?;
            let value: Value = serde_json::from_str(&contents).map_err(Error::from)?;
            return Ok(Self::from_json(&value));
        }
        Err(Error::NotFound(format!("no plugin manifest in {}", directory.display())))
    }

    pub fn to_json(&self) -> Value {
        let mut exports = Map::new();
        for (key, value) in &self.entrypoints {
            exports.insert(key.clone(), Value::String(value.clone()));
        }
        json!({
            "id": self.id,
            "name": self.name,
            "library": self.library,
            "exports": Value::Object(exports),
            "options": self.options,
        })
    }

    /// Conventional TS entrypoint names, even when the manifest omits them.
    pub fn resolve(&self, entrypoint: &str) -> Option<&str> {
        self.entrypoints
            .get(entrypoint)
            .map(String::as_str)
            .or_else(|| match entrypoint {
                "server" => self.entrypoints.get("").map(String::as_str),
                _ => None,
            })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeInfo {
    pub name: String,
    pub version: String,
    pub channel: String,
    pub abi: Abi,
}

impl RuntimeInfo {
    pub fn current() -> Self {
        Self {
            name: "opencode-rust".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            channel: "native".into(),
            abi: Abi::current(),
        }
    }
}

impl Default for RuntimeInfo {
    fn default() -> Self {
        Self::current()
    }
}

/// One loaded native module. Modules are isolated: each owns its identity,
/// runtime version and manifest rather than sharing mutable global state.
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub id: String,
    pub name: String,
    pub version: String,
    pub runtime: RuntimeInfo,
    pub manifest: Manifest,
}

#[derive(Clone, Default)]
pub struct ModuleRegistry {
    modules: Arc<std::sync::RwLock<BTreeMap<String, Module>>>,
}

impl ModuleRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, module: Module) -> Result<(), Error> {
        if module.runtime.abi.major != Abi::current().major {
            return Err(Error::Unsupported(format!(
                "module {} requires ABI {}.x",
                module.id, module.runtime.abi.major
            )));
        }
        self.modules
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(module.id.clone(), module);
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<Module> {
        self.modules.read().unwrap_or_else(|e| e.into_inner()).get(id).cloned()
    }

    pub fn list(&self) -> Vec<Module> {
        self.modules.read().unwrap_or_else(|e| e.into_inner()).values().cloned().collect()
    }

    pub fn remove(&self, id: &str) -> Option<Module> {
        self.modules.write().unwrap_or_else(|e| e.into_inner()).remove(id)
    }
}

impl std::fmt::Debug for ModuleRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModuleRegistry").field("modules", &self.list().len()).finish()
    }
}

// ---------------------------------------------------------------------------
// Source tracking

#[derive(Clone, Debug, PartialEq)]
struct Fingerprint {
    modified: u128,
    len: u64,
}

impl Fingerprint {
    fn of(path: &Path) -> Self {
        match std::fs::metadata(path) {
            Ok(metadata) => Self {
                modified: metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|duration| duration.as_nanos())
                    .unwrap_or(0),
                len: metadata.len(),
            },
            Err(_) => Self {
                modified: 0,
                len: 0,
            },
        }
    }
}

#[derive(Clone, Debug)]
struct SourceState {
    fingerprint: Fingerprint,
    version: u64,
    cleanups: Vec<Registration>,
}

/// Digest-style source cache: `track` records a file fingerprint, `refresh`
/// reports changed files and disposes their previous generation's cleanups.
/// The host decides when to call `refresh` (poll, watcher or explicit reload).
#[derive(Clone, Default)]
pub struct SourceCache {
    entries: Arc<std::sync::Mutex<BTreeMap<PathBuf, SourceState>>>,
    next_version: Arc<AtomicU64>,
}

impl SourceCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn track(&self, path: impl AsRef<Path>) -> u64 {
        let path = path.as_ref().to_path_buf();
        let fingerprint = Fingerprint::of(&path);
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(state) = entries.get_mut(&path) {
            if state.fingerprint != fingerprint {
                state.fingerprint = fingerprint;
                state.version = self.next_version.fetch_add(1, Ordering::Relaxed) + 1;
                for cleanup in state.cleanups.drain(..) {
                    let _ = cleanup.dispose_blocking();
                }
            }
            state.version
        } else {
            let version = self.next_version.fetch_add(1, Ordering::Relaxed) + 1;
            entries.insert(
                path,
                SourceState {
                    fingerprint,
                    version,
                    cleanups: Vec::new(),
                },
            );
            version
        }
    }

    pub fn version(&self, path: impl AsRef<Path>) -> Option<u64> {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(path.as_ref())
            .map(|state| state.version)
    }

    /// Recheck tracked files; returns paths whose fingerprint changed.
    pub fn refresh(&self) -> Vec<PathBuf> {
        let paths: Vec<PathBuf> = {
            let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            entries.keys().cloned().collect()
        };
        let mut changed = Vec::new();
        for path in paths {
            let fingerprint = Fingerprint::of(&path);
            let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(state) = entries.get_mut(&path) {
                if state.fingerprint != fingerprint {
                    changed.push(path.clone());
                    self.track_locked(&mut entries, &path, fingerprint);
                }
            }
        }
        changed
    }

    fn track_locked(
        &self,
        entries: &mut std::sync::MutexGuard<'_, BTreeMap<PathBuf, SourceState>>,
        path: &Path,
        fingerprint: Fingerprint,
    ) {
        if let Some(state) = entries.get_mut(path) {
            state.fingerprint = fingerprint;
            state.version = self.next_version.fetch_add(1, Ordering::Relaxed) + 1;
            for cleanup in state.cleanups.drain(..) {
                let _ = cleanup.dispose_blocking();
            }
        }
    }

    /// Attach a cleanup to a source generation (a plugin's unload/hot-reload
    /// cleanup runs when the file changes or the cache is disposed).
    pub fn on_cleanup(&self, path: impl AsRef<Path>, cleanup: Registration) {
        let path = path.as_ref();
        if let Some(state) = self
            .entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(path)
        {
            state.cleanups.push(cleanup);
        }
    }

    pub fn dispose(&self) -> Result<(), Error> {
        let states: Vec<_> = std::mem::take(&mut *self.entries.lock().unwrap_or_else(|e| e.into_inner()))
            .into_values()
            .collect();
        for state in states {
            for cleanup in state.cleanups {
                cleanup.dispose_blocking()?;
            }
        }
        Ok(())
    }
}

impl std::fmt::Debug for SourceCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SourceCache")
            .field("files", &self.entries.lock().unwrap_or_else(|e| e.into_inner()).len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_reads_plugin_and_package_shapes() {
        let manifest = Manifest::from_json(&json!({
            "name": "example",
            "main": "libexample.so",
            "exports": {"server": "./server", "tui": "./tui"},
            "options": {"verbose": true}
        }));
        assert_eq!(manifest.id, "example");
        assert_eq!(manifest.library, "libexample.so");
        assert_eq!(manifest.resolve("tui"), Some("./tui"));
        assert_eq!(manifest.options["verbose"], json!(true));
    }

    #[test]
    fn modules_are_version_checked() {
        let registry = ModuleRegistry::new();
        let mut module = Module {
            id: "example".into(),
            name: "example".into(),
            version: "1.0.0".into(),
            runtime: RuntimeInfo::current(),
            manifest: Manifest::default(),
        };
        registry.register(module.clone()).unwrap();
        assert_eq!(registry.list().len(), 1);
        module.runtime.abi.major = 99;
        assert!(registry.register(module).is_err());
    }

    #[test]
    fn source_cache_disposes_previous_generation() {
        let cache = SourceCache::new();
        let path = std::env::temp_dir().join(format!("opencode-abi-source-{}", std::process::id()));
        std::fs::write(&path, "one").unwrap();
        let version = cache.track(&path);
        let calls = Arc::new(AtomicU64::new(0));
        let counter = calls.clone();
        cache.on_cleanup(&path, Registration::from_fn(move || {
            counter.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }));
        std::fs::write(&path, "two").unwrap();
        assert!(cache.refresh().contains(&path));
        assert!(cache.version(&path).unwrap() > version);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        std::fs::remove_file(&path).unwrap();
    }
}
