//! The channel server Claude Code starts next to the session.
//!
//! It listens on `127.0.0.1`, checks the key, cleans what arrives and pushes
//! it into the session as a channel notification over MCP.

pub mod control;
pub mod http;
pub mod key;
pub mod limits;
pub mod mcp;
pub mod reply;
pub mod request;
mod state;
#[cfg(test)]
mod tests;

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Map, Value};
use subtle::ConstantTimeEq;
use tokio::net::{TcpListener, UnixListener};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use zeroize::Zeroizing;

use crate::clipboard::{self, Clipboard};
use crate::paths;
use key::Keys;
use limits::Limits;
use reply::Replies;
use request::Params;

/// Argument the launcher's MCP config uses to start this role.
pub const ROLE: &str = "--listen-internal-serve";

const ROTATION_CHECK: Duration = Duration::from_secs(5);
/// How long the copied URL may stay on the clipboard.
pub const CLIPBOARD_LIFETIME: Duration = Duration::from_secs(180);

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

#[derive(Debug, PartialEq)]
pub struct AlreadyRegistered;

#[derive(Debug, PartialEq)]
pub enum CopyError {
    NotRegistered,
    Denied,
    Clipboard,
}

pub struct App {
    pub config: Config,
    pub port: u16,
    keys: Mutex<Keys>,
    limits: Mutex<Limits>,
    outgoing: mpsc::UnboundedSender<Value>,
    is_connected: AtomicBool,
    clipboard: Arc<dyn Clipboard>,
    /// The plugin's registration proof, set once.
    registration: Mutex<Option<Zeroizing<String>>>,
    /// What we last put on the clipboard: its change count and text.
    copied: Mutex<Option<(i64, Zeroizing<String>)>>,
    replies: Mutex<Replies>,
    http_client: reqwest::Client,
}

impl App {
    pub fn new(config: Config, port: u16, keys: Keys, outgoing: mpsc::UnboundedSender<Value>) -> Self {
        Self::with_clipboard(config, port, keys, outgoing, clipboard::system())
    }

    pub fn with_clipboard(
        config: Config,
        port: u16,
        keys: Keys,
        outgoing: mpsc::UnboundedSender<Value>,
        clipboard: Arc<dyn Clipboard>,
    ) -> Self {
        Self {
            config,
            port,
            keys: Mutex::new(keys),
            limits: Mutex::new(Limits::default()),
            outgoing,
            is_connected: AtomicBool::new(false),
            clipboard,
            registration: Mutex::new(None),
            copied: Mutex::new(None),
            replies: Mutex::new(Replies::default()),
            http_client: reply::client(),
        }
    }

    pub fn keys(&self) -> MutexGuard<'_, Keys> {
        lock(&self.keys)
    }

    pub fn limits(&self) -> MutexGuard<'_, Limits> {
        lock(&self.limits)
    }

    pub fn replies(&self) -> MutexGuard<'_, Replies> {
        lock(&self.replies)
    }

    pub fn http_client(&self) -> &reqwest::Client {
        &self.http_client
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
            self.replies().add(id.clone(), reply_to, Instant::now());
        }
        for (name, value) in params.labels {
            meta.insert(name, value.into());
        }
        self.send(mcp::channel_notification(content, meta));
        Some(id)
    }

    /// Only the first registration counts. The plugin registers at session
    /// start, before Claude can run anything.
    pub fn register_plugin(&self, proof: &str) -> Result<(), AlreadyRegistered> {
        let mut registration = lock(&self.registration);
        if registration.is_some() {
            return Err(AlreadyRegistered);
        }
        *registration = Some(Zeroizing::new(proof.to_owned()));
        Ok(())
    }

    /// Copies the URL for the registered plugin. Returns the key's time left.
    pub fn copy_url(&self, proof: &str, now: SystemTime) -> Result<Option<Duration>, CopyError> {
        match &*lock(&self.registration) {
            None => return Err(CopyError::NotRegistered),
            Some(registered) if !bool::from(registered.as_bytes().ct_eq(proof.as_bytes())) => {
                return Err(CopyError::Denied);
            }
            Some(_) => {}
        }
        self.rotate_if_expired(now);
        let (url, left) = {
            let keys = self.keys();
            let url = Zeroizing::new(format!("http://127.0.0.1:{}/?key={}", self.port, keys.current()));
            (url, keys.remaining(now))
        };
        let change = self.clipboard.write_concealed(&url).map_err(|_| CopyError::Clipboard)?;
        self.clear_clipboard_later(change, url.clone());
        *lock(&self.copied) = Some((change, url));
        Ok(left)
    }

    fn clear_clipboard_later(&self, change: i64, url: Zeroizing<String>) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let clipboard = self.clipboard.clone();
        runtime.spawn(async move {
            tokio::time::sleep(CLIPBOARD_LIFETIME).await;
            clipboard.clear_if_ours(change, &url);
        });
    }

    /// Clears our URL from the clipboard if it is still there.
    fn clear_clipboard_now(&self) {
        if let Some((change, url)) = lock(&self.copied).take() {
            self.clipboard.clear_if_ours(change, &url);
        }
    }

    pub fn write_state(&self) -> io::Result<()> {
        let keys = self.keys();
        state::write(&self.config.dir, self.port, keys.generation(), keys.expires_at())
    }

    /// Rotates an expired key, forgets pending reply addresses, drops the old
    /// URL from the clipboard and tells the plugin through `state.json`.
    pub fn rotate_if_expired(&self, now: SystemTime) -> bool {
        let rotated = self.keys().rotate_if_expired(now);
        if rotated {
            self.replies().clear();
            self.clear_clipboard_now();
            let _ = self.write_state();
        }
        rotated
    }

    fn shutdown(&self) {
        self.clear_clipboard_now();
        let _ = std::fs::remove_dir_all(&self.config.dir);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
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
    let socket_path = config.dir.join(paths::SOCKET_FILE);
    let _ = std::fs::remove_file(&socket_path);
    let control = UnixListener::bind(&socket_path)?;
    std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(0o600))?;

    let keys = Keys::new(config.ttl, SystemTime::now());
    let (outgoing, outgoing_rx) = mpsc::unbounded_channel();
    let app = Arc::new(App::new(config, port, keys, outgoing));
    app.write_state()?;

    tokio::spawn(http::serve(app.clone(), listener));
    tokio::spawn(control::serve(app.clone(), control));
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
