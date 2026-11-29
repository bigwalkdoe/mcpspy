//! End-to-end tests for `mcpspy compare`.

use anyhow::Result;
use mcpspy::core::db::TelemetryDb;
use mcpspy::core::models::RpcRecord;
use std::path::Path;
use std::process::Command;

fn seed(path: &Path, server: &str, req_tokens: i64, resp_tokens: i64) -> Result<()> {
    let db = TelemetryDb::open(path)?;
    db.record(RpcRecord {
        session_id: "test-session".into(),
        server_name: server.into(),
        rpc_id: Some("1".into()),
        method: "tools/call".into(),
        tool_name: Some("read_file".into()),
        started_at_ms: chrono::Utc::now().timestamp_millis(),
        duration_ms: 12.0,
        req_bytes: 100,
        resp_bytes: 200,
        req_tokens,
        resp_tokens,
        is_error: false,
        error_message: None,
        req_preview: None,
        resp_preview: None,
    })
}

#[test]
fn compare_reports_token_savings_between_databases() -> Result<()> {
    let baseline = tempfile::NamedTempFile::new()?;
    let optimized = tempfile::NamedTempFile::new()?;
    seed(baseline.path(), "alpha", 400, 600)?;
    seed(optimized.path(), "alpha", 300, 450)?;

    let output = Command::new(env!("CARGO_BIN_EXE_mcpspy"))
        .arg("compare")
        .arg("--baseline")
        .arg(baseline.path())
        .arg("--optimized")
        .arg(optimized.path())
        .arg("--json")
        .output()?;

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(value["rows"][0]["server_name"], "alpha");
    assert_eq!(value["rows"][0]["baseline_tokens"], 1000);
    assert_eq!(value["rows"][0]["optimized_tokens"], 750);
    assert_eq!(value["rows"][0]["token_saving_pct"], 25.0);
    Ok(())
}

#[test]
fn compare_rejects_missing_database_path() -> Result<()> {
    let output = Command::new(env!("CARGO_BIN_EXE_mcpspy"))
        .arg("compare")
        .arg("--baseline")
        .arg("/nonexistent/mcpspy-baseline.db")
        .arg("--optimized")
        .arg("/nonexistent/mcpspy-optimized.db")
        .output()?;

    assert!(!output.status.success(), "expected a non-zero exit status");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("database not found"),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}
