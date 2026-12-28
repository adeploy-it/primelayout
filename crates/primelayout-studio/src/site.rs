//! The web site served from its folder, for working on it: the designer's
//! page is told which version it is, and asks whether there is a newer one.
//! Published, the site is plain files on any host and does none of this.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use crate::http::{self, Request, Response};
use crate::is_ours;

const HEAD: &str = "<head>";
const DESIGNER: &str = "designer.html";

/// Serve the site in `dir` until the process ends.
pub fn serve(listener: TcpListener, dir: PathBuf) -> std::io::Result<()> {
    let site = Site::new(dir);
    http::serve(listener, move |req| site.answer(req))
}

pub struct Site {
    dir: PathBuf,
}

impl Site {
    pub fn new(dir: PathBuf) -> Site {
        Site { dir }
    }

    pub fn answer(&self, req: &Request) -> Response {
        if !is_ours(req) {
            return Response::text(403, "the site only answers its own page");
        }
        if req.method != "GET" {
            return Response::text(405, "method not allowed");
        }
        match req.path.split('?').next().unwrap_or_default() {
            "/" => self.file("/index.html"),
            "/designer" | "/designer.html" => self.designer(),
            "/api/version" => match self.version() {
                Some(v) => Response::text(200, v),
                None => Response::text(503, "the site is being built"),
            },
            path => self.file(path),
        }
    }

    fn designer(&self) -> Response {
        // The version first: a change in between only means one more reload.
        let version = self.version().unwrap_or_default();
        match std::fs::read_to_string(self.dir.join(DESIGNER)) {
            Ok(page) => {
                let mark = format!("{HEAD}\n<meta name=\"version\" content=\"{version}\">");
                Response::html(page.replacen(HEAD, &mark, 1))
            }
            Err(e) => Response::text(404, format!("no page in {}: {e}", self.dir.display())),
        }
    }

    fn file(&self, path: &str) -> Response {
        let name = path.strip_prefix('/').unwrap_or_default();
        // Plain names only: nothing that climbs out, or that Windows reads
        // as a drive or a separator.
        let plain = |part: &str| !part.is_empty() && part != ".." && !part.contains(['\\', ':']);
        if !name.split('/').all(plain) {
            return Response::text(404, "not found");
        }
        // `/guide` is `guide.html`, as on the host that publishes the site.
        let page = format!("{name}.html");
        for name in [name, &page] {
            if let Ok(bytes) = std::fs::read(self.dir.join(name)) {
                return Response::bytes(content_type(name), bytes);
            }
        }
        Response::text(404, "not found")
    }

    /// What changes when any file does; `None` while the page is half written.
    fn version(&self) -> Option<String> {
        let page = std::fs::read_to_string(self.dir.join(DESIGNER)).ok()?;
        if !page.trim_end().ends_with("</html>") {
            return None;
        }
        let mut hash = DefaultHasher::new();
        page.hash(&mut hash);
        stamp(&self.dir, &mut hash).ok()?;
        Some(format!("{:x}", hash.finish()))
    }
}

/// Names, sizes and times of the files in `dir`, and in the folders inside.
fn stamp(dir: &Path, hash: &mut DefaultHasher) -> std::io::Result<()> {
    let mut entries = std::fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let meta = entry.metadata()?;
        entry.file_name().hash(hash);
        if meta.is_dir() {
            stamp(&entry.path(), hash)?;
        } else {
            (meta.len(), meta.modified()?).hash(hash);
        }
    }
    Ok(())
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, ext)| ext) {
        Some("wasm") => "application/wasm",
        Some("json") => "application/json; charset=utf-8",
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("png") => "image/png",
        Some("otf") => "font/otf",
        _ => "text/plain; charset=utf-8",
    }
}
