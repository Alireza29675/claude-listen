//! The control socket: how the plugin asks the server to copy the URL.
//!
//! The key never leaves the server this way. The server writes the clipboard
//! itself and answers only "ok" and the time left.
//!
//! Claude can run commands, so it could reach this socket too. To keep it
//! out, the plugin registers a random token at session start, before Claude
//! can act, and every copy must present it. Only the first registration
//! counts.
//!
//! Protocol, one line each way:
//!
//! ```text
//! register <token>   ->  ok | err already-registered
//! copy <token>       ->  ok <seconds left> | ok never | err <reason>
//! ```

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use zeroize::Zeroizing;

use super::{App, CopyError};

const READ_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_LINE: u64 = 256;
pub const TOKEN_LEN: usize = 64;

pub async fn serve(app: Arc<App>, listener: UnixListener) {
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        let app = app.clone();
        tokio::spawn(async move {
            let _ = handle(&app, stream).await;
        });
    }
}

pub async fn handle(app: &App, stream: UnixStream) -> std::io::Result<()> {
    // The folder is already owner-only; check the caller's user anyway.
    let same_user = stream
        .peer_cred()
        .is_ok_and(|cred| cred.uid() == unsafe { libc::getuid() });
    if !same_user {
        return Ok(());
    }

    let (read, mut write) = stream.into_split();
    let mut line = Zeroizing::new(String::new());
    let mut reader = BufReader::new(read.take(MAX_LINE));
    let read = tokio::time::timeout(READ_TIMEOUT, reader.read_line(&mut line)).await;
    if !matches!(read, Ok(Ok(n)) if n > 0) {
        return Ok(());
    }

    let answer = respond(app, line.trim_end());
    write.write_all(format!("{answer}\n").as_bytes()).await
}

fn respond(app: &App, line: &str) -> String {
    let Some((verb, token)) = line.split_once(' ') else {
        return "err bad-request".into();
    };
    if token.len() != TOKEN_LEN || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return "err bad-request".into();
    }
    match verb {
        "register" => match app.register_plugin(token) {
            Ok(()) => "ok".into(),
            Err(_) => "err already-registered".into(),
        },
        "copy" => match app.copy_url(token, SystemTime::now()) {
            Ok(Some(left)) => format!("ok {}", left.as_secs()),
            Ok(None) => "ok never".into(),
            Err(CopyError::NotRegistered) => "err not-registered".into(),
            Err(CopyError::Denied) => "err denied".into(),
            Err(CopyError::Clipboard) => "err clipboard".into(),
        },
        _ => "err bad-request".into(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::SystemTime;

    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::UnixStream;
    use tokio::sync::mpsc;

    use super::*;
    use crate::clipboard::fake::FakeClipboard;
    use crate::server::key::Keys;
    use crate::server::{App, Config};

    const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn app(clipboard: Arc<FakeClipboard>) -> Arc<App> {
        let (tx, _rx) = mpsc::unbounded_channel();
        let config = Config {
            dir: std::env::temp_dir(),
            ttl: Some(Duration::from_secs(7200)),
            port: 4242,
            max_body: 1,
        };
        let keys = Keys::with_key("the-key", Some(Duration::from_secs(7200)), SystemTime::now());
        Arc::new(App::with_clipboard(config, 4242, keys, tx, clipboard))
    }

    async fn ask(app: &Arc<App>, line: &str) -> String {
        let (client, server) = UnixStream::pair().unwrap();
        let app = app.clone();
        let task = tokio::spawn(async move { handle(&app, server).await });
        let (read, mut write) = client.into_split();
        write.write_all(format!("{line}\n").as_bytes()).await.unwrap();
        let mut answer = String::new();
        BufReader::new(read).read_line(&mut answer).await.unwrap();
        task.await.unwrap().unwrap();
        answer.trim_end().to_owned()
    }

    #[tokio::test]
    async fn copies_only_for_the_first_registered_token() {
        let clipboard = Arc::new(FakeClipboard::default());
        let app = app(clipboard.clone());

        assert_eq!(ask(&app, &format!("copy {TOKEN}")).await, "err not-registered");
        assert_eq!(ask(&app, &format!("register {TOKEN}")).await, "ok");
        assert_eq!(ask(&app, &format!("register {OTHER}")).await, "err already-registered");
        assert_eq!(ask(&app, &format!("copy {OTHER}")).await, "err denied");
        assert_eq!(clipboard.text(), None);

        let answer = ask(&app, &format!("copy {TOKEN}")).await;
        assert!(answer.starts_with("ok 71"), "{answer}");
        assert_eq!(clipboard.text().as_deref(), Some("http://127.0.0.1:4242/?key=the-key"));
    }

    #[tokio::test]
    async fn answers_never_reveal_the_key() {
        let app = app(Arc::new(FakeClipboard::default()));
        ask(&app, &format!("register {TOKEN}")).await;
        assert!(!ask(&app, &format!("copy {TOKEN}")).await.contains("the-key"));
    }

    #[tokio::test]
    async fn rotation_and_shutdown_clear_only_our_url() {
        let clipboard = Arc::new(FakeClipboard::default());
        let app = app(clipboard.clone());
        ask(&app, &format!("register {TOKEN}")).await;
        ask(&app, &format!("copy {TOKEN}")).await;

        // Another app re-writes the same URL: still ours, so it goes.
        let url = clipboard.text().unwrap();
        clipboard.copy_other(&url);
        app.rotate_if_expired(SystemTime::now() + Duration::from_secs(7200));
        assert_eq!(clipboard.text(), None);

        // Something else copied after us stays.
        ask(&app, &format!("copy {TOKEN}")).await;
        clipboard.copy_other("the user's own text");
        app.shutdown();
        assert_eq!(clipboard.text().as_deref(), Some("the user's own text"));
    }

    #[tokio::test]
    async fn rejects_malformed_lines() {
        let app = app(Arc::new(FakeClipboard::default()));
        assert_eq!(ask(&app, "copy").await, "err bad-request");
        assert_eq!(ask(&app, "copy short").await, "err bad-request");
        assert_eq!(ask(&app, &format!("paste {TOKEN}")).await, "err bad-request");
    }
}
