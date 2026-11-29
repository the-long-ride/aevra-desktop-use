use super::*;
use crate::agents::{self, AgentEnv, AgentTransport};

enum AgentAction {
    InstallMcp(String),
    UninstallMcp(String),
    InstallSkill(String),
    UninstallSkill(String),
    BatchInstallMcp,
    BatchUninstallMcp,
    BatchInstallSkill,
    BatchUninstallSkill,
    Refresh,
}

impl GuiApp {
    pub(super) fn draw_agents_section(&mut self, ui: &mut egui::Ui) {
        let p = theme::colors(ui);
        let mut action: Option<AgentAction> = None;

        theme::group(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            theme::group_title(ui, "AI coding agents (MCP & Skill)");
            ui.label(
                "Quickly register the aevra-desktop MCP server and link the canonical skill (~/.agents/skill/aevra-desktop) into detected AI coding agents.",
            );
            let detected_count = self.agent_statuses.iter().filter(|a| a.detected).count();
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "{detected_count} detected / {} supported",
                        self.agent_statuses.len()
                    ))
                    .strong(),
                );
                if ui.button("Refresh").clicked() {
                    action = Some(AgentAction::Refresh);
                }
                ui.checkbox(&mut self.show_all_agents, "Show undetected");
                let http_ok = self.config.http.enabled;
                if !http_ok {
                    self.agent_use_http = false;
                }
                ui.add_enabled(
                    http_ok,
                    egui::Checkbox::new(&mut self.agent_use_http, "Use HTTP transport"),
                )
                .on_hover_text("Default is stdio (recommended). Enable HTTP server below to register HTTP.");
            });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.strong("Batch MCP:");
                if ui
                    .add_enabled(detected_count > 0, egui::Button::new("Install MCP (all detected)"))
                    .clicked()
                {
                    action = Some(AgentAction::BatchInstallMcp);
                }
                if ui.button("Uninstall MCP (all)").clicked() {
                    action = Some(AgentAction::BatchUninstallMcp);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.strong("Batch Skill:");
                if ui
                    .add_enabled(
                        detected_count > 0,
                        egui::Button::new("Install Skill (all detected)"),
                    )
                    .clicked()
                {
                    action = Some(AgentAction::BatchInstallSkill);
                }
                if ui.button("Uninstall Skill (all)").clicked() {
                    action = Some(AgentAction::BatchUninstallSkill);
                }
            });

            ui.add_space(8.0);
            let rows: Vec<_> = self
                .agent_statuses
                .iter()
                .filter(|a| {
                    self.show_all_agents || a.detected || a.mcp_installed || a.skill_installed
                })
                .cloned()
                .collect();

            if rows.is_empty() {
                ui.label(
                    egui::RichText::new(
                        "No AI coding agents detected automatically. Check 'Show undetected' to install manually.",
                    )
                    .small()
                    .color(p.muted),
                );
            } else {
                for row in &rows {
                    ui.push_id(row.id, |ui| {
                        egui::Frame::new()
                            .fill(if row.mcp_installed || row.skill_installed {
                                p.soft
                            } else {
                                p.canvas
                            })
                            .stroke(egui::Stroke::new(1.0, p.line))
                            .corner_radius(4)
                            .inner_margin(egui::Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    ui.strong(row.name);
                                    if row.detected {
                                        theme::badge(ui, "Detected", p.success);
                                    } else {
                                        theme::badge(ui, "Not found", p.muted);
                                    }
                                    if row.mcp_installed {
                                        theme::badge(ui, "MCP", p.accent);
                                    }
                                    if row.skill_installed {
                                        theme::badge(ui, "Skill", p.accent);
                                    } else if row.skill_conflict {
                                        theme::badge(ui, "Skill conflict", p.danger);
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let skill_btn = if row.skill_installed {
                                                "Uninstall Skill"
                                            } else {
                                                "Install Skill"
                                            };
                                            if ui
                                                .button(skill_btn)
                                                .on_hover_text(format!(
                                                    "Skill link dir: {}",
                                                    row.skills_dir.display()
                                                ))
                                                .clicked()
                                            {
                                                action = Some(if row.skill_installed {
                                                    AgentAction::UninstallSkill(row.id.to_string())
                                                } else {
                                                    AgentAction::InstallSkill(row.id.to_string())
                                                });
                                            }
                                            let mcp_btn = if row.mcp_installed {
                                                "Uninstall MCP"
                                            } else {
                                                "Install MCP"
                                            };
                                            if ui
                                                .button(mcp_btn)
                                                .on_hover_text(format!(
                                                    "Config: {}",
                                                    row.config_path.display()
                                                ))
                                                .clicked()
                                            {
                                                action = Some(if row.mcp_installed {
                                                    AgentAction::UninstallMcp(row.id.to_string())
                                                } else {
                                                    AgentAction::InstallMcp(row.id.to_string())
                                                });
                                            }
                                        },
                                    );
                                });
                            });
                    });
                }
            }
        });

        if let Some(act) = action {
            self.run_agent_action(act);
        }
    }

    fn current_agent_transport(&self) -> AgentTransport {
        if self.agent_use_http && self.config.http.enabled {
            AgentTransport::Http {
                port: self.services.http.effective_port(self.config.http.port),
                token: self.config.http.token.clone(),
            }
        } else {
            AgentTransport::Stdio {
                exe: self.services.exe.clone(),
            }
        }
    }

    fn run_agent_action(&mut self, action: AgentAction) {
        let env = AgentEnv::native();
        let transport = self.current_agent_transport();
        match action {
            AgentAction::Refresh => {
                self.status = "Refreshed AI coding agents.".to_string();
            }
            AgentAction::InstallMcp(id) => match agents::install_mcp(&env, &id, &transport) {
                Ok(()) => self.status = format!("Installed MCP config for {id}."),
                Err(e) => self.status = format!("Failed to install MCP for {id}: {e}"),
            },
            AgentAction::UninstallMcp(id) => match agents::uninstall_mcp(&env, &id) {
                Ok(()) => self.status = format!("Uninstalled MCP config for {id}."),
                Err(e) => self.status = format!("Failed to uninstall MCP for {id}: {e}"),
            },
            AgentAction::InstallSkill(id) => match agents::install_skill(&env, &id) {
                Ok(()) => self.status = format!("Installed skill link for {id}."),
                Err(e) => self.status = format!("Failed to install skill for {id}: {e}"),
            },
            AgentAction::UninstallSkill(id) => match agents::uninstall_skill(&env, &id) {
                Ok(true) => {
                    self.status = format!(
                        "Uninstalled skill for {id} and removed ~/.agents/skill/aevra-desktop."
                    );
                }
                Ok(false) => self.status = format!("Uninstalled skill link for {id}."),
                Err(e) => self.status = format!("Failed to uninstall skill for {id}: {e}"),
            },
            AgentAction::BatchInstallMcp => {
                let res = agents::install_mcp_batch(&env, true, &transport);
                self.status = format_batch_status("Installed MCP", &res);
            }
            AgentAction::BatchUninstallMcp => {
                let res = agents::uninstall_mcp_batch(&env);
                self.status = format_batch_status("Uninstalled MCP", &res);
            }
            AgentAction::BatchInstallSkill => {
                let res = agents::install_skill_batch(&env, true);
                self.status = format_batch_status("Installed Skill", &res);
            }
            AgentAction::BatchUninstallSkill => {
                let res = agents::uninstall_skill_batch(&env);
                self.status = format_batch_status("Uninstalled Skill", &res);
            }
        }
        self.agent_statuses = agents::list_agents(&env);
    }
}

fn format_batch_status(verb: &str, out: &agents::BatchOutcome) -> String {
    if out.failed.is_empty() {
        format!("{verb} for {} agent(s).", out.succeeded.len())
    } else {
        let errs: Vec<String> = out
            .failed
            .iter()
            .map(|(id, err)| format!("{id}: {err}"))
            .collect();
        format!(
            "{verb} for {} agent(s); {} failed ({})",
            out.succeeded.len(),
            out.failed.len(),
            errs.join("; ")
        )
    }
}
