//! The helper the plugin runs to talk to the server's control socket.
//!
//! The plugin passes its token on stdin, so it never shows up in the process
//! list. The helper prints the server's one-line answer, which never holds
//! the key.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::process::ExitCode;
use std::time::Duration;

use zeroize::Zeroizing;

use crate::paths;

pub const COPY_ROLE: &str = "--listen-internal-copy";
pub const REGISTER_ROLE: &str = "--listen-internal-register";

const TIMEOUT: Duration = Duration::from_secs(5);

pub fn copy() -> ExitCode {
    run("copy")
}

pub fn register() -> ExitCode {
    run("register")
}

fn run(verb: &str) -> ExitCode {
    let answer = ask(verb).unwrap_or_else(|reason| format!("err {reason}"));
    println!("{answer}");
    if answer == "ok" || answer.starts_with("ok ") {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn ask(verb: &str) -> Result<String, &'static str> {
    let mut supplied = Zeroizing::new(String::new());
    std::io::stdin()
        .take(128)
        .read_to_string(&mut supplied)
        .map_err(|_| "no-token")?;

    let dir = std::env::var("CLAUDE_LISTEN_DIR").map_err(|_| "not-listening")?;
    let dir = paths::checked_session_dir(&dir).map_err(|_| "not-listening")?;
    let mut stream = UnixStream::connect(dir.join(paths::SOCKET_FILE)).map_err(|_| "not-ready")?;
    stream.set_read_timeout(Some(TIMEOUT)).map_err(|_| "socket")?;
    stream.set_write_timeout(Some(TIMEOUT)).map_err(|_| "socket")?;

    let request = Zeroizing::new(format!("{verb} {}\n", supplied.trim()));
    stream.write_all(request.as_bytes()).map_err(|_| "socket")?;
    let mut answer = String::new();
    BufReader::new(stream)
        .take(256)
        .read_line(&mut answer)
        .map_err(|_| "socket")?;
    Ok(answer.trim_end().to_owned())
}
