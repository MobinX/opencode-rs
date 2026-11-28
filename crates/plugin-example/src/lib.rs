//! Example native Rust plugin used to verify the plugin ABI and loader.
//! Built as a `cdylib` and loaded by `opencode_plugin::native`.

use opencode_plugin_abi::abi::{PluginAbi, ToolAbi, ABI_VERSION};
use std::ffi::{c_char, CString};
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
static TOOLS: Shared<[ToolAbi; 1]> = Shared::new();
static DESCRIPTOR: Shared<PluginAbi> = Shared::new();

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
