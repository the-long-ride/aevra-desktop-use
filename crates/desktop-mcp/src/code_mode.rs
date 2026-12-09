//! Bounded, read-only JavaScript-shaped Code Mode. The parser never evaluates JavaScript.
use crate::handlers::Server;
use desktop_core::{Call, DesktopError, Reply};
use desktop_policy::gate::{evaluate, window_visible, Target};
use rmcp::model::{JsonObject, Tool};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

pub(crate) const TOOL_NAME: &str = "code_mode";
const MAX_SOURCE_BYTES: usize = 2048;
const MAX_CALLS: usize = 8;
const MAX_WINDOWS: usize = 256;
const MAX_CANDIDATES: usize = 32;
const WINDOW_SCAN_TIMEOUT: Duration = Duration::from_secs(4);

pub(crate) fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "code": {
                "type": "string",
                "maxLength": MAX_SOURCE_BYTES,
                "description": "Assign read-only desktop_status, desktop_capabilities, or desktop_window_count calls (empty JSON args) using const NAME = await tools.TOOL({});, then return a name or array of names. Window count needs direct desktop_connect from this client first. No general JavaScript."
            }
        },
        "required": ["code"],
        "additionalProperties": false
    })
}

pub(crate) fn tool() -> Tool {
    let Value::Object(map) = schema() else {
        unreachable!("Code Mode schema is an object")
    };
    Tool::new(
        TOOL_NAME,
        "Compose bounded, read-only desktop status, capability and allowlisted-window counts. No app contents, input or JavaScript execution.",
        Arc::new(map) as Arc<JsonObject>,
    )
}

#[derive(Clone, Copy, Debug)]
enum Observation {
    Status,
    Capabilities,
    WindowCount,
}

#[derive(Debug)]
struct Program<'a> {
    calls: Vec<(&'a str, Observation)>,
    returns: Vec<&'a str>,
    array: bool,
}

fn identifier(s: &str) -> bool {
    if s.len() > 32 {
        return false;
    }
    let mut chars = s.bytes();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == b'_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

impl<'a> Program<'a> {
    fn parse(source: &'a str) -> Option<Self> {
        if source.len() > MAX_SOURCE_BYTES {
            return None;
        }
        let mut statements = source.trim().strip_suffix(';')?.split(';');
        let result = statements
            .next_back()?
            .trim()
            .strip_prefix("return ")?
            .trim();
        let (returns, array) = if let Some(items) = result.strip_prefix('[') {
            (
                items.strip_suffix(']')?.split(',').map(str::trim).collect(),
                true,
            )
        } else {
            (vec![result], false)
        };
        let mut calls = Vec::new();
        for statement in statements {
            if calls.len() == MAX_CALLS {
                return None;
            }
            let (variable, invocation) =
                statement.trim().strip_prefix("const ")?.split_once('=')?;
            let variable = variable.trim();
            if !identifier(variable) || calls.iter().any(|(name, _)| *name == variable) {
                return None;
            }
            let method = invocation.trim().strip_prefix("await tools.")?;
            let (method, arguments) = method.split_once('(')?;
            let arguments = arguments.trim().strip_suffix(')')?.trim();
            if arguments != "{}" {
                return None;
            }
            let operation = match method.trim_end() {
                "desktop_status" => Observation::Status,
                "desktop_capabilities" => Observation::Capabilities,
                "desktop_window_count" => Observation::WindowCount,
                _ => return None,
            };
            calls.push((variable, operation));
        }
        if calls.is_empty()
            || returns.len() > MAX_CALLS
            || returns
                .iter()
                .any(|name| !calls.iter().any(|(bound, _)| bound == name))
        {
            return None;
        }
        Some(Self {
            calls,
            returns,
            array,
        })
    }
}

fn invalid_program() -> DesktopError {
    DesktopError::new(
        "INVALID_REQUEST",
        "Invalid read-only Code Mode program. Use bounded const observations with empty JSON objects and a final return.",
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
    owner: &str,
) -> Result<(usize, u64, Arc<desktop_policy::Config>), DesktopError> {
    let (backend, epoch) = server.session.require_code_mode(owner)?;
    let original = server.config();
    check_window_scan(server, epoch, &original)?;
    let mut policy = (*original).clone();
    policy.allow_all_apps = false;
    if policy.allowed_apps.is_empty() {
        return Ok((0, epoch, original));
    }
    let Reply::Windows(windows) = backend
        .call_typed(Call::Windows)
        .await
        .map_err(|_| window_scan_unavailable())?
    else {
        return Err(window_scan_unavailable());
    };
    check_window_scan(server, epoch, &original)?;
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
        check_window_scan(server, epoch, &original)?;
        let target = match server.target_identity(&backend, &candidate.window_id).await {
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
    check_window_scan(server, epoch, &original)?;
    Ok((count, epoch, original))
}

pub(crate) async fn execute(
    server: &Server,
    owner: &str,
    args: &Value,
) -> Result<Value, DesktopError> {
    let input = args
        .get("code")
        .and_then(Value::as_str)
        .ok_or_else(invalid_program)?;
    // Validate the complete program before reading even the first observation.
    let program = Program::parse(input).ok_or_else(invalid_program)?;
    let mut values = BTreeMap::new();
    let mut window_scan = None;
    for (name, op) in program.calls {
        if !server.config().code_mode_enabled {
            return Err(DesktopError::new(
                "INVALID_REQUEST",
                "Code Mode is disabled.",
            ));
        }
        // Do not delegate to the direct handlers, which may return sensitive content.
        let value = match op {
            Observation::Status => json!({ "connected": server.session.status().connected }),
            Observation::Capabilities => json!({
                "platform": crate::handlers::Platform::name(),
                "foregroundInputSupported": server.platform.foreground_input,
                "captureSupported": server.platform.capture
            }),
            Observation::WindowCount => {
                if window_scan.is_none() {
                    window_scan = Some(
                        tokio::time::timeout(WINDOW_SCAN_TIMEOUT, count_windows(server, owner))
                            .await
                            .map_err(|_| window_scan_unavailable())??,
                    );
                }
                json!({ "count": window_scan.as_ref().expect("scan was filled").0 })
            }
        };
        values.insert(name, value);
    }
    if !server.config().code_mode_enabled {
        return Err(DesktopError::new(
            "INVALID_REQUEST",
            "Code Mode is disabled.",
        ));
    }
    if let Some((_, epoch, config)) = window_scan {
        check_window_scan(server, epoch, &config)?;
    }
    if program.array {
        Ok(Value::Array(
            program
                .returns
                .into_iter()
                .map(|name| values[name].clone())
                .collect(),
        ))
    } else {
        Ok(values[program.returns[0]].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_two_local_observations_and_a_bounded_return() {
        let program = Program::parse(
            "const s = await tools.desktop_status({});\n\
             const c = await tools.desktop_capabilities({});\n\
             return [s, c];",
        )
        .unwrap();
        assert_eq!(program.calls.len(), 2);
        assert_eq!(program.returns, ["s", "c"]);
    }

    #[test]
    fn declines_out_of_scope_syntax_and_inputs() {
        for invalid in [
            "const x = await tools.desktop_status({\"windowId\":\"sample\"}); return x;",
            "const x = await tools.desktop_status({}); return x.connected;",
            "const x = await tools.desktop_status({}); return x; return x;",
            "const x = await tools.desktop_status({}); const x = await tools.desktop_status({}); return x;",
            "const x = await tools.desktop_status({}); return y;",
            "const x = await tools.desktop_windows({}); return x;",
            "const x = await tools.desktop_describe({}); return x;",
            "const x = await tools.code_mode({}); return x;",
        ] {
            assert!(Program::parse(invalid).is_none());
        }
        let long = format!(
            "{}const x = await tools.desktop_status({{}}); return x;",
            " ".repeat(MAX_SOURCE_BYTES)
        );
        assert!(Program::parse(&long).is_none());
        let too_many = (0..=MAX_CALLS)
            .map(|i| format!("const x{i} = await tools.desktop_status({{}}); "))
            .collect::<String>();
        assert!(Program::parse(&format!("{too_many}return x0;")).is_none());
    }
}
