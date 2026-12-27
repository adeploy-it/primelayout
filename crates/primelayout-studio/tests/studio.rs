//! The studio's API, without a socket.

use std::path::PathBuf;

use primelayout_studio::http::Request;
use primelayout_studio::studio::Session;
use primelayout_studio::Studio;
use serde_json::{json, Value};

const TEMPLATE: &str = include_str!("../../../examples/invoice-free.plyt");

/// A folder of its own for each test, gone afterwards.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("pl-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for (file, text) in [("a.plyt", TEMPLATE), ("a.json", "{}"), ("notes.txt", "x")] {
            std::fs::write(dir.join(file), text).unwrap();
        }
        std::fs::write(dir.join("sub/b.plyt"), TEMPLATE).unwrap();
        Dir(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).display().to_string()
    }

    fn studio(&self, writable: bool) -> Studio {
        let (t, d) = (self.0.join("a.plyt"), self.0.join("a.json"));
        Studio::new(Session::new(t, d, writable))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn request(path: &str, body: &Value) -> Request {
    Request {
        method: "POST".into(),
        path: path.into(),
        host: "127.0.0.1:8787".into(),
        origin: Some("http://127.0.0.1:8787".into()),
        body: body.to_string().into_bytes(),
    }
}

fn post(s: &Studio, path: &str, body: Value) -> Value {
    let r = s.answer(&request(path, &body));
    assert_eq!(r.status, 200, "{path}");
    serde_json::from_slice(&r.body).unwrap()
}

#[test]
fn another_site_cannot_use_the_studio() {
    let dir = Dir::new("origin");
    let s = dir.studio(true);
    let status = |host: &str, origin: Option<&str>| {
        let mut r = request("/api/files", &json!({}));
        r.host = host.into();
        r.origin = origin.map(str::to_string);
        s.answer(&r).status
    };
    let here = "127.0.0.1:8787";
    assert_eq!(status(here, Some("http://127.0.0.1:8787")), 200);
    assert_eq!(status("localhost:8787", Some("http://localhost:8787")), 200);
    assert_eq!(status(here, None), 200);
    assert_eq!(status(here, Some("https://example.com")), 403);
    assert_eq!(status(here, Some("http://127.0.0.1:3000")), 403);
    assert_eq!(status(here, Some("null")), 403);
    assert_eq!(status("evil.example:8787", None), 403);
    assert_eq!(status("127.0.0.1.evil.example:8787", None), 403);
}

#[test]
fn reports_are_listed_opened_and_saved() {
    let dir = Dir::new("files");
    let s = dir.studio(true);

    let v = post(&s, "/api/files", json!({}));
    let names = |v: &Value| -> Vec<String> {
        let all = v.as_array().unwrap().iter();
        all.map(|f| f["name"].as_str().unwrap().into()).collect()
    };
    assert_eq!(names(&v["files"]), ["a.json", "a.plyt"]);
    assert_eq!(names(&v["folders"]), ["sub"]);

    // No data beside it: the open data stays.
    let v = post(&s, "/api/open", json!({ "path": dir.path("sub/b.plyt") }));
    assert_eq!(v["path"], json!(dir.path("sub/b.plyt")));
    assert_eq!(v["dataPath"], json!(dir.path("a.json")));

    let body = json!({ "template": TEMPLATE, "data": "{\"x\":1}", "path": dir.path("c.2026") });
    let v = post(&s, "/api/save", body);
    assert_eq!(v["path"], json!(dir.path("c.2026.plyt")), "{v}");
    let read = |n: &str| std::fs::read_to_string(dir.0.join(n)).unwrap();
    assert_eq!(read("c.2026.plyt"), TEMPLATE);
    assert_eq!(read("c.2026.json"), "{\"x\":1}");
    assert_eq!(read("a.json"), "{}", "the data opened before is untouched");

    let v = post(
        &s,
        "/api/save",
        json!({ "template": "nuovo", "data": "[]" }),
    );
    assert_eq!(v["ok"], json!(true));
    assert_eq!(read("c.2026.plyt"), "nuovo");
}

#[test]
fn what_is_refused_says_so() {
    let dir = Dir::new("refused");
    let s = dir.studio(false);
    let save = json!({ "template": "x", "data": "{}" });
    assert_eq!(post(&s, "/api/save", save)["ok"], json!(false));
    for path in ["notes.txt", "missing.plyt"] {
        let v = post(&s, "/api/open", json!({ "path": dir.path(path) }));
        assert_eq!(v["ok"], json!(false), "{path}");
    }
    let v = post(&s, "/api/files", json!({ "dir": dir.path("nope") }));
    assert_eq!(v["ok"], json!(false));
}

#[test]
fn the_engine_answers_through_the_studio() {
    let dir = Dir::new("engine");
    let v = post(
        &dir.studio(false),
        "/api/call/model",
        json!({ "template": TEMPLATE }),
    );
    assert_eq!(v["model"]["bands"].as_array().unwrap().len(), 5);
}
