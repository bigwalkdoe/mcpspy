//! `mcpspy top` — ratatui live dashboard.

use crate::tui;
use anyhow::Result;

pub fn run(db_path: &str) -> Result<()> {
    tui::run_tui(db_path)
}
