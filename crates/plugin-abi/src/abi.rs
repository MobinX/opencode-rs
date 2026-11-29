//! Native plugin ABI. Version 1 (`OPENCODE_PLUGIN_ABI`) stays as a
//! compatibility shim; version 2 (`OPENCODE_PLUGIN_ABI_V2`) carries structured
//! results/errors, tool context and dynamically sized output.

use crate::error::{Error, ERROR_OK};
use std::ffi::c_char;

pub const ABI_VERSION: u32 = 1;
pub const PLUGIN_SYMBOL: &str = "OPENCODE_PLUGIN_ABI";

/// Contract 2.x, append-only.
pub const ABI_VERSION_V2: u32 = 2;
pub const PLUGIN_SYMBOL_V2: &str = "OPENCODE_PLUGIN_ABI_V2";
pub const ABI_MAJOR: u32 = 2;
pub const ABI_MINOR: u32 = 0;
pub const FEATURES: &[&str] = &[
    "tool-context",
    "structured-errors",
    "dynamic-output",
    "storage",
    "rpc",
    "worktree",
    "tui-slots",
];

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

// ---------------------------------------------------------------------------
// Version 2: structured errors

/// Fixed-size tagged error. No heap ownership crosses the boundary.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ErrorAbi {
    pub code: u32,
    pub tag_len: u16,
    pub message_len: u16,
    pub data_len: u16,
    pub _reserved: u16,
    pub tag: [c_char; 64],
    pub message: [c_char; 512],
    pub data_json: [c_char; 1024],
}

fn write_c_field(destination: &mut [c_char], source: &str) -> u16 {
    let bytes = source.as_bytes();
    let length = bytes.len().min(destination.len());
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr() as *const c_char, destination.as_mut_ptr(), length);
    }
    length as u16
}

fn read_c_field(source: &[c_char], length: u16) -> String {
    let length = usize::from(length).min(source.len());
    let bytes = unsafe { std::slice::from_raw_parts(source.as_ptr() as *const u8, length) };
    String::from_utf8_lossy(bytes).into_owned()
}

impl ErrorAbi {
    pub fn ok() -> Self {
        Self {
            code: ERROR_OK,
            tag_len: 0,
            message_len: 0,
            data_len: 0,
            _reserved: 0,
            tag: [0; 64],
            message: [0; 512],
            data_json: [0; 1024],
        }
    }

    pub fn from_error(error: &Error) -> Self {
        let mut abi = Self::ok();
        abi.code = error.code();
        abi.tag_len = write_c_field(&mut abi.tag, &error.tag());
        let message = error.message();
        abi.message_len = write_c_field(&mut abi.message, &message);
        if let Some(data) = error.data() {
            abi.data_len = write_c_field(&mut abi.data_json, &data.to_string());
        }
        abi
    }

    pub fn to_error(&self) -> Option<Error> {
        if self.code == ERROR_OK {
            return None;
        }
        let data = if self.data_len == 0 {
            None
        } else {
            serde_json::from_str(&read_c_field(&self.data_json, self.data_len)).ok()
        };
        Some(Error::from_abi(
            self.code,
            &read_c_field(&self.tag, self.tag_len),
            &read_c_field(&self.message, self.message_len),
            data,
        ))
    }
}

impl Default for ErrorAbi {
    fn default() -> Self {
        Self::ok()
    }
}

// ---------------------------------------------------------------------------
// Version 2: tool context and dynamic output

/// Function pointers a plugin can use during a tool call: cooperative
/// cancellation and progress updates.
#[repr(C)]
pub struct ToolContextAbi {
    /// JSON with `sessionID`, `agent`, `messageID`, `id`, `codemode`, `automation`.
    pub json: *const c_char,
    pub is_aborted: Option<unsafe extern "C" fn(*const std::ffi::c_void) -> bool>,
    pub progress: Option<unsafe extern "C" fn(*const c_char, *const std::ffi::c_void) -> bool>,
    pub state: *const std::ffi::c_void,
}

/// `execute` returns a heap JSON string (never a borrowed pointer) and writes
/// structured failures into `error`. The host frees the result with
/// `free_result`.
#[repr(C)]
pub struct ToolAbiV2 {
    pub name: *const c_char,
    pub description: *const c_char,
    pub input_json: *const c_char,
    pub output_json: *const c_char,
    pub options_json: *const c_char,
    pub execute: unsafe extern "C" fn(
        *const c_char,
        *const ToolContextAbi,
        *mut ErrorAbi,
    ) -> *mut c_char,
    pub free_result: unsafe extern "C" fn(*mut c_char),
}

#[repr(C)]
pub struct PluginAbiV2 {
    pub version: u32,
    pub id: *const c_char,
    pub name: *const c_char,
    pub tool_count: usize,
    pub tools: *const ToolAbiV2,
    /// JSON object of plugin options (`ctx.options`).
    pub options_json: *const c_char,
    /// JSON object describing host features/version.
    pub capabilities_json: *const c_char,
}

/// Runtime/module identity for versioned native modules (PL26).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Abi {
    pub major: u32,
    pub minor: u32,
    pub features: Vec<String>,
}

impl Abi {
    pub fn current() -> Self {
        Self {
            major: ABI_MAJOR,
            minor: ABI_MINOR,
            features: FEATURES.iter().map(|feature| (*feature).to_owned()).collect(),
        }
    }

    pub fn has_minor(&self, minor: u32) -> bool {
        self.major == ABI_MAJOR && self.minor >= minor
    }

    pub fn has_feature(&self, feature: &str) -> bool {
        self.features.iter().any(|name| name == feature)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structured_error_crosses_the_abi() {
        let error = Error::rpc("rpc.invalid_input", "bad input").with_data(serde_json::json!({"field": "x"}));
        let abi = ErrorAbi::from_error(&error);
        assert_eq!(abi.to_error(), Some(error));
        assert!(ErrorAbi::ok().to_error().is_none());
    }

    #[test]
    fn abi_advertises_features() {
        let abi = Abi::current();
        assert!(abi.has_minor(0));
        assert!(abi.has_feature("structured-errors"));
        assert!(!abi.has_feature("jsx"));
    }
}
