//! The `reply` tool: Claude answers a message that came with `reply_to`.
//!
//! Claude can't pick the destination. `to` must equal the `reply_to` the
//! sender gave, and it is part of the tool input on purpose, so the
//! permission prompt shows where the text is going.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use url::Url;

use super::App;
use super::mcp::tool_error;

const LIFETIME: Duration = Duration::from_secs(3600);
const MAX_PENDING: usize = 2000;
const MAX_TEXT: usize = 256 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

pub fn tool_definitions() -> Value {
    json!([{
        "name": "reply",
        "description": "Send your answer back to the sender of a claude-listen message that has a reply_to attribute. \
    Pass the message's message_id, its reply_to value as `to`, and your answer as `text`. Each message can be answered once.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "message_id": { "type": "string", "description": "The message_id attribute of the message." },
                "to": { "type": "string", "description": "The reply_to attribute of the message, exactly as given." },
                "text": { "type": "string", "description": "Your answer." }
            },
            "required": ["message_id", "to", "text"],
            "additionalProperties": false
        }
    }])
}

#[derive(Default)]
pub struct Replies {
    pending: HashMap<String, (Url, Instant)>,
}

#[derive(Debug, PartialEq)]
pub enum ReplyError {
    Unknown,
    WrongDestination,
}

impl Replies {
    pub fn add(&mut self, id: String, to: Url, now: Instant) {
        self.pending.retain(|_, (_, at)| now.duration_since(*at) < LIFETIME);
        if self.pending.len() >= MAX_PENDING
            && let Some(oldest) = self
                .pending
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(id, _)| id.clone())
        {
            self.pending.remove(&oldest);
        }
        self.pending.insert(id, (to, now));
    }

    /// Takes the reply address for one answer.
    pub fn take(&mut self, id: &str, to: &str, now: Instant) -> Result<Url, ReplyError> {
        let (url, at) = self.pending.get(id).ok_or(ReplyError::Unknown)?;
        if now.duration_since(*at) >= LIFETIME {
            self.pending.remove(id);
            return Err(ReplyError::Unknown);
        }
        if url.as_str() != to {
            return Err(ReplyError::WrongDestination);
        }
        Ok(self.pending.remove(id).map(|(url, _)| url).expect("checked above"))
    }

    /// Puts an address back after a failed send, so Claude can retry.
    pub fn restore(&mut self, id: String, to: Url, now: Instant) {
        self.pending.insert(id, (to, now));
    }

    pub fn clear(&mut self) {
        self.pending.clear();
    }
}

pub async fn call(app: &App, params: &Value) -> Value {
    if params.get("name").and_then(Value::as_str) != Some("reply") {
        return tool_error("unknown tool");
    }
    let args = params.get("arguments").cloned().unwrap_or(Value::Null);
    let field = |name: &str| args.get(name).and_then(Value::as_str).map(str::to_owned);
    let (Some(id), Some(to), Some(text)) = (field("message_id"), field("to"), field("text")) else {
        return tool_error("message_id, to and text are all required");
    };
    if text.len() > MAX_TEXT {
        return tool_error("the answer is longer than 256 KB");
    }

    let url = match app.replies().take(&id, &to, Instant::now()) {
        Ok(url) => url,
        Err(ReplyError::Unknown) => {
            return tool_error(
                "this message can't be answered: it had no reply_to, was already answered, or is too old",
            );
        }
        Err(ReplyError::WrongDestination) => return tool_error("`to` must be exactly the message's reply_to"),
    };

    let body = json!({ "id": id, "text": text }).to_string();
    let sent = app
        .http_client()
        .post(url.clone())
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await;
    match sent {
        Ok(response) if response.status().is_success() => {
            json!({ "content": [{ "type": "text", "text": format!("Sent. The sender answered HTTP {}.", response.status().as_u16()) }], "isError": false })
        }
        Ok(response) => {
            app.replies().restore(id, url, Instant::now());
            tool_error(&format!(
                "The sender's endpoint answered HTTP {}.",
                response.status().as_u16()
            ))
        }
        Err(e) => {
            app.replies().restore(id, url, Instant::now());
            let reason = if e.is_timeout() {
                "it timed out".to_owned()
            } else {
                "the connection failed".to_owned()
            };
            tool_error(&format!("Couldn't reach the sender's endpoint: {reason}."))
        }
    }
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .no_proxy()
        .user_agent(format!("claude-listen/{}", crate::VERSION))
        .build()
        .expect("the HTTP client could not be built")
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::SystemTime;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::{mpsc, oneshot};

    use super::*;
    use crate::clipboard::fake::FakeClipboard;
    use crate::server::key::Keys;
    use crate::server::request::Params;
    use crate::server::{App, Config};

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn answers_once_and_only_to_the_given_address() {
        let now = Instant::now();
        let mut replies = Replies::default();
        replies.add("m_1".into(), url("https://example.com/hook"), now);
        assert_eq!(
            replies.take("m_1", "https://evil.example/", now),
            Err(ReplyError::WrongDestination)
        );
        assert!(replies.take("m_1", "https://example.com/hook", now).is_ok());
        assert_eq!(
            replies.take("m_1", "https://example.com/hook", now),
            Err(ReplyError::Unknown)
        );
        assert_eq!(
            replies.take("m_2", "https://example.com/hook", now),
            Err(ReplyError::Unknown)
        );
    }

    #[test]
    fn forgets_addresses_after_an_hour_or_a_clear() {
        let now = Instant::now();
        let mut replies = Replies::default();
        replies.add("m_1".into(), url("https://example.com/"), now);
        assert_eq!(
            replies.take("m_1", "https://example.com/", now + LIFETIME),
            Err(ReplyError::Unknown)
        );
        replies.add("m_2".into(), url("https://example.com/"), now);
        replies.clear();
        assert_eq!(
            replies.take("m_2", "https://example.com/", now),
            Err(ReplyError::Unknown)
        );
    }

    /// A one-shot HTTP endpoint that answers `status` and hands back the request.
    async fn endpoint(status: &'static str) -> (String, oneshot::Receiver<String>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let address = format!("http://127.0.0.1:{}/hook", listener.local_addr().unwrap().port());
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = stream.read(&mut buf).await.unwrap();
            let response = format!("HTTP/1.1 {status}\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\n\r\n");
            stream.write_all(response.as_bytes()).await.unwrap();
            let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
        });
        (address, rx)
    }

    fn app_with_message(reply_to: &str) -> (Arc<App>, String) {
        let (tx, _rx) = mpsc::unbounded_channel();
        let config = Config {
            dir: std::env::temp_dir(),
            ttl: None,
            port: 1,
            max_body: 1,
        };
        let keys = Keys::with_key("k", None, SystemTime::now());
        let app = Arc::new(App::with_clipboard(
            config,
            1,
            keys,
            tx,
            Arc::new(FakeClipboard::default()),
        ));
        app.mark_connected();
        let params = Params {
            reply_to: Some(url(reply_to)),
            ..Default::default()
        };
        let id = app.deliver("question".into(), params).unwrap();
        (app, id)
    }

    fn reply_args(id: &str, to: &str) -> Value {
        json!({ "name": "reply", "arguments": { "message_id": id, "to": to, "text": "the answer" } })
    }

    #[tokio::test]
    async fn posts_the_answer_to_reply_to() {
        let (address, request) = endpoint("200 OK").await;
        let (app, id) = app_with_message(&address);
        let result = call(&app, &reply_args(&id, &address)).await;
        assert_eq!(result["isError"], false, "{result}");
        let request = request.await.unwrap();
        assert!(request.starts_with("POST /hook HTTP/1.1"));
        assert!(request.contains(&format!("{{\"id\":\"{id}\",\"text\":\"the answer\"}}")));

        let again = call(&app, &reply_args(&id, &address)).await;
        assert_eq!(again["isError"], true);
    }

    #[tokio::test]
    async fn refuses_other_destinations() {
        let (address, _request) = endpoint("200 OK").await;
        let (app, id) = app_with_message(&address);
        let result = call(&app, &reply_args(&id, "http://127.0.0.1:9/elsewhere")).await;
        assert_eq!(result["isError"], true);
        assert_eq!(
            result["content"][0]["text"],
            "`to` must be exactly the message's reply_to"
        );
    }

    #[tokio::test]
    async fn does_not_follow_redirects() {
        let (address, request) = endpoint("302 Found").await;
        let (app, id) = app_with_message(&address);
        let result = call(&app, &reply_args(&id, &address)).await;
        assert_eq!(result["isError"], true);
        assert_eq!(result["content"][0]["text"], "The sender's endpoint answered HTTP 302.");
        request.await.unwrap();
    }
}
