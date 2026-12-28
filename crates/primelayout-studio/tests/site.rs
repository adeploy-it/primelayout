//! The web site served from its folder, while working on it.

use std::path::PathBuf;

use primelayout_studio::http::{Request, Response};
use primelayout_studio::site::Site;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("pl-site-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("site/fonts")).unwrap();
        let d = Dir(dir);
        d.write("private.txt", "private");
        d.write(
            "site/designer.html",
            "<head>\n<title>one</title></head></html>\n",
        );
        d.write("site/engine.wasm", "\0asm");
        d.write("site/fonts/a.otf", "font");
        d
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).unwrap();
    }

    fn site(&self) -> Site {
        Site::new(self.0.join("site"))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn request(path: &str, host: &str) -> Request {
    Request {
        method: "GET".into(),
        path: path.into(),
        host: host.into(),
        origin: None,
        body: Vec::new(),
    }
}

fn get(s: &Site, path: &str) -> Response {
    s.answer(&request(path, "127.0.0.1:8787"))
}

fn text(r: Response) -> String {
    assert_eq!(r.status, 200);
    String::from_utf8(r.body).unwrap()
}

#[test]
fn serves_the_files_of_the_folder_and_no_others() {
    let dir = Dir::new("files");
    let site = dir.site();
    let wasm = get(&site, "/engine.wasm");
    assert_eq!((wasm.status, wasm.content_type), (200, "application/wasm"));
    assert_eq!(text(get(&site, "/fonts/a.otf?x=1")), "font");
    for path in [
        "/none.txt",
        "/fonts",
        "/../private.txt",
        "/fonts/../../private.txt",
        "/fonts/..\\..\\private.txt",
        "//etc/passwd",
        "/C:/Windows/win.ini",
    ] {
        assert_eq!(get(&site, path).status, 404, "{path}");
    }
    let stranger = request("/engine.wasm", "evil.example");
    assert_eq!(site.answer(&stranger).status, 403);
}

#[test]
fn the_page_knows_its_version_and_any_file_changes_it() {
    let dir = Dir::new("version");
    let site = dir.site();
    let first = text(get(&site, "/api/version"));
    assert_eq!(text(get(&site, "/api/version")), first);
    let mark = format!("<head>\n<meta name=\"version\" content=\"{first}\">");
    assert!(text(get(&site, "/designer.html")).starts_with(&mark));

    dir.write("site/fonts/a.otf", "another font");
    let second = text(get(&site, "/api/version"));
    assert_ne!(first, second);
    dir.write(
        "site/designer.html",
        "<head>\n<title>two</title></head></html>\n\n",
    );
    assert_ne!(text(get(&site, "/api/version")), second);
    assert!(text(get(&site, "/designer")).contains("two"));
}

#[test]
fn the_first_page_is_plain_and_pages_answer_without_their_extension() {
    let dir = Dir::new("home");
    dir.write("site/index.html", "<head></head>home");
    dir.write("site/guide.html", "guide");
    let site = dir.site();
    assert_eq!(text(get(&site, "/")), "<head></head>home");
    assert_eq!(text(get(&site, "/index.html")), "<head></head>home");
    let guide = get(&site, "/guide");
    assert_eq!(guide.content_type, "text/html; charset=utf-8");
    assert_eq!(text(guide), "guide");
}

#[test]
fn a_page_being_written_has_no_version_yet() {
    let dir = Dir::new("half");
    dir.write("site/designer.html", "<head>\n<title>o");
    assert_eq!(get(&dir.site(), "/api/version").status, 503);
}
