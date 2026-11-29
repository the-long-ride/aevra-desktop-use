//! Command line parsing for GUI startup, direct desktop CLI execution, policy,
//! agent setup, and stdio/HTTP MCP serving.

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Tray icon and allowlist window, with an invocation-only HTTP port.
    Run {
        port: Option<u16>,
    },
    /// Serve MCP over stdio, hot-reloading the allowlist.
    Mcp,
    /// Serve loopback HTTP MCP headlessly (no GUI/tray required).
    Serve {
        port: Option<u16>,
    },
    Doctor {
        json: bool,
    },
    Tools {
        json: bool,
    },
    Call {
        tool: String,
        args_json: Option<String>,
        args_file: Option<String>,
    },
    Status {
        json: bool,
    },
    Apps {
        json: bool,
    },
    Windows {
        json: bool,
    },
    Describe {
        window_id: Option<String>,
        mode: Option<String>,
        max_nodes: Option<u64>,
        interactive_only: bool,
        compact: bool,
    },
    Capture {
        window_id: Option<String>,
        out_path: Option<String>,
    },
    Click {
        element_ref: Option<String>,
        x: Option<f64>,
        y: Option<f64>,
    },
    TypeText {
        text: String,
    },
    Key {
        keys: String,
    },
    Scroll {
        delta_y: f64,
    },
    Policy(PolicyCommand),
    Agents(AgentsCommand),
    Version,
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyCommand {
    Show { json: bool },
    AllowAll { enabled: bool },
    Allow { path: String },
    Disallow { path: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentsCommand {
    List { json: bool },
    InstallMcp { target: String, http: bool },
    UninstallMcp { target: String },
    InstallSkill { target: String },
    UninstallSkill { target: String },
}

pub const USAGE: &str = "\
aevra-desktop: let AI agents drive desktop apps via MCP or direct CLI.

USAGE:
    aevra-desktop [--port PORT]             open the tray icon and allowlist window (GUI build)
    aevra-desktop mcp                       serve MCP over stdio (for MCP clients to launch)
    aevra-desktop serve [--port PORT]       serve loopback HTTP MCP headlessly
    aevra-desktop doctor [--json]           check the platform, config and HTTP port
    aevra-desktop tools [--json]            list desktop_* tools and input schemas
    aevra-desktop call <tool> [--args JSON | --args-file FILE]
    aevra-desktop status|apps|windows [--json]
    aevra-desktop describe [--window ID] [--mode foreground|background] [--max-nodes N] [--interactive-only] [--compact|-c]
    aevra-desktop capture [--window ID] [--out FILE]
    aevra-desktop click [--ref REF | --x N --y N]
    aevra-desktop type <text>
    aevra-desktop key <keys>
    aevra-desktop scroll <deltaY>
    aevra-desktop policy show [--json] | allow-all off (turn it on in the app window) | allow <path> | disallow <path>
    aevra-desktop agents list [--json]
    aevra-desktop agents install-mcp <agent|all> [--transport stdio|http]
    aevra-desktop agents uninstall-mcp <agent|all>
    aevra-desktop agents install-skill <agent|all>
    aevra-desktop agents uninstall-skill <agent|all>
    aevra-desktop --version
    aevra-desktop --help

GUI STARTUP OPTIONS:
    --port PORT, --p PORT          HTTP listener port, digits only, 1..65535
    --port=PORT, --p=PORT          equivalent forms; only one port option allowed
    The override lasts for this invocation and HTTP must still be enabled in
    Settings. Quit any running GUI first. The wake-up socket stays automatic.
    The stdio mcp command does not bind HTTP and accepts no port option.

GNOME WAYLAND:
    Install the bundled aevra-desktop@the-long-ride.shell-extension.zip with
    gnome-extensions install, enable the extension, then allow access from its
    panel menu and approve the helper path after connecting. Reconnect after
    approval. Locking or pausing revokes access. Use doctor to check readiness.

KDE WAYLAND (KWin 6.6):
    Build the bundled aevra-wayland-kde-source.zip against your exact KWin version,
    explicitly enable the native plugin and create the private helper-path grant
    described in its README. Lock/restart needs a fresh grant and reconnect.
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliError(pub String);

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "error: {}\n\n{USAGE}", self.0)
    }
}

impl std::error::Error for CliError {}

/// Parses the arguments after the program name.
pub fn parse<I, S>(args: I) -> Result<Command, CliError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let args: Vec<String> = args.into_iter().map(|a| a.as_ref().to_string()).collect();
    let Some(first) = args.first().map(String::as_str) else {
        return Ok(Command::Run { port: None });
    };
    let rest: Vec<&str> = args[1..].iter().map(String::as_str).collect();
    let no_extra = |command: Command| {
        if rest.is_empty() {
            Ok(command)
        } else {
            Err(CliError(format!(
                "unexpected argument after {first}: {}",
                rest.join(" ")
            )))
        }
    };
    match first {
        "--port" | "--p" => parse_startup_port(&args),
        value if value.starts_with("--port=") || value.starts_with("--p=") => {
            parse_startup_port(&args)
        }
        "mcp" => no_extra(Command::Mcp),
        "serve" => parse_serve(&rest),
        "doctor" => Ok(Command::Doctor {
            json: parse_optional_json("doctor", &rest)?,
        }),
        "tools" => Ok(Command::Tools {
            json: parse_optional_json("tools", &rest)?,
        }),
        "status" => Ok(Command::Status {
            json: parse_optional_json("status", &rest)?,
        }),
        "apps" => Ok(Command::Apps {
            json: parse_optional_json("apps", &rest)?,
        }),
        "windows" => Ok(Command::Windows {
            json: parse_optional_json("windows", &rest)?,
        }),
        "call" => parse_call(&rest),
        "describe" => parse_describe(&rest),
        "capture" => parse_capture(&rest),
        "click" => parse_click(&rest),
        "type" => match rest.as_slice() {
            [text] => Ok(Command::TypeText {
                text: (*text).to_string(),
            }),
            _ => Err(CliError("type requires exactly one text argument".into())),
        },
        "key" => match rest.as_slice() {
            [keys] => Ok(Command::Key {
                keys: (*keys).to_string(),
            }),
            _ => Err(CliError("key requires exactly one key argument".into())),
        },
        "scroll" => match rest.as_slice() {
            [val] => Ok(Command::Scroll {
                delta_y: parse_finite_f64("scroll deltaY", val)?,
            }),
            _ => Err(CliError("scroll requires a numeric deltaY".into())),
        },
        "policy" => parse_policy(&rest),
        "agents" => parse_agents(&rest),
        "--version" | "-V" => no_extra(Command::Version),
        "--help" | "-h" | "help" => no_extra(Command::Help),
        other => Err(CliError(format!("unknown command: {other}"))),
    }
}

fn parse_optional_json(cmd: &str, rest: &[&str]) -> Result<bool, CliError> {
    match rest {
        [] => Ok(false),
        ["--json"] => Ok(true),
        other => Err(CliError(format!(
            "unexpected argument after {cmd}: {}",
            other.join(" ")
        ))),
    }
}

fn parse_port_value(flag: &str, value: &str) -> Result<u16, CliError> {
    value
        .parse::<u16>()
        .ok()
        .filter(|port| *port != 0)
        .filter(|_| !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()))
        .ok_or_else(|| CliError(format!("{flag} must be digits only, between 1 and 65535")))
}

fn parse_startup_port(args: &[String]) -> Result<Command, CliError> {
    let (flag, inline) = args[0]
        .split_once('=')
        .map_or((args[0].as_str(), None), |(flag, value)| {
            (flag, Some(value))
        });
    let value = inline.or_else(|| args.get(1).map(String::as_str));
    let Some(value) = value else {
        return Err(CliError(format!("{flag} requires a port number")));
    };
    if args.len() != if inline.is_some() { 1 } else { 2 } {
        return Err(CliError(
            "only one startup port option is allowed; remove duplicate options or extra arguments"
                .into(),
        ));
    }
    Ok(Command::Run {
        port: Some(parse_port_value(flag, value)?),
    })
}

fn parse_serve(rest: &[&str]) -> Result<Command, CliError> {
    if rest.is_empty() {
        return Ok(Command::Serve { port: None });
    }
    let owned: Vec<String> = rest.iter().map(|s| (*s).to_string()).collect();
    match parse_startup_port(&owned)? {
        Command::Run { port } => Ok(Command::Serve { port }),
        _ => unreachable!(),
    }
}

fn take_arg(args: &[&str], index: &mut usize, msg: &str) -> Result<String, CliError> {
    let val = args
        .get(*index + 1)
        .ok_or_else(|| CliError(msg.to_string()))?;
    *index += 2;
    Ok((*val).to_string())
}

fn parse_finite_f64(label: &str, raw: &str) -> Result<f64, CliError> {
    raw.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| CliError(format!("invalid {label}: {raw}")))
}

fn parse_call(rest: &[&str]) -> Result<Command, CliError> {
    let Some((&tool, tail)) = rest.split_first() else {
        return Err(CliError("call requires a tool name".into()));
    };
    let mut args_json = None;
    let mut args_file = None;
    let mut i = 0;
    while i < tail.len() {
        match tail[i] {
            "--args" => args_json = Some(take_arg(tail, &mut i, "--args requires a JSON string")?),
            "--args-file" => {
                args_file = Some(take_arg(tail, &mut i, "--args-file requires a path")?)
            }
            other => return Err(CliError(format!("unexpected argument after call: {other}"))),
        }
    }
    if args_json.is_some() && args_file.is_some() {
        return Err(CliError(
            "use either --args or --args-file, not both".into(),
        ));
    }
    Ok(Command::Call {
        tool: tool.to_string(),
        args_json,
        args_file,
    })
}

fn parse_describe(rest: &[&str]) -> Result<Command, CliError> {
    let mut window_id = None;
    let mut mode = None;
    let mut max_nodes = None;
    let mut interactive_only = false;
    let mut compact = false;
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            "--window" => window_id = Some(take_arg(rest, &mut i, "--window requires an id")?),
            "--mode" => {
                let v = take_arg(rest, &mut i, "--mode requires foreground or background")?;
                if !matches!(v.as_str(), "foreground" | "background") {
                    return Err(CliError(format!("invalid mode: {v}")));
                }
                mode = Some(v);
            }
            "--max-nodes" => {
                let raw = take_arg(rest, &mut i, "--max-nodes requires a number")?;
                let n = raw
                    .parse::<u64>()
                    .ok()
                    .filter(|n| (1..=5000).contains(n))
                    .ok_or_else(|| CliError("--max-nodes must be 1..5000".into()))?;
                max_nodes = Some(n);
            }
            "--interactive-only" => {
                interactive_only = true;
                i += 1;
            }
            "--compact" | "-c" => {
                compact = true;
                i += 1;
            }
            other => {
                return Err(CliError(format!(
                    "unexpected argument after describe: {other}"
                )))
            }
        }
    }
    Ok(Command::Describe {
        window_id,
        mode,
        max_nodes,
        interactive_only,
        compact,
    })
}

fn parse_capture(rest: &[&str]) -> Result<Command, CliError> {
    let mut window_id = None;
    let mut out_path = None;
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            "--window" => window_id = Some(take_arg(rest, &mut i, "--window requires an id")?),
            "--out" => out_path = Some(take_arg(rest, &mut i, "--out requires a file path")?),
            other => {
                return Err(CliError(format!(
                    "unexpected argument after capture: {other}"
                )))
            }
        }
    }
    Ok(Command::Capture {
        window_id,
        out_path,
    })
}

fn parse_click(rest: &[&str]) -> Result<Command, CliError> {
    let mut element_ref = None;
    let mut x = None;
    let mut y = None;
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            "--ref" => element_ref = Some(take_arg(rest, &mut i, "--ref requires a ref value")?),
            "--x" => {
                let v = take_arg(rest, &mut i, "--x requires a number")?;
                x = Some(parse_finite_f64("--x", &v)?);
            }
            "--y" => {
                let v = take_arg(rest, &mut i, "--y requires a number")?;
                y = Some(parse_finite_f64("--y", &v)?);
            }
            other => {
                return Err(CliError(format!(
                    "unexpected argument after click: {other}"
                )))
            }
        }
    }
    Ok(Command::Click { element_ref, x, y })
}

fn parse_policy(rest: &[&str]) -> Result<Command, CliError> {
    let Some((&sub, tail)) = rest.split_first() else {
        return Err(CliError(
            "policy requires a subcommand: show, allow-all, allow, disallow".into(),
        ));
    };
    match sub {
        "show" => Ok(Command::Policy(PolicyCommand::Show {
            json: parse_optional_json("policy show", tail)?,
        })),
        "allow-all" => match tail {
            ["on" | "true" | "1"] => Ok(Command::Policy(PolicyCommand::AllowAll { enabled: true })),
            ["off" | "false" | "0"] => {
                Ok(Command::Policy(PolicyCommand::AllowAll { enabled: false }))
            }
            _ => Err(CliError("policy allow-all requires 'on' or 'off'".into())),
        },
        "allow" => match tail {
            [path] => Ok(Command::Policy(PolicyCommand::Allow {
                path: (*path).to_string(),
            })),
            _ => Err(CliError("policy allow requires a single path".into())),
        },
        "disallow" => match tail {
            [path] => Ok(Command::Policy(PolicyCommand::Disallow {
                path: (*path).to_string(),
            })),
            _ => Err(CliError("policy disallow requires a single path".into())),
        },
        other => Err(CliError(format!("unknown policy subcommand: {other}"))),
    }
}

fn parse_agents(rest: &[&str]) -> Result<Command, CliError> {
    let Some((&sub, tail)) = rest.split_first() else {
        return Err(CliError(
            "agents requires a subcommand: list, install-mcp, uninstall-mcp, install-skill, uninstall-skill"
                .into(),
        ));
    };
    match sub {
        "list" => Ok(Command::Agents(AgentsCommand::List {
            json: parse_optional_json("agents list", tail)?,
        })),
        "install-mcp" => {
            let Some((&target, flags)) = tail.split_first() else {
                return Err(CliError("agents install-mcp requires <agent|all>".into()));
            };
            let http = match flags {
                [] | ["--transport", "stdio"] => false,
                ["--transport", "http"] => true,
                other => {
                    return Err(CliError(format!(
                        "unexpected argument after agents install-mcp: {}",
                        other.join(" ")
                    )))
                }
            };
            Ok(Command::Agents(AgentsCommand::InstallMcp {
                target: target.to_string(),
                http,
            }))
        }
        "uninstall-mcp" => match tail {
            [target] => Ok(Command::Agents(AgentsCommand::UninstallMcp {
                target: (*target).to_string(),
            })),
            _ => Err(CliError("agents uninstall-mcp requires <agent|all>".into())),
        },
        "install-skill" => match tail {
            [target] => Ok(Command::Agents(AgentsCommand::InstallSkill {
                target: (*target).to_string(),
            })),
            _ => Err(CliError("agents install-skill requires <agent|all>".into())),
        },
        "uninstall-skill" => match tail {
            [target] => Ok(Command::Agents(AgentsCommand::UninstallSkill {
                target: (*target).to_string(),
            })),
            _ => Err(CliError(
                "agents uninstall-skill requires <agent|all>".into(),
            )),
        },
        other => Err(CliError(format!("unknown agents subcommand: {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_arguments_start_the_tray() {
        assert_eq!(parse(Vec::<String>::new()), Ok(Command::Run { port: None }));
    }

    #[test]
    fn gui_accepts_both_port_aliases_with_equals_or_separate_values() {
        for (args, port) in [
            (vec!["--port=1"], 1),
            (vec!["--p=65535"], 65535),
            (vec!["--port", "48900"], 48900),
            (vec!["--p", "0048900"], 48900),
        ] {
            assert_eq!(
                parse(&args),
                Ok(Command::Run { port: Some(port) }),
                "{args:?}"
            );
        }
    }

    #[test]
    fn invalid_ports_and_duplicate_aliases_are_rejected() {
        for value in [
            "",
            "zero",
            "1.5",
            "-1",
            "0",
            "65536",
            "99999999999999999999",
            "+1",
            " 1",
            "1 ",
        ] {
            assert!(parse([format!("--port={value}")]).is_err(), "{value:?}");
            assert!(parse(["--p", value]).is_err(), "{value:?}");
        }
        for args in [
            vec!["--port"],
            vec!["--p"],
            vec!["--port=48900", "--port=48901"],
            vec!["--p", "48900", "--port=48900"],
            vec!["--p=48900", "--port", "48901"],
            vec!["mcp", "--port=48900"],
            vec!["mcp", "--verbose"],
            vec!["doctor", "--p=48900"],
            vec!["doctor", "--yaml"],
            vec!["doctor", "--json", "extra"],
            vec!["--version", "now"],
        ] {
            assert!(parse(&args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn the_known_commands_parse() {
        assert_eq!(parse(["mcp"]), Ok(Command::Mcp));
        assert_eq!(parse(["serve"]), Ok(Command::Serve { port: None }));
        assert_eq!(
            parse(["serve", "--port=49000"]),
            Ok(Command::Serve { port: Some(49000) })
        );
        assert_eq!(parse(["doctor"]), Ok(Command::Doctor { json: false }));
        assert_eq!(
            parse(["doctor", "--json"]),
            Ok(Command::Doctor { json: true })
        );
        assert_eq!(
            parse(["tools", "--json"]),
            Ok(Command::Tools { json: true })
        );
        assert_eq!(
            parse(["call", "desktop_status", "--args", "{}"]),
            Ok(Command::Call {
                tool: "desktop_status".into(),
                args_json: Some("{}".into()),
                args_file: None,
            })
        );
        assert_eq!(
            parse(["policy", "allow-all", "on"]),
            Ok(Command::Policy(PolicyCommand::AllowAll { enabled: true }))
        );
        assert_eq!(
            parse(["agents", "install-mcp", "all", "--transport", "http"]),
            Ok(Command::Agents(AgentsCommand::InstallMcp {
                target: "all".into(),
                http: true,
            }))
        );
        assert_eq!(
            parse(["describe", "-c", "--interactive-only", "--window", "w1"]),
            Ok(Command::Describe {
                window_id: Some("w1".into()),
                mode: None,
                max_nodes: None,
                interactive_only: true,
                compact: true,
            })
        );
        assert_eq!(parse(["--version"]), Ok(Command::Version));
        assert_eq!(parse(["-V"]), Ok(Command::Version));
        assert_eq!(parse(["--help"]), Ok(Command::Help));
        assert_eq!(parse(["-h"]), Ok(Command::Help));
    }

    #[test]
    fn unknown_commands_and_extra_arguments_are_errors_with_usage() {
        let err = parse(["frobnicate"]).unwrap_err();
        assert!(err.0.contains("frobnicate"));
        let shown = err.to_string();
        assert!(shown.contains("USAGE"));
        assert!(shown.contains("aevra-desktop mcp"));
    }
}
