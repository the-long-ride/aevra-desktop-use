//! Surgical JSON / JSONC / TOML / YAML MCP config editors (no external deps).
//!
//! The configs belong to other tools. JSON and JSONC edits splice only the managed member
//! into the original text (see `json_splice`), so comments, key order, indentation and line
//! endings survive an install and an uninstall.

use crate::agents::catalog::{ConfigFormat, McpEntryStyle};
use crate::agents::json_splice;
use serde_json::{json, Map, Value};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const SERVER_KEY: &str = "aevra-desktop";
const TOML_BEGIN: &str = "# BEGIN aevra-desktop managed MCP\n";
const TOML_END: &str = "# END aevra-desktop managed MCP\n";
const YAML_TOP_BEGIN: &str = "# BEGIN aevra-desktop managed MCP\n";
const YAML_TOP_END: &str = "# END aevra-desktop managed MCP\n";
const YAML_INDENT_BEGIN: &str = "  # BEGIN aevra-desktop managed MCP\n";
const YAML_INDENT_END: &str = "  # END aevra-desktop managed MCP\n";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentTransport {
    Stdio { exe: std::path::PathBuf },
    Http { port: u16, token: String },
}

pub fn mcp_entry_json(style: McpEntryStyle, transport: &AgentTransport) -> Value {
    match (style, transport) {
        (McpEntryStyle::OpenCode, AgentTransport::Stdio { exe }) => json!({
            "type": "local",
            "command": [exe.to_string_lossy(), "mcp"],
            "enabled": true,
        }),
        (McpEntryStyle::OpenCode, AgentTransport::Http { port, token }) => json!({
            "type": "remote",
            "url": format!("http://127.0.0.1:{port}/mcp"),
            "headers": { "Authorization": format!("Bearer {token}") },
            "enabled": true,
        }),
        (McpEntryStyle::Antigravity, AgentTransport::Http { port, token }) => json!({
            "serverUrl": format!("http://127.0.0.1:{port}/mcp"),
            "headers": { "Authorization": format!("Bearer {token}") },
        }),
        (McpEntryStyle::ClaudeStdio, AgentTransport::Stdio { exe }) => json!({
            "type": "stdio",
            "command": exe.to_string_lossy(),
            "args": ["mcp"],
        }),
        (_, AgentTransport::Stdio { exe }) => json!({
            "command": exe.to_string_lossy(),
            "args": ["mcp"],
        }),
        (_, AgentTransport::Http { port, token }) => json!({
            "type": "http",
            "url": format!("http://127.0.0.1:{port}/mcp"),
            "headers": { "Authorization": format!("Bearer {token}") },
        }),
    }
}

/// Removes `//` and `/* */` comments and trailing commas. Works on bytes but only ever
/// drops whole ASCII-delimited ranges, so multi-byte UTF-8 text is copied through intact.
fn strip_comments(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut no_comments: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut in_str = false;
    let mut escape = false;
    while i < bytes.len() {
        let ch = bytes[i];
        if in_str {
            no_comments.push(ch);
            if escape {
                escape = false;
            } else if ch == b'\\' {
                escape = true;
            } else if ch == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if ch == b'"' {
            in_str = true;
            no_comments.push(ch);
            i += 1;
            continue;
        }
        if ch == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if ch == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        no_comments.push(ch);
        i += 1;
    }

    // Remove trailing commas before `}` or `]`.
    let mut clean: Vec<u8> = Vec::with_capacity(no_comments.len());
    let mut j = 0;
    in_str = false;
    escape = false;
    while j < no_comments.len() {
        let ch = no_comments[j];
        if in_str {
            clean.push(ch);
            if escape {
                escape = false;
            } else if ch == b'\\' {
                escape = true;
            } else if ch == b'"' {
                in_str = false;
            }
            j += 1;
            continue;
        }
        if ch == b'"' {
            in_str = true;
            clean.push(ch);
            j += 1;
            continue;
        }
        if ch == b',' {
            let mut k = j + 1;
            while k < no_comments.len() && no_comments[k].is_ascii_whitespace() {
                k += 1;
            }
            if k < no_comments.len() && (no_comments[k] == b'}' || no_comments[k] == b']') {
                j += 1;
                continue;
            }
        }
        clean.push(ch);
        j += 1;
    }
    String::from_utf8_lossy(&clean).into_owned()
}

pub fn strip_jsonc(input: &str) -> String {
    let clean = strip_comments(input.strip_prefix('\u{feff}').unwrap_or(input));
    if clean.trim().is_empty() {
        "{}".to_string()
    } else {
        clean
    }
}

fn parse_json_obj(raw: &str, jsonc: bool) -> Result<Map<String, Value>, String> {
    let source = if jsonc {
        strip_jsonc(raw)
    } else if raw.trim().is_empty() {
        "{}".to_string()
    } else {
        raw.strip_prefix('\u{feff}').unwrap_or(raw).to_string()
    };
    let val: Value =
        serde_json::from_str(&source).map_err(|e| format!("invalid JSON config: {e}"))?;
    val.as_object()
        .cloned()
        .ok_or_else(|| "expected top-level JSON object".to_string())
}

pub fn is_mcp_installed(raw: &str, format: ConfigFormat, entry_path: &[&str]) -> bool {
    if raw.trim().is_empty() {
        return false;
    }
    match format {
        ConfigFormat::Json | ConfigFormat::Jsonc => {
            let Ok(root) = parse_json_obj(raw, format == ConfigFormat::Jsonc) else {
                return false;
            };
            let mut cur: Option<&Map<String, Value>> = Some(&root);
            for seg in entry_path {
                cur = cur.and_then(|m| m.get(*seg)).and_then(Value::as_object);
            }
            cur.is_some_and(|m| m.contains_key(SERVER_KEY))
        }
        ConfigFormat::Toml => {
            let norm = raw.replace("\r\n", "\n");
            norm.contains(TOML_BEGIN)
                || norm.contains(&format!("[{}.{SERVER_KEY}]", entry_path.join(".")))
        }
        ConfigFormat::Yaml => {
            let norm = raw.replace("\r\n", "\n");
            norm.contains(YAML_TOP_BEGIN)
                || norm.contains(YAML_INDENT_BEGIN)
                || yaml_has_server_entry(&norm)
        }
    }
}

/// True when `aevra-desktop:` is a direct child key of the top-level `mcp_servers:` mapping
/// (not a same-named key somewhere else in the file).
fn yaml_has_server_entry(norm: &str) -> bool {
    let mut in_servers = false;
    let mut child_indent: Option<usize> = None;
    for line in norm.lines() {
        let body = line.trim_start();
        if body.is_empty() || body.starts_with('#') {
            continue;
        }
        let indent = line.len() - body.len();
        if indent == 0 {
            in_servers = body
                .strip_prefix("mcp_servers:")
                .is_some_and(|rest| rest.trim().is_empty() || rest.trim_start().starts_with('#'));
            child_indent = None;
            continue;
        }
        if !in_servers {
            continue;
        }
        let expected = *child_indent.get_or_insert(indent);
        if indent == expected
            && [
                format!("{SERVER_KEY}:"),
                format!("\"{SERVER_KEY}\":"),
                format!("'{SERVER_KEY}':"),
            ]
            .iter()
            .any(|key| body.starts_with(key.as_str()))
        {
            return true;
        }
    }
    false
}

/// Builds the file for the first install when the file is empty or holds only comments.
fn fresh_json(raw: &str, path: &[&str], value: Value) -> Result<String, String> {
    let mut nested = Map::new();
    nested.insert(SERVER_KEY.to_string(), value);
    let mut out = Value::Object(nested);
    for seg in path.iter().rev() {
        let mut parent = Map::new();
        parent.insert((*seg).to_string(), out);
        out = Value::Object(parent);
    }
    let mut text =
        serde_json::to_string_pretty(&out).map_err(|e| format!("serialize failed: {e}"))?;
    text.push('\n');
    if raw.trim().is_empty() {
        return Ok(text);
    }
    let sep = if raw.ends_with('\n') { "" } else { "\n" };
    Ok(format!("{raw}{sep}{text}"))
}

fn is_blank_json(raw: &str, jsonc: bool) -> bool {
    if jsonc {
        strip_comments(raw.strip_prefix('\u{feff}').unwrap_or(raw))
            .trim()
            .is_empty()
    } else {
        raw.trim().is_empty()
    }
}

/// Safety net: the spliced text must still parse and hold (or lack) the managed entry.
fn checked_json_edit(
    updated: String,
    jsonc: bool,
    entry_path: &[&str],
    expect_installed: bool,
) -> Result<String, String> {
    let ok = parse_json_obj(&updated, jsonc).is_ok_and(|root| {
        let mut cur = Some(&root);
        for seg in entry_path {
            cur = cur.and_then(|m| m.get(*seg)).and_then(Value::as_object);
        }
        cur.is_some_and(|m| m.contains_key(SERVER_KEY)) == expect_installed
    });
    if ok {
        Ok(updated)
    } else {
        Err(format!(
            "could not edit this config without risking damage to it; {} the \"{SERVER_KEY}\" entry under \"{}\" by hand",
            if expect_installed { "add" } else { "remove" },
            entry_path.join(".")
        ))
    }
}

pub fn upsert_mcp(
    raw: &str,
    format: ConfigFormat,
    entry_path: &[&str],
    style: McpEntryStyle,
    transport: &AgentTransport,
) -> Result<String, String> {
    match format {
        ConfigFormat::Json | ConfigFormat::Jsonc => {
            let jsonc = format == ConfigFormat::Jsonc;
            parse_json_obj(raw, jsonc)?;
            let val = mcp_entry_json(style, transport);
            if is_blank_json(raw, jsonc) {
                return fresh_json(raw, entry_path, val);
            }
            let updated = json_splice::upsert_member(raw, entry_path, SERVER_KEY, &val)?;
            checked_json_edit(updated, jsonc, entry_path, true)
        }
        ConfigFormat::Toml => {
            let without_block = remove_block(&raw.replace("\r\n", "\n"), TOML_BEGIN, TOML_END)?;
            let cleared = strip_toml_table(&without_block, SERVER_KEY);
            let table = format_toml_block(transport);
            let sep = if cleared.is_empty() || cleared.ends_with('\n') {
                ""
            } else {
                "\n"
            };
            Ok(format!("{cleared}{sep}{TOML_BEGIN}{table}{TOML_END}"))
        }
        ConfigFormat::Yaml => upsert_yaml_mcp(raw, transport),
    }
}

pub fn remove_mcp(raw: &str, format: ConfigFormat, entry_path: &[&str]) -> Result<String, String> {
    if raw.trim().is_empty() {
        return Ok(raw.to_string());
    }
    match format {
        ConfigFormat::Json | ConfigFormat::Jsonc => {
            let jsonc = format == ConfigFormat::Jsonc;
            parse_json_obj(raw, jsonc)?;
            match json_splice::remove_member(raw, entry_path, SERVER_KEY)? {
                None => Ok(raw.to_string()),
                Some(updated) => checked_json_edit(updated, jsonc, entry_path, false),
            }
        }
        ConfigFormat::Toml => {
            let without_block = remove_block(&raw.replace("\r\n", "\n"), TOML_BEGIN, TOML_END)?;
            Ok(strip_toml_table(&without_block, SERVER_KEY))
        }
        ConfigFormat::Yaml => remove_yaml_mcp(raw),
    }
}

fn remove_block(norm: &str, begin: &str, end: &str) -> Result<String, String> {
    match (norm.find(begin), norm.find(end)) {
        (None, None) => Ok(norm.to_string()),
        (Some(start), Some(stop)) if stop >= start => {
            Ok(format!("{}{}", &norm[..start], &norm[stop + end.len()..]))
        }
        _ => Err("conflicting managed MCP markers in config".to_string()),
    }
}

fn strip_toml_table(norm: &str, key: &str) -> String {
    let prefix = format!("[mcp_servers.{key}");
    let mut out = String::with_capacity(norm.len());
    let mut skipping = false;
    for line in norm.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let matches_exact = trimmed == format!("{prefix}]");
            let matches_sub = trimmed.starts_with(&format!("{prefix}."));
            skipping = matches_exact || matches_sub;
            if skipping {
                continue;
            }
        }
        if !skipping {
            out.push_str(line);
        }
    }
    out
}

fn toml_quote(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\""))
}

fn format_toml_block(transport: &AgentTransport) -> String {
    match transport {
        AgentTransport::Stdio { exe } => format!(
            "[mcp_servers.{SERVER_KEY}]\ncommand = {}\nargs = [\"mcp\"]\n",
            toml_quote(&exe.to_string_lossy())
        ),
        AgentTransport::Http { port, token } => format!(
            "[mcp_servers.{SERVER_KEY}]\nurl = {}\nhttp_headers = {{ Authorization = {} }}\n",
            toml_quote(&format!("http://127.0.0.1:{port}/mcp")),
            toml_quote(&format!("Bearer {token}"))
        ),
    }
}

fn format_yaml_entry(transport: &AgentTransport) -> String {
    match transport {
        AgentTransport::Stdio { exe } => format!(
            "  {SERVER_KEY}:\n    command: {}\n    args: [\"mcp\"]\n",
            toml_quote(&exe.to_string_lossy())
        ),
        AgentTransport::Http { port, token } => format!(
            "  {SERVER_KEY}:\n    url: {}\n    headers:\n      Authorization: {}\n",
            toml_quote(&format!("http://127.0.0.1:{port}/mcp")),
            toml_quote(&format!("Bearer {token}"))
        ),
    }
}

fn upsert_yaml_mcp(raw: &str, transport: &AgentTransport) -> Result<String, String> {
    let cleaned = remove_yaml_mcp(raw)?;
    let norm = cleaned.replace("\r\n", "\n");
    let entry = format_yaml_entry(transport);
    let mut lines: Vec<&str> = norm.split_inclusive('\n').collect();
    if let Some(pos) = lines.iter().position(|line| {
        let t = line.trim_end_matches(['\r', '\n']);
        t == "mcp_servers:" || t == "mcp_servers: {}" || t == "mcp_servers: []"
    }) {
        lines[pos] = "mcp_servers:\n";
        let mut out = String::new();
        for (idx, line) in lines.iter().enumerate() {
            out.push_str(line);
            if idx == pos {
                out.push_str(YAML_INDENT_BEGIN);
                out.push_str(&entry);
                out.push_str(YAML_INDENT_END);
            }
        }
        return Ok(out);
    }
    let sep = if norm.is_empty() || norm.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    Ok(format!(
        "{norm}{sep}{YAML_TOP_BEGIN}mcp_servers:\n{entry}{YAML_TOP_END}"
    ))
}

fn remove_yaml_mcp(raw: &str) -> Result<String, String> {
    let norm = raw.replace("\r\n", "\n");
    let no_indent = remove_block(&norm, YAML_INDENT_BEGIN, YAML_INDENT_END)?;
    remove_block(&no_indent, YAML_TOP_BEGIN, YAML_TOP_END)
}

/// Resolves a symlinked config to the file it points at, so the link is kept and the real
/// target is replaced.
fn resolve_write_target(path: &Path) -> Result<PathBuf, String> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => match std::fs::canonicalize(path) {
            Ok(real) => Ok(real),
            Err(_) => {
                let link = std::fs::read_link(path)
                    .map_err(|e| format!("could not read link {}: {e}", path.display()))?;
                Ok(if link.is_absolute() {
                    link
                } else {
                    path.parent().unwrap_or_else(|| Path::new(".")).join(link)
                })
            }
        },
        _ => Ok(path.to_path_buf()),
    }
}

fn create_temp_beside(target: &Path) -> Result<(PathBuf, std::fs::File), String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = target.parent().unwrap_or_else(|| Path::new("."));
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "config".to_string());
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    for _ in 0..32 {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".{name}.{}.{nanos}.{n}.tmp", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // Owner-only from the first byte: a config can hold a bearer token.
            options.mode(0o600);
        }
        match options.open(&tmp) {
            Ok(file) => return Ok((tmp, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("could not open {}: {e}", tmp.display())),
        }
    }
    Err(format!(
        "could not create a temporary file beside {}",
        target.display()
    ))
}

/// Replaces `path` with `content` through a unique temporary file in the same directory.
/// A symlinked config is written through to its real target (the link stays), and on Unix
/// the original file's permissions are kept (a new file is created owner-only, 0600).
pub fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    let target = resolve_write_target(path)?;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
    }
    #[cfg(unix)]
    let original_permissions = std::fs::metadata(&target).ok().map(|m| m.permissions());
    let (tmp, mut file) = create_temp_beside(&target)?;
    let written = (|| {
        file.write_all(content.as_bytes())
            .map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
        file.sync_all()
            .map_err(|e| format!("could not sync {}: {e}", tmp.display()))?;
        #[cfg(unix)]
        if let Some(permissions) = original_permissions {
            std::fs::set_permissions(&tmp, permissions)
                .map_err(|e| format!("could not set permissions on {}: {e}", tmp.display()))?;
        }
        Ok(())
    })();
    drop(file);
    let result = written.and_then(|()| {
        std::fs::rename(&tmp, &target)
            .map_err(|e| format!("could not replace {}: {e}", target.display()))
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::catalog::McpEntryStyle;

    fn stdio() -> AgentTransport {
        AgentTransport::Stdio {
            exe: PathBuf::from("/opt/bin/aevra-desktop"),
        }
    }

    fn install(raw: &str, format: ConfigFormat, path: &[&str]) -> Result<String, String> {
        upsert_mcp(raw, format, path, McpEntryStyle::Standard, &stdio())
    }

    #[test]
    fn strip_jsonc_keeps_non_ascii_text() {
        let raw = "{ // note é\n  \"name\": \"café ✓ 日本\", /* ü */ \"k\": [1,], }";
        let value: Value = serde_json::from_str(&strip_jsonc(raw)).unwrap();
        assert_eq!(value["name"], "café ✓ 日本");
        assert_eq!(value["k"], json!([1]));
    }

    #[test]
    fn json_edit_keeps_key_order_comments_and_non_ascii() {
        let original = "{\n  \"zeta\": \"é\",\n  // keep this comment\n  \"alpha\": 1,\n  \"mcpServers\": {\n    \"zz\": { \"command\": \"日本\" }\n  }\n}\n";
        let with = install(original, ConfigFormat::Jsonc, &["mcpServers"]).unwrap();
        assert!(with.contains("// keep this comment"));
        assert!(with.contains("\"zeta\": \"é\""));
        assert!(with.find("zeta").unwrap() < with.find("alpha").unwrap());
        assert!(is_mcp_installed(
            &with,
            ConfigFormat::Jsonc,
            &["mcpServers"]
        ));
        let back = remove_mcp(&with, ConfigFormat::Jsonc, &["mcpServers"]).unwrap();
        assert_eq!(
            back, original,
            "install then uninstall must be byte-identical"
        );
    }

    #[test]
    fn plain_json_keeps_unsorted_keys_and_round_trips() {
        let original =
            "{\n  \"z\": 1,\n  \"a\": { \"y\": 2, \"b\": 3 },\n  \"mcpServers\": {}\n}\n";
        let with = install(original, ConfigFormat::Json, &["mcpServers"]).unwrap();
        assert!(with.find("\"z\"").unwrap() < with.find("\"a\"").unwrap());
        assert!(with.contains("\"y\": 2, \"b\": 3"));
        let back = remove_mcp(&with, ConfigFormat::Json, &["mcpServers"]).unwrap();
        assert_eq!(back, original);
    }

    #[test]
    fn entry_keys_keep_their_written_order() {
        let with = install("{}", ConfigFormat::Json, &["mcpServers"]).unwrap();
        assert!(
            with.find("\"command\"").unwrap() < with.find("\"args\"").unwrap(),
            "{with}"
        );
    }

    #[test]
    fn blank_and_comment_only_files_get_a_fresh_entry() {
        let fresh = install("", ConfigFormat::Json, &["mcpServers"]).unwrap();
        assert!(is_mcp_installed(
            &fresh,
            ConfigFormat::Json,
            &["mcpServers"]
        ));
        let commented = install("// my notes\n", ConfigFormat::Jsonc, &["mcp"]).unwrap();
        assert!(commented.starts_with("// my notes\n"));
        assert!(is_mcp_installed(&commented, ConfigFormat::Jsonc, &["mcp"]));
    }

    #[test]
    fn invalid_config_is_refused_not_rewritten() {
        let err = install("{ \"a\": ", ConfigFormat::Jsonc, &["mcp"]).unwrap_err();
        assert!(err.contains("invalid JSON config"), "{err}");
    }

    #[test]
    fn yaml_entry_must_sit_under_mcp_servers() {
        let unrelated = "model: x\nprofiles:\n  aevra-desktop:\n    note: other tool\n";
        assert!(!is_mcp_installed(unrelated, ConfigFormat::Yaml, &[]));
        let nested_deeper = "mcp_servers:\n  other:\n    aevra-desktop: 1\n";
        assert!(!is_mcp_installed(nested_deeper, ConfigFormat::Yaml, &[]));
        let other_top = "other:\n  aevra-desktop: 1\nmcp_servers:\n  x: {}\n";
        assert!(!is_mcp_installed(other_top, ConfigFormat::Yaml, &[]));
        let hand_written = "mcp_servers:\n  other: {}\n  aevra-desktop:\n    command: x\n";
        assert!(is_mcp_installed(hand_written, ConfigFormat::Yaml, &[]));
    }

    #[test]
    fn write_atomic_uses_unique_temp_and_leaves_no_residue() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let squatter = dir.path().join("config.json.tmp");
        std::fs::write(&squatter, "user data").unwrap();
        write_atomic(&path, "one").unwrap();
        write_atomic(&path, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        assert_eq!(std::fs::read_to_string(&squatter).unwrap(), "user data");
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 2, "unexpected files: {names:?}");
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_keeps_permissions_and_writes_through_symlinks() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let real_dir = dir.path().join("dotfiles");
        std::fs::create_dir_all(&real_dir).unwrap();
        let real = real_dir.join("claude.json");
        std::fs::write(&real, "old").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.path().join(".claude.json");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        write_atomic(&link, "new").unwrap();

        assert!(std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
        let mode = std::fs::metadata(&real).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        let fresh = dir.path().join("fresh.json");
        write_atomic(&fresh, "x").unwrap();
        let fresh_mode = std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o777;
        assert_eq!(fresh_mode, 0o600);
    }
}
