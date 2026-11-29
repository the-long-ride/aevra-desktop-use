//! Standalone headless CLI core (`aevra-desktop-cli`), zero GUI dependencies required.

use std::process::ExitCode;

fn main() -> ExitCode {
    desktop_app::exec::run_main("aevra-desktop-cli", false)
}
