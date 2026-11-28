//! Native `cdylib` plugin loader.

use async_trait::async_trait;
use libloading::{Library, Symbol};
use opencode_plugin_abi::abi::{PluginAbi, ToolAbi, ABI_VERSION, PLUGIN_SYMBOL};
use opencode_plugin_abi::{Error, Tool};
use serde_json::Value;
use std::ffi::{c_char, CStr};
use std::path::Path;
use std::sync::Arc;

unsafe fn cstr(pointer: *const c_char) -> String {
    if pointer.is_null() {
        String::new()
    } else {
        CStr::from_ptr(pointer).to_string_lossy().into_owned()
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

    async fn execute(&self, args: Value) -> Result<String, Error> {
        let json = serde_json::to_string(&args).map_err(|e| Error::ToolFailure(e.to_string()))?;
        let input = std::ffi::CString::new(json).map_err(|e| Error::ToolFailure(e.to_string()))?;
        let mut buffer = vec![0u8; 64 * 1024];
        let written = unsafe {
            (self.execute)(
                input.as_ptr(),
                buffer.as_mut_ptr() as *mut c_char,
                buffer.len(),
            )
        };
        if written < 0 {
            return Err(Error::ToolFailure("native plugin tool failed".to_owned()));
        }
        let bytes = &buffer[..(written as usize).min(buffer.len())];
        let value: Value = serde_json::from_slice(bytes).map_err(|e| Error::ToolFailure(e.to_string()))?;
        Ok(match value {
            Value::String(text) => text,
            other => other.to_string(),
        })
    }
}

/// Load a native plugin from a `.so`/`.dylib`/`.dll` file.
pub fn load(path: &Path) -> Result<Vec<Arc<dyn Tool>>, String> {
    let library = Arc::new(unsafe { Library::new(path) }.map_err(|e| e.to_string())?);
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
            let tool: &'static ToolAbi = &*entry;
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
    let _ = unsafe { cstr(plugin.id) };
    let _ = unsafe { cstr(plugin.name) };
    Ok(tools)
}

/// Load all native plugins from a directory.
pub fn load_dir(path: &Path) -> Vec<Arc<dyn Tool>> {
    let mut tools = Vec::new();
    for entry in walkdir::WalkDir::new(path).max_depth(2).into_iter().flatten() {
            let path = entry.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| matches!(e, "so" | "dylib" | "dll"))
                .unwrap_or(false)
            {
                match load(&path) {
                    Ok(mut loaded) => tools.append(&mut loaded),
                    Err(error) => eprintln!("plugin load failed for {}: {error}", path.display()),
                }
            }
    }
    tools
}
