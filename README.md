# aevra-desktop

Latest release: **1.1.0**. Current source version: **1.2.0** (not released yet; see the [changelog](CHANGELOG.md)).

A native desktop-control MCP server. It runs the desktop backends from
[aevra](https://github.com/the-long-ride/aevra) in-process and exposes the `desktop_*` tools to
MCP clients over stdio and loopback HTTP. An allowlist that you manage in a tray icon and
settings window decides which apps the tools can reach. By default nothing is reachable until you allow it (or turn on **Allow all apps** in the Apps tab; it can only be enabled from the Desktop app window, the CLI can turn it off but never on).

## Keep using your mouse while the agent works

Aevra Desktop supports mouse-free background automation: an agent can invoke buttons, set values, select items and toggle controls through the application's accessibility API while you use your mouse and keyboard elsewhere. This is useful when you want the agent to work in one application while you continue in another.

1. Allow the target application in **Apps**.
2. Have the agent call `desktop_describe` with `mode: "background"` and an explicit `windowId`.
3. Use the returned refs with `desktop_invoke`, `desktop_set_value`, `desktop_select` or `desktop_toggle`; refresh the describe after mutations or stale refs.

These semantic operations address the target controls directly and do not synthesize host mouse/keyboard events. Explicit foreground click/type/key/scroll tools use shared OS input and need a coordinated turn. An app may bring a window or dialog forward after an action; `focusChanged` reports that and suspends the lease until a fresh describe. Work on separate windows or fields when possible, since simultaneous edits to the same content can still conflict.

### Is this the same desktop engine as root Aevra?

Yes: both products consume the canonical helper implementation, including mouse-free semantic actions, native capture/input and target guards. Root Aevra runs the stdio helper behind gateway workspace/connector policy; this project hosts the library in-process and adds an app allowlist, native UI and Activity history. The overlay prepares the pinned vendor checkout from canonical source; it does not create a separate native backend implementation. Sessions and access settings belong to each host independently, so assign a shared target to one host at a time.

## Why Aevra Desktop?

Use this project for background desktop work alongside your own activity, with app access managed from a native window.

- **App access you can see:** discover applications, search the Apps list and choose which executables clients may reach. The allowlist applies to running clients as you edit it.
- **Semantic actions for background work:** UI Automation, macOS AX and Linux AT-SPI expose controls for invoke/set/select/toggle actions. Explicit screenshot and foreground-input tools handle workflows that need pixels or native events.
- **A native management interface:** Apps, Activity and Settings follow Aevra's visual style. Activity has search, outcome/app filters, sortable columns and pagination; unchanged refreshes preserve the table layout. HTTP state is visible in the header.
- **One native implementation across both products:** the canonical helper library supplies target attribution, protected-field refusal, guarded input and cleanup. The standalone host adds executable allowlisting and local call history.
- **Direct MCP setup:** use the native binary over stdio, or enable authenticated loopback HTTP from Settings. The tray/settings interface manages policy; headless `mcp` clients use the same configuration.

## How it differs from the other Aevra repositories

| Project                                                         | Focus                                                                               | Access and workflow                                                             |
| --------------------------------------------------------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| **Aevra Desktop — this repository**                             | Native application windows and accessibility controls                               | Application allowlist, native settings/tray UI and local Activity history       |
| [Aevra](https://github.com/the-long-ride/aevra)                 | Files, commands, Git, processes, browser/desktop tools and upstream MCP aggregation | Gateway Web UI, workspace/connector policy, approvals and hash-chained auditing |
| [Aevra Browser](https://github.com/the-long-ride/aevra-browser) | Browser tabs through an extension or CDP                                            | A shared local browser daemon and one-time extension pairing                    |

Choose Desktop for an application-focused setup. Choose the gateway for coordinated workspace automation and its approval/audit model. Choose Browser for browser-only automation. Desktop's local Activity history records calls without argument values; gateway auditing and per-connection grants belong to the root product.

## Recent changes in current source

Version **1.0.0** includes a custom GUI HTTP startup port with `--port` / `--p`.
See the [startup-port specification](docs/specs/2026-10-19-custom-startup-port.md)
and [1.0.0 changelog](CHANGELOG.md#100---2026-10-19) for its invocation-only scope,
Settings behavior and existing-instance recovery.

The native UI now groups controls with clearer borders and spacing, uses Aevra's canonical logo, and provides a responsive Activity toolbar plus author/source links. Window capture is supported on Windows, macOS 13+, Ubuntu X11, GNOME Wayland and KDE KWin 6.6. Foreground clicks, typing, keys and scrolling are not available on X11; see the [platform table](#tools-and-platform-support) for alternatives and prerequisites.

Window reads carry the original authorized identity and recheck the current allowlist before returning data. Disconnect/reconnect invalidates session generations, pending connect/read completions and stale refs/mappings. GNOME refuses Shell-owned keyboard input and handles decorated frame/buffer geometry; KDE wheel input accepts fractional native pointer positions.

The additional native/UI work above is recorded under [1.0.0](CHANGELOG.md#100---2026-10-19); the source tree is at the unreleased version **1.2.0**. This minor update adds optional local Code Mode; see the [Code Mode specification](docs/specs/features/local-code-mode.md) and [1.2.0 changelog](CHANGELOG.md#120---unreleased). Native macOS, physical-GPU capture and production Wayland approval/lock acceptance remain open. The browser project's pinned drivers are released independently.

## Install

Download the archive for your platform from the
[releases page](https://github.com/the-long-ride/aevra-desktop-use/releases) and check it against the
`.sha256` file beside it.

| Platform                    | Desktop App archive (`aevra-desktop`)                                  | Headless CLI archive (`aevra-desktop-cli`)                                       |
| --------------------------- | ---------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| Windows x64 / arm64         | `aevra-desktop-win32-x64.zip`, `aevra-desktop-win32-arm64.zip`         | `aevra-desktop-cli-win32-x64.zip`, `aevra-desktop-cli-win32-arm64.zip`           |
| macOS Apple silicon / Intel | `aevra-desktop-darwin-arm64.zip`, `aevra-desktop-darwin-x64.zip`       | `aevra-desktop-cli-darwin-arm64.tar.gz`, `aevra-desktop-cli-darwin-x64.tar.gz`   |
| Linux x64 / arm64           | `aevra-desktop-linux-x64.tar.gz`, `aevra-desktop-linux-arm64.tar.gz`   | `aevra-desktop-cli-linux-x64.tar.gz`, `aevra-desktop-cli-linux-arm64.tar.gz`     |

`install-desktop.ps1` installs `aevra-desktop.exe` into `%LOCALAPPDATA%\aevra-desktop` and creates a Start Menu shortcut; `install-cli.ps1` installs `aevra-desktop-cli.exe` into `%LOCALAPPDATA%\aevra-desktop\bin`. Each adds its directory to the user's `PATH` (keeping existing `%VAR%` entries as they are). On macOS, the ad-hoc signed (not notarised) `.app` bundle holds its own **Accessibility** grant cleanly across MCP clients; the standalone bare `aevra-desktop-cli` binary inherits Accessibility permission only from the launching terminal app.

### Windows

Unzip anywhere and run `aevra-desktop.exe`. SmartScreen may warn about an unsigned download;
choose "More info" then "Run anyway". The tray icon appears in the notification area.

### macOS

1. Unzip and move `aevra-desktop.app` to `/Applications`.
2. The app is ad-hoc signed, not notarised, so Gatekeeper blocks the first launch. Clear the
   quarantine flag once:

   ```sh
   xattr -d com.apple.quarantine /Applications/aevra-desktop.app
   ```

3. Start the app, then grant it **Accessibility**: System Settings, Privacy & Security,
   Accessibility, switch `aevra-desktop` on. The permission belongs to the app bundle, so MCP
   clients must launch the binary inside it (see below). `aevra-desktop doctor` reports whether
   the permission is in place.

The app runs from the menu bar only and has no Dock icon.

### Linux

Unpack the archive and put `aevra-desktop` on your `PATH`. Optionally copy
`aevra-desktop.desktop` to `~/.local/share/applications/` and `aevra-desktop.png` to
`~/.local/share/icons/` for a launcher entry.

The backend reads other apps through AT-SPI, so the accessibility bus must be running
(package `at-spi2-core`; on GNOME it is on by default). Toolkits only publish their widgets when
accessibility is enabled for the session. The tray uses the StatusNotifierItem D-Bus service
(KDE, and GNOME with the AppIndicator extension). If no tray host exists the settings window
still opens, and `aevra-desktop mcp` never needs either.

## Allow apps

To choose the GUI's loopback HTTP port for one launch, run
`aevra-desktop --port=48900` (or `--p=48900`, `--port 48900`, `--p 48900`).
The value must contain only digits and be between 1 and 65535; pass the port
option only once. Enable HTTP in Settings to start listening. The selected port
appears in Settings and its HTTP client snippet, survives configuration reloads,
and stays separate from the saved port when you save other settings. While an
override is active, the saved port field is read-only. Quit a running GUI from
the tray before relaunching with a port option; an existing GUI cannot adopt it.
The window wake-up socket still chooses its own free port. The `mcp` command
uses stdio and does not accept a port option.
See the [implemented startup-port specification](docs/specs/2026-10-19-custom-startup-port.md)
for exact validation, defaults and reload behavior.

Run `aevra-desktop`. The native window follows Aevra web UI colors, monospace typography,
and compact controls. Use **Light theme** / **Dark theme** in the header to switch appearance.
The header uses the canonical Aevra logo and a green HTTP dot while listening, red when off
or failed (hover for details). The underlined footer links open the author GitHub profile and the aevra-desktop-use source repository.
The header shows the HTTP listener state; save feedback stays visible below the scrolling content.
Related controls are grouped with thin borders and extra padding. Settings sections have
larger gaps, and each app has its own outlined row for easier scanning.
The window has three tabs:

- **Apps** includes an **Allow all apps for AI agents** switch at the top (keeps self-window, unverified WebView2, and password/credential guards active) plus the installed-app allowlist with allowed, running and custom indicators. Search by name, use **Rescan apps**, or **Add custom...** to allow by path.
- **Activity** searches all retained calls across the current log and both rotated logs. Search
  tool, app or result text; filter by outcome or app; click a column heading to sort or reverse
  its order. Choose 25, 50 or 100 rows per page and use Previous/Next. Dates and times use UTC.
  Search/filter/sort changes return to page one; history refreshes in the background without
  replacing unchanged results or flashing a refresh label. Search and filters share one row
  in wide windows and use two rows at narrower widths. Argument
  values and typed text are never recorded.
- **Settings** includes **AI coding agents (MCP & Skill)** to detect and install/uninstall MCP configs and the canonical skill (`~/.agents/skill/aevra-desktop` symlinked into Claude Code, Codex, Antigravity, OpenCode, Devin CLI, Grok CLI, DeepSeek Harness, Hermes Agent, Pi, Cursor, Windsurf, Gemini CLI, and Kiro, with batch install/uninstall controls), plus HTTP server settings, port/token controls, and copy-ready snippets.

The allowlist is the file below. Both `aevra-desktop mcp` and the HTTP server re-read it when it
changes, so edits in the window apply to running clients at once.

| Platform | Config file                                                         |
| -------- | ------------------------------------------------------------------- |
| Windows  | `%APPDATA%\aevra-desktop\config.json`                               |
| macOS    | `~/Library/Application Support/aevra-desktop/config.json`           |
| Linux    | `$XDG_CONFIG_HOME/aevra-desktop/config.json` (default `~/.config/`) |

Always refused, whatever the allowlist or Allow-all toggle says: password, one-time-code and payment fields, values
that look like card numbers or credentials, the secure desktop and elevated windows, and
aevra-desktop's own window. Unless **Allow all apps** is enabled, windows of apps that are not allowed are not listed.

## Connect an MCP client

### stdio

The client launches `aevra-desktop mcp`. Use the path of the binary you installed:

```json
{
  "mcpServers": {
    "aevra-desktop": {
      "command": "<path to aevra-desktop>",
      "args": ["mcp"]
    }
  }
}
```

On macOS the command is `/Applications/aevra-desktop.app/Contents/MacOS/aevra-desktop`.

### HTTP

Turn on the HTTP server in **Settings**. The switch saves immediately; use **Apply port**
when changing the port. It binds to `127.0.0.1` only,
refuses any `Host` or `Origin` that is not loopback, and requires the token on every request
except `GET /healthz`.

```json
{
  "mcpServers": {
    "aevra-desktop": {
      "type": "http",
      "url": "http://127.0.0.1:47851/mcp",
      "headers": { "Authorization": "Bearer <token from Settings>" }
    }
  }
}
```

The server is off by default. The token is generated on first run; **Regenerate** replaces it,
and clients that still send the old one get 401. Treat it like a password: anyone who can reach
loopback with the token can drive your allowed apps.

The CLI only sends the token to a listener that first identifies itself as this server (an
unauthenticated request must get the server's own `401` answer); any other service on the port
never sees it, and the command runs in-process instead.

#### Where the token is written

With the HTTP transport (`agents install-mcp <agent> --transport http`, or the *Use HTTP transport* option in
Settings) the token is copied, in plain text, into each agent's own MCP config as an
`Authorization: Bearer <token>` header (or `http_headers` / `headers` in that agent's format):
Claude Code `~/.claude.json`, Codex `~/.codex/config.toml`, Antigravity
`~/.gemini/antigravity/mcp_config.json`, OpenCode `~/.config/opencode/opencode.json[c]`, Devin
`mcp_config.json`, Grok `~/.grok/config.toml`, DeepSeek `mcp.json`, Hermes `~/.hermes/config.yaml`,
Pi `~/.pi/agent/mcp.json`, Cursor `~/.cursor/mcp.json`, Windsurf
`~/.codeium/windsurf/mcp_config.json`, Gemini CLI `~/.gemini/settings.json`, Kiro
`~/.kiro/settings/mcp.json`. Those files are not managed by Aevra Desktop: keep them out of
backups and repositories, and use **Regenerate** if one leaks. On Unix a new config is created with
mode `0600` and an existing file keeps its permissions. The default stdio transport writes no
token anywhere.

## Local Code Mode (optional)

Open **Settings → Code Mode** and turn on **Enable local Code Mode**. In a headless configuration, set `"codeModeEnabled": true` in the server's existing configuration file. The setting is off by default. Reconnect clients that cache the MCP tool list after changing it.

On stdio and authenticated loopback HTTP, call `code_mode_search` with
`{"query":""}` to see the three available JavaScript method signatures. Search
never lists apps or windows. Pass an async function body as `code_mode`'s
`code` string. Only its final JSON value is returned, not intermediate reads.

```js
const caps = await tools.desktop_capabilities({});
if (!caps.windowCountSupported) return { checked: false };
const { count } = await tools.desktop_window_count({});
return { checked: true, anyOpen: count > 0 };
```

- `desktop_status({})` reports whether **this client** connected.
  `desktop_capabilities({})` reports platform features, not live OS grants.
  `windowCountSupported` requires an attributed connection for this client.
- For counts, first add individual apps to **Allowed apps**, then use the direct
  `desktop_connect` tool from this client. Even **Allow all apps** does not
  count other windows. A run scans once, revalidating authority on every read
  and before returning. Reconnects and policy changes invalidate pending results.
  No titles, identifiers, or window content are exposed.
- Each program runs in a fresh local WebAssembly sandbox with no host filesystem,
  network, screen capture, input, or permission-prompt APIs. Code Mode does not
  use a hosted service. The runner accepts 2,048 UTF-8 source bytes, eight calls,
  and an 8 KiB JSON result, with one run at a time per server and a five-second
  deadline. A scan can inspect up to 256 reported windows and 32 candidates
  within four seconds. A failed or over-budget observation returns an error,
  never a partial result. Direct tools and app permissions do not change.

## Tools and platform support

Seventeen tools, with the names and input schemas of aevra's desktop tools, minus
`desktop_request_access` (the allowlist replaces per-window access requests).

| Tool group                                      | Windows | macOS 13+                                                     | Linux                                               |
| ----------------------------------------------- | ------- | ------------------------------------------------------------- | --------------------------------------------------- |
| Session, app/window discovery, describe         | yes     | AX permission                                                 | AT-SPI provider                                     |
| Semantic actions, leases and `desktop_act_many` | yes     | AX                                                            | AT-SPI                                              |
| `desktop_capture`                               | yes     | ScreenCaptureKit; Screen Recording; native acceptance pending | Ubuntu X11 Composite; GNOME and KWin 6.6 companions |
| Foreground click/type/key/scroll                | yes     | CoreGraphics; Accessibility; native acceptance pending        | GNOME and KWin 6.6 companions; refused on X11      |

Capture and input readiness are probed separately. `doctor` reports recovery steps, and missing runtime permission returns `DESKTOP_PERMISSION_REQUIRED`. On X11, foreground input returns `DESKTOP_INPUT_UNSUPPORTED` because it cannot be confined to the approved window. Attributed window capture and authorized target-bound AT-SPI semantic actions remain available. All operations retain the app allowlist; whole-desktop capture remains refused. GNOME needs the bundled Aevra Desktop Access companion: install/enable its extension, enable access, connect once, approve the actual helper path in its panel menu and reconnect. Lock/pause revokes access. Native GNOME 50/Ubuntu 26.04 fixtures run through both repositories; GNOME 46 CI is configured. KDE KWin 6.6 now has a native companion built against the exact compositor version; see the [roadmap](docs/ROADMAP.md) and [Wayland setup](https://github.com/the-long-ride/aevra/blob/main/docs/user-manual/22-wayland-desktop.md). XWayland and privileged uinput fallback remain refused.

Background actions go through the platform accessibility API (UI Automation, AX, AT-SPI) and do
not move the mouse or type into whatever has focus. An app may still take focus when a control
is invoked; the result says so (`focusChanged`) and the lease is suspended until the next
`desktop_describe`.

Window and element text returned by the tools is marked as untrusted data.

**Security:** Allow all apps trusts every agent that can run commands as your user, because such an agent can also edit the config file directly; other processes running as the same user are trusted too, and the bearer token is stored in plain text in agent configs.

## Commands & separated CLI / Desktop bundles

Releases publish two bundles per platform:
- **Desktop App** (`aevra-desktop-<os>-<arch>`): single-bundle binary containing both the Desktop UI/tray and all CLI commands (`packaging/installers/install-desktop.{sh,ps1}`).
- **CLI Core** (`aevra-desktop-cli-<os>-<arch>`): headless binary compiled with `--no-default-features` and zero GUI dependencies (`packaging/installers/install-cli.{sh,ps1}`).

```text
aevra-desktop [--port PORT]             open the tray icon and allowlist window (GUI build)
aevra-desktop mcp                       serve MCP over stdio
aevra-desktop serve [--port PORT]       serve loopback HTTP MCP headlessly
aevra-desktop doctor [--json]           check the platform, config and HTTP port
aevra-desktop tools [--json]            list desktop_* tools and schemas
aevra-desktop call <tool> [--args JSON | --args-file FILE]
aevra-desktop status|apps|windows [--json]
aevra-desktop describe [--window ID] [--mode foreground|background] [--max-nodes N] [--interactive-only] [--compact|-c]
aevra-desktop capture [--window ID] [--out FILE]
aevra-desktop click [--ref REF | --x N --y N]
aevra-desktop type <text> | key <keys> | scroll <deltaY>
aevra-desktop policy show [--json] | allow-all off (turn it on in the app window) | allow <path> | disallow <path>
aevra-desktop agents list [--json] | install-mcp|uninstall-mcp|install-skill|uninstall-skill <agent|all>
aevra-desktop --version
```

## Build from source

The local Code Mode runner is built into both desktop and CLI binaries. Before
the first build/test, and whenever the runner revision changes, prepare the
WebAssembly guest from the same immutable Git revision as its Rust host. Run
the preparation step natively on each OS and architecture; precompiled bytes
are target-specific and are not part of the source checkout. No
Node.js, helper daemon or runtime download is required after installation.

The source uses the aevra v1.2.1 submodule plus a reviewed canonical helper overlay exported from the sibling Aevra repository. Run `node scripts/prepare-helper.mjs` after initializing submodules. The overlay is hash-checked, idempotent, and refuses local edits; it does not change the pinned base revision.

```sh
git clone --recurse-submodules https://github.com/the-long-ride/aevra-desktop-use aevra-desktop
cd aevra-desktop
node scripts/prepare-helper.mjs
rustup target add wasm32-wasip1
node scripts/prepare-code-mode.mjs
cargo build --release --locked
```

Use stable Rust 1.97.1 or newer and Node.js 24 for `scripts/check-pins.mjs`, which
checks that `crates/desktop-core` consumes the prepared canonical helper library without mirroring native platform dependencies. Linux builds need `libwayland-dev` and `libxkbcommon-dev`; foreground input needs a supported Wayland companion; X11 window capture needs a compositing window manager. The native Windows test builds aevra's WinForms fixture and needs
the .NET 8 SDK; it skips itself without one.

See the [specification index](docs/specs/INDEX.md) for Code Mode, the HTTP startup port and the release workflow.

## Native capture/input verification

`cargo test --workspace --locked` covers shared contracts, handlers and allowlist refusals. The explicitly ignored native tests are separate acceptance runs, and fail when their required prerequisites are missing.

On Linux install Xvfb, x11-xkb-utils, python3-gi, gir1.2-gtk-3.0, at-spi2-core and dbus-x11. Then run:

```sh
AEVRA_GTK_FIXTURE="$PWD/vendor/aevra/helper/tests/fixtures/portable_gtk_fixture.py" \
dbus-run-session -- cargo test -p aevra-desktop-helper --locked native_x11_ -- --ignored --nocapture --test-threads=1
```

The tests create private displays. They check capture beneath an occluding sentinel, actual mouse/key/wheel events, and the real AX/AT-SPI backend against an accessible GTK fixture: ref clicks, exact Unicode text, Ctrl+A replacement, attributed JPEG capture, and protected-field refusal. The same canonical tests execute in root Aevra.

On a Mac, build `vendor/aevra/helper/tests/fixtures/PortableMacFixture.swift` using `swiftc -framework AppKit`, grant the test host Accessibility and Screen Recording, and set `AEVRA_MAC_FIXTURE` to that binary. Run `cargo test -p aevra-desktop-helper --locked native_macos_capture_and_input -- --ignored --nocapture`. This fixture checks actual pixels, an unnamed/unshareable occluder, Unicode text, a Command chord, clicks and scrolling. Native macOS execution is still pending; build matrices alone do not establish parity.

To refresh the source overlay during coordinated development, run `python helper/export-desktop-overlay.py ../aevra-desktop --sync` from the canonical Aevra checkout. It updates only the previous exact generated overlay and aborts on local drift. Until upstream source can be pinned, commit the reviewed patch and manifest together with the standalone integration changes.

The native helper is a shared library; standalone keeps only its actor/error facade in `desktop-core`. Window reads carry the host-authorized identity through native collection and recheck current app policy before returning data. Disconnect/reconnect invalidates the session generation, old refs and native mappings; cancelled connect completions and in-flight reads from older sessions cannot publish. Observe again after recovery. Decorated GNOME geometry and Shell-owned keyboard focus are checked explicitly, and KDE scrolling accepts valid fractional native positions.

## License

[MIT](LICENSE).

Native macOS builds require installed Xcode 26+ for the current Metal bridge dependency, even when targeting older supported macOS releases. CI runs the canonical `vendor/aevra/helper/setup-macos.mjs` prerequisite to select and verify the SDK. The repository Cargo config embeds `/usr/lib/swift` as a runtime search path for test and release binaries.

Run the dedicated Windows acceptance with `pwsh -File scripts/test-native-windows.ps1`. It compiles the Rust test and the .NET fixture with the runner account into fresh build output, then passes the prepared fixture directory to the test in the same desktop session. The temporary standard account needs the .NET runtime but does not restore packages or compile. Compiler diagnostics remain visible, and preparation failures stop the required run before account creation. Elevated GitHub runners use a temporary standard-user logon, verified before the suspended child is resumed; account and scoped desktop/build-folder grants are removed afterward. Non-elevated local runs use the existing restricted-token path. Before either path, the launcher opens and reads the actual desktop/window-station ACLs with the required desktop object rights; this probe does not change permissions. Missing fixture/.NET prerequisites fail the required run. Production control still refuses elevated helpers and targets. Keep `.node-version` and `.cargo/config.toml` in the source checkout; CI regression tests depend on these files.
