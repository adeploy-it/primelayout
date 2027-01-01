//! One report, one process. A template can ask for more work than anyone
//! wants to do, and a thread cannot be stopped: a process can, and when it
//! runs out of memory it goes alone.
//!
//! The request goes in as it came; what comes out is one byte that says what
//! it is, then the bytes.

use std::io::{Read, Write};
use std::process::{ExitCode, Stdio};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::time::timeout;

use crate::Config;
use primelayout_render::{make, Made, Refused};

const PDF: u8 = b'P';
const HTML: u8 = b'H';
const REQUEST: u8 = b'R';
const REPORT: u8 = b'E';

/// What a Rust program exits with after a panic.
const PANICKED: i32 = 101;

pub enum Answer {
    Pdf(Vec<u8>),
    Html(Vec<u8>),
    /// The two errors, as JSON.
    BadRequest(Vec<u8>),
    BadReport(Vec<u8>),
    /// Stopped, and why.
    TooMuch(String),
    Broken,
}

/// The server's side. Dropped halfway, as when the caller hangs up, it takes
/// the process with it.
pub async fn run(config: &Config, request: &[u8]) -> Answer {
    match timeout(config.timeout, talk(config, request)).await {
        Ok(Ok(answer)) => answer,
        Ok(Err(e)) => {
            eprintln!("worker: {e}");
            Answer::Broken
        }
        Err(_) => {
            let seconds = config.timeout.as_secs_f32();
            Answer::TooMuch(format!("the report took more than {seconds} seconds"))
        }
    }
}

async fn talk(config: &Config, request: &[u8]) -> std::io::Result<Answer> {
    let mut child = Command::new(&config.program)
        .arg("worker")
        .arg(config.memory.to_string())
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    let (Some(mut stdin), Some(stdout)) = (stdin, stdout) else {
        return Err(std::io::Error::other("no pipes"));
    };
    // It reads everything before it writes. If it dies first, how it ended
    // says more than the broken pipe.
    let _ = stdin.write_all(request).await;
    drop(stdin);

    let mut out = Vec::new();
    let room = config.max_output as u64 + 1;
    stdout.take(room + 1).read_to_end(&mut out).await?;
    if out.len() as u64 > room {
        let most = config.max_output;
        return Ok(Answer::TooMuch(format!(
            "the report is larger than {most} bytes"
        )));
    }
    let status = child.wait().await?;
    if !status.success() {
        return Ok(match status.code() {
            Some(PANICKED) => Answer::Broken,
            _ => Answer::TooMuch("the report needs too much memory".into()),
        });
    }
    let kind = out.first().copied();
    out.drain(..1.min(out.len()));
    Ok(match kind {
        Some(PDF) => Answer::Pdf(out),
        Some(HTML) => Answer::Html(out),
        Some(REQUEST) => Answer::BadRequest(out),
        Some(REPORT) => Answer::BadReport(out),
        _ => Answer::Broken,
    })
}

/// The worker's side: one request from standard input, then the end.
pub fn main(memory: u64) -> ExitCode {
    // The message of a panic may quote the text it stumbled on, and that is
    // somebody's data: where it happened is enough for the log.
    std::panic::set_hook(Box::new(|panic| match panic.location() {
        Some(at) => eprintln!("worker: panicked at {at}"),
        None => eprintln!("worker: panicked"),
    }));
    if let Err(e) = limit(memory) {
        eprintln!("worker: cannot limit memory: {e}");
        return ExitCode::from(PANICKED as u8);
    }
    let mut request = Vec::new();
    if std::io::stdin().read_to_end(&mut request).is_err() {
        return ExitCode::FAILURE;
    }
    let (kind, bytes) = match make(&request, &[]) {
        Ok(Made::Pdf(b)) => (PDF, b),
        Ok(Made::Html(b)) => (HTML, b),
        Err(Refused::Request(e)) => (REQUEST, e.to_string().into_bytes()),
        Err(Refused::Report(e)) => (REPORT, e.to_string().into_bytes()),
    };
    let mut out = std::io::stdout();
    let sent = out.write_all(&[kind]).and_then(|()| out.write_all(&bytes));
    match sent.and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

#[cfg(target_os = "linux")]
fn limit(memory: u64) -> std::io::Result<()> {
    use rustix::process::{setrlimit, Resource, Rlimit};
    let most = |n| Rlimit {
        current: Some(n),
        maximum: Some(n),
    };
    setrlimit(Resource::As, most(memory))?;
    // A crash must not leave somebody's data on the disk.
    setrlimit(Resource::Core, most(0))?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn limit(_: u64) -> std::io::Result<()> {
    Ok(())
}
