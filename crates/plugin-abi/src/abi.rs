//! The native Rust plugin ABI (`docs/plugin-abi.md`).
//! No JavaScript host and no Luau VM: plugins are native shared libraries.

use std::ffi::c_char;

pub const ABI_VERSION: u32 = 1;
pub const PLUGIN_SYMBOL: &str = "OPENCODE_PLUGIN_ABI";

#[repr(C)]
pub struct ToolAbi {
    pub name: *const c_char,
    pub description: *const c_char,
    pub input_json: *const c_char,
    /// `execute(args_json, out_buffer, capacity) -> written bytes (or -1 on error)`.
    pub execute: unsafe extern "C" fn(*const c_char, *mut c_char, usize) -> isize,
}

#[repr(C)]
pub struct PluginAbi {
    pub version: u32,
    pub id: *const c_char,
    pub name: *const c_char,
    pub tool_count: usize,
    pub tools: *const ToolAbi,
}
