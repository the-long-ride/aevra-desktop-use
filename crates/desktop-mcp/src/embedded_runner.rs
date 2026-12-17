//! Both application entry points share this same one-shot child.
//! The guest is compiled from the pinned runner checkout before building Desktop;
//! neither the executable path nor the guest is supplied through MCP.
use crate::code_mode::protocol::CHILD_ARG;
use std::process::ExitCode;

pub fn code_mode_child() -> Option<ExitCode> {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next()?.as_os_str() != CHILD_ARG || arguments.next().is_some() {
        return None;
    }
    Some(if aevra_code_mode::execute_embedded().is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
