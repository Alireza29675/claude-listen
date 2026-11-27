//! The command you run: `claude-listen <any claude args>`.
//!
//! It prepares a session folder and the plugin, then replaces itself with
//! `claude`, adding the channel server and the plugin for this session only.

use std::ffi::OsString;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use crate::cli::{self, Options};
use crate::server::{self, key, mcp};
use crate::{VERSION, paths};

const PLUGIN_FILES: &[(&str, &str)] = &[
    (
        ".claude-plugin/plugin.json",
        include_str!("../plugin/.claude-plugin/plugin.json"),
    ),
    ("commands/copy-url.md", include_str!("../plugin/commands/copy-url.md")),
    ("hooks/hooks.json", include_str!("../plugin/hooks/hooks.json")),
    ("hooks/register.ts", include_str!("../plugin/hooks/register.ts")),
];

/// Claude Code subcommands, which run without a session.
const SUBCOMMANDS: &[&str] = &[
    "agents",
    "attach",
    "auth",
    "auto-mode",
    "doctor",
    "gateway",
    "import",
    "install",
    "logs",
    "mcp",
    "plugin",
    "plugins",
    "purge",
    "respawn",
    "rm",
    "setup-token",
    "stop",
    "kill",
    "ultrareview",
    "update",
    "upgrade",
];

/// A session folder that never got a server is cleaned up after this long.
const ABANDONED_AFTER: Duration = Duration::from_secs(600);

const HELP: &str = "\
claude-listen – start Claude Code with a private webhook URL

usage: claude-listen [claude options...]

In the session, run /claude-listen:copy-url to copy the URL, then POST to it.

options (everything else goes to claude):
  --listen-ttl <duration>   how long a key lives before it rotates (default 2h, 0 = never)
  --listen-port <port>      use a fixed port instead of a random one
  --listen-max-body <size>  largest message accepted (default 64KB, up to 4MB)
  --listen-help             show this help
  --listen-version          show the version
";

pub fn main(args: Vec<String>) -> ExitCode {
    let split = match cli::split(args) {
        Ok(split) => split,
        Err(e) => return fail(&e, 2),
    };
    if split.options.help {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if split.options.version {
        println!("claude-listen {VERSION}");
        return ExitCode::SUCCESS;
    }
    let claude = match find_claude() {
        Some(claude) => claude,
        None => return fail("couldn't find `claude` on your PATH", 127),
    };

    match passthrough(&split.claude_args) {
        Some(Passthrough::Print) => {
            eprintln!("claude-listen: channels don't work with -p, so this runs plain claude.");
            return exec(Command::new(claude).args(&split.claude_args));
        }
        Some(Passthrough::Plain) => return exec(Command::new(claude).args(&split.claude_args)),
        None => {}
    }

    if let Some(why) = unattended(&split.claude_args) {
        if !split.options.allow_unattended {
            return fail(
                &format!(
                    "permission prompts are off ({why}).\n  \
                     Anyone with the webhook URL could then run commands with nobody watching.\n  \
                     Start without it, or add --listen-allow-unattended if you really mean it."
                ),
                1,
            );
        }
        eprintln!(
            "claude-listen: permission prompts are off. Anyone with the webhook URL can run commands unattended."
        );
    }

    let session = match prepare() {
        Ok(session) => session,
        Err(e) => return fail(&format!("couldn't prepare the session: {e}"), 1),
    };
    let mut command = Command::new(claude);
    command
        .args(claude_args(&split.claude_args, &session, &split.options))
        .env("CLAUDE_LISTEN_DIR", &session.dir)
        .env("CLAUDE_LISTEN_BIN", &session.exe);
    eprintln!("claude-listen: starting. Run /claude-listen:copy-url in the session to copy the webhook URL.");
    exec(&mut command)
}

fn fail(message: &str, code: u8) -> ExitCode {
    eprintln!("claude-listen: {message}");
    ExitCode::from(code)
}

fn exec(command: &mut Command) -> ExitCode {
    let error = command.exec();
    fail(&format!("couldn't start claude: {error}"), 126)
}

#[derive(Debug, PartialEq)]
enum Passthrough {
    /// A subcommand, `--help` or `--version`: no session to listen in.
    Plain,
    /// `-p`: channels only work in interactive sessions.
    Print,
}

/// The arguments before `--`, which are the only ones claude parses as options.
fn options_part(args: &[String]) -> &[String] {
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    &args[..end]
}

fn passthrough(args: &[String]) -> Option<Passthrough> {
    let head = options_part(args);
    if head.first().is_some_and(|first| SUBCOMMANDS.contains(&first.as_str())) {
        return Some(Passthrough::Plain);
    }
    if head
        .iter()
        .any(|a| matches!(a.as_str(), "-h" | "--help" | "-v" | "--version"))
    {
        return Some(Passthrough::Plain);
    }
    if head.iter().any(|a| a == "-p" || a == "--print") {
        return Some(Passthrough::Print);
    }
    None
}

/// Says why permission prompts would be off, if they would be.
fn unattended(args: &[String]) -> Option<String> {
    let head = options_part(args);
    for (i, arg) in head.iter().enumerate() {
        let bypass_mode = (arg == "--permission-mode" && head.get(i + 1).is_some_and(|m| m == "bypassPermissions"))
            || arg == "--permission-mode=bypassPermissions";
        if arg == "--dangerously-skip-permissions" || arg == "--allow-dangerously-skip-permissions" || bypass_mode {
            return Some(arg.clone());
        }
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let settings = [
        home.map(|h| h.join(".claude/settings.json")),
        Some(PathBuf::from(".claude/settings.json")),
        Some(PathBuf::from(".claude/settings.local.json")),
    ];
    settings.into_iter().flatten().find_map(|path| {
        let text = fs::read_to_string(&path).ok()?;
        bypass_in_settings(&text).then(|| format!("defaultMode in {}", path.display()))
    })
}

fn bypass_in_settings(text: &str) -> bool {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|settings| {
            settings
                .pointer("/permissions/defaultMode")?
                .as_str()
                .map(|m| m == "bypassPermissions")
        })
        .unwrap_or(false)
}

fn find_claude() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("CLAUDE_LISTEN_CLAUDE").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(path));
    }
    let me = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join("claude"))
        .find(|candidate| {
            let is_executable = fs::metadata(candidate).is_ok_and(|m| {
                use std::os::unix::fs::PermissionsExt;
                m.is_file() && m.permissions().mode() & 0o111 != 0
            });
            is_executable && candidate.canonicalize().ok() != me
        })
}

struct Session {
    dir: PathBuf,
    plugin_dir: PathBuf,
    exe: PathBuf,
}

fn prepare() -> std::io::Result<Session> {
    let exe = std::env::current_exe()?.canonicalize()?;
    let sessions = paths::sessions_dir()?;
    paths::create_private_dir(&paths::root()?)?;
    paths::create_private_dir(&sessions)?;
    remove_stale_sessions(&sessions);

    let dir = sessions.join(key::random_hex(paths::SESSION_ID_LEN / 2));
    paths::create_private_dir(&dir)?;
    let plugin_dir = paths::plugin_dir(VERSION)?;
    write_plugin(&plugin_dir)?;
    Ok(Session { dir, plugin_dir, exe })
}

/// Rewrites only files whose content changed, so running sessions that watch
/// the plugin folder don't reload for nothing.
fn write_plugin(dir: &Path) -> std::io::Result<()> {
    for (relative, contents) in PLUGIN_FILES {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            paths::create_private_dir(parent)?;
        }
        if fs::read(&path).ok().as_deref() != Some(contents.as_bytes()) {
            paths::write_private_file(&path, contents.as_bytes())?;
        }
    }
    Ok(())
}

/// Removes folders of sessions whose server has exited.
fn remove_stale_sessions(sessions: &Path) {
    let Ok(entries) = fs::read_dir(sessions) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let named_like_a_session = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(paths::is_session_id);
        if named_like_a_session && is_stale(&path) {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

fn is_stale(dir: &Path) -> bool {
    match fs::read_to_string(dir.join(paths::STATE_FILE)) {
        Ok(text) => {
            let pid = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|s| s["pid"].as_i64());
            !pid.is_some_and(is_running)
        }
        Err(_) => fs::metadata(dir)
            .and_then(|m| m.modified())
            .is_ok_and(|at| SystemTime::now().duration_since(at).unwrap_or_default() > ABANDONED_AFTER),
    }
}

fn is_running(pid: i64) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // Signal 0 checks for the process without touching it.
    pid > 0
        && (unsafe { libc::kill(pid, 0) } == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM))
}

/// The user's arguments, with ours added before any `--`.
fn claude_args(user: &[String], session: &Session, options: &Options) -> Vec<OsString> {
    let split_at = user.iter().position(|a| a == "--").unwrap_or(user.len());
    let config = mcp_config(session, options).to_string();
    let ours: [OsString; 6] = [
        "--plugin-dir".into(),
        session.plugin_dir.clone().into(),
        "--mcp-config".into(),
        config.into(),
        "--dangerously-load-development-channels".into(),
        format!("server:{}", mcp::SERVER_NAME).into(),
    ];
    let mut args: Vec<OsString> = user[..split_at].iter().map(OsString::from).collect();
    args.extend(ours);
    args.extend(user[split_at..].iter().map(OsString::from));
    args
}

/// Nothing in here is secret: the server makes the key after it starts.
fn mcp_config(session: &Session, options: &Options) -> Value {
    json!({
        "mcpServers": {
            mcp::SERVER_NAME: {
                "type": "stdio",
                "command": session.exe,
                "args": [server::ROLE],
                "env": {
                    "CLAUDE_LISTEN_DIR": session.dir,
                    "CLAUDE_LISTEN_TTL": options.ttl.map_or(0, |ttl| ttl.as_secs()).to_string(),
                    "CLAUDE_LISTEN_PORT": options.port.to_string(),
                    "CLAUDE_LISTEN_MAX_BODY": options.max_body.to_string(),
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn session() -> Session {
        Session {
            dir: PathBuf::from("/home/me/.claude-listen/sessions/0123456789abcdef"),
            plugin_dir: PathBuf::from("/home/me/.claude-listen/plugin/0.1.0"),
            exe: PathBuf::from("/usr/local/bin/claude-listen"),
        }
    }

    #[test]
    fn plain_runs_for_subcommands_help_and_version() {
        assert_eq!(passthrough(&args(&["mcp", "list"])), Some(Passthrough::Plain));
        assert_eq!(passthrough(&args(&["--version"])), Some(Passthrough::Plain));
        assert_eq!(passthrough(&args(&["-h"])), Some(Passthrough::Plain));
        assert_eq!(passthrough(&args(&["-p", "hi"])), Some(Passthrough::Print));
        assert_eq!(passthrough(&args(&["--model", "opus", "fix mcp"])), None);
        assert_eq!(passthrough(&args(&["--", "-p"])), None);
    }

    #[test]
    fn notices_when_permission_prompts_are_off() {
        assert_eq!(
            unattended(&args(&["--dangerously-skip-permissions"])).as_deref(),
            Some("--dangerously-skip-permissions")
        );
        assert!(unattended(&args(&["--permission-mode", "bypassPermissions"])).is_some());
        assert!(unattended(&args(&["--permission-mode=bypassPermissions"])).is_some());
        assert!(unattended(&args(&["--allow-dangerously-skip-permissions"])).is_some());
        assert!(!bypass_in_settings(r#"{"permissions":{"defaultMode":"auto"}}"#));
        assert!(bypass_in_settings(
            r#"{"permissions":{"defaultMode":"bypassPermissions"}}"#
        ));
        assert!(!bypass_in_settings("not json"));
    }

    #[test]
    fn adds_its_flags_before_double_dash() {
        let built = claude_args(
            &args(&["--model", "opus", "--", "a prompt"]),
            &session(),
            &Options::default(),
        );
        let built: Vec<String> = built.into_iter().map(|a| a.into_string().unwrap()).collect();
        assert_eq!(&built[..2], &["--model", "opus"]);
        assert_eq!(built[2], "--plugin-dir");
        assert_eq!(built[4], "--mcp-config");
        assert_eq!(
            &built[6..],
            &[
                "--dangerously-load-development-channels",
                "server:claude-listen",
                "--",
                "a prompt"
            ]
        );
    }

    #[test]
    fn mcp_config_carries_settings_but_no_secret() {
        let options = Options {
            ttl: None,
            port: 8788,
            ..Options::default()
        };
        let config = mcp_config(&session(), &options);
        let server = &config["mcpServers"]["claude-listen"];
        assert_eq!(server["args"], json!(["--listen-internal-serve"]));
        assert_eq!(server["env"]["CLAUDE_LISTEN_TTL"], "0");
        assert_eq!(server["env"]["CLAUDE_LISTEN_PORT"], "8788");
        assert!(!config.to_string().to_lowercase().contains("key"));
    }

    #[test]
    fn plugin_version_matches_the_crate() {
        let manifest: Value = serde_json::from_str(PLUGIN_FILES[0].1).unwrap();
        assert_eq!(manifest["name"], "claude-listen");
        assert_eq!(manifest["version"], VERSION);
    }

    #[test]
    fn dead_sessions_are_stale() {
        let dir = std::env::temp_dir().join(format!("claude-listen-stale-{}", key::random_hex(8)));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(paths::STATE_FILE), r#"{"pid": 999999}"#).unwrap();
        assert!(is_stale(&dir));
        fs::write(
            dir.join(paths::STATE_FILE),
            format!(r#"{{"pid": {}}}"#, std::process::id()),
        )
        .unwrap();
        assert!(!is_stale(&dir));
        fs::remove_file(dir.join(paths::STATE_FILE)).unwrap();
        assert!(!is_stale(&dir), "a fresh folder without a server yet is kept");
        fs::remove_dir_all(&dir).unwrap();
    }
}
