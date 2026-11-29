//! aevra-desktop application logic: installed-app discovery, allowlist hot
//! reload, the tray, the window and the command line.

pub mod agents;
#[cfg(feature = "gui")]
mod branding;
pub mod cli;
pub mod cli_http;
pub mod controller;
pub mod doctor;
pub mod exec;
#[cfg(feature = "gui")]
pub mod gui;
pub mod mcp_stdio;
pub mod scan;
pub mod single_instance;
#[cfg(feature = "gui")]
pub mod tray;
#[cfg(feature = "gui")]
pub mod ui;
pub mod watch;
