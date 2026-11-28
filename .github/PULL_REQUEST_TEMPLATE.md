## What changed

<!-- Short description of the behavior change. Reference the relevant SPEC.md section. -->

## Verification

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --all-targets --all-features -- -D warnings`
- [ ] `cargo test --locked`
- [ ] Feature-gated builds checked (no-default-features and mcp-only)
- [ ] `cargo publish --dry-run` if packaging or metadata changed
- [ ] `CHANGELOG.md` updated for user-visible changes
- [ ] `docs/` updated if command behavior or defaults changed

## Protocol and safety impact

- [ ] `stdout` remains a pure JSON-RPC pipe in `wrap` and `mcp` modes
- [ ] Malformed JSON lines are still forwarded verbatim
- [ ] New stored text passes through the secret redactor
- [ ] `src/core/` remains free of UI and transport dependencies

<!-- Do not paste real secrets, logs, or telemetry into this PR. -->
