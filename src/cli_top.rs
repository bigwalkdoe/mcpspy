//! `mcpspy top` — ratatui live dashboard (Phase 3).

use crate::tui;
use anyhow::Result;

pub fn run(db_path: &str) -> Result<()> {
    tui::run_tui(db_path)
}
