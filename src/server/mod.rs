//! The channel server Claude Code starts next to the session.
//!
//! It listens on `127.0.0.1`, checks the key, cleans what arrives and pushes
//! it into the session as a channel notification over MCP.

pub mod http;
pub mod key;
pub mod limits;
pub mod mcp;
pub mod request;
mod state;
#[cfg(test)]
mod tests;

use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use serde_json::{Map, Value};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;

use crate::paths;
use key::Keys;
use limits::Limits;
use request::Params;

/// Argument the launcher's MCP config uses to start this role.
pub const ROLE: &str = "--listen-internal-serve";

const ROTATION_CHECK: Duration = Duration::from_secs(5);

pub struct Config {
    pub dir: PathBuf,
    pub ttl: Option<Duration>,
    pub port: u16,
    pub max_body: usize,
}

impl Config {
    /// The launcher passes these through the MCP server's environment. None of
    /// them is secret: the key is made here, after start.
    pub fn from_env() -> Result<Self, String> {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        let dir = var("CLAUDE_LISTEN_DIR").ok_or("CLAUDE_LISTEN_DIR is not set")?;
        let dir = paths::checked_session_dir(&dir).map_err(|e| e.to_string())?;
        let number = |name: &str, default: u64| match var(name) {
            Some(v) => v.parse::<u64>().map_err(|_| format!("{name} must be a number")),
            None => Ok(default),
        };
        let ttl = number("CLAUDE_LISTEN_TTL", 2 * 3600)?;
        let port = u16::try_from(number("CLAUDE_LISTEN_PORT", 0)?).map_err(|_| "CLAUDE_LISTEN_PORT is too large")?;
        let max_body = usize::try_from(number("CLAUDE_LISTEN_MAX_BODY", 64 * 1024)?).map_err(|_| "bad body size")?;
        Ok(Self {
            dir,
            ttl: (ttl > 0).then(|| Duration::from_secs(ttl)),
            port,
            max_body,
        })
    }
}

pub struct App {
    pub config: Config,
    pub port: u16,
    keys: Mutex<Keys>,
    limits: Mutex<Limits>,
    outgoing: mpsc::UnboundedSender<Value>,
    is_connected: AtomicBool,
}

impl App {
    pub fn new(config: Config, port: u16, keys: Keys, outgoing: mpsc::UnboundedSender<Value>) -> Self {
        Self {
            config,
            port,
            keys: Mutex::new(keys),
            limits: Mutex::new(Limits::default()),
            outgoing,
            is_connected: AtomicBool::new(false),
        }
    }

    pub fn keys(&self) -> MutexGuard<'_, Keys> {
        self.keys.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn limits(&self) -> MutexGuard<'_, Limits> {
        self.limits.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn send(&self, message: Value) {
        let _ = self.outgoing.send(message);
    }

    pub fn mark_connected(&self) {
        self.is_connected.store(true, Ordering::SeqCst);
    }

    /// Pushes a message into the session. Returns its id, or `None` while
    /// Claude Code hasn't finished connecting.
    pub fn deliver(&self, content: String, params: Params) -> Option<String> {
        if !self.is_connected.load(Ordering::SeqCst) {
            return None;
        }
        let id = format!("m_{}", key::random_hex(4));
        let mut meta = Map::new();
        if let Some(from) = params.from {
            meta.insert("from".into(), from.into());
        }
        meta.insert("message_id".into(), id.clone().into());
        if let Some(reply_to) = params.reply_to {
            meta.insert("reply_to".into(), reply_to.as_str().into());
        }
        for (name, value) in params.labels {
            meta.insert(name, value.into());
        }
        self.send(mcp::channel_notification(content, meta));
        Some(id)
    }

    pub fn write_state(&self) -> io::Result<()> {
        let keys = self.keys();
        state::write(&self.config.dir, self.port, keys.generation(), keys.expires_at())
    }

    /// Rotates an expired key and tells the plugin through `state.json`.
    pub fn rotate_if_expired(&self, now: SystemTime) -> bool {
        let rotated = self.keys().rotate_if_expired(now);
        if rotated {
            let _ = self.write_state();
        }
        rotated
    }

    fn shutdown(&self) {
        let _ = std::fs::remove_dir_all(&self.config.dir);
    }
}

pub fn main() -> ExitCode {
    let config = match Config::from_env() {
        Ok(config) => config,
        Err(e) => {
            eprintln!("claude-listen: {e}");
            return ExitCode::FAILURE;
        }
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build();
    let result = match runtime {
        Ok(runtime) => runtime.block_on(run(config)),
        Err(e) => Err(e),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("claude-listen: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn run(config: Config) -> io::Result<()> {
    paths::create_private_dir(&config.dir)?;
    let listener = TcpListener::bind(("127.0.0.1", config.port)).await?;
    let port = listener.local_addr()?.port();
    let keys = Keys::new(config.ttl, SystemTime::now());
    let (outgoing, outgoing_rx) = mpsc::unbounded_channel();
    let app = Arc::new(App::new(config, port, keys, outgoing));
    app.write_state()?;

    tokio::spawn(http::serve(app.clone(), listener));
    if app.config.ttl.is_some() {
        tokio::spawn(rotate_on_expiry(app.clone()));
    }

    tokio::select! {
        () = mcp::run(app.clone(), outgoing_rx) => {}
        () = stop_signal() => {}
    }
    app.shutdown();
    Ok(())
}

async fn rotate_on_expiry(app: Arc<App>) {
    let mut tick = tokio::time::interval(ROTATION_CHECK);
    loop {
        tick.tick().await;
        app.rotate_if_expired(SystemTime::now());
    }
}

async fn stop_signal() {
    let (Ok(mut term), Ok(mut int), Ok(mut hup)) = (
        signal(SignalKind::terminate()),
        signal(SignalKind::interrupt()),
        signal(SignalKind::hangup()),
    ) else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = term.recv() => {}
        _ = int.recv() => {}
        _ = hup.recv() => {}
    }
}
