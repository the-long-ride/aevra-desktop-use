//! Headless CLI command dispatcher shared by `aevra-desktop` (1 bundle binary)
//! and `aevra-desktop-cli` (standalone CLI core).

use crate::agents::{self, AgentEnv, AgentTransport};
use crate::cli::{AgentsCommand, Command, PolicyCommand, USAGE};
use crate::cli_http::{self, RemoteToolResult};
use crate::controller::{self, HttpManager};
use crate::doctor;
use crate::mcp_stdio;
use crate::scan::{identity_key, AppCatalog, Catalog};
use crate::watch::watch_config;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use desktop_core::actor;
use desktop_mcp::Server;
use desktop_policy::activity::ActivityLog;
use desktop_policy::config::{load, save, validate};
use desktop_policy::paths::{config_file, native_config_dir};
use desktop_policy::{AllowedApp, AppIdentity, Config};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

/// Shared `main` of `aevra-desktop` and `aevra-desktop-cli`; `program` prefixes errors.
pub fn run_main(program: &str, allow_gui: bool) -> ExitCode {
    if let Some(exit) = desktop_mcp::code_mode_child() {
        return exit;
    }
    let command = match crate::cli::parse(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(2);
        }
    };
    let (code, message) = exit_status(program, dispatch(command, allow_gui));
    if let Some(message) = message {
        eprintln!("{message}");
    }
    ExitCode::from(code)
}

/// Exit code (0 ok, 2 usage, 1 failure) and the line to print for a command result.
fn exit_status(program: &str, result: Result<(), String>) -> (u8, Option<String>) {
    match result {
        Ok(()) => (0, None),
        Err(message) => match message.strip_prefix("usage: ") {
            Some(usage) => (2, Some(format!("{program}: {usage}"))),
            None => (1, Some(format!("{program}: {message}"))),
        },
    }
}

pub fn dispatch(command: Command, allow_gui: bool) -> Result<(), String> {
    match command {
        Command::Version => {
            println!("aevra-desktop {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Command::Help => {
            print!("{USAGE}");
            Ok(())
        }
        Command::Doctor { json } => {
            let backend = doctor::probe_backend(Duration::from_secs(10));
            let report = doctor::collect(&config_file(&native_config_dir()), backend);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).unwrap_or_default()
                );
            } else {
                print!("{}", doctor::render_text(&report));
            }
            Ok(())
        }
        Command::Mcp => mcp_stdio::run(),
        Command::Serve { port } => run_headless_http(port),
        Command::Tools { json } => run_tools(json),
        Command::Call {
            tool,
            args_json,
            args_file,
        } => {
            let args = parse_call_args(args_json.as_deref(), args_file.as_deref())?;
            run_tool_call(&tool, args, None)
        }
        Command::Status { json } => {
            let res = invoke_tool("desktop_status", json!({}))?;
            if json {
                println!("{}", res.text);
            } else {
                let v: Value = serde_json::from_str(&res.text).unwrap_or(Value::Null);
                println!("{}", format_status_text(&v));
            }
            Ok(())
        }
        Command::Apps { json } => {
            let res = invoke_tool("desktop_apps", json!({}))?;
            if json {
                println!("{}", res.text);
            } else {
                let v: Value = serde_json::from_str(&res.text).unwrap_or(Value::Null);
                println!("{}", format_apps_text(&v));
            }
            Ok(())
        }
        Command::Windows { json } => {
            let res = invoke_tool("desktop_windows", json!({}))?;
            if json {
                println!("{}", res.text);
            } else {
                let v: Value = serde_json::from_str(&res.text).unwrap_or(Value::Null);
                println!("{}", format_windows_text(&v));
            }
            Ok(())
        }
        Command::Describe {
            window_id,
            mode,
            max_nodes,
            interactive_only,
            compact,
        } => {
            let mut obj = serde_json::Map::new();
            if let Some(w) = window_id {
                obj.insert("windowId".into(), json!(w));
            }
            if let Some(m) = mode {
                obj.insert("mode".into(), json!(m));
            }
            if let Some(n) = max_nodes {
                obj.insert("maxNodes".into(), json!(n));
            }
            if interactive_only {
                obj.insert("interactiveOnly".into(), json!(true));
            }
            let res = invoke_tool("desktop_describe", Value::Object(obj))?;
            if compact {
                let parsed: Value = serde_json::from_str(&res.text)
                    .map_err(|e| format!("invalid describe JSON: {e}"))?;
                println!("{}", format_compact_describe(&parsed));
            } else {
                println!("{}", res.text);
            }
            Ok(())
        }
        Command::Capture {
            window_id,
            out_path,
        } => {
            let mut obj = serde_json::Map::new();
            if let Some(w) = window_id {
                obj.insert("windowId".into(), json!(w));
            }
            run_tool_call("desktop_capture", Value::Object(obj), out_path.as_deref())
        }
        Command::Click { element_ref, x, y } => {
            let mut obj = serde_json::Map::new();
            if let Some(r) = element_ref {
                obj.insert("ref".into(), json!(r));
            }
            if let Some(xv) = x {
                obj.insert("x".into(), json!(xv));
            }
            if let Some(yv) = y {
                obj.insert("y".into(), json!(yv));
            }
            run_tool_call("desktop_click", Value::Object(obj), None)
        }
        Command::TypeText { text } => run_tool_call("desktop_type", json!({ "text": text }), None),
        Command::Key { keys } => run_tool_call("desktop_key", json!({ "keys": keys }), None),
        Command::Scroll { delta_y } => {
            run_tool_call("desktop_scroll", json!({ "deltaY": delta_y }), None)
        }
        Command::Policy(sub) => run_policy(sub),
        Command::Agents(sub) => run_agents(sub),
        Command::Run { port } => run_gui_or_usage(port, allow_gui),
    }
}

fn run_gui_or_usage(port: Option<u16>, allow_gui: bool) -> Result<(), String> {
    #[cfg(feature = "gui")]
    if allow_gui {
        return crate::gui::run_with_port(port);
    }
    let _ = allow_gui;
    if port.is_some() {
        return Err(
            "usage: --port is only valid with the GUI (use `serve --port PORT` for headless HTTP)"
                .to_string(),
        );
    }
    print!("{USAGE}");
    Ok(())
}

fn load_valid_config(path: &Path) -> Result<Config, String> {
    let config = load(path).map_err(|e| e.to_string())?;
    let problems = validate(&config);
    if !problems.is_empty() {
        return Err(format!("invalid config: {}", problems.join("; ")));
    }
    Ok(config)
}

fn run_headless_http(port_override: Option<u16>) -> Result<(), String> {
    let dir = native_config_dir();
    let path = config_file(&dir);
    let mut config = load_valid_config(&path)?;
    if !path.exists() {
        save(&path, &config).map_err(|e| e.to_string())?;
    }
    config.http.enabled = true;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let catalog = Arc::new(Catalog::native());
    let server = Arc::new(Server::new(
        actor::native(),
        config.clone(),
        ActivityLog::new(&dir),
        catalog as Arc<dyn AppCatalog>,
    ));
    let http = Arc::new(HttpManager::with_port_override(
        Arc::clone(&server),
        runtime.handle().clone(),
        port_override,
    ));
    controller::apply(&server, &http, runtime.handle(), config);
    match http.status() {
        controller::HttpStatus::Running(addr) => {
            eprintln!("aevra-desktop: listening on http://{addr}/mcp");
        }
        controller::HttpStatus::Failed(why) => return Err(why),
        controller::HttpStatus::Stopped => return Err("HTTP server failed to start".into()),
    }
    let _watcher = {
        let server = Arc::clone(&server);
        let http = Arc::clone(&http);
        let handle = runtime.handle().clone();
        watch_config(&path, move |mut cfg| {
            cfg.http.enabled = true;
            controller::apply(&server, &http, &handle, cfg);
        })
        .map_err(|e| format!("could not watch config: {e}"))?
    };
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

fn run_tools(as_json: bool) -> Result<(), String> {
    let tools = desktop_mcp::tools::tool_list();
    if as_json {
        let list: Vec<Value> = tools
            .into_iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "inputSchema": Value::Object((*t.input_schema).clone()),
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({ "tools": list })).unwrap_or_default()
        );
    } else {
        for t in tools {
            println!(
                "{:<24} {}",
                t.name,
                t.description.as_deref().unwrap_or_default()
            );
        }
    }
    Ok(())
}

fn parse_call_args(args_json: Option<&str>, args_file: Option<&str>) -> Result<Value, String> {
    let raw = match (args_json, args_file) {
        (Some(text), None) => text.to_string(),
        (None, Some(path)) => {
            std::fs::read_to_string(path).map_err(|e| format!("could not read {path}: {e}"))?
        }
        (None, None) => return Ok(json!({})),
        (Some(_), Some(_)) => return Err("use either --args or --args-file".into()),
    };
    serde_json::from_str(&raw).map_err(|e| format!("invalid tool arguments JSON: {e}"))
}

fn needs_backend_connection(tool: &str) -> bool {
    !matches!(
        tool,
        "desktop_status" | "desktop_apps" | "desktop_connect" | "desktop_disconnect"
    )
}

fn run_tool_call(tool: &str, args: Value, image_out: Option<&str>) -> Result<(), String> {
    let result = invoke_tool(tool, args)?;
    if let Some(out_file) = image_out {
        if let Some((data, mime_type)) = result.image {
            let bytes = decode_base64(&data)?;
            std::fs::write(out_file, &bytes)
                .map_err(|e| format!("could not write {out_file}: {e}"))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "saved": out_file,
                    "mimeType": mime_type,
                    "bytes": bytes.len(),
                }))
                .unwrap_or_default()
            );
            return Ok(());
        }
    }
    println!("{}", result.text);
    Ok(())
}

/// Calls a tool through the running loopback HTTP MCP daemon when enabled and
/// listening (preserving session leases and element refs across CLI calls),
/// falling back to a one-shot local `Server` otherwise.
fn invoke_tool(tool: &str, args: Value) -> Result<RemoteToolResult, String> {
    let dir = native_config_dir();
    let path = config_file(&dir);
    let config = load_valid_config(&path)?;
    if config.http.enabled {
        if let Some(remote) =
            cli_http::try_call(&dir, config.http.port, &config.http.token, tool, &args)?
        {
            return Ok(remote);
        }
    }
    if tool == "desktop_click" && args.get("ref").is_some() {
        return Err(
            "element refs require a persistent MCP session: start `aevra-desktop serve --port <PORT>` with HTTP enabled before running `describe` -> `click --ref`".to_string(),
        );
    }
    let result = execute_one_shot(&dir, config, tool, args)?;
    let image = result.content.iter().find_map(|c| {
        c.as_image()
            .map(|img| (img.data.clone(), img.mime_type.clone()))
    });
    Ok(RemoteToolResult {
        text: extract_result_text(&result),
        image,
    })
}

fn execute_one_shot(
    dir: &Path,
    config: Config,
    tool: &str,
    args: Value,
) -> Result<desktop_mcp::CallToolResult, String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let server = Arc::new(Server::new(
        actor::native(),
        config,
        ActivityLog::new(dir),
        Arc::new(Catalog::native()) as Arc<dyn AppCatalog>,
    ));
    runtime.block_on(async {
        let mut connected = false;
        if needs_backend_connection(tool) {
            let conn = server.call("cli", "desktop_connect", json!({})).await;
            if conn.is_error == Some(true) {
                return Err(extract_result_text(&conn));
            }
            connected = true;
        }
        let result = server.call("cli", tool, args).await;
        if connected {
            let _ = server.call("cli", "desktop_disconnect", json!({})).await;
        }
        if result.is_error == Some(true) {
            return Err(extract_result_text(&result));
        }
        Ok(result)
    })
}

fn format_status_text(v: &Value) -> String {
    let connected = v.get("connected").and_then(Value::as_bool).unwrap_or(false);
    let platform = v
        .get("platform")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let allowed = v.get("allowedApps").and_then(Value::as_u64).unwrap_or(0);
    let allow_all = v
        .get("allowAllApps")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    format!(
        "platform: {platform}\nconnected: {connected}\nallowAllApps: {allow_all}\nallowedApps: {allowed}"
    )
}

fn format_apps_text(v: &Value) -> String {
    let apps = v
        .get("apps")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if apps.is_empty() {
        return "no allowed apps".to_string();
    }
    apps.iter()
        .map(|a| {
            let name = a.get("name").and_then(Value::as_str).unwrap_or("?");
            let running = a.get("running").and_then(Value::as_bool).unwrap_or(false);
            format!("{name}\trunning={running}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_windows_text(v: &Value) -> String {
    let windows = v
        .get("result")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if windows.is_empty() {
        return "no visible allowed windows".to_string();
    }
    windows
        .iter()
        .map(|w| {
            let id = w.get("windowId").and_then(Value::as_str).unwrap_or("-");
            let title = w.get("title").and_then(Value::as_str).unwrap_or("");
            let app = w.get("appName").and_then(Value::as_str).unwrap_or("");
            format!("{id}\t{app}\t{title}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Formats a `desktop_describe` JSON payload as one compact line per element.
pub fn format_compact_describe(value: &Value) -> String {
    let mut lines = Vec::new();
    if let Some(window) = value.get("window").and_then(Value::as_object) {
        let id = window
            .get("windowId")
            .or_else(|| window.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("-");
        let title = window.get("title").and_then(Value::as_str).unwrap_or("");
        if title.is_empty() {
            lines.push(format!("window {id}"));
        } else {
            let quoted = serde_json::to_string(title).unwrap_or_else(|_| format!("\"{title}\""));
            lines.push(format!("window {id} {quoted}"));
        }
    }
    if let Some(nodes) = value.get("nodes").and_then(Value::as_array) {
        for node in nodes {
            let r = node.get("ref").and_then(Value::as_str).unwrap_or("-");
            let role = node.get("role").and_then(Value::as_str).unwrap_or("node");
            let mut parts = vec![format!("[{r}]"), role.to_string()];
            if let Some(name) = node
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                parts.push(serde_json::to_string(name).unwrap_or_else(|_| format!("\"{name}\"")));
            }
            if let Some(val) = node
                .get("value")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                let q = serde_json::to_string(val).unwrap_or_else(|_| format!("\"{val}\""));
                parts.push(format!("= {q}"));
            }
            let disabled = node.get("enabled").and_then(Value::as_bool) == Some(false)
                || node.get("disabled").and_then(Value::as_bool) == Some(true);
            if disabled {
                parts.push("(disabled)".into());
            }
            if node
                .get("sensitive")
                .is_some_and(|v| !v.is_null() && v != false)
            {
                parts.push("(sensitive)".into());
            }
            lines.push(parts.join(" "));
        }
    }
    if value.get("truncated").and_then(Value::as_bool) == Some(true) {
        lines.push("... (truncated)".into());
    }
    lines.join("\n")
}

fn identity_from_path(app_path: String) -> AppIdentity {
    if Path::new(&app_path).extension().is_some_and(|e| e == "app") {
        AppIdentity::Bundle { path: app_path }
    } else {
        AppIdentity::Exe { path: app_path }
    }
}

fn extract_result_text(result: &desktop_mcp::CallToolResult) -> String {
    result
        .content
        .iter()
        .find_map(|c| c.as_text().map(|t| t.text.clone()))
        .unwrap_or_else(|| "{}".to_string())
}

const ALLOW_ALL_ENABLE_REFUSAL: &str = "refusing to enable allow-all from the command line: turn on \"Allow all apps for AI agents\" in the Aevra Desktop app window instead. `policy allow-all off` still works.";

/// Allow-all lets every agent reach every app, so only the Desktop app window can turn it on.
/// The CLI can turn it off and show it, never on.
fn allow_all_change(enabled: bool) -> Result<(), String> {
    if enabled {
        Err(ALLOW_ALL_ENABLE_REFUSAL.to_string())
    } else {
        Ok(())
    }
}

fn run_policy(cmd: PolicyCommand) -> Result<(), String> {
    if let PolicyCommand::AllowAll { enabled } = &cmd {
        allow_all_change(*enabled)?;
    }
    let dir = native_config_dir();
    let path = config_file(&dir);
    let mut config = load_valid_config(&path)?;
    match cmd {
        PolicyCommand::Show { json } => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "configPath": path.display().to_string(),
                        "allowAllApps": config.allow_all_apps,
                        "allowedApps": config.allowed_apps,
                        "http": {
                            "enabled": config.http.enabled,
                            "port": config.http.port,
                        }
                    }))
                    .unwrap_or_default()
                );
            } else {
                println!("config: {}", path.display());
                println!("allow all apps: {}", config.allow_all_apps);
                println!("allowed apps: {}", config.allowed_apps.len());
                for app in &config.allowed_apps {
                    println!("  - {} ({})", app.name, app.id);
                }
            }
            Ok(())
        }
        PolicyCommand::AllowAll { enabled } => {
            config.allow_all_apps = enabled;
            save(&path, &config).map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "allowAllApps": config.allow_all_apps,
                    "configPath": path.display().to_string(),
                }))
                .unwrap_or_default()
            );
            Ok(())
        }
        PolicyCommand::Allow { path: app_path } => {
            let p = Path::new(&app_path);
            let name = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("invalid app path: {app_path}"))?;
            let identity = identity_from_path(app_path);
            let key = identity_key(&identity);
            if !config
                .allowed_apps
                .iter()
                .any(|a| identity_key(&a.identity) == key)
            {
                config.allowed_apps.push(AllowedApp::new(name, identity));
                save(&path, &config).map_err(|e| e.to_string())?;
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "allowedApps": config.allowed_apps.len(),
                }))
                .unwrap_or_default()
            );
            Ok(())
        }
        PolicyCommand::Disallow { path: app_path } => {
            let identity = identity_from_path(app_path);
            let key = identity_key(&identity);
            config
                .allowed_apps
                .retain(|a| identity_key(&a.identity) != key);
            save(&path, &config).map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "allowedApps": config.allowed_apps.len(),
                }))
                .unwrap_or_default()
            );
            Ok(())
        }
    }
}

fn run_agents(cmd: AgentsCommand) -> Result<(), String> {
    let env = AgentEnv::native();
    match cmd {
        AgentsCommand::List { json } => {
            let statuses = agents::list_agents(&env);
            if json {
                let items: Vec<Value> = statuses
                    .iter()
                    .map(|s| {
                        json!({
                            "id": s.id,
                            "name": s.name,
                            "detected": s.detected,
                            "evidence": s.evidence.label(),
                            "format": s.format,
                            "configPath": s.config_path.display().to_string(),
                            "skillsDir": s.skills_dir.display().to_string(),
                            "mcpInstalled": s.mcp_installed,
                            "skillInstalled": s.skill_installed,
                            "skillConflict": s.skill_conflict,
                        })
                    })
                    .collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "canonicalSkillDir": agents::skills::canonical_skill_dir(&env.home).display().to_string(),
                        "agents": items,
                    }))
                    .unwrap_or_default()
                );
            } else {
                for s in statuses {
                    println!(
                        "{:<14} {:<18} detected={:<5} mcp={:<5} skill={:<5}",
                        s.id, s.name, s.detected, s.mcp_installed, s.skill_installed
                    );
                }
            }
            Ok(())
        }
        AgentsCommand::InstallMcp { target, http } => {
            let transport = if http {
                let path = config_file(&native_config_dir());
                let cfg = load_valid_config(&path)?;
                if !path.exists() {
                    save(&path, &cfg).map_err(|e| e.to_string())?;
                }
                AgentTransport::Http {
                    port: cfg.http.port,
                    token: cfg.http.token,
                }
            } else {
                AgentTransport::Stdio {
                    exe: std::env::current_exe().unwrap_or_else(|_| PathBuf::from("aevra-desktop")),
                }
            };
            if target == "all" {
                let res = agents::install_mcp_batch(&env, true, &transport);
                print_batch("install-mcp", &res)
            } else {
                agents::install_mcp(&env, &target, &transport)?;
                println!("Installed MCP config for {target}.");
                Ok(())
            }
        }
        AgentsCommand::UninstallMcp { target } => {
            if target == "all" {
                let res = agents::uninstall_mcp_batch(&env);
                print_batch("uninstall-mcp", &res)
            } else {
                agents::uninstall_mcp(&env, &target)?;
                println!("Uninstalled MCP config for {target}.");
                Ok(())
            }
        }
        AgentsCommand::InstallSkill { target } => {
            if target == "all" {
                let res = agents::install_skill_batch(&env, true);
                print_batch("install-skill", &res)
            } else {
                agents::install_skill(&env, &target)?;
                println!("Installed skill symlink for {target}.");
                Ok(())
            }
        }
        AgentsCommand::UninstallSkill { target } => {
            if target == "all" {
                let res = agents::uninstall_skill_batch(&env);
                print_batch("uninstall-skill", &res)
            } else {
                let removed_canonical = agents::uninstall_skill(&env, &target)?;
                if removed_canonical {
                    println!(
                        "Uninstalled skill for {target} and cleaned ~/.agents/skill/aevra-desktop."
                    );
                } else {
                    println!("Uninstalled skill symlink for {target}.");
                }
                Ok(())
            }
        }
    }
}

fn print_batch(action: &str, out: &agents::BatchOutcome) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "action": action,
            "succeeded": out.succeeded,
            "skipped": out.skipped,
            "failed": out.failed,
        }))
        .unwrap_or_default()
    );
    if out.failed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} agent(s) failed during {action}",
            out.failed.len()
        ))
    }
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = input.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    STANDARD
        .decode(cleaned.as_bytes())
        .map_err(|e| format!("invalid base64: {e}"))
}

#[cfg(test)]
mod tests {
    use super::{allow_all_change, decode_base64, exit_status, format_compact_describe};
    use serde_json::json;

    #[test]
    fn decode_base64_ignores_whitespace_and_rejects_invalid_input() {
        assert_eq!(decode_base64("Zm 9v\n").unwrap(), b"foo");
        assert!(decode_base64("not!base64").is_err());
    }

    #[test]
    fn compact_describe_formats_header_flags_and_cuts_payload_size() {
        let payload = json!({
            "window": {
                "windowId": "win-42",
                "title": "Settings — Notepad"
            },
            "nodes": [
                { "ref": "e1", "role": "button", "name": "Save", "enabled": true },
                { "ref": "e2", "role": "textfield", "name": "API Key", "value": "secret", "enabled": false, "sensitive": "credential" },
                { "role": "label", "name": "Status", "disabled": true }
            ],
            "truncated": true
        });
        let compact = format_compact_describe(&payload);
        let lines: Vec<&str> = compact.lines().collect();
        assert_eq!(
            lines,
            vec![
                "window win-42 \"Settings — Notepad\"",
                "[e1] button \"Save\"",
                "[e2] textfield \"API Key\" = \"secret\" (disabled) (sensitive)",
                "[-] label \"Status\" (disabled)",
                "... (truncated)",
            ]
        );
        let pretty = serde_json::to_string_pretty(&payload).unwrap();
        assert!(compact.len() * 2 < pretty.len());
    }

    #[test]
    fn allow_all_enable_is_refused_and_points_to_the_app_switch() {
        let err = allow_all_change(true).unwrap_err();
        assert!(err.contains("Allow all apps for AI agents"), "{err}");
        assert!(err.contains("Aevra Desktop app"), "{err}");
    }

    #[test]
    fn allow_all_disable_is_allowed() {
        assert!(allow_all_change(false).is_ok());
    }

    #[test]
    fn exit_status_maps_usage_and_failures_with_the_program_prefix() {
        assert_eq!(exit_status("aevra-desktop-cli", Ok(())), (0, None));
        assert_eq!(
            exit_status("aevra-desktop-cli", Err("usage: policy needs x".into())),
            (2, Some("aevra-desktop-cli: policy needs x".into()))
        );
        assert_eq!(
            exit_status("aevra-desktop", Err("boom".into())),
            (1, Some("aevra-desktop: boom".into()))
        );
    }
}
