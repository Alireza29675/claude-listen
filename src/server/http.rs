//! The webhook endpoint: `POST http://127.0.0.1:<port>/?key=...`.
//!
//! Checks run cheapest and most suspicious first: method, path, browser
//! signals, lockout, key, parameters, rate, and only then the body.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use http_body_util::{BodyExt, Full, LengthLimitError, Limited};
use hyper::body::Incoming;
use hyper::header::{self, HeaderMap, HeaderValue};
use hyper::http::request::Parts;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use super::App;
use super::request::{self, Params};

const MAX_CONNECTIONS: usize = 16;
const HEADER_TIMEOUT: Duration = Duration::from_secs(5);
const BODY_TIMEOUT: Duration = Duration::from_secs(10);
const DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
/// hyper's smallest read buffer, which also caps the request head.
const MAX_HEAD: usize = 8 * 1024;

pub async fn serve(app: Arc<App>, listener: TcpListener) {
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        // Over the cap, drop the connection instead of queueing it.
        let Ok(slot) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let app = app.clone();
        tokio::spawn(async move {
            let service = service_fn(move |req| handle(app.clone(), req));
            let _ = http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(HEADER_TIMEOUT)
                .max_buf_size(MAX_HEAD)
                .keep_alive(false)
                .serve_connection(TokioIo::new(stream), service)
                .await;
            drop(slot);
        });
    }
}

pub async fn handle(app: Arc<App>, req: Request<Incoming>) -> Result<Response<Full<Bytes>>, Infallible> {
    let (parts, body) = req.into_parts();
    let result = match check(&app, &parts) {
        Ok(params) => read_body(&parts.headers, body, app.config.max_body)
            .await
            .and_then(|bytes| {
                let text = std::str::from_utf8(&bytes)
                    .map_err(|_| (StatusCode::BAD_REQUEST, "the body must be UTF-8 text".to_owned()))?;
                app.deliver(request::clean_body(text), params).ok_or((
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Claude Code isn't connected yet".to_owned(),
                ))
            }),
        Err(rejection) => {
            drain(&parts.headers, body, app.config.max_body).await;
            Err(rejection)
        }
    };
    Ok(match result {
        Ok(id) => respond(StatusCode::ACCEPTED, json!({ "id": id })),
        Err((status, message)) => respond(status, json!({ "error": message })),
    })
}

type Rejection = (StatusCode, String);

fn reject(status: StatusCode, message: &str) -> Rejection {
    (status, message.to_owned())
}

/// Everything that can be decided before reading the body.
fn check(app: &App, parts: &Parts) -> Result<Params, Rejection> {
    if parts.method != Method::POST {
        return Err(reject(StatusCode::METHOD_NOT_ALLOWED, "only POST is accepted"));
    }
    if parts.uri.path() != "/" {
        return Err(reject(StatusCode::NOT_FOUND, "not found"));
    }
    check_not_a_browser(&parts.headers, app.port)?;

    let now = Instant::now();
    if app.limits().is_locked(now) {
        return Err(reject(
            StatusCode::TOO_MANY_REQUESTS,
            "too many wrong keys, try again in a minute",
        ));
    }

    let query = parts.uri.query();
    let key = match (request::find_key(query), bearer(&parts.headers)) {
        (Some(_), Some(_)) => {
            return Err(reject(
                StatusCode::BAD_REQUEST,
                "send the key once, in the URL or the header",
            ));
        }
        (from_query, from_header) => from_query.or(from_header),
    };
    let is_valid = key
        .as_deref()
        .is_some_and(|key| app.keys().verify(key, SystemTime::now()));
    if !is_valid {
        app.limits().record_failure(now);
        return Err(reject(StatusCode::UNAUTHORIZED, "invalid or expired key"));
    }

    let params = request::parse_params(query).map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    if !app.limits().allow_message(now) {
        return Err(reject(StatusCode::TOO_MANY_REQUESTS, "too many messages, slow down"));
    }
    Ok(params)
}

/// Browsers mark cross-site requests; plain HTTP clients don't. Refusing those
/// marks keeps web pages out even before the key is checked, and the `Host`
/// check stops DNS rebinding.
fn check_not_a_browser(headers: &HeaderMap, port: u16) -> Result<(), Rejection> {
    let refused = || reject(StatusCode::FORBIDDEN, "requests from browsers are not accepted");
    if headers.contains_key(header::ORIGIN) {
        return Err(refused());
    }
    if headers.get("sec-fetch-site").is_some_and(|site| site != "none") {
        return Err(refused());
    }
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("");
    let expected = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if !expected.iter().any(|e| e.eq_ignore_ascii_case(host)) {
        return Err(reject(StatusCode::FORBIDDEN, "unexpected Host header"));
    }
    Ok(())
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim().to_owned())
}

fn declared_length(headers: &HeaderMap) -> Option<usize> {
    headers.get(header::CONTENT_LENGTH)?.to_str().ok()?.parse().ok()
}

async fn read_body(headers: &HeaderMap, body: Incoming, max: usize) -> Result<Bytes, Rejection> {
    let too_large = || reject(StatusCode::PAYLOAD_TOO_LARGE, "the body is too large");
    if declared_length(headers).is_some_and(|len| len > max) {
        return Err(too_large());
    }
    match tokio::time::timeout(BODY_TIMEOUT, Limited::new(body, max).collect()).await {
        Err(_) => Err(reject(StatusCode::REQUEST_TIMEOUT, "the body took too long")),
        Ok(Err(e)) if e.downcast_ref::<LengthLimitError>().is_some() => Err(too_large()),
        Ok(Err(_)) => Err(reject(StatusCode::BAD_REQUEST, "could not read the body")),
        Ok(Ok(collected)) => Ok(collected.to_bytes()),
    }
}

/// Reads and drops a rejected request's body, so the client gets the answer
/// instead of a connection reset. Bounded by the same size cap, with a
/// shorter timeout.
async fn drain(headers: &HeaderMap, body: Incoming, max: usize) {
    if declared_length(headers).is_some_and(|len| len > max) {
        return;
    }
    let _ = tokio::time::timeout(DRAIN_TIMEOUT, Limited::new(body, max).collect()).await;
}

fn respond(status: StatusCode, body: Value) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(body.to_string())));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
