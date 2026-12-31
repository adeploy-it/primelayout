//! The API as a caller sees it, each report in its own process as in
//! production; only the socket is missing.

use std::net::SocketAddr;
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::Router;
use primelayout_api::{router, Config};
use serde_json::{json, Value};
use tower::ServiceExt;

const TEMPLATE: &str = include_str!("../../../examples/first.plyt");
const SALES: &str = include_str!("../../../ui/site/examples/sales.plyt");
const SALES_DATA: &str = include_str!("../../../ui/site/examples/sales.json");

fn config() -> Config {
    Config {
        per_minute: 1000,
        ..Config::new(env!("CARGO_BIN_EXE_primelayout-api").into())
    }
}

fn api(config: Config) -> Router {
    router(config).layer(MockConnectInfo(SocketAddr::from(([192, 0, 2, 1], 1234))))
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Answer {
    fn header(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .map_or("", |v| v.to_str().unwrap_or(""))
    }

    fn error(&self) -> Value {
        assert_eq!(self.header("content-type"), "application/json");
        let v: Value = serde_json::from_slice(&self.body).unwrap();
        v["error"].clone()
    }
}

async fn send(api: &Router, request: Request<Body>) -> Answer {
    let r = api.clone().oneshot(request).await.unwrap();
    let (head, body) = r.into_parts();
    Answer {
        status: head.status,
        headers: head.headers,
        body: to_bytes(body, usize::MAX).await.unwrap().to_vec(),
    }
}

fn post(body: impl Into<Body>) -> Request<Body> {
    Request::post("/v1/render").body(body.into()).unwrap()
}

async fn render(api: &Router, body: Value) -> Answer {
    send(api, post(body.to_string())).await
}

fn invoice() -> Value {
    json!({ "number": "7/2026", "lines": [
        { "desc": "Hosting", "qty": 2, "amount": 80 },
    ] })
}

#[tokio::test]
async fn a_template_and_its_data_make_a_pdf() {
    let a = render(
        &api(config()),
        json!({ "template": TEMPLATE, "data": invoice() }),
    )
    .await;
    assert_eq!(
        a.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&a.body)
    );
    assert_eq!(a.header("content-type"), "application/pdf");
    assert!(a.body.starts_with(b"%PDF"));
}

#[tokio::test]
async fn the_first_example_adds_up_its_lines() {
    let body = json!({ "template": TEMPLATE, "format": "html", "data": {
        "number": "7/2026",
        "lines": [{ "desc": "a", "qty": 1, "amount": 180 }, { "desc": "b", "qty": 2, "amount": 345.5 }]
    } });
    let r = send(&api(config()), post(body.to_string())).await;
    assert!(String::from_utf8(r.body).unwrap().contains("Total: 525.50"));
}

#[tokio::test]
async fn or_an_html_page_that_can_run_nothing() {
    let body = json!({ "template": TEMPLATE, "data": invoice(), "format": "html" });
    let a = render(&api(config()), body).await;
    assert_eq!(a.status, StatusCode::OK);
    assert_eq!(a.header("content-type"), "text/html; charset=utf-8");
    assert!(a
        .header("content-security-policy")
        .contains("default-src 'none'"));
    assert_eq!(a.header("x-content-type-options"), "nosniff");
    let page = String::from_utf8(a.body).unwrap();
    assert!(page.starts_with("<!DOCTYPE html>"));
    assert!(page.contains("Hosting"));
}

#[tokio::test]
async fn parameters_reach_the_report() {
    let data: Value = serde_json::from_str(SALES_DATA).unwrap();
    let ask = |params: Value| json!({ "template": SALES, "data": data, "format": "html", "params": params });
    let api = api(config());
    let all = render(&api, ask(json!(null))).await;
    let one = render(&api, ask(json!({ "top": 1 }))).await;
    assert_eq!((all.status, one.status), (StatusCode::OK, StatusCode::OK));
    assert_ne!(all.body, one.body);
    let a = render(&api, ask(json!({ "nope": 1 }))).await;
    assert_eq!(a.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(a.error()["stage"], "params");
}

#[tokio::test]
async fn a_mistake_in_the_template_says_where() {
    let a = render(&api(config()), json!({ "template": "@bogus\n" })).await;
    assert_eq!(a.status, StatusCode::UNPROCESSABLE_ENTITY);
    let e = a.error();
    assert_eq!(e["stage"], "template");
    assert_eq!(e["line"], 1);
}

#[tokio::test]
async fn a_request_that_makes_no_sense_is_a_bad_request() {
    let api = api(config());
    let deep = "[".repeat(100_000);
    for body in [
        "not json",
        "[]",
        "{}",
        r#"{"template":1}"#,
        r#"{"template":"x","format":"docx"}"#,
        r#"{"template":"x","tempalte":"y"}"#,
        deep.as_str(),
    ] {
        let a = send(&api, post(body.to_string())).await;
        let start = &body[..body.len().min(40)];
        assert_eq!(a.status, StatusCode::BAD_REQUEST, "{start}");
        assert_eq!(a.error()["stage"], "request", "{start}");
    }
}

/// Nothing a template says makes the server open a file or read a variable:
/// every face is the one it carries.
#[tokio::test]
async fn a_template_cannot_reach_the_machine() {
    let api = api(config());
    for file in ["/etc/passwd", "$HOME", "../../../etc/shadow", "${PATH}"] {
        let face = format!("@font body\n  family: Inter\n  file: {file}\n  style: regular\n");
        let t = format!(
            "#primelayout 0.2\n{face}@style text\n  font: body\n  size: 10pt\n@band report-header\n  text style:text | Hi\n"
        );
        let a = render(&api, json!({ "template": t })).await;
        let said = String::from_utf8_lossy(&a.body);
        assert_eq!(a.status, StatusCode::OK, "{file}: {said}");
    }
}

#[tokio::test]
async fn strict_refuses_what_a_reader_would_see_broken() {
    let mut data = invoice();
    data["number"] = json!("\u{6f22}");
    let mut body = json!({ "template": TEMPLATE, "data": data });
    let api = api(config());
    assert_eq!(render(&api, body.clone()).await.status, StatusCode::OK);
    body["strict"] = json!(true);
    let a = render(&api, body).await;
    assert_eq!(a.status, StatusCode::UNPROCESSABLE_ENTITY);
    let e = a.error();
    assert_eq!(e["stage"], "check");
    let said = e["issues"][0]["message"].as_str().unwrap();
    assert!(said.contains("no glyph"), "{e}");
}

/// Enough rows to keep the engine busy for seconds, in a small request.
fn heavy() -> Value {
    let rows = vec![json!({ "desc": "x", "qty": 1, "amount": 1 }); 100_000];
    json!({ "template": TEMPLATE, "data": { "number": "1", "lines": rows } })
}

#[tokio::test]
async fn a_report_that_takes_too_long_is_stopped() {
    let api = api(Config {
        timeout: Duration::from_millis(100),
        ..config()
    });
    let a = render(&api, heavy()).await;
    assert_eq!(a.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(a.error()["stage"], "limits");
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn one_that_wants_too_much_memory_stops_alone() {
    let api = api(Config {
        memory: 48 << 20,
        ..config()
    });
    let a = render(&api, heavy()).await;
    assert_eq!(a.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(a.error()["stage"], "limits");
    let a = render(&api, json!({ "template": TEMPLATE, "data": invoice() })).await;
    assert_eq!(a.status, StatusCode::OK, "the server goes on");
}

#[tokio::test]
async fn requests_and_reports_have_a_size() {
    let small = api(Config {
        max_body: 100,
        ..config()
    });
    let a = render(&small, json!({ "template": TEMPLATE })).await;
    assert_eq!(a.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(a.error()["stage"], "limits");

    let small = api(Config {
        max_output: 100,
        ..config()
    });
    let a = render(&small, json!({ "template": TEMPLATE, "data": invoice() })).await;
    assert_eq!(a.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(a.error()["stage"], "limits");
}

#[tokio::test]
async fn each_caller_has_so_many_a_minute() {
    let api = api(Config {
        per_minute: 2,
        client_ip_header: Some("x-forwarded-for".parse().unwrap()),
        ..config()
    });
    let ask = |ip: &'static str| {
        let mut r = post("{}");
        r.headers_mut()
            .insert("x-forwarded-for", ip.parse().unwrap());
        send(&api, r)
    };
    assert_eq!(ask("203.0.113.5").await.status, StatusCode::BAD_REQUEST);
    // What the caller wrote in the header itself changes nothing.
    let forged = ask("198.51.100.1, 203.0.113.5").await;
    assert_eq!(forged.status, StatusCode::BAD_REQUEST);
    let a = ask("198.51.100.2, 203.0.113.5").await;
    assert_eq!(a.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(a.header("retry-after").parse::<u64>().unwrap() <= 60);
    assert_eq!(ask("203.0.113.6").await.status, StatusCode::BAD_REQUEST);
    // One IPv6 customer has a whole /64.
    assert_eq!(ask("2001:db8::1").await.status, StatusCode::BAD_REQUEST);
    assert_eq!(ask("2001:db8::2").await.status, StatusCode::BAD_REQUEST);
    let a = ask("2001:db8::3").await;
    assert_eq!(a.status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn one_caller_does_not_take_every_worker() {
    let api = api(Config {
        workers: 2,
        at_once: 1,
        ..config()
    });
    let body = json!({ "template": TEMPLATE, "data": invoice() });
    let (a, b) = tokio::join!(render(&api, body.clone()), render(&api, body.clone()));
    let mut both = [a.status, b.status];
    both.sort();
    assert_eq!(both, [StatusCode::OK, StatusCode::TOO_MANY_REQUESTS]);
    assert_eq!(render(&api, body).await.status, StatusCode::OK);
}

#[tokio::test]
async fn a_full_server_says_so_at_once() {
    let api = api(Config {
        workers: 1,
        queue: 1,
        ..config()
    });
    let body = json!({ "template": TEMPLATE, "data": invoice() });
    let (a, b) = tokio::join!(render(&api, body.clone()), render(&api, body.clone()));
    let mut both = [a.status, b.status];
    both.sort();
    assert_eq!(both, [StatusCode::OK, StatusCode::SERVICE_UNAVAILABLE]);
    assert_eq!(render(&api, body).await.status, StatusCode::OK);
}

#[tokio::test]
async fn pages_of_other_sites_can_call_it() {
    let api = api(config());
    let preflight = Request::builder()
        .method(Method::OPTIONS)
        .uri("/v1/render")
        .header("origin", "https://example.com")
        .header("access-control-request-method", "POST")
        .header("access-control-request-headers", "content-type")
        .body(Body::empty())
        .unwrap();
    let a = send(&api, preflight).await;
    assert_eq!(a.status, StatusCode::NO_CONTENT);
    assert_eq!(a.header("access-control-allow-origin"), "*");
    assert_eq!(a.header("access-control-allow-headers"), "content-type");
    // An error too, or the page could not read what it says.
    let a = send(&api, post("{}")).await;
    assert_eq!(a.header("access-control-allow-origin"), "*");
}

#[tokio::test]
async fn it_says_what_it_is_and_where_its_source_is() {
    let api = api(config());
    let get = |path: &str| Request::get(path).body(Body::empty()).unwrap();
    let a = send(&api, get("/")).await;
    assert_eq!(a.status, StatusCode::OK);
    let v: Value = serde_json::from_slice(&a.body).unwrap();
    assert_eq!(v["source"], "https://github.com/adeploy-it/primelayout");
    assert_eq!(send(&api, get("/health")).await.status, StatusCode::OK);
    let a = send(&api, get("/nope")).await;
    assert_eq!(a.status, StatusCode::NOT_FOUND);
    assert_eq!(a.error()["stage"], "request");
    let a = send(&api, get("/v1/render")).await;
    assert_eq!(a.status, StatusCode::METHOD_NOT_ALLOWED);
}
