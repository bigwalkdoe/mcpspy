//! `mcpspy stats` — CLI summary tables (Phase 3).

use crate::cli_util::{format_duration_ms, format_token_count, parse_duration_ms};
use anyhow::Result;
use mcpspy::core::db::TelemetryDb;
use mcpspy::core::models::{ServerSummary, ToolSummary};
use std::path::Path;

/// Render the ranked summary as a plain-text table.
pub fn render_table(servers: &[ServerSummary], tools: &[ToolSummary], violations: i64) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "{:<20} {:>7} {:>9} {:>9} {:>10} {:>10} {:>10} {:>5}\n",
        "SERVER", "CALLS", "REQ TOK", "RESP TOK", "AVG", "P50", "P95", "ERR"
    ));
    out.push_str(&"-".repeat(88));
    out.push('\n');
    out.push_str(&format!("schema violations: {violations}\n"));

    if servers.is_empty() && tools.is_empty() {
        out.push_str("no calls recorded yet\n");
        return out;
    }

    out.push_str("Per server:\n");
    for s in servers {
        out.push_str(&format!(
            "{:<20} {:>7} {:>9} {:>9} {:>10} {:>10} {:>10} {:>5}\n",
            s.server_name,
            s.total_calls,
            format_token_count(s.total_req_tokens),
            format_token_count(s.total_resp_tokens),
            format_duration_ms(s.avg_duration_ms),
            format_duration_ms(s.p50_duration_ms),
            format_duration_ms(s.p95_duration_ms),
            s.error_count,
        ));
    }

    out.push_str("\nPer tool:\n");
    out.push_str(&format!(
        "{:<20} {:<20} {:>7} {:>9} {:>9} {:>10} {:>10}\n",
        "SERVER", "TOOL", "CALLS", "REQ TOK", "RESP TOK", "AVG", "P50"
    ));
    out.push_str(&"-".repeat(88));
    out.push('\n');
    for t in tools {
        out.push_str(&format!(
            "{:<20} {:<20} {:>7} {:>9} {:>9} {:>10} {:>10}\n",
            t.server_name,
            t.tool_name,
            t.total_calls,
            format_token_count(t.total_req_tokens),
            format_token_count(t.total_resp_tokens),
            format_duration_ms(t.avg_duration_ms),
            format_duration_ms(t.p50_duration_ms),
        ));
    }

    out
}

/// Render the ranked summary as a JSON document.
pub fn render_json(
    servers: &[ServerSummary],
    tools: &[ToolSummary],
    violations: i64,
) -> Result<String> {
    let value = serde_json::json!({
        "servers": servers,
        "tools": tools,
        "schema_violations": violations,
    });
    Ok(serde_json::to_string_pretty(&value)?)
}

/// Open the DB, compute summaries for the `since` window, and print them.
pub fn run(db_path: &str, server: Option<&str>, since: &str, json: bool) -> Result<()> {
    let db = TelemetryDb::open(Path::new(db_path))?;
    let since_ms = chrono::Utc::now().timestamp_millis() - parse_duration_ms(since)?;

    let rt = tokio::runtime::Runtime::new()?;
    let mut servers = rt.block_on(db.server_summary(server, Some(since_ms)))?;
    let mut tools = rt.block_on(db.tool_summary(server, Some(since_ms)))?;
    let violations = rt.block_on(db.violation_count(server, Some(since_ms)))?;
    servers.sort_by_key(|s| std::cmp::Reverse(s.total_calls));
    tools.sort_by_key(|t| std::cmp::Reverse(t.total_calls));

    let output = if json {
        render_json(&servers, &tools, violations)?
    } else {
        render_table(&servers, &tools, violations)
    };
    println!("{output}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(name: &str) -> ServerSummary {
        ServerSummary {
            server_name: name.into(),
            total_calls: 10,
            total_req_tokens: 1_200,
            total_resp_tokens: 3_400,
            avg_duration_ms: 12.5,
            p95_duration_ms: 45.0,
            p50_duration_ms: 12.5,
            error_count: 1,
        }
    }

    fn tool(server_name: &str, name: &str) -> ToolSummary {
        ToolSummary {
            server_name: server_name.into(),
            tool_name: name.into(),
            total_calls: 5,
            total_req_tokens: 600,
            total_resp_tokens: 1_700,
            avg_duration_ms: 8.0,
            p95_duration_ms: 20.0,
            p50_duration_ms: 12.5,
            error_count: 0,
        }
    }

    #[test]
    fn render_table_has_headers_and_rows() {
        let out = render_table(&[server("alpha")], &[tool("alpha", "read_file")], 2);
        assert!(out.contains("SERVER"), "output: {out}");
        assert!(out.contains("CALLS"), "output: {out}");
        assert!(out.contains("REQ TOK"), "output: {out}");
        assert!(out.contains("RESP TOK"), "output: {out}");
        assert!(out.contains("AVG"), "output: {out}");
        assert!(out.contains("P50"), "output: {out}");
        assert!(out.contains("P95"), "output: {out}");
        assert!(out.contains("12.50ms"), "output: {out}");
        assert!(out.contains("ERR"), "output: {out}");
        assert!(out.contains("alpha"), "output: {out}");
        assert!(out.contains("read_file"), "output: {out}");
        assert!(out.contains("1.2k"), "output: {out}");
        assert!(out.contains("12.50ms"), "output: {out}");
        assert!(out.contains("schema violations: 2"), "output: {out}");
    }

    #[test]
    fn render_table_handles_empty_data() {
        let out = render_table(&[], &[], 0);
        assert!(out.contains("SERVER"), "output: {out}");
        assert!(out.contains("no calls"), "output: {out}");
    }

    #[test]
    fn render_json_is_valid_and_complete() {
        let out = render_json(&[server("alpha")], &[tool("alpha", "read_file")], 3).unwrap();
        let val: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert!(val.get("servers").is_some());
        assert!(val.get("tools").is_some());
        assert_eq!(val["servers"][0]["server_name"], "alpha");
        assert_eq!(val["tools"][0]["tool_name"], "read_file");
        assert_eq!(val["schema_violations"], 3);
    }
}
