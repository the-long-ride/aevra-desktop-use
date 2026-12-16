//! The `desktop_*` MCP tools, ported from aevra's Worker dispatch, behind the
//! allowlist gate.

pub mod apps;
mod embedded_runner;
pub use embedded_runner::code_mode_child;
mod code_mode;
pub mod handlers;
pub mod http;
pub mod leases;
pub mod rmcp_server;
pub mod session;
pub mod tools;

pub use handlers::{Output, Platform, Server};
pub use http::{serve_http, HttpError, UNAUTHORIZED_MESSAGE};
pub use rmcp::model::CallToolResult;
pub use rmcp_server::{serve_stdio, Connection};
