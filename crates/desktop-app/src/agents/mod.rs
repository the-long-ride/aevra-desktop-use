//! Headless AI coding agent integration: detection, MCP config editing, and
//! canonical `~/.agents/skill/aevra-desktop` + per-agent symlink lifecycle.

pub mod catalog;
pub mod config_edit;
mod json_splice;
pub mod skills;

pub use catalog::{
    all_skills_dirs, find_agent, format_label, resolve_paths, AgentEnv, AgentSpec, DetectEvidence,
    AGENT_SPECS,
};
pub use config_edit::AgentTransport;
use config_edit::{is_mcp_installed, remove_mcp, upsert_mcp, write_atomic};
use skills::{
    agent_link_path, canonical_skill_dir, cleanup_canonical_if_unreferenced, install_agent_skill,
    link_state, uninstall_agent_skill, LinkState,
};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct AgentStatus {
    pub id: &'static str,
    pub name: &'static str,
    pub detected: bool,
    pub evidence: DetectEvidence,
    pub config_path: PathBuf,
    pub skills_dir: PathBuf,
    pub format: &'static str,
    pub mcp_installed: bool,
    pub skill_installed: bool,
    pub skill_conflict: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BatchOutcome {
    pub succeeded: Vec<String>,
    pub skipped: Vec<String>,
    pub failed: Vec<(String, String)>,
}

pub fn list_agents(env: &AgentEnv) -> Vec<AgentStatus> {
    let canonical = canonical_skill_dir(&env.home);
    AGENT_SPECS
        .iter()
        .map(|spec| {
            let resolved = resolve_paths(spec, env);
            let mcp_installed = resolved
                .config_path
                .is_file()
                .then(|| std::fs::read_to_string(&resolved.config_path).ok())
                .flatten()
                .is_some_and(|raw| is_mcp_installed(&raw, spec.format, spec.entry_path));
            let link = agent_link_path(&resolved.skills_dir);
            let (skill_installed, skill_conflict) = match link_state(&link, &canonical) {
                Ok(LinkState::Owned) => (true, false),
                Ok(LinkState::Conflict) => (false, true),
                _ => (false, false),
            };
            AgentStatus {
                id: spec.id,
                name: spec.name,
                detected: resolved.evidence != DetectEvidence::None,
                evidence: resolved.evidence,
                config_path: resolved.config_path,
                skills_dir: resolved.skills_dir,
                format: format_label(spec.format),
                mcp_installed,
                skill_installed,
                skill_conflict,
            }
        })
        .collect()
}

pub fn install_mcp(
    env: &AgentEnv,
    agent_id: &str,
    transport: &AgentTransport,
) -> Result<(), String> {
    let spec = find_agent(agent_id).ok_or_else(|| format!("unknown agent: {agent_id}"))?;
    let resolved = resolve_paths(spec, env);
    let raw = catalog::read_file_or_empty(&resolved.config_path)?;
    let updated = upsert_mcp(&raw, spec.format, spec.entry_path, spec.style, transport)?;
    write_atomic(&resolved.config_path, &updated)
}

pub fn uninstall_mcp(env: &AgentEnv, agent_id: &str) -> Result<(), String> {
    let spec = find_agent(agent_id).ok_or_else(|| format!("unknown agent: {agent_id}"))?;
    let resolved = resolve_paths(spec, env);
    if !resolved.config_path.is_file() {
        return Ok(());
    }
    let raw = catalog::read_file_or_empty(&resolved.config_path)?;
    let updated = remove_mcp(&raw, spec.format, spec.entry_path)?;
    if updated != raw {
        write_atomic(&resolved.config_path, &updated)?;
    }
    Ok(())
}

pub fn install_skill(env: &AgentEnv, agent_id: &str) -> Result<(), String> {
    let spec = find_agent(agent_id).ok_or_else(|| format!("unknown agent: {agent_id}"))?;
    let resolved = resolve_paths(spec, env);
    install_agent_skill(&env.home, &resolved.skills_dir)
}

/// Removes `agent_id`'s symlink and deletes `~/.agents/skill/aevra-desktop` once zero agents remain linked.
pub fn uninstall_skill(env: &AgentEnv, agent_id: &str) -> Result<bool, String> {
    let spec = find_agent(agent_id).ok_or_else(|| format!("unknown agent: {agent_id}"))?;
    let resolved = resolve_paths(spec, env);
    let all_dirs = all_skills_dirs(env);
    uninstall_agent_skill(&env.home, &resolved.skills_dir, &all_dirs)
}

pub fn install_mcp_batch(
    env: &AgentEnv,
    detected_only: bool,
    transport: &AgentTransport,
) -> BatchOutcome {
    let mut out = BatchOutcome::default();
    for status in list_agents(env) {
        if detected_only && !status.detected {
            out.skipped.push(status.id.to_string());
            continue;
        }
        match install_mcp(env, status.id, transport) {
            Ok(()) => out.succeeded.push(status.id.to_string()),
            Err(e) => out.failed.push((status.id.to_string(), e)),
        }
    }
    out
}

pub fn uninstall_mcp_batch(env: &AgentEnv) -> BatchOutcome {
    let mut out = BatchOutcome::default();
    for status in list_agents(env) {
        if !status.mcp_installed {
            continue;
        }
        match uninstall_mcp(env, status.id) {
            Ok(()) => out.succeeded.push(status.id.to_string()),
            Err(e) => out.failed.push((status.id.to_string(), e)),
        }
    }
    out
}

pub fn install_skill_batch(env: &AgentEnv, detected_only: bool) -> BatchOutcome {
    let mut out = BatchOutcome::default();
    for status in list_agents(env) {
        if detected_only && !status.detected {
            out.skipped.push(status.id.to_string());
            continue;
        }
        match install_skill(env, status.id) {
            Ok(()) => out.succeeded.push(status.id.to_string()),
            Err(e) => out.failed.push((status.id.to_string(), e)),
        }
    }
    out
}

pub fn uninstall_skill_batch(env: &AgentEnv) -> BatchOutcome {
    let mut out = BatchOutcome::default();
    let all_dirs = all_skills_dirs(env);
    for status in list_agents(env) {
        if !status.skill_installed {
            continue;
        }
        match uninstall_agent_skill(&env.home, &status.skills_dir, &all_dirs) {
            Ok(_) => out.succeeded.push(status.id.to_string()),
            Err(e) => out.failed.push((status.id.to_string(), e)),
        }
    }
    let _ = cleanup_canonical_if_unreferenced(&env.home, &all_dirs);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn test_env(home: &std::path::Path) -> AgentEnv {
        AgentEnv {
            home: home.to_path_buf(),
            env: BTreeMap::new(),
            path_dirs: Vec::new(),
            is_windows: cfg!(windows),
        }
    }

    #[test]
    fn json_jsonc_toml_yaml_install_and_uninstall_preserve_siblings() {
        let dir = tempfile::tempdir().unwrap();
        let env = test_env(dir.path());
        std::fs::create_dir_all(dir.path().join(".config").join("opencode")).unwrap();
        std::fs::write(
            dir.path().join(".config").join("opencode").join("opencode.jsonc"),
            "{\n  // user comment\n  \"mcp\": { \"other\": { \"type\": \"local\", \"command\": [\"x\"] }, },\n}\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join(".codex")).unwrap();
        std::fs::write(
            dir.path().join(".codex").join("config.toml"),
            "model = \"gpt-5\"\n\n[mcp_servers.other]\ncommand = \"x\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join(".hermes")).unwrap();
        std::fs::write(
            dir.path().join(".hermes").join("config.yaml"),
            "model: hermes\nmcp_servers:\n  other:\n    command: x\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join(".pi").join("agent")).unwrap();
        std::fs::create_dir_all(dir.path().join(".claude")).unwrap();

        let transport = AgentTransport::Stdio {
            exe: PathBuf::from("/opt/bin/aevra-desktop"),
        };
        for id in [
            "claude", "codex", "opencode", "hermes", "pi", "grok", "devin", "deepseek",
        ] {
            install_mcp(&env, id, &transport).unwrap();
        }
        let statuses = list_agents(&env);
        for id in [
            "claude", "codex", "opencode", "hermes", "pi", "grok", "devin", "deepseek",
        ] {
            assert!(
                statuses.iter().find(|s| s.id == id).unwrap().mcp_installed,
                "{id} should report mcp_installed"
            );
        }

        let codex_text = std::fs::read_to_string(dir.path().join(".codex/config.toml")).unwrap();
        assert!(codex_text.contains("[mcp_servers.other]"));
        assert!(codex_text.contains("[mcp_servers.aevra-desktop]"));

        let hermes_text = std::fs::read_to_string(dir.path().join(".hermes/config.yaml")).unwrap();
        assert!(hermes_text.contains("  other:\n    command: x"));
        assert!(hermes_text.contains("  aevra-desktop:"));

        for id in [
            "claude", "codex", "opencode", "hermes", "pi", "grok", "devin", "deepseek",
        ] {
            uninstall_mcp(&env, id).unwrap();
        }
        let codex_after = std::fs::read_to_string(dir.path().join(".codex/config.toml")).unwrap();
        assert!(codex_after.contains("[mcp_servers.other]"));
        assert!(!codex_after.contains("aevra-desktop"));

        let hermes_after = std::fs::read_to_string(dir.path().join(".hermes/config.yaml")).unwrap();
        assert!(hermes_after.contains("other:"));
        assert!(!hermes_after.contains("aevra-desktop"));
    }

    #[test]
    fn canonical_skill_persists_until_all_agent_symlinks_are_uninstalled() {
        let dir = tempfile::tempdir().unwrap();
        let env = test_env(dir.path());
        install_skill(&env, "claude").unwrap();
        install_skill(&env, "codex").unwrap();

        let canonical = canonical_skill_dir(dir.path());
        assert!(canonical.join("SKILL.md").is_file());
        assert!(dir
            .path()
            .join(".claude/skills/aevra-desktop/SKILL.md")
            .is_file());
        assert!(dir
            .path()
            .join(".codex/skills/aevra-desktop/SKILL.md")
            .is_file());

        // Uninstall Claude only: canonical skill must remain because Codex still links to it.
        let removed_canonical_first = uninstall_skill(&env, "claude").unwrap();
        assert!(!removed_canonical_first);
        assert!(canonical.join("SKILL.md").is_file());
        assert!(!dir.path().join(".claude/skills/aevra-desktop").exists());
        assert!(dir
            .path()
            .join(".codex/skills/aevra-desktop/SKILL.md")
            .is_file());

        // Uninstall Codex (last agent): canonical skill must now be deleted too.
        let removed_canonical_last = uninstall_skill(&env, "codex").unwrap();
        assert!(removed_canonical_last);
        assert!(!canonical.exists());
    }

    #[test]
    fn conflict_directory_is_never_overwritten_or_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let env = test_env(dir.path());
        let conflict = dir.path().join(".pi/agent/skills/aevra-desktop");
        std::fs::create_dir_all(&conflict).unwrap();
        std::fs::write(conflict.join("custom.txt"), "keep").unwrap();

        assert!(install_skill(&env, "pi").is_err());
        assert!(uninstall_skill(&env, "pi").is_err());
        assert_eq!(
            std::fs::read_to_string(conflict.join("custom.txt")).unwrap(),
            "keep"
        );
    }

    #[test]
    fn batch_targets_detected_agents_only() {
        let dir = tempfile::tempdir().unwrap();
        let mut env = test_env(dir.path());
        let bin_dir = dir.path().join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let exe_name = if env.is_windows { "pi.exe" } else { "pi" };
        std::fs::write(bin_dir.join(exe_name), "stub").unwrap();
        env.path_dirs.push(bin_dir);
        std::fs::create_dir_all(dir.path().join(".claude")).unwrap();

        let mcp_res = install_mcp_batch(
            &env,
            true,
            &AgentTransport::Stdio {
                exe: PathBuf::from("aevra-desktop"),
            },
        );
        assert_eq!(mcp_res.succeeded, vec!["claude", "pi"]);
        assert!(mcp_res.failed.is_empty());

        let skill_res = install_skill_batch(&env, true);
        assert_eq!(skill_res.succeeded, vec!["claude", "pi"]);
        assert!(canonical_skill_dir(dir.path()).join("SKILL.md").is_file());

        let skill_off = uninstall_skill_batch(&env);
        assert_eq!(skill_off.succeeded, vec!["claude", "pi"]);
        assert!(!canonical_skill_dir(dir.path()).exists());
    }

    #[test]
    fn toml_install_replaces_preexisting_unmarked_table_without_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let env = test_env(dir.path());
        std::fs::create_dir_all(dir.path().join(".codex")).unwrap();
        let cfg = dir.path().join(".codex").join("config.toml");
        std::fs::write(
            &cfg,
            "model = \"gpt-5\"\n\n[mcp_servers.aevra-desktop]\ncommand = \"old-bin\"\nargs = [\"mcp\"]\n\n[mcp_servers.other]\ncommand = \"x\"\n",
        )
        .unwrap();

        install_mcp(
            &env,
            "codex",
            &AgentTransport::Stdio {
                exe: PathBuf::from("/new/aevra-desktop"),
            },
        )
        .unwrap();
        let updated = std::fs::read_to_string(&cfg).unwrap();
        assert_eq!(updated.matches("[mcp_servers.aevra-desktop]").count(), 1);
        assert!(updated.contains("\"/new/aevra-desktop\""));
        assert!(!updated.contains("old-bin"));
        assert!(updated.contains("[mcp_servers.other]"));
    }
}
