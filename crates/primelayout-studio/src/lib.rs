//! PrimeLayout Studio, as a library: the designer's page, served with the
//! engine behind it.
//!
//! Two front ends use it. `primelayout-studio` serves it on loopback for a
//! browser; the desktop app (`primelayout-desktop`) serves it on a private
//! loopback port and opens it in a native window. Either way the page is
//! the same file, built from `ui/`.
//!
//! Loopback only, on purpose, and only for its own page: the studio reads
//! and writes report files, so a request that another site made the browser
//! send is refused (see [`is_ours`]).

pub mod http;
pub mod site;
pub mod studio;

use std::net::TcpListener;
use std::sync::{Arc, Mutex, MutexGuard};

use primelayout_design::{Engine, Reply};
use serde_json::{json, Value};

use http::{Request, Response};
use studio::Session;

/// The designer, one self-contained file. `ui/README.md` says how to rebuild
/// it; it is kept in the repository so building the studio needs no Node.
pub const PAGE: &str = include_str!("../assets/designer.html");

/// Serve the studio until the process ends.
pub fn serve(listener: TcpListener, session: Session) -> std::io::Result<()> {
    let studio = Studio::new(session);
    http::serve(listener, move |req| studio.answer(req))
}

pub struct Studio {
    session: Arc<Mutex<Session>>,
    /// One compile at a time: the work is CPU-bound, and a page that asks
    /// three times at once wants the last answer.
    engine: Mutex<Engine>,
}

impl Studio {
    pub fn new(session: Session) -> Studio {
        let session = Arc::new(Mutex::new(session));
        let files = Arc::clone(&session);
        let engine = Engine::new(move |t| {
            let base = locked(&files).base();
            primelayout_core::load_fonts(t, &base)
        });
        Studio {
            session,
            engine: Mutex::new(engine),
        }
    }

    pub fn answer(&self, req: &Request) -> Response {
        if !is_ours(req) {
            return Response::text(403, "the studio only answers its own page");
        }
        // The query string only ever carries cache-busters.
        let path = req.path.split('?').next().unwrap_or_default();
        match (req.method.as_str(), path) {
            ("GET", "/") => Response::html(PAGE),
            ("GET", "/api/session") => outcome(locked(&self.session).describe()),
            ("GET", _) if path.starts_with("/api/font/") => {
                match locked(&self.engine).font(&path["/api/font/".len()..]) {
                    Some(bytes) => Response::bytes("font/ttf", bytes),
                    None => Response::text(404, "no such font"),
                }
            }
            ("POST", _) => match serde_json::from_slice(&req.body) {
                Ok(body) => self.post(path, &body),
                Err(e) => Response::text(400, format!("bad request body: {e}")),
            },
            ("GET", _) => Response::text(404, "not found"),
            _ => Response::text(405, "method not allowed"),
        }
    }

    fn post(&self, path: &str, body: &Value) -> Response {
        let text = |key: &str| body[key].as_str();
        if let Some(op) = path.strip_prefix("/api/call/") {
            return match locked(&self.engine).call(op, body) {
                Reply::Json(v) => Response::json(v.to_string()),
                Reply::File { mime, bytes } => Response::bytes(mime, bytes),
            };
        }
        let mut session = locked(&self.session);
        outcome(match path {
            "/api/files" => {
                let here = session.base();
                studio::list(text("dir").unwrap_or(&here.to_string_lossy()))
            }
            "/api/open" => session
                .open(text("path").unwrap_or_default())
                .and_then(|()| session.describe()),
            "/api/save" => match (text("template"), text("data")) {
                (Some(template), Some(data)) => session
                    .write(template, data, text("path"))
                    .and_then(|()| session.describe()),
                _ => Err("nothing to save".into()),
            },
            _ => return Response::text(404, "not found"),
        })
    }
}

/// Whether a request comes from the studio's own page.
///
/// Any site open in the same browser can send requests to a loopback port.
/// It cannot forge `Origin`, and a name of its own pointed at 127.0.0.1
/// still shows in `Host`.
fn is_ours(req: &Request) -> bool {
    let name = req.host.rsplit_once(':').map_or(&*req.host, |(n, _)| n);
    let local = matches!(name, "127.0.0.1" | "localhost");
    let same = |o: &String| o.strip_prefix("http://") == Some(&req.host);
    local && req.origin.as_ref().is_none_or(same)
}

fn outcome(done: Result<Value, String>) -> Response {
    let v = match done {
        Ok(mut v) => {
            v["ok"] = json!(true);
            v
        }
        Err(e) => json!({ "ok": false, "error": e }),
    };
    Response::json(v.to_string())
}

/// A lock is only poisoned by a panic in another request, which left the
/// state as good as it was: files and fonts are replaced whole.
fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
