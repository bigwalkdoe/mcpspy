# mcpspy compare Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add `mcpspy compare`, which quantifies token and latency changes between two telemetry databases so the `*cut` token-savings workflow in the README can be run directly.

**Architecture:** A new binary-only module `src/cli_compare.rs` holds pure comparison/render functions plus a thin `run` that opens two `TelemetryDb`s, reads `server_summary` for the same `--since` window, and joins rows by server name. `src/main.rs` gains a `Compare` subcommand. Nothing in `src/core/` changes.

**Tech Stack:** Rust 2024, clap derive, tokio runtime, rusqlite (via `TelemetryDb`), serde_json, existing `cli_util` duration/format helpers.

**Spec:** `SPEC.md` (invariants and CLI command list), `README.md` (treecut/logcut token-savings workflow).

## Global Constraints

- `stdout` is a pure report/command pipe; diagnostics go to stderr.
- `src/core/` must never import `clap`, `ratatui`, `crossterm`, or `rmcp`.
- Reuse `TelemetryDb::server_summary` and `cli_util::parse_duration_ms`; do not add dependencies.
- Tests: TDD red-green for every new function; full `cargo fmt`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --locked`, feature-gated checks, and `cargo publish --dry-run` before any release.

## Review Focus

- A baseline with zero tokens must report savings as `null`/`n/a`, never a divide-by-zero, `NaN`, or a fabricated 100% (Task 1 test).
- A server present in only one database must still appear with zero for the missing side (Task 1 test).
- Savings must be based on total tokens (req + resp), not on call count (Task 1 test).
- A missing database path must fail with a clear error instead of silently creating an empty DB (Task 3 test).
- `--json` must emit valid JSON containing both baseline and optimized values for each row (Task 2 and Task 3 tests).

---

### Task 1: Comparison model and join

**Files:**
- Create: `src/cli_compare.rs`
- Test: inline `#[cfg(test)] mod tests` in the same file

**Interfaces:**
- Consumes: `mcpspy::core::models::ServerSummary`.
- Produces: `pub fn token_saving_pct(baseline: i64, optimized: i64) -> Option<f64>`, `pub struct CompareRow`, `pub fn compare_servers(baseline: &[ServerSummary], optimized: &[ServerSummary]) -> Vec<CompareRow>`.
  `CompareRow` fields: `server_name: String`, `baseline_calls: i64`, `optimized_calls: i64`, `baseline_tokens: i64`, `optimized_tokens: i64`, `token_saving_pct: Option<f64>`, `baseline_p50_ms: f64`, `optimized_p50_ms: f64`, `baseline_p95_ms: f64`, `optimized_p95_ms: f64`, `baseline_errors: i64`, `optimized_errors: i64`. Derive `Debug, Clone, Serialize`.

- [ ] **Step 1: Write the failing tests for `token_saving_pct` and `compare_servers`**

Create `src/cli_compare.rs` containing only the test module, and add `mod cli_compare;` to `src/main.rs`. Assert: `token_saving_pct(1000, 750) == Some(25.0)`; `token_saving_pct(0, 500) == None`; join of one shared server and one baseline-only and one optimized-only server yields three rows, missing-side tokens/calls are 0, and rows are sorted by descending `baseline_tokens - optimized_tokens`. Make the shared row have equal call counts on both sides but different token totals, so the test pins token-based savings.

- [ ] **Step 2: Run `cargo test --bin mcpspy cli_compare` and confirm the tests fail to compile with unresolved `token_saving_pct` and `compare_servers`**

- [ ] **Step 3: Implement the two functions and struct in `src/cli_compare.rs`**

`token_saving_pct` returns `None` when `baseline <= 0`; otherwise `(baseline - optimized) as f64 / baseline as f64 * 100.0`. Tokens are `total_req_tokens + total_resp_tokens`. Sort by token delta descending, then server name ascending for stable ties.

- [ ] **Step 4: Run `cargo test --bin mcpspy cli_compare` and confirm all tests pass**

- [ ] **Step 5: Commit `feat: add telemetry comparison model`**

### Task 2: Table and JSON renderers

**Files:**
- Modify: `src/cli_compare.rs`
- Test: inline `#[cfg(test)] mod tests` in the same file

**Interfaces:**
- Consumes: `CompareRow` from Task 1.
- Produces: `pub fn render_table(rows: &[CompareRow]) -> String`, `pub fn render_json(rows: &[CompareRow]) -> anyhow::Result<String>`.

- [ ] **Step 1: Write the failing renderer tests**

Assert table contains headers `SERVER`, `BASE TOK`, `OPT TOK`, `SAVING`, `P50`, `P95`, and a row for `alpha` with `25.0%`; assert `render_table(&[])` contains `no data`. Assert `render_json` parses as JSON, has top-level `rows`, and each row has `server_name`, `baseline_tokens`, `optimized_tokens`, and `token_saving_pct` with the shared row's value equal to 25.0.

- [ ] **Step 2: Run `cargo test --bin mcpspy cli_compare` and confirm the tests fail on missing functions**

- [ ] **Step 3: Implement the renderers in `src/cli_compare.rs`**

Use `cli_util::format_token_count` and `format_duration_ms` for the table; format `None` savings as `n/a`. JSON is pretty-printed `{"rows": [...]}` via `serde_json`.

- [ ] **Step 4: Run `cargo test --bin mcpspy cli_compare` and confirm all tests pass**

- [ ] **Step 5: Commit `feat: render comparison table and JSON`**

### Task 3: CLI wiring, end-to-end test, and docs

**Files:**
- Modify: `src/cli_compare.rs`, `src/main.rs`, `README.md`, `docs/usage.md`, `SPEC.md`, `CHANGELOG.md`
- Create: `tests/compare_tests.rs`

**Interfaces:**
- Consumes: renderers and `compare_servers` from Tasks 1–2; `TelemetryDb::record`, `RpcRecord` for seeding test databases.
- Produces: `pub fn run(baseline_path: &str, optimized_path: &str, server: Option<&str>, since: &str, json: bool) -> anyhow::Result<()>`; CLI form `mcpspy compare --baseline <PATH> --optimized <PATH> [--server NAME] [--since 24h] [--json]`.

- [ ] **Step 1: Write the failing end-to-end test in `tests/compare_tests.rs`**

Seed two temporary SQLite DBs with `TelemetryDb::record`: baseline server `alpha` with `req_tokens=400, resp_tokens=600`, optimized `alpha` with `req_tokens=300, resp_tokens=450`, timestamps now. Spawn `env!("CARGO_BIN_EXE_mcpspy")` with `compare --baseline … --optimized … --json`. Assert exit success, valid JSON, `rows[0].server_name == "alpha"`, `baseline_tokens == 1000`, `optimized_tokens == 750`, `token_saving_pct == 25.0`. Add a second test asserting a nonexistent baseline path exits non-zero and stderr contains `database not found`.

- [ ] **Step 2: Run `cargo test --test compare_tests` and confirm both tests fail because the subcommand does not exist**

- [ ] **Step 3: Implement `run` and wire the `Compare` variant into `src/main.rs`**

Expand `~` on both paths with `cli_util::expand_tilde`; reject nonexistent paths with `anyhow::bail!("database not found: {path}")`; open both DBs; compute one shared `since_ms` from `parse_duration_ms(since)`; call `server_summary(server, Some(since_ms))` on each; compare, sort, render, print.

- [ ] **Step 4: Run `cargo test --test compare_tests` and confirm both tests pass**

- [ ] **Step 5: Update docs**

Add `compare` to README features and usage guide, to `SPEC.md` §5 CLI list, and to `CHANGELOG.md` under `Unreleased`.

- [ ] **Step 6: Run the full verification gate**

`cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --locked`, `cargo check --locked --no-default-features`, `cargo check --locked --no-default-features --features mcp`, `cargo publish --dry-run --allow-dirty`.

- [ ] **Step 7: Commit `feat: add compare command for token savings`**
