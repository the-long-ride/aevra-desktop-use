//! Catalog and environment detection for AI coding agents.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigFormat {
    Json,
    Jsonc,
    Toml,
    Yaml,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpEntryStyle {
    Standard,
    ClaudeStdio,
    Antigravity,
    OpenCode,
    TomlTable,
    YamlMap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectEvidence {
    Path,
    Config,
    None,
}

impl DetectEvidence {
    pub fn label(self) -> &'static str {
        match self {
            DetectEvidence::Path => "path",
            DetectEvidence::Config => "config",
            DetectEvidence::None => "none",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AgentSpec {
    pub id: &'static str,
    pub aliases: &'static [&'static str],
    pub name: &'static str,
    pub bins: &'static [&'static str],
    pub format: ConfigFormat,
    pub entry_path: &'static [&'static str],
    pub style: McpEntryStyle,
    pub resolve_paths_fn: fn(&AgentEnv) -> (PathBuf, PathBuf, Vec<PathBuf>),
}

#[derive(Debug, Clone)]
pub struct AgentEnv {
    pub home: PathBuf,
    pub env: BTreeMap<String, String>,
    pub path_dirs: Vec<PathBuf>,
    pub is_windows: bool,
}

impl AgentEnv {
    pub fn native() -> Self {
        let env: BTreeMap<String, String> = std::env::vars().collect();
        let home = env
            .get("HOME")
            .or_else(|| env.get("USERPROFILE"))
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let path_var = env
            .get("PATH")
            .or_else(|| env.get("Path"))
            .map(String::as_str)
            .unwrap_or("");
        let path_dirs = std::env::split_paths(path_var).collect();
        Self {
            home,
            env,
            path_dirs,
            is_windows: cfg!(windows),
        }
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.env
            .get(key)
            .map(String::as_str)
            .filter(|v| !v.trim().is_empty())
    }

    pub fn on_path(&self, bins: &[&str]) -> bool {
        let exts: Vec<String> = if self.is_windows {
            let raw = self.get("PATHEXT").unwrap_or(".COM;.EXE;.BAT;.CMD");
            let mut list = vec![String::new()];
            for ext in raw.split(';') {
                let t = ext.trim();
                if !t.is_empty() {
                    list.push(t.to_string());
                    list.push(t.to_lowercase());
                }
            }
            list
        } else {
            vec![String::new()]
        };
        for dir in &self.path_dirs {
            for bin in bins {
                for ext in &exts {
                    if dir.join(format!("{bin}{ext}")).is_file() {
                        return true;
                    }
                }
            }
        }
        false
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedPaths {
    pub config_path: PathBuf,
    pub skills_dir: PathBuf,
    pub evidence: DetectEvidence,
}

fn claude_paths(env: &AgentEnv) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let home = &env.home;
    let dir = env
        .get("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".claude"));
    let cfg = if env.get("CLAUDE_CONFIG_DIR").is_some() {
        dir.join(".claude.json")
    } else {
        home.join(".claude.json")
    };
    (cfg, dir.join("skills"), vec![dir])
}

fn codex_paths(env: &AgentEnv) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let dir = env
        .get("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| env.home.join(".codex"));
    (dir.join("config.toml"), dir.join("skills"), vec![dir])
}

fn antigravity_paths(env: &AgentEnv) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let agy = env.home.join(".gemini").join("antigravity");
    let legacy = env.home.join(".gemini").join("config");
    let dir = if !agy.join("mcp_config.json").exists() && legacy.exists() {
        legacy
    } else {
        agy
    };
    (dir.join("mcp_config.json"), dir.join("skills"), vec![dir])
}

fn opencode_paths(env: &AgentEnv) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let base = env
        .get("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| env.home.join(".config"));
    let dir = base.join("opencode");
    let cfg = env
        .get("OPENCODE_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let jsonc = dir.join("opencode.jsonc");
            if jsonc.exists() {
                jsonc
            } else {
                dir.join("opencode.json")
            }
        });
    (cfg, dir.join("skills"), vec![dir])
}

fn devin_paths(env: &AgentEnv) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let cfg_dir = env.home.join(".config").join("devin");
    let dot_dir = env.home.join(".devin");
    let appdata_dir = env.get("APPDATA").map(|v| PathBuf::from(v).join("devin"));
    let dir = if let Some(ref ap) = appdata_dir {
        if env.is_windows && ap.exists() {
            ap.clone()
        } else if dot_dir.exists() && !cfg_dir.exists() {
            dot_dir
        } else {
            cfg_dir
        }
    } else if dot_dir.exists() && !cfg_dir.exists() {
        dot_dir
    } else {
        cfg_dir
    };
    (dir.join("mcp_config.json"), dir.join("skills"), vec![dir])
}

fn grok_paths(env: &AgentEnv) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let dir = env.home.join(".grok");
    (dir.join("config.toml"), dir.join("skills"), vec![dir])
}

fn deepseek_paths(env: &AgentEnv) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let dsh = env.home.join(".dsh");
    let alt = env.home.join(".deepseek");
    let dir = if !dsh.exists() && alt.exists() {
        alt
    } else {
        dsh
    };
    (dir.join("mcp.json"), dir.join("skills"), vec![dir])
}

fn hermes_paths(env: &AgentEnv) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let dir = env.home.join(".hermes");
    (dir.join("config.yaml"), dir.join("skills"), vec![dir])
}

fn pi_paths(env: &AgentEnv) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let dir = env.home.join(".pi").join("agent");
    let root = env.home.join(".pi");
    (dir.join("mcp.json"), dir.join("skills"), vec![dir, root])
}

fn cursor_paths(env: &AgentEnv) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let dir = env.home.join(".cursor");
    (dir.join("mcp.json"), dir.join("skills"), vec![dir])
}

fn windsurf_paths(env: &AgentEnv) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let dir = env.home.join(".codeium").join("windsurf");
    (dir.join("mcp_config.json"), dir.join("skills"), vec![dir])
}

fn gemini_cli_paths(env: &AgentEnv) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let dir = env.home.join(".gemini");
    (dir.join("settings.json"), dir.join("skills"), vec![dir])
}

fn kiro_paths(env: &AgentEnv) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let dir = env.home.join(".kiro");
    (
        dir.join("settings").join("mcp.json"),
        dir.join("skills"),
        vec![dir],
    )
}

pub const AGENT_SPECS: &[AgentSpec] = &[
    AgentSpec {
        id: "claude",
        aliases: &["claude-code"],
        name: "Claude Code",
        bins: &["claude"],
        format: ConfigFormat::Json,
        entry_path: &["mcpServers"],
        style: McpEntryStyle::ClaudeStdio,
        resolve_paths_fn: claude_paths,
    },
    AgentSpec {
        id: "codex",
        aliases: &["openai-codex"],
        name: "Codex",
        bins: &["codex"],
        format: ConfigFormat::Toml,
        entry_path: &["mcp_servers"],
        style: McpEntryStyle::TomlTable,
        resolve_paths_fn: codex_paths,
    },
    AgentSpec {
        id: "antigravity",
        aliases: &["agy", "antigravity-ide"],
        name: "Antigravity",
        bins: &["antigravity", "agy", "antigravity-ide"],
        format: ConfigFormat::Json,
        entry_path: &["mcpServers"],
        style: McpEntryStyle::Antigravity,
        resolve_paths_fn: antigravity_paths,
    },
    AgentSpec {
        id: "opencode",
        aliases: &[],
        name: "OpenCode",
        bins: &["opencode"],
        format: ConfigFormat::Jsonc,
        entry_path: &["mcp"],
        style: McpEntryStyle::OpenCode,
        resolve_paths_fn: opencode_paths,
    },
    AgentSpec {
        id: "devin",
        aliases: &["devin-cli"],
        name: "Devin CLI",
        bins: &["devin"],
        format: ConfigFormat::Json,
        entry_path: &["mcpServers"],
        style: McpEntryStyle::Standard,
        resolve_paths_fn: devin_paths,
    },
    AgentSpec {
        id: "grok",
        aliases: &["grok-cli"],
        name: "Grok CLI",
        bins: &["grok"],
        format: ConfigFormat::Toml,
        entry_path: &["mcp_servers"],
        style: McpEntryStyle::TomlTable,
        resolve_paths_fn: grok_paths,
    },
    AgentSpec {
        id: "deepseek",
        aliases: &["deepseek-harness", "dsh"],
        name: "DeepSeek Harness",
        bins: &["dsh", "deepseek", "deepseek-harness"],
        format: ConfigFormat::Json,
        entry_path: &["mcpServers"],
        style: McpEntryStyle::Standard,
        resolve_paths_fn: deepseek_paths,
    },
    AgentSpec {
        id: "hermes",
        aliases: &["hermes-agent"],
        name: "Hermes Agent",
        bins: &["hermes"],
        format: ConfigFormat::Yaml,
        entry_path: &["mcp_servers"],
        style: McpEntryStyle::YamlMap,
        resolve_paths_fn: hermes_paths,
    },
    AgentSpec {
        id: "pi",
        aliases: &["pi-agent", "pi-coding-agent"],
        name: "Pi Coding Agent",
        bins: &["pi"],
        format: ConfigFormat::Json,
        entry_path: &["mcpServers"],
        style: McpEntryStyle::Standard,
        resolve_paths_fn: pi_paths,
    },
    AgentSpec {
        id: "cursor",
        aliases: &[],
        name: "Cursor",
        bins: &["cursor"],
        format: ConfigFormat::Json,
        entry_path: &["mcpServers"],
        style: McpEntryStyle::Standard,
        resolve_paths_fn: cursor_paths,
    },
    AgentSpec {
        id: "windsurf",
        aliases: &[],
        name: "Windsurf",
        bins: &["windsurf"],
        format: ConfigFormat::Json,
        entry_path: &["mcpServers"],
        style: McpEntryStyle::Standard,
        resolve_paths_fn: windsurf_paths,
    },
    AgentSpec {
        id: "gemini-cli",
        aliases: &["gemini"],
        name: "Gemini CLI",
        bins: &["gemini"],
        format: ConfigFormat::Json,
        entry_path: &["mcpServers"],
        style: McpEntryStyle::Standard,
        resolve_paths_fn: gemini_cli_paths,
    },
    AgentSpec {
        id: "kiro",
        aliases: &["kiro-cli"],
        name: "Kiro",
        bins: &["kiro", "kiro-cli"],
        format: ConfigFormat::Json,
        entry_path: &["mcpServers"],
        style: McpEntryStyle::Standard,
        resolve_paths_fn: kiro_paths,
    },
];

pub fn find_agent(id: &str) -> Option<&'static AgentSpec> {
    let key = id.trim().to_ascii_lowercase();
    AGENT_SPECS
        .iter()
        .find(|spec| spec.id == key || spec.aliases.contains(&key.as_str()))
}

pub fn resolve_paths(spec: &AgentSpec, env: &AgentEnv) -> ResolvedPaths {
    let (config_path, skills_dir, extra_dirs) = (spec.resolve_paths_fn)(env);

    let evidence = if env.on_path(spec.bins) {
        DetectEvidence::Path
    } else if config_path.is_file() || has_existing_dir(&extra_dirs) {
        DetectEvidence::Config
    } else {
        DetectEvidence::None
    };

    ResolvedPaths {
        config_path,
        skills_dir,
        evidence,
    }
}

fn has_existing_dir(dirs: &[PathBuf]) -> bool {
    dirs.iter().any(|d| d.is_dir())
}

pub fn all_skills_dirs(env: &AgentEnv) -> Vec<PathBuf> {
    AGENT_SPECS
        .iter()
        .map(|spec| resolve_paths(spec, env).skills_dir)
        .collect()
}

pub fn format_label(format: ConfigFormat) -> &'static str {
    match format {
        ConfigFormat::Json => "json",
        ConfigFormat::Jsonc => "jsonc",
        ConfigFormat::Toml => "toml",
        ConfigFormat::Yaml => "yaml",
    }
}

pub fn read_file_or_empty(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("could not read {}: {e}", path.display())),
    }
}
