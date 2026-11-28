//! `mcpspy mcp` — self-inspecting MCP server (Phase 3).

use crate::mcp;
use anyhow::Result;

pub fn run(db_path: &str) -> Result<()> {
    mcp::run(db_path)
}
