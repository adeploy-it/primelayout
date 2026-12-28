//! Counting who asks: how often, and how many times at once.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::http::{HeaderMap, HeaderName};

const MINUTE: Duration = Duration::from_secs(60);

pub struct Rate {
    /// In a minute, and at once.
    most: (u32, u32),
    seen: Mutex<Seen>,
}

struct Seen {
    since: Instant,
    /// Emptied every minute, so it holds no more than a minute's callers.
    asked: HashMap<IpAddr, u32>,
    /// Requests not answered yet.
    open: HashMap<IpAddr, u32>,
}

/// A request being answered; dropping it is having answered.
pub struct Pass<'a> {
    rate: &'a Rate,
    caller: IpAddr,
}

impl Rate {
    pub fn new(per_minute: u32, at_once: u32) -> Rate {
        Rate {
            most: (per_minute, at_once),
            seen: Mutex::new(Seen {
                since: Instant::now(),
                asked: HashMap::new(),
                open: HashMap::new(),
            }),
        }
    }

    /// One more from this caller, or why not and the seconds to wait.
    pub fn enter(&self, caller: IpAddr) -> Result<Pass<'_>, (String, u64)> {
        let (per_minute, at_once) = self.most;
        let mut seen = self.seen();
        if seen.since.elapsed() >= MINUTE {
            seen.since = Instant::now();
            seen.asked.clear();
        }
        if seen.asked.get(&caller).is_some_and(|n| *n >= per_minute) {
            let wait = MINUTE.saturating_sub(seen.since.elapsed());
            let why = format!("at most {per_minute} reports a minute");
            return Err((why, wait.as_secs().max(1)));
        }
        if seen.open.get(&caller).is_some_and(|n| *n >= at_once) {
            return Err((format!("at most {at_once} reports at once"), 1));
        }
        *seen.asked.entry(caller).or_default() += 1;
        *seen.open.entry(caller).or_default() += 1;
        Ok(Pass { rate: self, caller })
    }

    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for Pass<'_> {
    fn drop(&mut self) {
        let mut seen = self.rate.seen();
        if let Some(n) = seen.open.get_mut(&self.caller) {
            *n -= 1;
            if *n == 0 {
                seen.open.remove(&self.caller);
            }
        }
    }
}

/// Who is asking. In a list the last address is the one our proxy wrote; the
/// others came with the request, and may say anything.
pub fn caller(headers: &HeaderMap, from: Option<&HeaderName>, peer: SocketAddr) -> IpAddr {
    let told = from
        .and_then(|name| headers.get_all(name).iter().next_back())
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit(',').next())
        .and_then(|v| v.trim().parse().ok());
    match told.unwrap_or(peer.ip()).to_canonical() {
        // Whoever has one IPv6 address usually has the 2^64 around it.
        IpAddr::V6(ip) => {
            let network = ip.to_bits() >> 64 << 64;
            IpAddr::V6(Ipv6Addr::from_bits(network))
        }
        v4 => v4,
    }
}
