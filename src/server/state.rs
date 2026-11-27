//! `state.json`: what the plugin needs to show notices. Nothing secret.

use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::paths;

#[derive(Serialize)]
struct State {
    version: u32,
    pid: u32,
    port: u16,
    generation: u64,
    /// Unix seconds, or null when the key never expires.
    expires_at: Option<u64>,
}

pub fn write(dir: &Path, port: u16, generation: u64, expires_at: Option<SystemTime>) -> io::Result<()> {
    let state = State {
        version: 1,
        pid: std::process::id(),
        port,
        generation,
        expires_at: expires_at.map(|at| at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()),
    };
    let json = serde_json::to_vec_pretty(&state).map_err(io::Error::other)?;
    paths::write_private_file(&dir.join(paths::STATE_FILE), &json)
}
