use std::process::ExitCode;

fn main() -> ExitCode {
    desktop_app::exec::run_main("aevra-desktop", cfg!(feature = "gui"))
}
