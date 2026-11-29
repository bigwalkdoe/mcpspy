# Evolution memories (scope: project)

### [architecture] Build history and phase execution (scope: project)

Five commits on 2026-11-28/29 built the whole project: `dd3066b` initial, `5678838` docs/metadata, `2320659` security+lint, `5566d8d` p50+schema violations, `9321f7d` v0.2.0 hardening, then `a2158db` added `--version` for v0.2.1 and a docs-alignment commit for v0.2.2. The SPEC's four phases were executed inline, then two unimplemented promises (p50, schema violations) became an unofficial Phase 5 and release hardening Phase 6. No feature branches; all work on `main`.

### [project-config] Release state (scope: project)

`v0.2.0` tag points at `9321f7d`, published on GitHub with four target artifacts (Linux x86_64, macOS x86_64 + aarch64, Windows x86_64) plus `.sha256` files. `v0.2.1` added `--version`/`-V` (TDD test in `tests/cli_version_tests.rs`); `v0.2.2` aligns stale docs/comments with shipped code. Both patch releases ship the same four artifacts. crates.io has mcpspy 0.2.2; verify with `cargo install mcpspy --version 0.2.2 --locked`. MCP Registry metadata lives in `server.json`.

### [architecture] Sibling `*cut` ecosystem (scope: project)

Same author (`bigwalkdoe`) maintains `treecut` (AST/call-graph slicing), `logcut` (runtime log/stacktrace/compiler-error slicing), `agentcut` (installs both, writes merged MCP configs and a `/cut-debug` command), and `mcpspy` (MCP traffic/token auditing). mcpspy's README documents a token-savings workflow that wraps treecut and logcut and compares `stats --json` token totals. This is the intended integration context for future work.
