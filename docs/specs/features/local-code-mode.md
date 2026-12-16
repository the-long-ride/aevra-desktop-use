---
schema_version: 1
id: "feature.local-code-mode"
title: "Local Desktop Code Mode"
kind: "feature"
status: "verified"
summary: "Run bounded, read-only JavaScript over stdio or authenticated loopback HTTP with current client and app permission checks."
tags: ["desktop", "sandbox", "mcp", "authorization"]
source_paths: ["crates/desktop-app/src/exec.rs", "crates/desktop-app/src/ui/settings_screen.rs", "crates/desktop-app/tests/code_mode_stdio.rs", "crates/desktop-mcp/src/code_mode.rs", "crates/desktop-mcp/src/code_mode/broker.rs", "crates/desktop-mcp/src/code_mode/protocol.rs", "crates/desktop-mcp/src/embedded_runner.rs", "crates/desktop-mcp/src/handlers/mod.rs", "crates/desktop-mcp/src/handlers/read.rs", "crates/desktop-mcp/src/http.rs", "crates/desktop-mcp/src/rmcp_server.rs", "crates/desktop-mcp/src/session.rs", "crates/desktop-mcp/tests/code_mode.rs", "crates/desktop-mcp/tests/transport.rs", "crates/desktop-policy/src/config.rs", "crates/desktop-policy/src/gate.rs"]
related_specs: ["workflow.release", "feature.http-startup-port"]
last_doc_update_at: "2026-12-16T11:22:40+00:00"
last_verified_at: "2026-12-16T10:13:38+00:00"
last_verified_code_commit: "5cad717cbd15ab0d0bb54ff97cd4e302aa43620e"
last_source_change_commit: "5cad717cbd15ab0d0bb54ff97cd4e302aa43620e"
last_source_change_at: "2026-12-16T11:22:40+00:00"
source_fingerprint: "sha256:3a9b55890da47944457409e8afc74eca8cb773ae54eda6d564821c95bb44f299"
---

# Local Desktop Code Mode

## Purpose and boundaries

Combine a small set of read-only observations without exposing the general
Desktop MCP dispatcher to a program. There is no host file, network, screenshot,
input, or permission-prompt interface. The direct tools and permissions are still
separate.

## Observable behavior

- **Settings → Code Mode → Enable local Code Mode** is off by default. Headless
  installations can set `codeModeEnabled` in the existing configuration. Both
  stdio and authenticated loopback HTTP use the setting. Reconnect clients that
  cache their MCP tool list.
- With the setting on, `code_mode_search` searches three method descriptions and
  signatures without accessing the desktop. Pass an async JavaScript body to
  `code_mode`; it returns only the final JSON value.
- `desktop_status` reports this client's connection state. `desktop_capabilities`
  reports platform features, not whether OS capture or input permission has been
  granted. On X11 it reports foreground input unsupported and still advertises
  window capture capability. Only an attributed direct `desktop_connect` for the same client makes
  `desktop_window_count` available.
- Counts include only individually allowed, positively attributed native windows,
  even if Allow all apps is on. Own, refused, and stale targets are excluded. No
  window titles, identifiers, or contents are returned. A scan that cannot be
  safely completed fails rather than returning a partial count.
- The broker permits one program at a time per server, with 2,048 UTF-8 source
  bytes, eight calls, an 8 KiB JSON result, and a five-second deadline. A count
  scans at most 256 reported windows and 32 candidates within four seconds. It
  checks the current policy and client session before reads and before disclosure.
  Client-visible errors do not echo the submitted program.

## Interfaces and data

The public tools use a query string (up to 80 UTF-8 bytes) or a code string;
the broker's three method calls take an empty object. The host starts the
application's one-shot embedded runner, with a cleared environment and bounded
private pipes. Programs run in the packaged WebAssembly guest, not in a local
shell or a hosted service. The application does not fetch a runtime at launch.

## Code map

- `crates/desktop-app/src/ui/settings_screen.rs` and `crates/desktop-policy/src/config.rs` — opt-in switch and persisted default.
- `crates/desktop-mcp/src/rmcp_server.rs` — conditional tool discovery across existing transports.
- `crates/desktop-mcp/src/code_mode.rs` — public limits, signatures, and native window-count attribution.
- `crates/desktop-mcp/src/code_mode/broker.rs` and `crates/desktop-mcp/src/session.rs` — owner/session/policy binding and checks around observations.
- `crates/desktop-mcp/src/code_mode/protocol.rs` and `crates/desktop-mcp/src/embedded_runner.rs` — bounded one-shot process protocol and fixed packaged runtime.

## Verification

The Code Mode integration and transport tests cover actual control flow, defaults,
scope, invalid input, per-client connection, changing policy, and bounded counts.
The stdio executable fixture checks the real application entry point. Native
GUI operation, OS grants, and desktop backend acceptance are separate from these
fixture tests.

## Related documentation

- [Build, version and release](../workflows/release.md)
- [Custom HTTP startup port](../2026-10-19-custom-startup-port.md)
