//! WAL-mode SQLite telemetry store.
//!
//! Uses `rusqlite` (bundled) with `PRAGMA journal_mode=WAL` and
//! `busy_timeout(5000)` so multiple wrapped MCP servers can log
//! concurrently without `SQLITE_BUSY` lock errors.

use crate::models::{RecentCall, RpcRecord, SchemaViolation, ServerSummary, ToolSummary};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OpenFlags};
use std::fs::{self, Permissions};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// Default path for the telemetry database.
pub fn default_db_path() -> std::path::PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("mcpspy")
        .join("telemetry.db")
}

/// Restrict the database directory and file to owner-only access so
/// telemetry (which may contain redacted payload previews and metadata) is
/// not readable by other users on a shared system.
fn restrict_permissions(path: &Path) -> anyhow::Result<()> {
    // Only tighten the parent directory when we create it; never modify an
    // existing directory's permissions (which may be shared, e.g. /tmp).
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        fs::create_dir_all(parent)?;
        #[cfg(unix)]
        fs::set_permissions(parent, Permissions::from_mode(0o700))?;
    }

    // Create/touch the file before rusqlite opens it so it exists with
    // owner-only permissions (rusqlite does not set the file mode itself).
    if !path.exists() {
        std::fs::File::create(path)?;
    }
    #[cfg(unix)]
    fs::set_permissions(path, Permissions::from_mode(0o600))?;
    Ok(())
}

/// Restrict `<path>-wal` and `<path>-shm` to owner-only (0600) when they
/// exist. In WAL mode committed frames live in `-wal` and the shared-memory
/// index in `-shm`, so these must be locked down alongside the main database
/// file. Best-effort: skips siblings that don't exist or are already
/// restrictive, so repeated writes don't needless chmod syscalls.
fn restrict_wal_shm(path: &Path) {
    #[cfg(unix)]
    {
        for suffix in ["-wal", "-shm"] {
            let sib_str = format!("{}{suffix}", path.display());
            let sib = Path::new(&sib_str);
            if !sib.exists() {
                continue;
            }
            let already = fs::metadata(sib)
                .map(|m| m.permissions().mode() & 0o777 == 0o600)
                .unwrap_or(false);
            if !already {
                let _ = fs::set_permissions(sib, Permissions::from_mode(0o600));
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

/// Open (or create) a WAL-mode SQLite connection with sane pragmas.
fn open_conn(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open_with_flags(path, OpenFlags::default())?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "busy_timeout", "5000")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    restrict_wal_shm(path);
    Ok(conn)
}

/// Initialize the schema on a fresh or existing connection.
pub fn init_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS rpc_calls (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            session_id TEXT NOT NULL,
            server_name TEXT NOT NULL,
            rpc_id TEXT,
            method TEXT NOT NULL,
            tool_name TEXT,
            started_at_ms INTEGER NOT NULL,
            duration_ms REAL NOT NULL,
            req_bytes INTEGER NOT NULL,
            resp_bytes INTEGER NOT NULL,
            req_tokens INTEGER NOT NULL,
            resp_tokens INTEGER NOT NULL,
            is_error INTEGER NOT NULL DEFAULT 0,
            error_message TEXT,
            req_preview TEXT,
            resp_preview TEXT
        );
        CREATE TABLE IF NOT EXISTS schema_violations (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            session_id TEXT NOT NULL,
            server_name TEXT NOT NULL,
            rpc_id TEXT,
            direction TEXT NOT NULL,
            code TEXT NOT NULL,
            detail TEXT NOT NULL,
            raw_preview TEXT,
            started_at_ms INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_violation_server_time ON schema_violations(server_name, started_at_ms DESC);
        CREATE INDEX IF NOT EXISTS idx_rpc_server_time ON rpc_calls(server_name, started_at_ms DESC);
        CREATE INDEX IF NOT EXISTS idx_rpc_tool ON rpc_calls(tool_name);",
    )?;
    Ok(())
}

/// TelemetryDb handle. Records are written directly to SQLite.
#[derive(Clone)]
pub struct TelemetryDb {
    db_path: std::path::PathBuf,
}

impl TelemetryDb {
    /// Open the database at `path` and init the schema.
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        // Restrict directory and file to owner-only access before creating
        // or opening the database.
        restrict_permissions(path)?;

        let db_path = path.to_path_buf();

        // Run schema init synchronously on first open
        {
            let conn = open_conn(&db_path)?;
            init_schema(&conn)?;
            drop(conn);
        }

        Ok(TelemetryDb { db_path })
    }

    /// Record a completed RPC call. Synchronous (writes directly to SQLite).
    pub fn record(&self, record: RpcRecord) -> anyhow::Result<()> {
        let conn = open_conn(&self.db_path)?;
        conn.execute(
            "INSERT INTO rpc_calls
                (session_id, server_name, rpc_id, method, tool_name,
                 started_at_ms, duration_ms, req_bytes, resp_bytes,
                 req_tokens, resp_tokens, is_error, error_message,
                 req_preview, resp_preview)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            rusqlite::params![
                record.session_id,
                record.server_name,
                record.rpc_id,
                record.method,
                record.tool_name,
                record.started_at_ms,
                record.duration_ms,
                record.req_bytes,
                record.resp_bytes,
                record.req_tokens,
                record.resp_tokens,
                record.is_error as i32,
                record.error_message,
                record.req_preview,
                record.resp_preview,
            ],
        )?;
        // The write may have created `-wal`/`-shm`; tighten them too.
        restrict_wal_shm(&self.db_path);
        Ok(())
    }

    /// Record a JSON-RPC schema violation (synchronous).
    pub fn record_violation(&self, violation: SchemaViolation) -> anyhow::Result<()> {
        let conn = open_conn(&self.db_path)?;
        conn.execute(
            "INSERT INTO schema_violations
                (session_id, server_name, rpc_id, direction, code, detail,
                 raw_preview, started_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            rusqlite::params![
                violation.session_id,
                violation.server_name,
                violation.rpc_id,
                violation.direction,
                violation.code,
                violation.detail,
                violation.raw_preview,
                violation.started_at_ms,
            ],
        )?;
        // The write may have created `-wal`/`-shm`; tighten them too.
        restrict_wal_shm(&self.db_path);
        Ok(())
    }

    /// Most recent schema violations first, optionally filtered by server.
    pub async fn recent_violations(
        &self,
        limit: i64,
        server: Option<&str>,
    ) -> anyhow::Result<Vec<SchemaViolation>> {
        let server = server.map(str::to_string);
        let db_path = self.db_path.clone();
        tokio::task::spawn_blocking(move || -> rusqlite::Result<Vec<SchemaViolation>> {
            let conn = open_conn(&db_path)?;
            let mut sql = String::from(
                "SELECT session_id, server_name, rpc_id, direction, code, detail,
                        raw_preview, started_at_ms
                  FROM schema_violations WHERE 1=1",
            );
            let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
            if let Some(ref s) = server {
                sql.push_str(" AND server_name = ?");
                params.push(Box::new(s.clone()));
            }
            sql.push_str(" ORDER BY started_at_ms DESC LIMIT ?");
            params.push(Box::new(limit));

            let mut stmt = conn.prepare(&sql)?;
            let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
            let rows = stmt.query_map(&refs[..], |row| {
                Ok(SchemaViolation {
                    session_id: row.get(0)?,
                    server_name: row.get(1)?,
                    rpc_id: row.get(2)?,
                    direction: row.get(3)?,
                    code: row.get(4)?,
                    detail: row.get(5)?,
                    raw_preview: row.get(6)?,
                    started_at_ms: row.get(7)?,
                })
            })?;
            rows.collect()
        })
        .await
        .map_err(|e| anyhow::anyhow!("spawn_blocking failed: {e}"))?
        .map_err(|e| anyhow::anyhow!(e))
    }

    /// Count schema violations, optionally filtered by server and start time.
    pub async fn violation_count(
        &self,
        server: Option<&str>,
        since_ms: Option<i64>,
    ) -> anyhow::Result<i64> {
        let server = server.map(str::to_string);
        let db_path = self.db_path.clone();
        tokio::task::spawn_blocking(move || -> rusqlite::Result<i64> {
            let conn = open_conn(&db_path)?;
            let mut sql = String::from("SELECT COUNT(*) FROM schema_violations WHERE 1=1");
            let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
            if let Some(ref s) = server {
                sql.push_str(" AND server_name = ?");
                params.push(Box::new(s.clone()));
            }
            if let Some(since) = since_ms {
                sql.push_str(" AND started_at_ms >= ?");
                params.push(Box::new(since));
            }
            let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
            conn.query_row(&sql, &refs[..], |row| row.get(0))
        })
        .await
        .map_err(|e| anyhow::anyhow!("spawn_blocking failed: {e}"))?
        .map_err(|e| anyhow::anyhow!(e))
    }

    /// Get the database path used by this handle.
    pub fn path(&self) -> &Path {
        &self.db_path
    }

    /// Run a read-only query against the database.
    pub async fn query<F, R>(&self, f: F) -> anyhow::Result<R>
    where
        F: FnOnce(&Connection) -> rusqlite::Result<R> + Send + 'static,
        R: Send + 'static,
    {
        let path = self.db_path.clone();
        let result = tokio::task::spawn_blocking(move || -> rusqlite::Result<R> {
            let conn = open_conn(&path)?;
            f(&conn)
        })
        .await
        .map_err(|e| anyhow::anyhow!("spawn_blocking failed: {e}"))?;
        result.map_err(|e| anyhow::anyhow!(e))
    }

    /// Per-server summary: total calls, tokens, avg/p95 latency, errors.
    pub async fn server_summary(
        &self,
        server: Option<&str>,
        since_ms: Option<i64>,
    ) -> anyhow::Result<Vec<ServerSummary>> {
        let server = server.map(|s| s.to_string());
        let db_path = self.db_path.clone();
        tokio::task::spawn_blocking(move || -> rusqlite::Result<Vec<ServerSummary>> {
            let conn = open_conn(&db_path)?;

            let mut sql = String::from(
                "SELECT server_name,
                        COUNT(*),
                        COALESCE(SUM(req_tokens), 0),
                        COALESCE(SUM(resp_tokens), 0),
                        AVG(duration_ms),
                        is_error
                  FROM rpc_calls
                  WHERE 1=1",
            );
            let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

            if let Some(ref s) = server {
                sql.push_str(" AND server_name = ?");
                params.push(Box::new(s.clone()));
            }
            if let Some(since) = since_ms {
                sql.push_str(" AND started_at_ms >= ?");
                params.push(Box::new(since));
            }

            sql.push_str(" GROUP BY server_name, is_error ORDER BY server_name");

            let mut summaries: std::collections::BTreeMap<String, ServerSummary> =
                std::collections::BTreeMap::new();

            {
                let mut stmt = conn.prepare(&sql)?;
                let param_refs: Vec<&dyn rusqlite::ToSql> =
                    params.iter().map(|p| p.as_ref()).collect();
                let rows = stmt.query_map(&param_refs[..], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, f64>(4)?,
                        row.get::<_, i32>(5)? == 1,
                    ))
                })?;

                for row in rows {
                    let (sname, calls, req_tok, resp_tok, avg_dur, is_err) = row?;
                    let entry = summaries.entry(sname.clone()).or_insert(ServerSummary {
                        server_name: sname,
                        total_calls: 0,
                        total_req_tokens: 0,
                        total_resp_tokens: 0,
                        avg_duration_ms: 0.0,
                        p95_duration_ms: 0.0,
                        p50_duration_ms: 0.0,
                        error_count: 0,
                    });
                    entry.total_calls += calls;
                    entry.total_req_tokens += req_tok;
                    entry.total_resp_tokens += resp_tok;
                    entry.avg_duration_ms = (entry.avg_duration_ms
                        * (entry.total_calls - calls) as f64
                        + avg_dur * calls as f64)
                        / entry.total_calls as f64;
                    if is_err {
                        entry.error_count += calls;
                    }
                }
            }

            // Latency percentiles per server
            for (sname, summary) in &mut summaries {
                summary.p50_duration_ms = percentile_latency(&conn, sname, since_ms, 0.50)?;
                summary.p95_duration_ms = percentile_latency(&conn, sname, since_ms, 0.95)?;
            }

            Ok(summaries.into_values().collect())
        })
        .await
        .map_err(|e| anyhow::anyhow!("spawn_blocking failed: {e}"))?
        .map_err(|e| anyhow::anyhow!(e))
    }

    /// Per-tool summary per server.
    pub async fn tool_summary(
        &self,
        server: Option<&str>,
        since_ms: Option<i64>,
    ) -> anyhow::Result<Vec<ToolSummary>> {
        let server = server.map(|s| s.to_string());
        let db_path = self.db_path.clone();
        tokio::task::spawn_blocking(move || -> rusqlite::Result<Vec<ToolSummary>> {
            let conn = open_conn(&db_path)?;

            let mut sql = String::from(
                "SELECT server_name, tool_name,
                        COUNT(*),
                        COALESCE(SUM(req_tokens), 0),
                        COALESCE(SUM(resp_tokens), 0),
                        AVG(duration_ms),
                        COALESCE(SUM(is_error), 0)
                  FROM rpc_calls
                  WHERE tool_name IS NOT NULL AND 1=1",
            );
            let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

            if let Some(ref s) = server {
                sql.push_str(" AND server_name = ?");
                params.push(Box::new(s.clone()));
            }
            if let Some(since) = since_ms {
                sql.push_str(" AND started_at_ms >= ?");
                params.push(Box::new(since));
            }

            sql.push_str(" GROUP BY server_name, tool_name ORDER BY server_name, tool_name");

            let mut stmt = conn.prepare(&sql)?;
            let param_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
            let rows = stmt.query_map(&param_refs[..], |row| {
                Ok(ToolSummary {
                    server_name: row.get::<_, String>(0)?,
                    tool_name: row.get::<_, String>(1)?,
                    total_calls: row.get::<_, i64>(2)?,
                    total_req_tokens: row.get::<_, i64>(3)?,
                    total_resp_tokens: row.get::<_, i64>(4)?,
                    avg_duration_ms: row.get::<_, f64>(5)?,
                    p95_duration_ms: 0.0,
                    p50_duration_ms: 0.0,
                    error_count: row.get::<_, i64>(6)?,
                })
            })?;

            let mut results = Vec::new();
            for row in rows {
                results.push(row?);
            }
            for summary in &mut results {
                summary.p50_duration_ms = percentile_latency_for_tool(
                    &conn,
                    &summary.server_name,
                    &summary.tool_name,
                    since_ms,
                    0.50,
                )?;
                summary.p95_duration_ms = percentile_latency_for_tool(
                    &conn,
                    &summary.server_name,
                    &summary.tool_name,
                    since_ms,
                    0.95,
                )?;
            }
            Ok(results)
        })
        .await
        .map_err(|e| anyhow::anyhow!("spawn_blocking failed: {e}"))?
        .map_err(|e| anyhow::anyhow!(e))
    }

    /// Recent calls (most recent first), optionally filtered by server.
    pub async fn recent_calls(
        &self,
        limit: i64,
        server: Option<&str>,
        errors_only: bool,
    ) -> anyhow::Result<Vec<RecentCall>> {
        let server = server.map(|s| s.to_string());
        let db_path = self.db_path.clone();
        tokio::task::spawn_blocking(move || -> rusqlite::Result<Vec<RecentCall>> {
            let conn = open_conn(&db_path)?;

            let mut sql = String::from(
                "SELECT started_at_ms, server_name, method, tool_name,
                        duration_ms, req_tokens, resp_tokens, is_error
                  FROM rpc_calls
                  WHERE 1=1",
            );
            let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

            if let Some(ref s) = server {
                sql.push_str(" AND server_name = ?");
                params.push(Box::new(s.clone()));
            }
            if errors_only {
                sql.push_str(" AND is_error = 1");
            }

            sql.push_str(" ORDER BY started_at_ms DESC LIMIT ?");
            params.push(Box::new(limit));

            let mut stmt = conn.prepare(&sql)?;
            let param_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
            let rows = stmt.query_map(&param_refs[..], |row| {
                let started_at_ms: i64 = row.get(0)?;
                let started_at =
                    DateTime::from_timestamp_millis(started_at_ms).unwrap_or_else(Utc::now);
                Ok(RecentCall {
                    started_at,
                    server_name: row.get::<_, String>(1)?,
                    method: row.get::<_, String>(2)?,
                    tool_name: row.get::<_, Option<String>>(3)?,
                    duration_ms: row.get::<_, f64>(4)?,
                    req_tokens: row.get::<_, i64>(5)?,
                    resp_tokens: row.get::<_, i64>(6)?,
                    is_error: row.get::<_, i32>(7)? == 1,
                })
            })?;

            let mut results = Vec::new();
            for row in rows {
                results.push(row?);
            }
            Ok(results)
        })
        .await
        .map_err(|e| anyhow::anyhow!("spawn_blocking failed: {e}"))?
        .map_err(|e| anyhow::anyhow!(e))
    }

    /// Delete records older than `older_than_ms` and VACUUM.
    pub async fn prune(&self, older_than_ms: i64) -> anyhow::Result<u64> {
        let db_path = self.db_path.clone();
        tokio::task::spawn_blocking(move || -> rusqlite::Result<u64> {
            let conn = open_conn(&db_path)?;
            let calls = conn.execute(
                "DELETE FROM rpc_calls WHERE started_at_ms < ?1",
                rusqlite::params![older_than_ms],
            )?;
            let violations = conn.execute(
                "DELETE FROM schema_violations WHERE started_at_ms < ?1",
                rusqlite::params![older_than_ms],
            )?;
            conn.execute_batch("VACUUM;")?;
            Ok((calls + violations) as u64)
        })
        .await
        .map_err(|e| anyhow::anyhow!("spawn_blocking failed: {e}"))?
        .map_err(|e| anyhow::anyhow!(e))
    }
}

/// Latency percentile for a given server (approximate using sorted index).
fn percentile_latency(
    conn: &Connection,
    server: &str,
    since_ms: Option<i64>,
    percentile: f64,
) -> rusqlite::Result<f64> {
    let mut sql = "SELECT duration_ms FROM rpc_calls WHERE server_name = ?1".to_string();
    let mut params: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(server.to_string())];

    if let Some(since) = since_ms {
        sql.push_str(" AND started_at_ms >= ?2");
        params.push(Box::new(since));
    }

    sql.push_str(" ORDER BY duration_ms");

    let mut stmt = conn.prepare(&sql)?;
    let param_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
    let rows: Vec<f64> = stmt
        .query_map(&param_refs[..], |row| row.get::<_, f64>(0))?
        .filter_map(Result::ok)
        .collect();

    if rows.is_empty() {
        return Ok(0.0);
    }

    let idx = (((rows.len() as f64) * percentile).ceil() as usize - 1).min(rows.len() - 1);
    Ok(rows[idx])
}

/// Latency percentile for a specific server + tool pair.
fn percentile_latency_for_tool(
    conn: &Connection,
    server: &str,
    tool: &str,
    since_ms: Option<i64>,
    percentile: f64,
) -> rusqlite::Result<f64> {
    let mut sql =
        "SELECT duration_ms FROM rpc_calls WHERE server_name = ?1 AND tool_name = ?2".to_string();
    let mut params: Vec<Box<dyn rusqlite::ToSql>> =
        vec![Box::new(server.to_string()), Box::new(tool.to_string())];

    if let Some(since) = since_ms {
        sql.push_str(" AND started_at_ms >= ?3");
        params.push(Box::new(since));
    }

    sql.push_str(" ORDER BY duration_ms");

    let mut stmt = conn.prepare(&sql)?;
    let param_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
    let rows: Vec<f64> = stmt
        .query_map(&param_refs[..], |row| row.get::<_, f64>(0))?
        .filter_map(Result::ok)
        .collect();

    if rows.is_empty() {
        return Ok(0.0);
    }
    let idx = (((rows.len() as f64) * percentile).ceil() as usize - 1).min(rows.len() - 1);
    Ok(rows[idx])
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    fn test_db_path() -> std::path::PathBuf {
        let f = NamedTempFile::new().unwrap();
        f.path().to_path_buf()
    }

    async fn setup_db() -> TelemetryDb {
        let path = test_db_path();
        let db = TelemetryDb::open(&path).unwrap();
        // Records are written directly, no background writer needed for sync tests
        db
    }

    #[tokio::test]
    async fn test_open_and_record() {
        let db = setup_db().await;

        let record = RpcRecord {
            session_id: "sess-1".to_string(),
            server_name: "test-server".to_string(),
            rpc_id: Some("1".to_string()),
            method: "tools/list".to_string(),
            tool_name: None,
            started_at_ms: chrono::Utc::now().timestamp_millis(),
            duration_ms: 12.5,
            req_bytes: 100,
            resp_bytes: 200,
            req_tokens: 25,
            resp_tokens: 50,
            is_error: false,
            error_message: None,
            req_preview: Some("{\"jsonrpc\":\"2.0\"}".to_string()),
            resp_preview: Some("{\"tools\":[]}".to_string()),
        };
        db.record(record).unwrap();

        let calls = db.recent_calls(10, None, false).await.unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].server_name, "test-server");
        assert_eq!(calls[0].method, "tools/list");
        assert_eq!(calls[0].req_tokens, 25);
        assert_eq!(calls[0].resp_tokens, 50);
        assert!(!calls[0].is_error);
    }

    #[tokio::test]
    async fn test_concurrent_writes() {
        let path = test_db_path();
        let db1 = TelemetryDb::open(&path).unwrap();
        let db2 = TelemetryDb::open(&path).unwrap();

        let db1_clone = db1.clone();
        let h1 = tokio::spawn(async move {
            for i in 0..10 {
                let _ = db1_clone.record(RpcRecord {
                    session_id: "sess".to_string(),
                    server_name: "srv-a".to_string(),
                    rpc_id: Some(format!("{i}")),
                    method: "tools/call".to_string(),
                    tool_name: Some("read".to_string()),
                    started_at_ms: chrono::Utc::now().timestamp_millis(),
                    duration_ms: 5.0,
                    req_bytes: 50,
                    resp_bytes: 80,
                    req_tokens: 12,
                    resp_tokens: 20,
                    is_error: false,
                    error_message: None,
                    req_preview: None,
                    resp_preview: None,
                });
            }
        });
        let db2_clone = db2.clone();
        let h2 = tokio::spawn(async move {
            for i in 0..10 {
                let _ = db2_clone.record(RpcRecord {
                    session_id: "sess".to_string(),
                    server_name: "srv-b".to_string(),
                    rpc_id: Some(format!("{i}")),
                    method: "tools/call".to_string(),
                    tool_name: Some("write".to_string()),
                    started_at_ms: chrono::Utc::now().timestamp_millis(),
                    duration_ms: 10.0,
                    req_bytes: 60,
                    resp_bytes: 90,
                    req_tokens: 15,
                    resp_tokens: 25,
                    is_error: false,
                    error_message: None,
                    req_preview: None,
                    resp_preview: None,
                });
            }
        });
        let _ = tokio::join!(h1, h2);

        let all = db1.clone().recent_calls(100, None, false).await.unwrap();
        assert_eq!(all.len(), 20);
    }

    #[tokio::test]
    async fn test_prune() {
        let db = setup_db().await;

        let now = chrono::Utc::now().timestamp_millis();
        let old = now - 100_000;

        let _ = db.record(RpcRecord {
            session_id: "sess".to_string(),
            server_name: "srv".to_string(),
            rpc_id: None,
            method: "initialize".to_string(),
            tool_name: None,
            started_at_ms: old,
            duration_ms: 1.0,
            req_bytes: 10,
            resp_bytes: 10,
            req_tokens: 2,
            resp_tokens: 2,
            is_error: false,
            error_message: None,
            req_preview: None,
            resp_preview: None,
        });
        let _ = db.record(RpcRecord {
            session_id: "sess".to_string(),
            server_name: "srv".to_string(),
            rpc_id: None,
            method: "initialized".to_string(),
            tool_name: None,
            started_at_ms: now,
            duration_ms: 1.0,
            req_bytes: 10,
            resp_bytes: 10,
            req_tokens: 2,
            resp_tokens: 2,
            is_error: false,
            error_message: None,
            req_preview: None,
            resp_preview: None,
        });

        let deleted = db.prune(now - 50_000).await.unwrap();
        assert_eq!(deleted, 1);

        let remaining = db.recent_calls(10, None, false).await.unwrap();
        assert_eq!(remaining.len(), 1);
    }

    #[test]
    fn test_default_db_path_returns_something() {
        let _path = default_db_path();
    }

    #[tokio::test]
    async fn test_tool_summary_computes_p95_and_errors() {
        let db = setup_db().await;
        let now = chrono::Utc::now().timestamp_millis();
        for (i, duration) in [1.0, 2.0, 3.0, 4.0, 5.0].iter().enumerate() {
            db.record(RpcRecord {
                session_id: "s".into(),
                server_name: "srv".into(),
                rpc_id: Some(format!("{i}")),
                method: "tools/call".into(),
                tool_name: Some("read".into()),
                started_at_ms: now - (i as i64),
                duration_ms: *duration,
                req_bytes: 10,
                resp_bytes: 20,
                req_tokens: 5,
                resp_tokens: 10,
                is_error: i == 4,
                error_message: None,
                req_preview: None,
                resp_preview: None,
            })
            .unwrap();
        }

        let summaries = db.tool_summary(None, None).await.unwrap();
        assert_eq!(summaries.len(), 1);
        assert!(
            summaries[0].p95_duration_ms >= 4.0,
            "p95 should reflect recorded durations: {}",
            summaries[0].p95_duration_ms
        );
        assert_eq!(summaries[0].error_count, 1);
    }

    #[tokio::test]
    async fn test_summaries_compute_p50() {
        let db = setup_db().await;
        let now = chrono::Utc::now().timestamp_millis();
        for (i, duration) in [1.0, 2.0, 3.0, 4.0, 5.0].iter().enumerate() {
            db.record(RpcRecord {
                session_id: "s".into(),
                server_name: "srv".into(),
                rpc_id: Some(format!("{i}")),
                method: "tools/call".into(),
                tool_name: Some("read".into()),
                started_at_ms: now - (i as i64),
                duration_ms: *duration,
                req_bytes: 10,
                resp_bytes: 20,
                req_tokens: 5,
                resp_tokens: 10,
                is_error: false,
                error_message: None,
                req_preview: None,
                resp_preview: None,
            })
            .unwrap();
        }

        let servers = db.server_summary(None, None).await.unwrap();
        let tools = db.tool_summary(None, None).await.unwrap();
        assert!(
            (servers[0].p50_duration_ms - 3.0).abs() < f64::EPSILON,
            "server p50: {}",
            servers[0].p50_duration_ms
        );
        assert!(
            (tools[0].p50_duration_ms - 3.0).abs() < f64::EPSILON,
            "tool p50: {}",
            tools[0].p50_duration_ms
        );
    }

    #[tokio::test]
    async fn test_record_and_query_schema_violations() {
        let db = setup_db().await;
        let now = chrono::Utc::now().timestamp_millis();
        for code in ["bad_version", "invalid_params"] {
            db.record_violation(SchemaViolation {
                session_id: "s".into(),
                server_name: "srv".into(),
                rpc_id: Some("1".into()),
                direction: "request".into(),
                code: code.into(),
                detail: format!("detail for {code}"),
                raw_preview: Some("{\"jsonrpc\":\"1.0\"}".into()),
                started_at_ms: now,
            })
            .unwrap();
        }

        let found = db.recent_violations(10, None).await.unwrap();
        assert_eq!(found.len(), 2);
        let count = db.violation_count(None, None).await.unwrap();
        assert_eq!(count, 2);
    }

    #[tokio::test]
    async fn test_prune_also_removes_old_violations() {
        let db = setup_db().await;
        let now = chrono::Utc::now().timestamp_millis();
        let old = now - 100_000;

        db.record(RpcRecord {
            session_id: "s".into(),
            server_name: "srv".into(),
            rpc_id: None,
            method: "initialize".into(),
            tool_name: None,
            started_at_ms: old,
            duration_ms: 1.0,
            req_bytes: 10,
            resp_bytes: 10,
            req_tokens: 2,
            resp_tokens: 2,
            is_error: false,
            error_message: None,
            req_preview: None,
            resp_preview: None,
        })
        .unwrap();
        db.record_violation(SchemaViolation {
            session_id: "s".into(),
            server_name: "srv".into(),
            rpc_id: None,
            direction: "request".into(),
            code: "bad_version".into(),
            detail: "x".into(),
            raw_preview: None,
            started_at_ms: old,
        })
        .unwrap();
        db.record_violation(SchemaViolation {
            session_id: "s".into(),
            server_name: "srv".into(),
            rpc_id: None,
            direction: "request".into(),
            code: "bad_version".into(),
            detail: "x".into(),
            raw_preview: None,
            started_at_ms: now,
        })
        .unwrap();

        let deleted = db.prune(now - 50_000).await.unwrap();
        assert_eq!(
            deleted, 2,
            "one call and one old violation should be deleted"
        );
        let remaining = db.recent_violations(10, None).await.unwrap();
        assert_eq!(remaining.len(), 1);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn test_open_restricts_db_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("nested").join("telemetry.db");

        let db = TelemetryDb::open(&db_path).unwrap();
        db.record(RpcRecord {
            session_id: "s".into(),
            server_name: "srv".into(),
            rpc_id: None,
            method: "initialize".into(),
            tool_name: None,
            started_at_ms: chrono::Utc::now().timestamp_millis(),
            duration_ms: 1.0,
            req_bytes: 10,
            resp_bytes: 10,
            req_tokens: 1,
            resp_tokens: 1,
            is_error: false,
            error_message: None,
            req_preview: None,
            resp_preview: None,
        })
        .unwrap();

        // Parent directory must be owner-only (0o700).
        let parent_mode = fs::metadata(dir.path().join("nested"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(
            parent_mode & 0o777,
            0o700,
            "parent dir mode: {:o}",
            parent_mode
        );

        // Database file must be owner-only (0o600).
        let file_mode = fs::metadata(&db_path).unwrap().permissions().mode();
        assert_eq!(file_mode & 0o777, 0o600, "db file mode: {:o}", file_mode);

        // Sanity: the record is still readable through the API.
        assert_eq!(db.recent_calls(10, None, false).await.unwrap().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn test_restrict_wal_shm_tightens_siblings() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("telemetry.db");

        // Create the WAL/SHM siblings with permissive modes.
        for suffix in ["-wal", "-shm"] {
            let sib = dir.path().join(format!("telemetry.db{suffix}"));
            std::fs::write(&sib, b"test").unwrap();
            std::fs::set_permissions(&sib, std::fs::Permissions::from_mode(0o644)).unwrap();
        }

        restrict_wal_shm(&db_path);

        // Both siblings must now be owner-only.
        for suffix in ["-wal", "-shm"] {
            let sib = dir.path().join(format!("telemetry.db{suffix}"));
            let mode = std::fs::metadata(&sib).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{} mode: {:o}", suffix, mode);
        }
    }
}
