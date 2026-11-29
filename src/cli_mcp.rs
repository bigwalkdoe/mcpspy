//! `mcpspy mcp` — self-inspecting MCP server.

use crate::mcp;
use anyhow::Result;

pub fn run(db_path: &str) -> Result<()> {
    mcp::run(db_path)
}
