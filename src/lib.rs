//! Core library re-exports for integration tests.
//!
//! `src/main.rs` is the binary (Clap CLI router). This `lib.rs` exposes
//! `mcpspy::core` so tests and external consumers can use the core API
//! without pulling in the CLI, TUI, or MCP transport layers.

pub mod core;
pub mod license;
pub mod license_sdk;

pub use core::*;
