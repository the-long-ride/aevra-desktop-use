//! The only host API available to generated programs. Never call the general
//! dispatcher here: it returns window metadata and can initiate side effects.
use super::*;
use desktop_policy::Config;

pub(super) struct Broker<'a> {
    server: &'a Server,
    owner: &'a str,
    config: Arc<Config>,
    session: crate::session::CodeModeSnapshot,
    count: Option<usize>,
}

impl<'a> Broker<'a> {
    pub(super) fn new(server: &'a Server, owner: &'a str) -> Self {
        Self {
            server,
            owner,
            config: server.config(),
            session: server.session.code_mode_snapshot(owner),
            count: None,
        }
    }

    pub(super) fn runner(&self) -> Option<&std::path::Path> {
        self.server.code_mode_exe.as_deref()
    }

    pub(super) fn check(&self) -> Result<(), DesktopError> {
        if !self.config.code_mode_enabled
            || !Arc::ptr_eq(&self.config, &self.server.config())
            || self.session != self.server.session.code_mode_snapshot(self.owner)
        {
            return Err(unavailable());
        }
        Ok(())
    }

    pub(super) async fn observe(
        &mut self,
        method: &str,
        args: Value,
    ) -> Result<Value, DesktopError> {
        self.check()?;
        if !args.as_object().is_some_and(|object| object.is_empty()) {
            return Err(invalid_program());
        }
        let result = match method {
            "desktop_status" => json!({ "connected": self.session.connected }),
            "desktop_capabilities" => json!({
                "platform": crate::handlers::Platform::name(),
                "foregroundInputSupported": self.server.platform.foreground_input,
                "captureSupported": self.server.platform.capture,
                "windowCountSupported": self.session.can_count
            }),
            "desktop_window_count" => {
                // Even a cached scan requires an authorized client and live session.
                let (backend, epoch) = self.server.session.require_code_mode(self.owner)?;
                if epoch != self.session.epoch {
                    return Err(unavailable());
                }
                let count = match self.count {
                    Some(value) => value,
                    None => {
                        let n = tokio::time::timeout(
                            WINDOW_SCAN_TIMEOUT,
                            count_windows(self.server, &backend, epoch, &self.config),
                        )
                        .await
                        .map_err(|_| window_scan_unavailable())??;
                        self.count = Some(n);
                        n
                    }
                };
                json!({ "count": count })
            }
            _ => return Err(invalid_program()),
        };
        self.check()?;
        Ok(result)
    }
}
