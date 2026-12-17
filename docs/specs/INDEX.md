# Aevra Desktop specifications

Aevra Desktop exposes native application controls through a trusted local MCP
host. Start with the narrow contract that matches the task.

- [Local Desktop Code Mode](features/local-code-mode.md): opt-in, bounded
  JavaScript, client-scoped status, and individually allowed window counts.
- [Custom HTTP startup port](2026-10-19-custom-startup-port.md): GUI invocation
  override, loopback listener, config reload and stdio boundaries.
- [Build, version and release](workflows/release.md): Cargo versions, native
  helper overlay, runner/guest pin, artifacts and source validation.

For other direct-tool capabilities and installed app behavior, see the
repository `README.md` and `docs/ROADMAP.md`.
