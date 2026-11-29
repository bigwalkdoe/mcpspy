//! `mcpspy compare` — quantify token and latency changes between two telemetry databases.

use crate::cli_util::{expand_tilde, format_duration_ms, format_token_count, parse_duration_ms};
use anyhow::{Result, bail};
use mcpspy::core::db::TelemetryDb;
use mcpspy::core::models::ServerSummary;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

/// One server's baseline/optimized comparison row.
#[derive(Debug, Clone, Serialize)]
pub struct CompareRow {
    pub server_name: String,
    pub baseline_calls: i64,
    pub optimized_calls: i64,
    pub baseline_tokens: i64,
    pub optimized_tokens: i64,
    pub token_saving_pct: Option<f64>,
    pub baseline_p50_ms: f64,
    pub optimized_p50_ms: f64,
    pub baseline_p95_ms: f64,
    pub optimized_p95_ms: f64,
    pub baseline_errors: i64,
    pub optimized_errors: i64,
}

/// Percentage of baseline tokens saved, or `None` when there is no baseline to divide by.
pub fn token_saving_pct(baseline: i64, optimized: i64) -> Option<f64> {
    if baseline <= 0 {
        return None;
    }
    Some((baseline - optimized) as f64 / baseline as f64 * 100.0)
}

/// Join two server summaries by name, keeping servers that appear in only one database.
pub fn compare_servers(baseline: &[ServerSummary], optimized: &[ServerSummary]) -> Vec<CompareRow> {
    let mut joined: BTreeMap<&str, (Option<&ServerSummary>, Option<&ServerSummary>)> =
        BTreeMap::new();
    for s in baseline {
        joined.entry(&s.server_name).or_insert((None, None)).0 = Some(s);
    }
    for s in optimized {
        joined.entry(&s.server_name).or_insert((None, None)).1 = Some(s);
    }

    let mut rows: Vec<CompareRow> = joined
        .into_iter()
        .map(|(name, (b, o))| {
            let baseline_tokens = b.map_or(0, |s| s.total_req_tokens + s.total_resp_tokens);
            let optimized_tokens = o.map_or(0, |s| s.total_req_tokens + s.total_resp_tokens);
            CompareRow {
                server_name: name.to_string(),
                baseline_calls: b.map_or(0, |s| s.total_calls),
                optimized_calls: o.map_or(0, |s| s.total_calls),
                baseline_tokens,
                optimized_tokens,
                token_saving_pct: token_saving_pct(baseline_tokens, optimized_tokens),
                baseline_p50_ms: b.map_or(0.0, |s| s.p50_duration_ms),
                optimized_p50_ms: o.map_or(0.0, |s| s.p50_duration_ms),
                baseline_p95_ms: b.map_or(0.0, |s| s.p95_duration_ms),
                optimized_p95_ms: o.map_or(0.0, |s| s.p95_duration_ms),
                baseline_errors: b.map_or(0, |s| s.error_count),
                optimized_errors: o.map_or(0, |s| s.error_count),
            }
        })
        .collect();

    rows.sort_by(|a, b| {
        let delta_a = a.baseline_tokens as i128 - a.optimized_tokens as i128;
        let delta_b = b.baseline_tokens as i128 - b.optimized_tokens as i128;
        delta_b
            .cmp(&delta_a)
            .then_with(|| a.server_name.cmp(&b.server_name))
    });
    rows
}

/// Render the comparison as a plain-text table.
pub fn render_table(rows: &[CompareRow]) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "{:<20} {:>9} {:>9} {:>8} {:>10} {:>10} {:>10} {:>10} {:>9}\n",
        "SERVER",
        "BASE TOK",
        "OPT TOK",
        "SAVING",
        "BASE P50",
        "OPT P50",
        "BASE P95",
        "OPT P95",
        "B/O ERR"
    ));
    out.push_str(&"-".repeat(104));
    out.push('\n');

    if rows.is_empty() {
        out.push_str("no data\n");
        return out;
    }

    for row in rows {
        let saving = row
            .token_saving_pct
            .map_or_else(|| "n/a".to_string(), |pct| format!("{pct:.1}%"));
        out.push_str(&format!(
            "{:<20} {:>9} {:>9} {:>8} {:>10} {:>10} {:>10} {:>10} {:>9}\n",
            row.server_name,
            format_token_count(row.baseline_tokens),
            format_token_count(row.optimized_tokens),
            saving,
            format_duration_ms(row.baseline_p50_ms),
            format_duration_ms(row.optimized_p50_ms),
            format_duration_ms(row.baseline_p95_ms),
            format_duration_ms(row.optimized_p95_ms),
            format!("{}/{}", row.baseline_errors, row.optimized_errors),
        ));
    }
    out
}

/// Render the comparison as a JSON document.
pub fn render_json(rows: &[CompareRow]) -> Result<String> {
    Ok(serde_json::to_string_pretty(
        &serde_json::json!({ "rows": rows }),
    )?)
}

/// Open two telemetry stores, compare their summaries, and print the report.
pub fn run(
    baseline_path: &str,
    optimized_path: &str,
    server: Option<&str>,
    since: &str,
    json: bool,
) -> Result<()> {
    let baseline_path = expand_tilde(baseline_path);
    let optimized_path = expand_tilde(optimized_path);
    for path in [&baseline_path, &optimized_path] {
        if !Path::new(path).exists() {
            bail!("database not found: {path}");
        }
    }

    let baseline_db = TelemetryDb::open(Path::new(&baseline_path))?;
    let optimized_db = TelemetryDb::open(Path::new(&optimized_path))?;
    let since_ms = chrono::Utc::now().timestamp_millis() - parse_duration_ms(since)?;

    let rt = tokio::runtime::Runtime::new()?;
    let baseline_servers = rt.block_on(baseline_db.server_summary(server, Some(since_ms)))?;
    let optimized_servers = rt.block_on(optimized_db.server_summary(server, Some(since_ms)))?;

    let rows = compare_servers(&baseline_servers, &optimized_servers);
    let output = if json {
        render_json(&rows)?
    } else {
        render_table(&rows)
    };
    println!("{output}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcpspy::core::models::ServerSummary;

    fn summary(name: &str, calls: i64, req: i64, resp: i64) -> ServerSummary {
        ServerSummary {
            server_name: name.into(),
            total_calls: calls,
            total_req_tokens: req,
            total_resp_tokens: resp,
            avg_duration_ms: 10.0,
            p50_duration_ms: 9.0,
            p95_duration_ms: 20.0,
            error_count: 0,
        }
    }

    fn row(
        name: &str,
        baseline_tokens: i64,
        optimized_tokens: i64,
        pct: Option<f64>,
    ) -> CompareRow {
        CompareRow {
            server_name: name.into(),
            baseline_calls: 10,
            optimized_calls: 10,
            baseline_tokens,
            optimized_tokens,
            token_saving_pct: pct,
            baseline_p50_ms: 12.5,
            optimized_p50_ms: 9.0,
            baseline_p95_ms: 40.0,
            optimized_p95_ms: 30.0,
            baseline_errors: 1,
            optimized_errors: 0,
        }
    }

    #[test]
    fn render_table_has_headers_and_savings() {
        let out = render_table(&[row("alpha", 1000, 750, Some(25.0))]);
        for header in ["SERVER", "BASE TOK", "OPT TOK", "SAVING", "P50", "P95"] {
            assert!(out.contains(header), "missing {header} in: {out}");
        }
        assert!(out.contains("alpha"), "output: {out}");
        assert!(out.contains("25.0%"), "output: {out}");
    }

    #[test]
    fn render_table_handles_empty_rows() {
        assert!(render_table(&[]).contains("no data"));
    }

    #[test]
    fn render_json_contains_both_sides_and_savings() {
        let out = render_json(&[row("alpha", 1000, 750, Some(25.0))]).unwrap();
        let value: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(value["rows"][0]["server_name"], "alpha");
        assert_eq!(value["rows"][0]["baseline_tokens"], 1000);
        assert_eq!(value["rows"][0]["optimized_tokens"], 750);
        assert_eq!(value["rows"][0]["token_saving_pct"], 25.0);
    }

    #[test]
    fn token_saving_pct_uses_baseline_as_denominator() {
        assert_eq!(token_saving_pct(1000, 750), Some(25.0));
    }

    #[test]
    fn token_saving_pct_handles_zero_baseline() {
        assert_eq!(token_saving_pct(0, 500), None);
        assert_eq!(token_saving_pct(-5, 500), None);
    }

    #[test]
    fn compare_servers_joins_by_name_and_sorts_by_token_delta() {
        // Shared "alpha" has equal call counts but different token totals.
        let baseline = vec![
            summary("alpha", 10, 400, 600),
            summary("beta", 5, 800, 1200),
        ];
        let optimized = vec![summary("alpha", 10, 300, 450), summary("gamma", 2, 40, 60)];

        let rows = compare_servers(&baseline, &optimized);

        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].server_name, "beta");
        assert_eq!(rows[1].server_name, "alpha");
        assert_eq!(rows[2].server_name, "gamma");

        let alpha = &rows[1];
        assert_eq!(alpha.baseline_calls, 10);
        assert_eq!(alpha.optimized_calls, 10);
        assert_eq!(alpha.baseline_tokens, 1000);
        assert_eq!(alpha.optimized_tokens, 750);
        assert_eq!(alpha.token_saving_pct, Some(25.0));

        let beta = &rows[0];
        assert_eq!(beta.baseline_calls, 5);
        assert_eq!(beta.optimized_calls, 0);
        assert_eq!(beta.optimized_tokens, 0);
        assert_eq!(beta.token_saving_pct, Some(100.0));

        let gamma = &rows[2];
        assert_eq!(gamma.baseline_calls, 0);
        assert_eq!(gamma.baseline_tokens, 0);
        assert_eq!(gamma.token_saving_pct, None);
    }
}
