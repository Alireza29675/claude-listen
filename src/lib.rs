//! claude-listen gives a Claude Code session a private webhook URL.
//!
//! One binary plays three roles: the launcher you run, the channel server
//! Claude Code starts next to itself, and a small helper the plugin uses to
//! ask the server to copy the URL.

pub mod cli;
pub mod clipboard;
pub mod helper;
pub mod launcher;
pub mod paths;
pub mod server;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
