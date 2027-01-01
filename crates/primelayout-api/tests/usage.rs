//! Whether the service is used, and how: the counts it prints after calls of
//! every kind.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode};
use axum::Router;
use primelayout_api::usage::{self, Usage};
use primelayout_api::{router, Config};
use serde_json::{json, Value};
use tower::ServiceExt;

const PROGRAM: &str = env!("CARGO_BIN_EXE_primelayout-api");
const TEMPLATE: &str = include_str!("../../../examples/first.plyt");

/// An empty folder, one for each test.
fn folder(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn api(usage: &Arc<Usage>) -> Router {
    let config = Config {
        per_minute: 1000,
        usage: Some(usage.clone()),
        ..Config::new(PROGRAM.into())
    };
    router(config).layer(MockConnectInfo(SocketAddr::from(([192, 0, 2, 1], 1234))))
}

async fn ask(api: &Router, header: (&str, &str), body: &Value) -> StatusCode {
    let request = Request::post("/v1/render")
        .header(header.0, header.1)
        .body(Body::from(body.to_string()))
        .unwrap();
    api.clone().oneshot(request).await.unwrap().status()
}

/// As the owner of a server reads it.
fn table(dir: &Path) -> String {
    let out = Command::new(PROGRAM).arg("usage").arg(dir).output();
    let out = out.unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// Today, 7 days, 30 days, always.
fn line(table: &str, what: &str) -> [u64; 4] {
    let numbers = table.lines().find_map(|l| l.strip_prefix(what));
    let numbers = numbers.unwrap_or_else(|| panic!("no {what} in:\n{table}"));
    let numbers: Vec<u64> = numbers
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect();
    numbers.try_into().unwrap()
}

#[tokio::test]
async fn calls_are_counted_by_format_outcome_and_where_they_come_from() {
    let dir = folder("kinds");
    let usage = Arc::new(Usage::open(&dir).unwrap());
    let api = api(&usage);
    let pdf = json!({ "template": TEMPLATE, "data": { "number": "1", "lines": [] } });
    let mut html = pdf.clone();
    html["format"] = json!("html");
    let python = ("user-agent", "primelayout-client-python/1.2.0");
    assert_eq!(ask(&api, python, &pdf).await, StatusCode::OK);
    assert_eq!(ask(&api, python, &html).await, StatusCode::OK);
    let page = ("origin", "https://example.com");
    assert_eq!(ask(&api, page, &pdf).await, StatusCode::OK);
    let curl = ("user-agent", "curl/8.5.0");
    assert_eq!(ask(&api, curl, &json!({})).await, StatusCode::BAD_REQUEST);
    usage.save().unwrap();

    let table = table(&dir);
    for (what, n) in [
        ("report pdf", 2),
        ("report html", 1),
        ("from python", 2),
        ("from web-page", 1),
        ("from curl", 1),
        ("error 400", 1),
    ] {
        assert_eq!(line(&table, what), [n; 4], "{what}");
    }
    let times = table.lines().filter(|l| l.starts_with("time "));
    let today = |l: &str| l.split_whitespace().rev().nth(3).unwrap().parse::<u64>();
    assert_eq!(times.map(|l| today(l).unwrap()).sum::<u64>(), 3);
}

/// What callers write about themselves never reaches the disk: it could be
/// anything, and say who they are.
#[tokio::test]
async fn nothing_of_the_caller_is_kept() {
    let dir = folder("nothing");
    let usage = Arc::new(Usage::open(&dir).unwrap());
    let api = api(&usage);
    for agent in [
        "AcmeBilling/1.0 (mario@acme.example)",
        "primelayout-client-acme/1.0",
        "primelayout-client-python-acme/1.0",
    ] {
        ask(&api, ("user-agent", agent), &json!({ "template": "Acme" })).await;
    }
    ask(&api, ("origin", "https://acme.example"), &json!({})).await;
    usage.save().unwrap();
    assert_eq!(line(&table(&dir), "from other"), [3; 4]);
    for file in std::fs::read_dir(&dir).unwrap() {
        let kept = std::fs::read_to_string(file.unwrap().path()).unwrap();
        let kept = kept.to_lowercase();
        assert!(!kept.contains("acme") && !kept.contains("192.0"), "{kept}");
    }
}

/// A caller that gives up has had its work done all the same.
#[tokio::test]
async fn one_that_hangs_up_is_counted_too() {
    let dir = folder("hangs-up");
    let usage = Arc::new(Usage::open(&dir).unwrap());
    let api = api(&usage);
    let rows = vec![json!({ "desc": "x", "qty": 1, "amount": 1 }); 100_000];
    let heavy = json!({ "template": TEMPLATE, "data": { "number": "1", "lines": rows } });
    let wait = Duration::from_millis(50);
    let answer = tokio::time::timeout(wait, ask(&api, ("x-a", "b"), &heavy)).await;
    assert!(answer.is_err(), "it was meant to be slow");
    usage.save().unwrap();
    assert_eq!(line(&table(&dir), "error hung-up"), [1; 4]);
}

#[test]
fn counts_outlive_the_server_and_add_up_over_the_days() {
    let dir = folder("days");
    let today = usage::today();
    for (day, reports) in [(today - 40, 1), (today - 29, 2), (today - 6, 4), (today, 8)] {
        // Each time a server that starts again.
        let usage = Usage::open(&dir).unwrap();
        for _ in 0..reports {
            usage.count_on(day, ["report pdf"]);
        }
        usage.save().unwrap();
    }
    let usage = Usage::open(&dir).unwrap();
    usage.count_on(today, ["report pdf"]);
    usage.save().unwrap();
    assert_eq!(line(&table(&dir), "report pdf"), [9, 13, 15, 16]);
}

#[test]
fn days_have_the_names_people_give_them() {
    for (day, name) in [
        (0, "1970-01-01"),
        (19_782, "2024-02-29"),
        (20_088, "2024-12-31"),
        (20_820, "2027-01-02"),
    ] {
        assert_eq!(usage::date(day), name);
    }
}
