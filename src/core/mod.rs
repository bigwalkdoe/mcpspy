//! Public API facade for the `mcpspy` core crate.
//!
//! `src/core/` remains completely free of `clap`, `ratatui`, `crossterm`,
//! and `rmcp`. All UI and transport concerns live in `src/main.rs`,
//! `src/tui.rs`, and `src/mcp.rs`.

pub mod db;
pub mod jsonrpc;
pub mod models;
pub mod proxy;
pub mod redactor;
pub mod tokens;

pub use db::TelemetryDb;
pub use models::{RecentCall, RpcRecord, SchemaViolation, ServerSummary, ToolSummary};
pub use proxy::run_proxy;
pub use redactor::Redactor;
pub use tokens::TokenEstimator;
