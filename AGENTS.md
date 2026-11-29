# Aevra Desktop Agent Guide

- Architecture & install guide: `README.md`, specs under `docs/specs/`
- Coding standards (judgement calls): `CODING_STANDARDS.md`
- Canonical helper overlay: `scripts/prepare-helper.mjs` overlays `vendor/aevra`; `m vendor/aevra` in `git status` reflects that local overlay state — never `git reset` `vendor/aevra` blindly.
- MCP parity lock: `crates/desktop-mcp/tests/parity.rs` pins tool names and `additionalProperties: false` schemas against `vendor/aevra`; add new MCP parameters in `aevra` first.
- Verification commands (run both GUI and headless CLI checks):
  - `cargo fmt --check`
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`
  - `cargo clippy -p desktop-app --no-default-features --all-targets --locked -- -D warnings`
  - `cargo test --workspace --locked` and `cargo test -p desktop-app --no-default-features --lib --locked`
  - `node scripts/check-pins.mjs && node --test scripts/helper-overlay.test.mjs scripts/library-boundary.test.mjs scripts/release-workflows.test.mjs`
