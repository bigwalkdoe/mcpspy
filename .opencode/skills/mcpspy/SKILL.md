---
name: mcpspy
description: Measure what an MCP server actually costs - wrap any stdio MCP server transparently to record per-call latency, token estimates, errors and schema violations in local SQLite, then read them with stats, tail, top or compare, or let an agent audit itself via the mcpspy mcp tools (get_mcp_stats, get_slow_calls). Use when optimizing token burn or debugging a misbehaving MCP server.
---

# mcpspy

Zero-config, local-first MCP traffic inspector, latency profiler and token auditor. Two ways in:

- **CLI** (any shell): `mcpspy <wrap|init|stats|tail|top|compare|prune>`
- **MCP** (`stdio` server): `mcpspy mcp` exposes `get_mcp_stats` and `get_slow_calls`

## When to use it

- An MCP server feels slow or burns too many tokens and you want numbers per call.
- You changed a server's slicing/limits and want before/after evidence.
- You suspect malformed JSON-RPC or schema violations from a server.
- An agent needs to audit its own token burn (via `mcpspy mcp`).

Don't use it for non-MCP processes - it speaks JSON-RPC 2.0 over stdio.

## Quick start

```bash
cargo install --path .
mcpspy wrap --name treecut -- treecut mcp      # use this command anywhere the MCP server command goes
mcpspy init ~/.config/opencode/opencode.json   # or rewrite existing config entries (keeps a .bak)
mcpspy stats                                  # ranked per-tool table
```

- `--db <path>` - use a separate telemetry database (e.g. one per experiment); default is the shared local store.
- `--no-payloads` - store metadata only, no redacted payload previews.

## The optimal loop

1. **Wrap** - replace the server command with `mcpspy wrap --name <label> -- <original command>` (or `mcpspy init <config>` to rewrite a config in place).
2. **Do the work** - run the agent normally; the proxy forwards frames byte-for-byte and records telemetry.
3. **Read the numbers** - `mcpspy stats [--server X] [--since 7d] [--json]`, then `mcpspy tail -n 20 --errors-only` for problems.
4. **Compare experiments** - `mcpspy compare --baseline A --optimized B` for token savings and p50/p95 changes between two databases.
5. **Watch live if needed** - `mcpspy top` (TUI), then `mcpspy prune --older-than 7d`.

## Rules of thumb

- In proxy mode stdout carries only JSON-RPC - never wrap it in something that prints banners, or the client breaks.
- Malformed JSON is passed through untouched; use `mcpspy tail --violations` to see schema issues.
- Payload previews are redacted before hitting disk (tokens, keys, passwords, DB URLs); `--no-payloads` removes them entirely.
- Use one `--db` per experiment so `compare` is meaningful.
- Latency and token counts are estimates from framing - good for ranking, not billing.

## Command map

| Goal | CLI | MCP tool |
|---|---|---|
| Wrap a server | `mcpspy wrap [--name LABEL] [--no-payloads] -- <cmd>` | - |
| Auto-wrap a config | `mcpspy init <config>` | - |
| Ranked stats | `mcpspy stats [--server] [--since] [--json]` | `get_mcp_stats` |
| Recent calls / errors / violations | `mcpspy tail [-n] [--errors-only] [--violations]` | - |
| Slow calls | - | `get_slow_calls` |
| Live TUI | `mcpspy top` | - |
| Compare two databases | `mcpspy compare --baseline A --optimized B [--json]` | - |
| Prune old rows | `mcpspy prune --older-than 7d` | - |

## Troubleshooting

- **`stats` is empty** - the server was not started through `wrap`, or you are reading a different `--db`.
- **MCP client fails to parse the stream** - a wrapper around `mcpspy wrap` is printing to stdout; remove it.
- **Payload previews missing** - expected with `--no-payloads`, and secrets are always redacted before storage.
- **`top` unavailable** - the binary was built without the `tui` feature (`cargo build --no-default-features` drops it).
- **Config rewritten badly** - `mcpspy init` keeps a `.bak` of the original file; restore it and retry.
- **Concurrent servers block** - the WAL store has a 5s busy timeout; a long-running writer can still make another server wait.

## For other agents

- **OpenCode / Claude Code / Cursor**: point the MCP server's command at `mcpspy wrap -- <original command>`, or run `mcpspy init` on the config.
- **Self-audit**: add `mcpspy mcp` as a second MCP server so the agent can call `get_mcp_stats` / `get_slow_calls`.
