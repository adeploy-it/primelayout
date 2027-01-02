//! Calls as Umami is told of them, by something that listens where Umami
//! would.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode};
use axum::Router;
use primelayout_api::umami::Umami;
use primelayout_api::{router, Config};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::time::timeout;
use tower::ServiceExt;

const PROGRAM: &str = env!("CARGO_BIN_EXE_primelayout-api");
const TEMPLATE: &str = include_str!("../../../examples/first.plyt");
const WEBSITE: &str = "6c0f3f6e-0000-4000-8000-000000000001";

fn api(umami: &str, per_minute: u32) -> Router {
    let config = Config {
        per_minute,
        umami: Some(Umami::start(umami.into(), WEBSITE.into())),
        ..Config::new(PROGRAM.into())
    };
    router(config).layer(MockConnectInfo(SocketAddr::from(([192, 0, 2, 1], 1234))))
}

async fn ask(api: &Router, agent: &str, body: &Value) -> StatusCode {
    let request = Request::post("/v1/render")
        .header("user-agent", agent)
        .body(Body::from(body.to_string()))
        .unwrap();
    api.clone().oneshot(request).await.unwrap().status()
}

fn good() -> Value {
    json!({ "template": TEMPLATE, "data": { "number": "1", "lines": [] } })
}

/// The next request, whole, and its body as JSON.
async fn told(listener: &TcpListener) -> (String, Value) {
    let (mut stream, _) = timeout(Duration::from_secs(5), listener.accept())
        .await
        .expect("nothing was sent")
        .unwrap();
    let mut text = String::new();
    loop {
        let mut some = [0; 4096];
        let n = stream.read(&mut some).await.unwrap();
        text += std::str::from_utf8(&some[..n]).unwrap();
        let body = text.split_once("\r\n\r\n").map(|(_, body)| body);
        if let Some(Ok(v)) = body.map(serde_json::from_str) {
            let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
            stream.write_all(answer).await.unwrap();
            return (text, v);
        }
        assert!(n > 0, "cut short: {text}");
    }
}

#[tokio::test]
async fn each_report_and_each_error_is_an_event() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = api(&listener.local_addr().unwrap().to_string(), 1000);

    let python = "primelayout-client-python/0.1.0";
    assert_eq!(ask(&api, python, &good()).await, StatusCode::OK);
    let (text, v) = told(&listener).await;
    assert!(text.starts_with("POST /api/send HTTP/1.1\r\n"), "{text}");
    assert_eq!(v["type"], "event");
    let event = &v["payload"];
    assert_eq!(event["website"], WEBSITE);
    assert_eq!(event["name"], "report-pdf");
    assert_eq!(event["url"], "/v1/render");
    assert_eq!(event["data"]["from"], "python");
    assert!(event["data"]["time"].as_str().unwrap().contains("-"));

    let agent = "AcmeBilling/1.0 (mario@acme.example)";
    assert_eq!(ask(&api, agent, &json!({})).await, StatusCode::BAD_REQUEST);
    let (text, v) = told(&listener).await;
    assert_eq!(v["payload"]["name"], "error-400");
    assert_eq!(v["payload"]["data"], json!({ "from": "other" }));
    // Nothing of who called.
    assert!(!text.contains("cme") && !text.contains("192.0"), "{text}");
}

/// Anyone can make thousands of these in a minute, and each would be a row.
#[tokio::test]
async fn calls_turned_away_at_the_door_are_not_events() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = api(&listener.local_addr().unwrap().to_string(), 1);
    ask(&api, "curl/8", &json!({})).await;
    let status = ask(&api, "curl/8", &json!({})).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    told(&listener).await;
    let more = timeout(Duration::from_millis(300), listener.accept()).await;
    assert!(more.is_err());
}

#[tokio::test]
async fn reports_do_not_wait_for_it() {
    // Takes calls and never answers.
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let silent_address = silent.local_addr().unwrap().to_string();
    // Nobody there.
    for address in [silent_address.as_str(), "127.0.0.1:1"] {
        let api = api(address, 1000);
        let since = Instant::now();
        for _ in 0..3 {
            assert_eq!(ask(&api, "curl/8", &good()).await, StatusCode::OK);
        }
        assert!(since.elapsed() < Duration::from_secs(4), "{address}");
    }
}
