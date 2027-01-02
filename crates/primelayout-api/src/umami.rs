//! The same counts as [`crate::usage`], call by call, for whoever wants to see
//! them in [Umami](https://umami.is): an event for each report and each error,
//! with our names for it and nothing of who called.
//!
//! Umami is expected on the same machine or network: this speaks plain HTTP.
//! It is told after the fact and may not be there; no report waits for it.

use std::io::{Error, Result};
use std::time::Duration;

use serde_json::{json, Map, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{channel, Receiver, Sender};
use tokio::time::timeout;

/// Events kept while Umami is slow. Past these they are lost.
const WAITING: usize = 1000;

const PATIENCE: Duration = Duration::from_secs(5);

/// Umami drops in silence what looks like a robot, as a bare `name/version`
/// does.
const AGENT: &str = concat!(
    "Mozilla/5.0 (compatible; primelayout-api/",
    env!("CARGO_PKG_VERSION"),
    ")"
);

/// Turned away before being read: too many, or no room. Strangers could make
/// any number of these.
const AT_THE_DOOR: [&str; 2] = ["error 429", "error 503"];

#[derive(Clone)]
pub struct Umami(Sender<Value>);

impl Umami {
    /// `address` is host and port; `website` the id Umami gave to this one.
    /// Needs the runtime that will send.
    pub fn start(address: String, website: String) -> Umami {
        let (sender, events) = channel(WAITING);
        tokio::spawn(send_all(address, website, events));
        Umami(sender)
    }

    /// `names` are those counted: `report pdf`, `from python` and so on.
    pub fn tell(&self, names: &[&str]) {
        if names.iter().any(|name| AT_THE_DOOR.contains(name)) {
            return;
        }
        let mut event = Map::new();
        let mut data = Map::new();
        for name in names {
            match name.split_once(' ') {
                Some((kind @ ("from" | "time"), what)) => data.insert(kind.into(), what.into()),
                _ => event.insert("name".into(), name.replace(' ', "-").into()),
            };
        }
        event.insert("data".into(), data.into());
        let _ = self.0.try_send(event.into());
    }
}

async fn send_all(address: String, website: String, mut events: Receiver<Value>) {
    let mut well = true;
    while let Some(mut event) = events.recv().await {
        event["website"] = json!(website);
        event["url"] = json!("/v1/render");
        let body = json!({ "type": "event", "payload": event }).to_string();
        let sent = timeout(PATIENCE, send(&address, &body)).await;
        let sent = sent.unwrap_or_else(|_| Err(Error::other("no answer")));
        // Once for each time it breaks, not for each event.
        if let (true, Err(e)) = (well, &sent) {
            eprintln!("umami: {e}");
        }
        well = sent.is_ok();
    }
}

async fn send(address: &str, body: &str) -> Result<()> {
    let mut stream = TcpStream::connect(address).await?;
    let request = format!(
        "POST /api/send HTTP/1.1\r\nHost: {address}\r\nUser-Agent: {AGENT}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await?;
    let mut answer = Vec::new();
    stream.take(10_000).read_to_end(&mut answer).await?;
    let answer = String::from_utf8_lossy(&answer);
    let status = answer.split(' ').nth(1).unwrap_or("nothing");
    if status != "200" {
        return Err(Error::other(format!("it answered {status}")));
    }
    if answer.contains("\"beep\"") {
        return Err(Error::other("it took us for a robot"));
    }
    Ok(())
}
