---
schema_version: 1
id: "workflow.release"
title: "Build, version and release Desktop"
kind: "workflow"
status: "verified"
summary: "Prepare both independent Aevra pins, verify the canonical version, and package GUI and CLI artifacts from one tested source commit."
tags: ["release", "version", "lockfile", "build"]
source_paths: [".cargo/config.toml", ".github/workflows/ci.yml", ".github/workflows/release.yml", ".gitmodules", "Cargo.lock", "Cargo.toml", "crates/desktop-app/Cargo.toml", "crates/desktop-core/Cargo.toml", "crates/desktop-mcp/Cargo.toml", "crates/desktop-mcp/build.rs", "crates/desktop-policy/Cargo.toml", "packaging/licenses/code-mode/README.md", "packaging/macos/Info.plist", "patches/helper-parity.json", "patches/helper-parity.patch", "scripts/check-pins.mjs", "scripts/code-mode-build.test.mjs", "scripts/helper-overlay.test.mjs", "scripts/library-boundary.test.mjs", "scripts/prepare-code-mode.mjs", "scripts/prepare-helper.mjs", "scripts/release-target.mjs", "scripts/release-workflows.test.mjs"]
related_specs: ["feature.local-code-mode", "feature.http-startup-port"]
last_doc_update_at: "2026-12-16T11:22:40+00:00"
last_verified_at: "2026-12-17T03:51:19+00:00"
last_verified_code_commit: "6635e9249024a6722c0e374b4b57a5d149c35eaa"
last_source_change_commit: "aa61c076c9c724bf899db0d1dce55e4930e243db"
last_source_change_at: "2026-12-17T01:54:46+07:00"
source_fingerprint: "sha256:30f92b3ea58c25a33c16724c2532786cc6d67a4d4652af8708a1e46919bdd310"
---

# Build, version and release Desktop

## Purpose and boundaries

Build the native Desktop app and its headless CLI from the same reviewed source
without changing what the two MCP transports can do. A manifest bump or an open
pull request does not publish a release.

## Observable behavior

- The canonical source version is `[workspace.package].version` in `Cargo.toml`.
  The four Desktop packages inherit it and have matching entries in `Cargo.lock`.
  The independent native helper and Code Mode package keep their own versions.
  Release packaging fills both macOS bundle version fields from the validated tag.
- `vendor/aevra` supplies the canonical native helper. Its gitlink is checked
  against the overlay manifest and source hashes. The overlay script completes
  an intact baseline or accepts an already prepared tree; it refuses drift or
  partial changes instead of discarding user edits. The validated overlay carries
  the canonical X11 foreground-input refusal without moving the helper gitlink or
  the separate Code Mode source pin. Both GUI and CLI consume the same helper.
- Desktop's sandbox runner is a separate exact Cargo Git revision. The guest and
  precompile tool come from that same checkout. Build native bytes on the host
  matching the intended release target. The build checks revision, target, path
  and digest against the prepared artifact; it does not fetch one at runtime.
- The release workflow accepts a version-tag push or manual dispatch with an
  existing versioned tag. Tag validation selects one commit. CI and both package
  variants use that same commit. The release job derives notes from the matching
  changelog section and includes checksums and relevant license notices.

## Workflow

1. Initialize the pinned native helper and prepare its overlay.
2. Use Rust 1.97.1 or a newer stable release. Build the pinned Code Mode artifact
   on the target platform, then build with Cargo's lockfile. Keep macOS bundle
   placeholders in source: packaging fills them.
3. On an authorized release, use the validated matching tag. The required CI
   must pass before packages can advance to publishing.

## Code map

- `Cargo.toml` and `Cargo.lock` — canonical version, local crate versions and runner pin.
- `scripts/prepare-helper.mjs` and `patches/helper-parity.json` — validated native helper overlay.
- `scripts/prepare-code-mode.mjs` and `crates/desktop-mcp/build.rs` — native artifact derivation and consistency checks.
- `scripts/release-target.mjs` and `.github/workflows/release.yml` — version and source validation, package matrix and release notes.

## Verification

`check-pins.mjs` verifies the prepared helper/library boundary. The Code Mode
build, overlay, library-boundary and release-workflow tests use local fixtures.
The X11 safety checks keep captured-window attribution and prove no foreground
requests dispatch; the ordinary mocked tests keep authorized semantic actions
separate. Private native X11 and Wayland fixtures remain hosted checks. Version
checks do not prove platform-specific runtime operation or publication.

## Related documentation

- [Local Desktop Code Mode](../features/local-code-mode.md)
- [Custom HTTP startup port](../2026-10-19-custom-startup-port.md)
