//! Port of `packages/core/src/oauth/**` (device-code authorization flow).

pub mod device;

pub use device::{DeviceCode, Service, Token};
