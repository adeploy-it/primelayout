//! Whether the service is used, and how: for each day (UTC) how many reports
//! of each format, what kind of program asked, how long they took and what
//! went wrong. Not who asked, nor for what.
//!
//! Every name counted is one of ours, never a text that came with a request:
//! so the counts say nothing about a caller, and strangers cannot make them
//! grow. They are kept in memory and written now and then, a file a day.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Error, ErrorKind, Result, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::http::{header, HeaderMap, StatusCode};
use serde_json::json;

use crate::umami::Umami;

/// Our own libraries, by what they say in `User-Agent` before the version.
const PROGRAMS: [(&str, &str); 5] = [
    ("primelayout-client-js", "from js"),
    ("primelayout-client-python", "from python"),
    ("primelayout-client-php", "from php"),
    ("primelayout-client-dotnet", "from dotnet"),
    ("curl", "from curl"),
];

/// The first word of every name, in the order of the table.
const KINDS: [&str; 4] = ["report", "from", "time", "error"];

/// Days since 1970.
pub type Day = u64;

type Counts = BTreeMap<String, u64>;

pub struct Usage {
    dir: PathBuf,
    /// Today, and the days not written yet.
    days: Mutex<BTreeMap<Day, Counts>>,
}

/// A request being answered: counted when dropped, so also when its caller
/// hangs up halfway.
pub struct Asked {
    usage: Option<Arc<Usage>>,
    umami: Option<Umami>,
    from: &'static str,
    since: Instant,
    outcome: Vec<String>,
}

impl Usage {
    /// Goes on from what the folder has for today. Fails now, rather than
    /// when there is something to lose, if it cannot write there.
    pub fn open(dir: &Path) -> Result<Usage> {
        fs::create_dir_all(dir)?;
        let today = today();
        let counts = read(&day_file(dir, today))?;
        let usage = Usage {
            dir: dir.into(),
            days: Mutex::new(BTreeMap::from([(today, counts)])),
        };
        usage.save()?;
        Ok(usage)
    }

    pub fn count_on<'a>(&self, day: Day, names: impl IntoIterator<Item = &'a str>) {
        let mut days = self.days();
        let counts = days.entry(day).or_default();
        for name in names {
            *counts.entry(name.into()).or_default() += 1;
        }
    }

    /// Days that are over are let go once written.
    pub fn save(&self) -> Result<()> {
        let mut days = self.days();
        for (day, counts) in days.iter() {
            write(&day_file(&self.dir, *day), counts)?;
        }
        let today = today();
        days.retain(|day, _| *day >= today);
        Ok(())
    }

    fn days(&self) -> MutexGuard<'_, BTreeMap<Day, Counts>> {
        self.days.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Asked {
    pub fn new(usage: Option<Arc<Usage>>, umami: Option<Umami>, headers: &HeaderMap) -> Asked {
        Asked {
            usage,
            umami,
            from: from(headers),
            since: Instant::now(),
            outcome: vec!["error hung-up".into()],
        }
    }

    pub fn answered(mut self, status: StatusCode, html: bool) {
        self.outcome = if status.is_success() {
            let format = if html { "report html" } else { "report pdf" };
            vec![format.into(), time(self.since.elapsed()).into()]
        } else {
            vec![format!("error {}", status.as_u16())]
        };
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        let outcome = self.outcome.iter().map(String::as_str);
        let names: Vec<&str> = outcome.chain([self.from]).collect();
        if let Some(usage) = &self.usage {
            usage.count_on(today(), names.iter().copied());
        }
        if let Some(umami) = &self.umami {
            umami.tell(&names);
        }
    }
}

/// Browsers say which page is asking, and only they do.
fn from(headers: &HeaderMap) -> &'static str {
    if headers.contains_key(header::ORIGIN) {
        return "from web-page";
    }
    let agent = headers.get(header::USER_AGENT);
    let program = agent
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split('/').next());
    let known = PROGRAMS.iter().find(|(name, _)| program == Some(name));
    known.map_or("from other", |(_, from)| from)
}

fn time(t: Duration) -> &'static str {
    match t.as_millis() {
        0..100 => "time under-0.1s",
        100..1000 => "time under-1s",
        1000..5000 => "time under-5s",
        _ => "time over-5s",
    }
}

/// What the folder says, as a table.
pub fn table(dir: &Path) -> Result<String> {
    let today = today();
    let since = [today, today - 6, today - 29, 0].map(date);
    let mut rows: BTreeMap<String, [u64; 4]> = BTreeMap::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        // Dates written this way sort as the days do.
        let day = path.file_stem().unwrap_or_default().to_string_lossy();
        for (name, n) in read(&path)? {
            let sums = rows.entry(name).or_default();
            for (sum, since) in sums.iter_mut().zip(&since) {
                if *day >= **since {
                    *sum += n;
                }
            }
        }
    }
    let mut out = format!(
        "{:16} {:>9} {:>9} {:>9} {:>9}\n",
        "", "today", "7 days", "30 days", "always"
    );
    for kind in KINDS {
        for (name, [day, week, month, always]) in &rows {
            if name.split(' ').next() == Some(kind) {
                out += &format!("{name:16} {day:>9} {week:>9} {month:>9} {always:>9}\n");
            }
        }
    }
    Ok(out)
}

pub fn today() -> Day {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |t| t.as_secs() / 86_400)
}

/// As in 2027-01-02. Years are taken to start in March, so that the day that
/// comes and goes is the last one.
pub fn date(day: Day) -> String {
    let day = day + 719_468;
    let (era, day) = (day / 146_097, day % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    format!("{:04}-{month:02}-{day:02}", era * 400 + year + next)
}

fn day_file(dir: &Path, day: Day) -> PathBuf {
    dir.join(date(day) + ".json")
}

/// A day without a file had no calls.
fn read(path: &Path) -> Result<Counts> {
    let text = match fs::read(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Counts::new()),
        read => read?,
    };
    serde_json::from_slice(&text).map_err(|e| {
        let why = format!("{}: {e}", path.display());
        Error::new(ErrorKind::InvalidData, why)
    })
}

/// The old file or the new one, never half of it, whatever happens meanwhile.
fn write(path: &Path, counts: &Counts) -> Result<()> {
    let new = path.with_extension("new");
    let mut file = File::create(&new)?;
    file.write_all(format!("{:#}\n", json!(counts)).as_bytes())?;
    file.sync_all()?;
    fs::rename(new, path)
}
