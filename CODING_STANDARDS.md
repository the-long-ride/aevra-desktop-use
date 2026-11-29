# Aevra Desktop Coding Standards

Automated checks (`cargo fmt --check`, `cargo clippy --locked -- -D warnings` on both default GUI and `--no-default-features`, `scripts/check-pins.mjs`, and `crates/desktop-mcp/tests/parity.rs`) enforce formatting, strict Rust lints, helper crate boundaries, and MCP parity. Keep them green rather than repeating lint rules in prose.

Reserve human/review judgement for:

- **Workspace crate reuse**: reuse `[workspace.dependencies]` pinned in root `Cargo.toml` (such as `base64`, `serde`, `serde_json`, `reqwest`, `subtle`) instead of hand-rolling parsers or codecs.
- **No direct platform deps outside helper**: native OS dependencies belong in `vendor/aevra/helper`, never in `desktop-core`.
- **Canonical submodule hygiene**: treat `vendor/aevra` as an overlay target managed by `scripts/prepare-helper.mjs`; preserve uncommitted edits when inspected.
