//! PrimeLayout over HTTP, for anyone to call: a template and its data in, a
//! PDF or HTML report out. `docs/API.md` has it from the caller's side.
//!
//! Whoever writes the template is a stranger, so nothing here trusts one:
//!
//! - every report is made in a process of its own, with so much time and so
//!   much memory, and only that process reads what was sent ([`worker`]);
//! - faces come from this program, never from the machine ([`report`]);
//! - callers are counted ([`rate`]), and past a number of requests at once
//!   the next is told to come back rather than kept;
//! - nothing that was sent is kept or logged; how much the service is used
//!   can be counted, without saying by whom ([`usage`], [`umami`]).
//!
//! TLS, and callers that send one byte a minute, are for the reverse proxy
//! in front.

pub mod rate;
pub mod report;
pub mod umami;
pub mod usage;
pub mod worker;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{self, HeaderName};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use serde_json::{json, Value};
use tokio::sync::Semaphore;
use tokio::time::timeout;

use rate::Rate;
use umami::Umami;
use usage::{Asked, Usage};
use worker::Answer;

/// How long a request may take to arrive once its headers have.
const ARRIVAL: Duration = Duration::from_secs(15);

/// A report opened from here is a page of this site: it may show itself and
/// nothing else, whatever it says.
const HTML_POLICY: &str =
    "sandbox; default-src 'none'; style-src 'unsafe-inline'; font-src data:; img-src data:";

pub struct Config {
    /// This program, to start again for each report.
    pub program: PathBuf,
    /// Reports made at once.
    pub workers: usize,
    /// Requests taken in at once, those being made included.
    pub queue: usize,
    /// For each report.
    pub timeout: Duration,
    /// Bytes for each report (on Linux; elsewhere there is no limit).
    pub memory: u64,
    pub max_body: usize,
    pub max_output: usize,
    /// Reports each caller may ask for in a minute.
    pub per_minute: u32,
    /// And how many before the first is ready.
    pub at_once: u32,
    /// Where the proxy in front writes the caller's address. Without a proxy
    /// it must stay empty: anyone could write anything there.
    pub client_ip_header: Option<HeaderName>,
    /// Where calls are counted, if they are.
    pub usage: Option<Arc<Usage>>,
    /// Who else is told of them.
    pub umami: Option<Umami>,
}

impl Config {
    pub fn new(program: PathBuf) -> Config {
        let workers = std::thread::available_parallelism().map_or(1, usize::from);
        Config {
            program,
            workers,
            queue: workers * 8,
            timeout: Duration::from_secs(20),
            memory: 512 << 20,
            max_body: 10 << 20,
            max_output: 50 << 20,
            per_minute: 30,
            at_once: 2,
            client_ip_header: None,
            usage: None,
            umami: None,
        }
    }
}

struct Api {
    queue: Semaphore,
    workers: Semaphore,
    rate: Rate,
    config: Config,
}

pub fn router(config: Config) -> Router {
    let api = Api {
        queue: Semaphore::new(config.queue),
        workers: Semaphore::new(config.workers),
        rate: Rate::new(config.per_minute, config.at_once),
        config,
    };
    Router::new()
        .route("/", get(about))
        .route("/health", get(|| async { "ok" }))
        .route("/v1/render", post(render))
        .fallback(|| async { refuse(StatusCode::NOT_FOUND, "request", "not found") })
        .method_not_allowed_fallback(|| async {
            let status = StatusCode::METHOD_NOT_ALLOWED;
            refuse(status, "request", "method not allowed")
        })
        .layer(middleware::from_fn(for_any_site))
        .with_state(Arc::new(api))
}

async fn about() -> Response {
    let about = json!({
        "name": "PrimeLayout API",
        "version": env!("CARGO_PKG_VERSION"),
        "render": "POST /v1/render",
        "docs": concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/docs/API.md"),
        "source": env!("CARGO_PKG_REPOSITORY"),
        "license": env!("CARGO_PKG_LICENSE"),
    });
    json_response(StatusCode::OK, &about)
}

async fn render(
    State(api): State<Arc<Api>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
) -> Response {
    let (usage, umami) = (api.config.usage.clone(), api.config.umami.clone());
    let asked = Asked::new(usage, umami, request.headers());
    let response = make(&api, peer, request).await;
    // Only a page comes with a policy.
    let policy = header::CONTENT_SECURITY_POLICY;
    asked.answered(response.status(), response.headers().contains_key(policy));
    response
}

async fn make(api: &Api, peer: SocketAddr, request: Request) -> Response {
    let config = &api.config;
    let caller = rate::caller(request.headers(), config.client_ip_header.as_ref(), peer);
    let _pass = match api.rate.enter(caller) {
        Ok(pass) => pass,
        Err((why, wait)) => return later(StatusCode::TOO_MANY_REQUESTS, &why, wait),
    };
    let busy = || later(StatusCode::SERVICE_UNAVAILABLE, "too busy right now", 5);
    let Ok(_place) = api.queue.try_acquire() else {
        return busy();
    };

    let body = match timeout(ARRIVAL, to_bytes(request.into_body(), config.max_body)).await {
        Ok(Ok(body)) => body,
        // Or the caller is gone, and nobody reads this.
        Ok(Err(_)) => {
            let message = format!("a request is at most {} bytes", config.max_body);
            return refuse(StatusCode::PAYLOAD_TOO_LARGE, "limits", message);
        }
        Err(_) => {
            let status = StatusCode::REQUEST_TIMEOUT;
            return refuse(status, "limits", "the request took too long to arrive");
        }
    };

    let Ok(Ok(_worker)) = timeout(config.timeout, api.workers.acquire()).await else {
        return busy();
    };
    match worker::run(config, &body).await {
        Answer::Pdf(bytes) => file("application/pdf", bytes),
        Answer::Html(bytes) => {
            let mut r = file("text/html; charset=utf-8", bytes);
            let policy = HeaderValue::from_static(HTML_POLICY);
            r.headers_mut()
                .insert(header::CONTENT_SECURITY_POLICY, policy);
            r
        }
        Answer::BadRequest(error) => json_bytes(StatusCode::BAD_REQUEST, error),
        Answer::BadReport(error) => json_bytes(StatusCode::UNPROCESSABLE_ENTITY, error),
        Answer::TooMuch(why) => refuse(StatusCode::UNPROCESSABLE_ENTITY, "limits", why),
        Answer::Broken => {
            let status = StatusCode::INTERNAL_SERVER_ERROR;
            refuse(status, "internal", "this one is our fault")
        }
    }
}

/// Any page may call: there is no session here for one to borrow.
async fn for_any_site(request: Request, next: Next) -> Response {
    let mut response = match *request.method() {
        Method::OPTIONS => StatusCode::NO_CONTENT.into_response(),
        _ => next.run(request).await,
    };
    let mut set = |name, value| {
        let headers: &mut HeaderMap = response.headers_mut();
        headers.insert(name, HeaderValue::from_static(value));
    };
    set(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    set(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, POST");
    set(header::ACCESS_CONTROL_ALLOW_HEADERS, "content-type");
    set(header::ACCESS_CONTROL_EXPOSE_HEADERS, "retry-after");
    set(header::ACCESS_CONTROL_MAX_AGE, "86400");
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(header::CACHE_CONTROL, "no-store");
    response
}

fn file(content_type: &'static str, bytes: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, content_type)], bytes).into_response()
}

fn refuse(status: StatusCode, stage: &str, message: impl Into<String>) -> Response {
    json_response(status, &report::error(stage, message, 0))
}

fn later(status: StatusCode, message: &str, seconds: u64) -> Response {
    let mut r = refuse(status, "limits", message);
    r.headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from(seconds));
    r
}

fn json_response(status: StatusCode, v: &Value) -> Response {
    json_bytes(status, v.to_string().into_bytes())
}

fn json_bytes(status: StatusCode, bytes: Vec<u8>) -> Response {
    let kind = [(header::CONTENT_TYPE, "application/json")];
    (status, kind, Body::from(bytes)).into_response()
}
