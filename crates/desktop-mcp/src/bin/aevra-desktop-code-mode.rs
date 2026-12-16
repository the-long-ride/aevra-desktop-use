//! Cargo integration tests use this entry instead of launching a libtest executable.
fn main() -> std::process::ExitCode {
    desktop_mcp::code_mode_child().unwrap_or(std::process::ExitCode::FAILURE)
}
