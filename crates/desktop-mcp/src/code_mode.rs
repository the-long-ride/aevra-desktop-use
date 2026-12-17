//! The programmable surface exposes only metadata and owner-scoped counts.
mod broker;
pub(crate) mod protocol;
use crate::handlers::Server;
use desktop_core::{Call, DesktopError, Reply};
use desktop_policy::gate::{evaluate, window_visible, Target};
use rmcp::model::{JsonObject, Tool};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

pub(crate) const TOOL_NAME: &str = "code_mode";
pub(crate) const SEARCH_NAME: &str = "code_mode_search";
const MAX_SOURCE_BYTES: usize = 2048;
const MAX_CALLS: usize = 8;
const MAX_WINDOWS: usize = 256;
const MAX_CANDIDATES: usize = 32;
const WINDOW_SCAN_TIMEOUT: Duration = Duration::from_secs(4);
const METHODS: [(&str, &str); 3] = [
    ("desktop_status", "{connected: boolean}"),
    ("desktop_capabilities", "{platform: string, foregroundInputSupported: boolean, captureSupported: boolean, windowCountSupported: boolean}"),
    ("desktop_window_count", "{count: number}"),
];

pub(crate) fn schema(name: &str) -> Value {
    let (key, limit) = if name == TOOL_NAME {
        ("code", MAX_SOURCE_BYTES)
    } else {
        ("query", 80)
    };
    json!({
        "type": "object",
        "properties": {(key): {"type": "string", "maxLength": limit}},
        "required": [key],
        "additionalProperties": false
    })
}

pub(crate) fn tool(name: &'static str) -> Tool {
    let Value::Object(map) = schema(name) else {
        unreachable!("Code Mode schema is an object")
    };
    let description = if name == TOOL_NAME {
        "Execute a local isolated async JavaScript body. Use code_mode_search to discover read-only methods. Example: const c = await tools.desktop_capabilities({}); if (!c.windowCountSupported) return false; return (await tools.desktop_window_count({})).count > 0; Return a small JSON value. No host files, network, input, or screenshots."
    } else {
        "Find desktop Code Mode methods by name or description. Use an empty query to list all. No desktop access."
    };
    Tool::new(name, description, Arc::new(map) as Arc<JsonObject>)
}

pub(crate) fn search(server: &Server, args: &Value) -> Result<Value, DesktopError> {
    let query = args["query"]
        .as_str()
        .filter(|s| s.len() <= 80)
        .ok_or_else(invalid_program)?;
    if !server.config().code_mode_enabled {
        return Err(unavailable());
    }
    let query = query.trim().to_ascii_lowercase();
    let signatures: Vec<_> = METHODS
        .iter()
        .filter(|(name, description)| {
            name.contains(&query) || description.to_ascii_lowercase().contains(&query)
        })
        .map(|(name, desc)| format!("tools.{name}({{}}): Promise<{desc}>"))
        .collect();
    Ok(json!(signatures))
}

fn invalid_program() -> DesktopError {
    DesktopError::new("INVALID_REQUEST", "Invalid or over-budget Code Mode program. Check the allowed methods, arguments and return value.")
}

fn unavailable() -> DesktopError {
    DesktopError::new(
        "DESKTOP_CODE_MODE_UNAVAILABLE",
        "The isolated runner is unavailable, timed out, or desktop access changed.",
    )
}

fn window_scan_unavailable() -> DesktopError {
    DesktopError::new(
        "DESKTOP_CODE_MODE_UNAVAILABLE",
        "Could not safely count allowed windows within the local scan limits.",
    )
}

fn check_window_scan(
    server: &Server,
    epoch: u64,
    original: &Arc<desktop_policy::Config>,
) -> Result<(), DesktopError> {
    server.session.verify_epoch(epoch)?;
    let current = server.config();
    if !current.code_mode_enabled || !Arc::ptr_eq(original, &current) {
        return Err(window_scan_unavailable());
    }
    Ok(())
}

async fn count_windows(
    server: &Server,
    backend: &desktop_core::BackendHandle,
    epoch: u64,
    original: &Arc<desktop_policy::Config>,
) -> Result<usize, DesktopError> {
    check_window_scan(server, epoch, original)?;
    let mut policy = (**original).clone();
    policy.allow_all_apps = false;
    if policy.allowed_apps.is_empty() {
        return Ok(0);
    }
    let Reply::Windows(windows) = backend
        .call_typed(Call::Windows)
        .await
        .map_err(|_| window_scan_unavailable())?
    else {
        return Err(window_scan_unavailable());
    };
    check_window_scan(server, epoch, original)?;
    if windows.len() > MAX_WINDOWS {
        return Err(window_scan_unavailable());
    }

    let mut ids = BTreeSet::new();
    let mut count = 0;
    for candidate in windows
        .iter()
        .filter(|window| window_visible(&policy, window, server.self_pid))
    {
        if candidate.window_id.is_empty() || !ids.insert(&candidate.window_id) {
            continue;
        }
        if ids.len() > MAX_CANDIDATES {
            return Err(window_scan_unavailable());
        }
        check_window_scan(server, epoch, original)?;
        let target = match server.target_identity(backend, &candidate.window_id).await {
            Ok(target) => target,
            Err(error)
                if matches!(
                    error.code.as_str(),
                    "DESKTOP_INPUT_REFUSED" | "DESKTOP_TARGET_CHANGED"
                ) =>
            {
                continue
            }
            Err(_) => return Err(window_scan_unavailable()),
        };
        if target.window.window_id == candidate.window_id
            && target.window_instance.window_id == candidate.window_id
            && target.window_instance.process_id != 0
            && !target.window_instance.process_started_at.trim().is_empty()
            && evaluate(
                &policy,
                &Target {
                    window: &target.window,
                    instance: Some(&target.window_instance),
                    host: target.host_application.as_ref(),
                },
                server.self_pid,
            )
            .is_allow()
        {
            count += 1;
        }
    }
    check_window_scan(server, epoch, original)?;
    Ok(count)
}

pub(crate) async fn execute(
    server: &Server,
    owner: &str,
    args: &Value,
) -> Result<Value, DesktopError> {
    let source = args["code"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= MAX_SOURCE_BYTES)
        .ok_or_else(invalid_program)?;
    let _permit = server
        .code_mode_slots
        .try_acquire()
        .map_err(|_| unavailable())?;
    let mut broker = broker::Broker::new(server, owner);
    broker.check()?;
    let value = tokio::time::timeout(
        Duration::from_secs(5),
        protocol::execute(&mut broker, source),
    )
    .await
    .map_err(|_| unavailable())??;
    broker.check()?;
    Ok(value)
}
