# mcpspy persistent memory

This directory replaces the unavailable `supermemory` / Cloudflare Agent Memory tools. Each entry has a `type` and `scope` matching the memory schema so it can be imported later.

## Index

- [project-config.md](project-config.md) — stack, commands, feature flags, toolchain
- [architecture.md](architecture.md) — modules, proxy flow, DB schema, interfaces
- [conventions.md](conventions.md) — TDD, commits, tests, docs workflow
- [gotchas.md](gotchas.md) — fixed bugs, known gaps, environment traps
- [evolution.md](evolution.md) — release history and the wider `*cut` ecosystem

## Entry format

Every entry is labeled `### [type] Title (scope: ...)` with `type` one of `project-config`, `architecture`, `learned-pattern`, `error-solution`, `preference`, and `scope` one of `project`, `user`.
