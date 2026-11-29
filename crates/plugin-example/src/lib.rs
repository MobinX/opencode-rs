//! Example native Rust plugin used to verify the plugin ABI and loader.
//! Built as a `cdylib` and loaded by `opencode_plugin::native`.
//!
//! It exports both the version 2 descriptor and the version 1 compatibility
//! symbol so an older host can still load it.

use opencode_plugin_abi::abi::{
    ErrorAbi, PluginAbi, PluginAbiV2, ToolAbi, ToolAbiV2, ToolContextAbi, ABI_MAJOR, ABI_MINOR,
    ABI_VERSION, ABI_VERSION_V2,
};
use opencode_plugin_abi::Error;
use std::ffi::{c_char, CString};
#[cfg(test)]
use std::ffi::CStr;
use std::sync::OnceLock;

struct Shared<T>(OnceLock<T>);
unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}

impl<T> Shared<T> {
    const fn new() -> Self {
        Self(OnceLock::new())
    }
    fn get_or_init<F: FnOnce() -> T>(&self, init: F) -> &T {
        self.0.get_or_init(init)
    }
}

static ID: Shared<CString> = Shared::new();
static NAME: Shared<CString> = Shared::new();
static TOOL_NAME: Shared<CString> = Shared::new();
static TOOL_DESCRIPTION: Shared<CString> = Shared::new();
static TOOL_INPUT: Shared<CString> = Shared::new();
static TOOL_OUTPUT: Shared<CString> = Shared::new();
static TOOL_OPTIONS: Shared<CString> = Shared::new();
static OPTIONS: Shared<CString> = Shared::new();
static CAPABILITIES: Shared<CString> = Shared::new();
static TOOLS: Shared<[ToolAbi; 1]> = Shared::new();
static DESCRIPTOR: Shared<PluginAbi> = Shared::new();
static TOOLS_V2: Shared<[ToolAbiV2; 1]> = Shared::new();
static DESCRIPTOR_V2: Shared<PluginAbiV2> = Shared::new();

// ---------------------------------------------------------------------------
// Version 1 compatibility shim

unsafe extern "C" fn hello_execute(
    _args: *const c_char,
    out: *mut c_char,
    capacity: usize,
) -> isize {
    let result = b"\"hello from native plugin\"";
    if capacity < result.len() {
        return -1;
    }
    std::ptr::copy_nonoverlapping(result.as_ptr(), out as *mut u8, result.len());
    result.len() as isize
}

#[no_mangle]
pub extern "C" fn OPENCODE_PLUGIN_ABI() -> *const PluginAbi {
    let id = ID.get_or_init(|| CString::new("opencode.plugin.example").unwrap());
    let name = NAME.get_or_init(|| CString::new("example").unwrap());
    let tool_name = TOOL_NAME.get_or_init(|| CString::new("hello_plugin").unwrap());
    let description =
        TOOL_DESCRIPTION.get_or_init(|| CString::new("Return a greeting from a native plugin.").unwrap());
    let input = TOOL_INPUT.get_or_init(|| {
        CString::new(r#"{"type":"object","properties":{}}"#).unwrap()
    });
    let tools = TOOLS.get_or_init(|| [ToolAbi {
        name: tool_name.as_ptr(),
        description: description.as_ptr(),
        input_json: input.as_ptr(),
        execute: hello_execute,
    }]);
    DESCRIPTOR.get_or_init(|| PluginAbi {
        version: ABI_VERSION,
        id: id.as_ptr(),
        name: name.as_ptr(),
        tool_count: 1,
        tools: tools.as_ptr(),
    })
}

// ---------------------------------------------------------------------------
// Version 2: structured result/errors, context and dynamic output

unsafe extern "C" fn hello_execute_v2(
    _args: *const c_char,
    context: *const ToolContextAbi,
    error_out: *mut ErrorAbi,
) -> *mut c_char {
    if context.is_null() || error_out.is_null() {
        return std::ptr::null_mut();
    }
    let context = &*context;
    if let Some(progress) = context.progress {
        let update = CString::new(r#"{"stage":"greeting"}"#).unwrap();
        progress(update.as_ptr(), context.state);
    }
    if context
        .is_aborted
        .is_some_and(|aborted| aborted(context.state))
    {
        *error_out = ErrorAbi::from_error(&Error::Interrupted("call cancelled".into()));
        return std::ptr::null_mut();
    }
    let result = r#"{"output":{"text":"hello from native plugin"},"content":[{"type":"text","text":"hello from native plugin"}],"metadata":{"abi":2}}"#;
    CString::new(result).unwrap().into_raw()
}

unsafe extern "C" fn free_result(pointer: *mut c_char) {
    if !pointer.is_null() {
        drop(CString::from_raw(pointer));
    }
}

#[no_mangle]
pub extern "C" fn OPENCODE_PLUGIN_ABI_V2() -> *const PluginAbiV2 {
    let id = ID.get_or_init(|| CString::new("opencode.plugin.example").unwrap());
    let name = NAME.get_or_init(|| CString::new("example").unwrap());
    let tool_name = TOOL_NAME.get_or_init(|| CString::new("hello_plugin").unwrap());
    let description =
        TOOL_DESCRIPTION.get_or_init(|| CString::new("Return a greeting from a native plugin.").unwrap());
    let input = TOOL_INPUT.get_or_init(|| {
        CString::new(r#"{"type":"object","properties":{}}"#).unwrap()
    });
    let output = TOOL_OUTPUT.get_or_init(|| {
        CString::new(r#"{"type":"object","properties":{"text":{"type":"string"}}}"#).unwrap()
    });
    let options = TOOL_OPTIONS.get_or_init(|| CString::new(r#"{"codemode":true}"#).unwrap());
    let plugin_options = OPTIONS.get_or_init(|| CString::new(r#"{"greeting":"hello"}"#).unwrap());
    let capabilities = CAPABILITIES.get_or_init(|| {
        CString::new(format!(
            r#"{{"major":{},"minor":{},"features":["tool-context","structured-errors","dynamic-output","storage","rpc","worktree","tui-slots"]}}"#,
            ABI_MAJOR, ABI_MINOR
        ))
        .unwrap()
    });
    let tools = TOOLS_V2.get_or_init(|| [ToolAbiV2 {
        name: tool_name.as_ptr(),
        description: description.as_ptr(),
        input_json: input.as_ptr(),
        output_json: output.as_ptr(),
        options_json: options.as_ptr(),
        execute: hello_execute_v2,
        free_result,
    }]);
    DESCRIPTOR_V2.get_or_init(|| PluginAbiV2 {
        version: ABI_VERSION_V2,
        id: id.as_ptr(),
        name: name.as_ptr(),
        tool_count: 1,
        tools: tools.as_ptr(),
        options_json: plugin_options.as_ptr(),
        capabilities_json: capabilities.as_ptr(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_descriptors_are_exported() {
        let v1 = unsafe { &*OPENCODE_PLUGIN_ABI() };
        assert_eq!(v1.version, ABI_VERSION);
        assert_eq!(v1.tool_count, 1);
        let v2 = unsafe { &*OPENCODE_PLUGIN_ABI_V2() };
        assert_eq!(v2.version, ABI_VERSION_V2);
        assert_eq!(v2.tool_count, 1);
        let tool = unsafe { &*v2.tools };
        assert!(!unsafe { CStr::from_ptr(tool.output_json) }
            .to_str()
            .unwrap()
            .is_empty());
    }

    #[test]
    fn v2_execute_returns_structured_json() {
        let v2 = unsafe { &*OPENCODE_PLUGIN_ABI_V2() };
        let tool = unsafe { &*v2.tools };
        let mut error = ErrorAbi::ok();
        let context = ToolContextAbi {
            json: std::ptr::null(),
            is_aborted: None,
            progress: None,
            state: std::ptr::null(),
        };
        let pointer = unsafe { (tool.execute)(std::ptr::null(), &context, &mut error) };
        assert!(!pointer.is_null());
        assert!(error.to_error().is_none());
        let text = unsafe { CStr::from_ptr(pointer) }.to_str().unwrap();
        assert!(text.contains(r#""text":"hello from native plugin""#));
        unsafe { (tool.free_result)(pointer) };
    }
}
