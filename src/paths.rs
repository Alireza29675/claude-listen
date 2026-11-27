//! Where claude-listen keeps its per-session files.
//!
//! ```text
//! ~/.claude-listen/
//! ├── plugin/<version>/        the Claude Code plugin, written by the launcher
//! └── sessions/<id>/           one folder per running session (0700)
//!     ├── state.json           port, key generation, expiry (no secrets)
//!     └── control.sock         the plugin's way to ask for a copy (0600)
//! ```

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub const STATE_FILE: &str = "state.json";
pub const SOCKET_FILE: &str = "control.sock";

/// Length of a session id: 8 random bytes as hex.
pub const SESSION_ID_LEN: usize = 16;

pub fn root() -> io::Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
    Ok(PathBuf::from(home).join(".claude-listen"))
}

pub fn sessions_dir() -> io::Result<PathBuf> {
    Ok(root()?.join("sessions"))
}

pub fn plugin_dir(version: &str) -> io::Result<PathBuf> {
    Ok(root()?.join("plugin").join(version))
}

pub fn is_session_id(id: &str) -> bool {
    id.len() == SESSION_ID_LEN && id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// Accepts a session folder only when it sits directly inside
/// `~/.claude-listen/sessions/` and is named like a session id. The server
/// deletes this folder on exit, so it must never point anywhere else.
pub fn checked_session_dir(raw: &str) -> io::Result<PathBuf> {
    let dir = PathBuf::from(raw);
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "not a claude-listen session folder");
    let name = dir.file_name().and_then(|name| name.to_str()).ok_or_else(invalid)?;
    if !is_session_id(name) || dir.parent() != Some(sessions_dir()?.as_path()) {
        return Err(invalid());
    }
    Ok(dir)
}

/// Creates a folder (and its parents) that only the owner can open.
pub fn create_private_dir(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

/// Writes a file only the owner can read, replacing it atomically.
pub fn write_private_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(contents)?;
        file.sync_all()?;
    }
    fs::rename(&tmp, path)
}
