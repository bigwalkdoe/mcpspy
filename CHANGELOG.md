# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.5] - 2026-12-05

### Changed
- MCP tool surface: annotations on both tools, TDQS-oriented tool descriptions.

## [0.2.4] - 2026-12-03

### Added

- MCP Registry metadata (`server.json`) and `mcp-name` ownership marker in README for registry publishing.
- `mcpspy compare --baseline <PATH> --optimized <PATH> [--server NAME] [--since DURATION] [--json]` — joins two telemetry databases by server name and reports token savings, p50/p95 latency, and error deltas. Missing paths fail explicitly; zero baselines report `n/a` instead of a fabricated percentage.

## [0.2.2] - 2026-11-29

### Changed

- Aligned `SPEC.md` and source-file comments with the shipped implementation: crate version, file layout, direct SQLite write model, `schema_violations` table, and the full CLI command list.
- Updated the bug-report template's version placeholder to the current release.

## [0.2.1] - 2026-11-29

### Added

- `--version` and `-V` flags printing `mcpspy <crate version>`; previously both were rejected as unexpected arguments.

## [0.2.0] - 2026-11-29

### Added

- Documentation suite under `docs/`: usage, MCP reference, architecture, and troubleshooting guides.
- Repository metadata: issue and pull-request templates, Dependabot configuration, CI workflow, contributing guide, and changelog.
- MCP Registry metadata (`server.json`) and MCPRush badge.
- p50 latency alongside p95 in `stats`, `top`, and the MCP `get_mcp_stats` payload.
- JSON-RPC 2.0 schema-violation detection and storage, with `mcpspy tail --violations` and a violation count in `stats` / `get_mcp_stats`.

### Changed

- Upgraded `ratatui` to 0.30.2 and `crossterm` to 0.29, pulling patched `lru` 0.18 and resolving RUSTSEC-2026-0002.

### Fixed

- `prune` now deletes old schema violations alongside old call records; previously violations accumulated forever.

## [0.1.0] - 2026-11-28

### Added

- Transparent stdio proxy (`mcpspy wrap`) with byte-for-byte frame forwarding, malformed-JSON pass-through, and request/response correlation by JSON-RPC id.
- Child stderr forwarding to host stderr.
- WAL-mode SQLite telemetry store with concurrent writes, token/latency accounting, and secret redaction on stored payload previews and error messages.
- CLI analytics: `stats` (table and JSON), `tail`, `prune`, and `init` for auto-wrapping MCP configs.
- Live `ratatui` dashboard (`mcpspy top`, feature `tui`).
- Self-inspecting `rmcp` stdio server (`mcpspy mcp`, feature `mcp`) exposing `get_mcp_stats` and `get_slow_calls`.
- Compound duration parsing such as `1h30m` and `2d12h`.
- End-to-end proxy tests and unit tests (48 passing).
