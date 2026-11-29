//! Native `cdylib` plugin loader.
//!
//! Version 2 (`OPENCODE_PLUGIN_ABI_V2`) carries structured results/errors, a
//! tool context (signal/progress) and heap-returned, dynamically sized output
//! (no 64 KiB buffer). Version 1 (`OPENCODE_PLUGIN_ABI`) stays as a
//! compatibility shim with its fixed buffer.

use async_trait::async_trait;
use libloading::{Library, Symbol};
use opencode_plugin_abi::abi::{
    ErrorAbi, PluginAbi, PluginAbiV2, ToolAbi, ToolAbiV2, ToolContextAbi, ABI_VERSION,
    ABI_VERSION_V2, PLUGIN_SYMBOL, PLUGIN_SYMBOL_V2,
};
use opencode_plugin_abi::runtime::{Manifest, SourceCache};
use opencode_plugin_abi::tool::{Signal, ToolContext, ToolResult};
use opencode_plugin_abi::{Error, Tool};
use serde_json::Value;
use std::collections::HashSet;
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

unsafe fn cstr(pointer: *const c_char) -> String {
    if pointer.is_null() {
        String::new()
    } else {
        CStr::from_ptr(pointer).to_string_lossy().into_owned()
    }
}

unsafe fn json_field(pointer: *const c_char) -> Value {
    let text = cstr(pointer);
    if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or_default()
    }
}

struct DynamicTool {
    name: String,
    description: String,
    input: Value,
    execute: unsafe extern "C" fn(*const c_char, *mut c_char, usize) -> isize,
    _library: Arc<Library>,
}

unsafe impl Send for DynamicTool {}
unsafe impl Sync for DynamicTool {}

#[async_trait]
impl Tool for DynamicTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> String {
        self.description.clone()
    }

    fn input(&self) -> Value {
        self.input.clone()
    }

    async fn execute_with_context(&self, args: Value, _context: ToolContext) -> Result<ToolResult, Error> {
        let json = serde_json::to_string(&args).map_err(Error::from)?;
        let input = CString::new(json).map_err(|e| Error::InvalidInput(e.to_string()))?;
        // Version 1 only has a fixed buffer; version 2 plugins return a heap
        // string and are loaded as `DynamicToolV2` instead.
        let mut buffer = vec![0u8; 64 * 1024];
        let written = unsafe {
            (self.execute)(
                input.as_ptr(),
                buffer.as_mut_ptr() as *mut c_char,
                buffer.len(),
            )
        };
        if written < 0 {
            return Err(Error::ToolFailure("native plugin tool failed (ABI v1)".into()));
        }
        let bytes = &buffer[..(written as usize).min(buffer.len())];
        let value: Value = serde_json::from_slice(bytes).map_err(Error::from)?;
        Ok(match value {
            Value::String(text) => ToolResult::text(text),
            other => ToolResult::output(other),
        })
    }
}

/// State passed to the v2 context callbacks.
struct AbiState {
    signal: Signal,
    progress: Box<dyn Fn(Value) -> Result<(), Error> + Send>,
}

unsafe extern "C" fn abi_is_aborted(state: *const c_void) -> bool {
    if state.is_null() {
        return false;
    }
    (*(state as *const AbiState)).signal.aborted()
}

unsafe extern "C" fn abi_progress(json: *const c_char, state: *const c_void) -> bool {
    if state.is_null() || json.is_null() {
        return false;
    }
    let text = CStr::from_ptr(json).to_string_lossy();
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    ((*(state as *const AbiState)).progress)(value).is_ok()
}

struct DynamicToolV2 {
    name: String,
    description: String,
    input: Value,
    output: Option<Value>,
    execute: unsafe extern "C" fn(*const c_char, *const ToolContextAbi, *mut ErrorAbi) -> *mut c_char,
    free_result: unsafe extern "C" fn(*mut c_char),
    _library: Arc<Library>,
}

unsafe impl Send for DynamicToolV2 {}
unsafe impl Sync for DynamicToolV2 {}

#[async_trait]
impl Tool for DynamicToolV2 {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> String {
        self.description.clone()
    }

    fn input(&self) -> Value {
        self.input.clone()
    }

    fn output(&self) -> Option<Value> {
        self.output.clone()
    }

    async fn execute_with_context(&self, args: Value, context: ToolContext) -> Result<ToolResult, Error> {
        let arguments = CString::new(serde_json::to_string(&args).map_err(Error::from)?)
            .map_err(|e| Error::InvalidInput(e.to_string()))?;
        let context_json = serde_json::json!({
            "sessionID": context.session_id,
            "agent": context.agent,
            "messageID": context.message_id,
            "id": context.id,
            "codemode": context.codemode,
            "automation": context.automation,
        });
        let context_json = CString::new(context_json.to_string())
            .map_err(|e| Error::InvalidInput(e.to_string()))?;

        let mut state = AbiState {
            signal: context.signal.clone(),
            progress: Box::new(move |metadata| context.progress.update(metadata)),
        };
        let abi_context = ToolContextAbi {
            json: context_json.as_ptr(),
            is_aborted: Some(abi_is_aborted),
            progress: Some(abi_progress),
            state: &mut state as *mut AbiState as *const c_void,
        };
        let mut error = ErrorAbi::ok();
        let pointer = unsafe { (self.execute)(arguments.as_ptr(), &abi_context, &mut error) };
        if pointer.is_null() {
            return Err(error.to_error().unwrap_or_else(|| Error::ToolFailure("native plugin returned no result".into())));
        }
        let bytes = unsafe { CStr::from_ptr(pointer).to_bytes() };
        let value: Value = serde_json::from_slice(bytes).map_err(Error::from)?;
        unsafe { (self.free_result)(pointer) };
        if let Some(error) = error.to_error() {
            return Err(error);
        }
        Ok(match value {
            Value::Object(object) if object.contains_key("output") || object.contains_key("content") => {
                ToolResult {
                    title: object.get("title").and_then(Value::as_str).map(str::to_owned),
                    output: object.get("output").cloned(),
                    content: match object.get("content") {
                        Some(Value::String(text)) => Some(vec![opencode_plugin_abi::tool::ToolContent::Text(text.clone())]),
                        Some(Value::Array(items)) => Some(
                            items
                                .iter()
                                .map(|item| match item.get("type").and_then(Value::as_str) {
                                    Some("file") => opencode_plugin_abi::tool::ToolContent::File {
                                        uri: item.get("uri").and_then(Value::as_str).unwrap_or_default().to_owned(),
                                        mime: item.get("mime").and_then(Value::as_str).unwrap_or_default().to_owned(),
                                        name: item.get("name").and_then(Value::as_str).map(str::to_owned),
                                    },
                                    _ => opencode_plugin_abi::tool::ToolContent::Text(
                                        item.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
                                    ),
                                })
                                .collect(),
                        ),
                        _ => None,
                    },
                    metadata: object.get("metadata").cloned(),
                }
            }
            other => ToolResult::text(match other {
                Value::String(text) => text,
                value => value.to_string(),
            }),
        })
    }
}

/// Load a v2 plugin descriptor; returns `None` when the symbol is absent.
unsafe fn load_v2(
    library: &Arc<Library>,
) -> Result<Option<(String, String, Vec<Arc<dyn Tool>>)>, String> {
    let descriptor: Symbol<unsafe extern "C" fn() -> *const PluginAbiV2> =
        match library.get(PLUGIN_SYMBOL_V2.as_bytes()) {
            Ok(symbol) => symbol,
            Err(_) => return Ok(None),
        };
    let plugin = unsafe { &*descriptor() };
    if plugin.version != ABI_VERSION_V2 {
        return Err(format!("unsupported plugin ABI version {}", plugin.version));
    }
    let capabilities = unsafe { json_field(plugin.capabilities_json) };
    let major = capabilities
        .get("major")
        .and_then(Value::as_u64)
        .unwrap_or(opencode_plugin_abi::abi::ABI_MAJOR as u64);
    if major != opencode_plugin_abi::abi::ABI_MAJOR as u64 {
        return Err(format!("unsupported plugin ABI major {major}"));
    }
    let id = unsafe { cstr(plugin.id) };
    let name = unsafe { cstr(plugin.name) };
    let entries = unsafe { std::slice::from_raw_parts(plugin.tools, plugin.tool_count) };
    let mut tools = Vec::new();
    for entry in entries {
        let tool: &ToolAbiV2 = &*entry;
        if (tool.execute as usize) == 0 || (tool.free_result as usize) == 0 {
            return Err("v2 plugin tool is missing execute/free_result".into());
        }
        tools.push(Arc::new(DynamicToolV2 {
            name: unsafe { cstr(tool.name) },
            description: unsafe { cstr(tool.description) },
            input: unsafe { json_field(tool.input_json) },
            output: match unsafe { json_field(tool.output_json) } {
                Value::Null => None,
                value => Some(value),
            },
            execute: tool.execute,
            free_result: tool.free_result,
            _library: library.clone(),
        }) as Arc<dyn Tool>);
    }
    Ok(Some((id, name, tools)))
}

/// Load a native plugin from a `.so`/`.dylib`/`.dll` file.
pub fn load(path: &Path) -> Result<Vec<Arc<dyn Tool>>, String> {
    let library = Arc::new(unsafe { Library::new(path) }.map_err(|e| e.to_string())?);
    if let Some((_, _, tools)) = unsafe { load_v2(&library)? } {
        return Ok(tools);
    }
    let descriptor: Symbol<unsafe extern "C" fn() -> *const PluginAbi> = unsafe {
        library.get(PLUGIN_SYMBOL.as_bytes())
    }
    .map_err(|e| e.to_string())?;
    let plugin = unsafe { &*descriptor() };
    if plugin.version != ABI_VERSION {
        return Err(format!("unsupported ABI version {}", plugin.version));
    }
    let mut tools = Vec::new();
    unsafe {
        let entries = std::slice::from_raw_parts(plugin.tools, plugin.tool_count);
        for entry in entries {
            let tool: &ToolAbi = &*entry;
            let input: Value = serde_json::from_str(&cstr(tool.input_json)).unwrap_or_default();
            let name = cstr(tool.name);
            let description = cstr(tool.description);
            let execute = tool.execute;
            tools.push(Arc::new(DynamicTool {
                name,
                description,
                input,
                execute,
                _library: library.clone(),
            }) as Arc<dyn Tool>);
        }
    }
    Ok(tools)
}

/// Resolve a plugin directory through `plugin.json` / `package.json` (PL04).
pub fn load_from_manifest(directory: &Path) -> Result<(Manifest, Vec<Arc<dyn Tool>>), String> {
    let manifest = Manifest::load(directory).map_err(|e| e.to_string())?;
    let library = if manifest.library.is_empty() {
        directory
            .join("plugin")
            .with_extension(std::env::consts::DLL_EXTENSION)
    } else {
        directory.join(&manifest.library)
    };
    let tools = load(&library)?;
    Ok((manifest, tools))
}

/// Load all native plugins from a directory, honoring manifests.
pub fn load_dir(path: &Path) -> Vec<Arc<dyn Tool>> {
    load_dir_with_manifests(path)
        .into_iter()
        .flat_map(|(_, tools)| tools)
        .collect()
}

/// Same discovery with manifest identity attached to each plugin.
pub fn load_dir_with_manifests(path: &Path) -> Vec<(Manifest, Vec<Arc<dyn Tool>>)> {
    let mut loaded = Vec::new();
    let mut seen = HashSet::new();
    for entry in walkdir::WalkDir::new(path).max_depth(2).into_iter().flatten() {
        let directory = entry.path();
        if !directory.is_dir() {
            continue;
        }
        if let Ok((manifest, tools)) = load_from_manifest(directory) {
            if !tools.is_empty() {
                loaded.push((manifest, tools));
            }
            continue;
        }
        for child in std::fs::read_dir(directory).into_iter().flatten().flatten() {
            let child_path = child.path();
            if !child_path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| matches!(extension, "so" | "dylib" | "dll"))
            {
                continue;
            }
            let canonical = child_path.canonicalize().unwrap_or_else(|_| child_path.clone());
            if !seen.insert(canonical) {
                continue;
            }
            match load(&child_path) {
                Ok(tools) if !tools.is_empty() => {
                    let manifest = Manifest {
                        id: child_path
                            .file_stem()
                            .and_then(|stem| stem.to_str())
                            .unwrap_or("plugin")
                            .trim_start_matches("lib")
                            .to_owned(),
                        name: child_path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("plugin")
                            .to_owned(),
                        library: child_path.to_string_lossy().into_owned(),
                        ..Manifest::default()
                    };
                    loaded.push((manifest, tools));
                }
                Ok(_) => {}
                Err(error) => eprintln!("plugin load failed for {}: {error}", child_path.display()),
            }
        }
    }
    loaded
}

/// Digest-based watch for native plugin sources (PL30). The host decides when
/// to poll via `refresh`; changed files get new generations and old cleanups
/// are disposed by `SourceCache`.
#[derive(Clone, Default)]
pub struct NativeSources {
    cache: SourceCache,
    directory: Option<PathBuf>,
}

impl NativeSources {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn watch_dir(&mut self, path: &Path) {
        self.directory = Some(path.to_path_buf());
        self.cache.track(path);
    }

    pub fn refresh(&self) -> Vec<PathBuf> {
        self.cache.refresh()
    }

    /// Load plugins only when their source directory changed.
    pub fn tools(&self) -> Vec<(Manifest, Vec<Arc<dyn Tool>>)> {
        match &self.directory {
            Some(directory) => {
                self.cache.track(directory);
                load_dir_with_manifests(directory)
            }
            None => Vec::new(),
        }
    }

    pub fn dispose(&self) -> Result<(), Error> {
        self.cache.dispose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_identity_is_read_from_directory() {
        let directory = std::env::temp_dir().join(format!("opencode-native-manifest-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(
            directory.join("plugin.json"),
            r#"{"id":"opencode.plugin.demo","library":"libdemo.so","exports":{"server":"./server"}}"#,
        )
        .unwrap();
        let manifest = Manifest::load(&directory).unwrap();
        assert_eq!(manifest.id, "opencode.plugin.demo");
        assert_eq!(manifest.resolve("server"), Some("./server"));
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
