//! A very small HTTP/1.1 server.
//!
//! Hand-rolled rather than pulled in: the studio binds to loopback and speaks
//! to one browser tab (or the desktop app's window), and a web framework
//! would be a dependency tree an order of magnitude larger than the engine
//! it is previewing.
//!
//! It understands exactly what that browser sends: a request line, headers,
//! and a `Content-Length` body. No chunked encoding, no keep-alive, no TLS.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

/// Largest request body accepted (64 MiB): data may carry photographs. Of
/// anything past this, a mistake or an attack, both deserve a refusal
/// rather than an allocation.
const MAX_BODY: usize = 64 << 20;

/// How long to wait for the client to close a finished connection before
/// dropping it (see the close dance in `handle`).
const DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

pub struct Request {
    pub method: String,
    pub path: String,
    /// The `Host` header, empty when absent.
    pub host: String,
    pub origin: Option<String>,
    pub body: Vec<u8>,
}

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl Response {
    pub fn html(body: impl Into<Vec<u8>>) -> Response {
        Response {
            status: 200,
            content_type: "text/html; charset=utf-8",
            body: body.into(),
        }
    }

    pub fn json(body: impl Into<Vec<u8>>) -> Response {
        Response {
            status: 200,
            content_type: "application/json; charset=utf-8",
            body: body.into(),
        }
    }

    pub fn bytes(content_type: &'static str, body: impl Into<Vec<u8>>) -> Response {
        Response {
            status: 200,
            content_type,
            body: body.into(),
        }
    }

    pub fn text(status: u16, body: impl Into<Vec<u8>>) -> Response {
        Response {
            status,
            content_type: "text/plain; charset=utf-8",
            body: body.into(),
        }
    }
}

/// Serve until the process is killed. `handler` runs on a thread per
/// connection; the studio's state is read-only or behind a lock.
pub fn serve<F>(listener: TcpListener, handler: F) -> std::io::Result<()>
where
    F: Fn(&Request) -> Response + Send + Sync + 'static,
{
    let handler = Arc::new(handler);
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let handler = Arc::clone(&handler);
        std::thread::spawn(move || {
            if let Err(e) = handle(stream, handler.as_ref()) {
                eprintln!("connection: {e}");
            }
        });
    }
    Ok(())
}

fn handle<F>(mut stream: TcpStream, handler: &F) -> std::io::Result<()>
where
    F: Fn(&Request) -> Response,
{
    // A response here can be a megabyte-scale write (a font, a PDF).
    // With Nagle on, that leaves the kernel dribbling it out in segments that
    // wait on the peer's delayed ACK — measured at ~20 seconds for 2 MB over
    // loopback. There is nothing to coalesce in a single-response connection.
    stream.set_nodelay(true)?;

    let response = match read_request(&mut stream) {
        Ok(req) => handler(&req),
        Err(msg) => Response::text(400, msg),
    };

    let head = format!(
        "HTTP/1.1 {} {}\r\n\
         Content-Type: {}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\r\n",
        response.status,
        reason(response.status),
        response.content_type,
        response.body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&response.body)?;
    stream.flush()?;

    // Let the client close first, then drop the socket.
    //
    // Two things were tried here and are worth not re-inventing. Closing
    // immediately after the write throws away whatever the send buffer has
    // not handed over yet: the client sees the response truncated at the
    // buffer boundary. Calling `shutdown(Write)` first — the textbook
    // answer — is worse on Windows: a FIN queued directly behind a
    // multi-kilobyte send stalled delivery of the tail for a full
    // retransmission timeout (~19 s) on one request in three, measured.
    //
    // The response carries a `Content-Length`, so the client needs no FIN
    // to know it is done. Waiting for *its* close, with a timeout so a
    // client that never closes cannot pin this thread, is what works.
    stream.set_read_timeout(Some(DRAIN_TIMEOUT))?;
    let mut sink = [0u8; 4096];
    while let Ok(n) = stream.read(&mut sink) {
        if n == 0 {
            break;
        }
    }
    Ok(())
}

fn read_request(stream: &mut TcpStream) -> Result<Request, String> {
    let mut reader = BufReader::new(stream);

    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("reading request line: {e}"))?;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    if method.is_empty() || path.is_empty() {
        return Err("malformed request line".to_string());
    }

    let mut headers = BTreeMap::new();
    loop {
        let mut h = String::new();
        let n = reader
            .read_line(&mut h)
            .map_err(|e| format!("reading headers: {e}"))?;
        if n == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if len > MAX_BODY {
        return Err(format!("request body larger than {MAX_BODY} bytes"));
    }
    let mut body = vec![0u8; len];
    reader
        .read_exact(&mut body)
        .map_err(|e| format!("reading body: {e}"))?;

    Ok(Request {
        method,
        path,
        host: headers.remove("host").unwrap_or_default(),
        origin: headers.remove("origin"),
        body,
    })
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        500 => "Internal Server Error",
        _ => "Unknown",
    }
}
