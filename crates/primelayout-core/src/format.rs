//! Value formatting: the filters an expression can pipe through.
//!
//! Formatting lives here rather than in the caller because a report's numbers
//! are part of its meaning: "4.000,00" and "4,000.00" are the same amount and
//! two different documents, and which one a template produces must be a
//! decision the template records, not a property of the machine it ran on.

use serde_json::Value;

use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    /// `1,234.56` — group with `,`, decimals with `.`.
    #[default]
    En,
    /// `1.234,56` — group with `.`, decimals with `,`.
    It,
}

impl Locale {
    /// Pick a locale from a BCP 47 tag. Unknown tags fall back to `En`, which
    /// is a choice about digits only — nothing else here is language-aware.
    pub fn from_tag(tag: &str) -> Locale {
        let lang = tag
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match lang.as_str() {
            "it" | "de" | "es" | "pt" | "nl" | "da" | "id" | "tr" => Locale::It,
            _ => Locale::En,
        }
    }

    fn separators(self) -> (char, char) {
        match self {
            Locale::En => (',', '.'),
            Locale::It => ('.', ','),
        }
    }
}

/// Round half away from zero, the way an amount is rounded by hand. 1.005 is
/// stored a hair below itself, so the half is looked for with a tolerance
/// far smaller than any digit a report prints.
pub(crate) fn round(n: f64, decimals: f64) -> f64 {
    let scale = 10f64.powi(decimals.clamp(-15.0, 15.0) as i32);
    let scaled = (n * scale).abs();
    // From 2^52 on there is no half to speak of.
    if !scaled.is_finite() || scaled >= (1u64 << 52) as f64 {
        return n;
    }
    // Kept small for large amounts too, or it would move their cents.
    let slack = (scaled * 1e-12).min(1e-3);
    ((scaled + slack + 0.5).floor() / scale).copysign(n)
}

/// Render a number with a fixed number of decimals, rounded as `round` does,
/// optionally grouping the integer part in threes.
pub fn number(v: f64, decimals: usize, group: bool, loc: Locale) -> String {
    let v = if decimals <= 15 {
        round(v, decimals as f64)
    } else {
        v
    };
    let (group_sep, dec_sep) = loc.separators();
    let negative = v.is_sign_negative() && v != 0.0;
    let s = format!("{:.*}", decimals, v.abs());
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i.to_string(), Some(f.to_string())),
        None => (s, None),
    };

    let int = if group {
        let mut out = String::with_capacity(int.len() + int.len() / 3);
        for (i, ch) in int.chars().enumerate() {
            if i > 0 && (int.len() - i) % 3 == 0 {
                out.push(group_sep);
            }
            out.push(ch);
        }
        out
    } else {
        int
    };

    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&int);
    if let Some(frac) = frac {
        out.push(dec_sep);
        out.push_str(&frac);
    }
    out
}

/// A value as it appears in a document when nothing asked for a format.
///
/// `null` renders empty on purpose: a report over real data has holes in it,
/// and a hole should leave a gap in the page, not the word "null".
pub fn plain(v: &Value, loc: Locale) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => match n.as_f64() {
            // Integers print without a decimal point; anything else keeps the
            // digits it was given, trimmed of trailing zeros.
            Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => number(f, 0, false, loc),
            Some(f) => trim_zeros(&number(f, 6, false, loc), loc),
            None => n.to_string(),
        },
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn trim_zeros(s: &str, loc: Locale) -> String {
    let (_, dec_sep) = loc.separators();
    if !s.contains(dec_sep) {
        return s.to_string();
    }
    let t = s.trim_end_matches('0');
    t.strip_suffix(dec_sep).unwrap_or(t).to_string()
}

fn as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        // Amounts arriving as strings are the normal case for anything that
        // came out of a database driver that refuses to lose precision.
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        _ => None,
    }
}

/// Apply one filter. `args` are already evaluated.
pub fn apply(name: &str, args: &[Value], v: Value, loc: Locale, line: usize) -> Result<Value> {
    let num_arg = |i: usize, default: usize| -> usize {
        args.get(i)
            .and_then(as_f64)
            .map_or(default, |f| f.max(0.0) as usize)
    };

    let out = match name {
        // `money` groups thousands; `num` does not. Both take the decimals.
        "money" => Value::String(number(as_f64(&v).unwrap_or(0.0), num_arg(0, 2), true, loc)),
        "num" => Value::String(number(as_f64(&v).unwrap_or(0.0), num_arg(0, 0), false, loc)),
        "upper" => Value::String(plain(&v, loc).to_uppercase()),
        "lower" => Value::String(plain(&v, loc).to_lowercase()),
        "date" => {
            let fmt = args
                .first()
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| match loc {
                    Locale::En => "yyyy-mm-dd".to_string(),
                    Locale::It => "dd/mm/yyyy".to_string(),
                });
            Value::String(date(&plain(&v, loc), &fmt))
        }
        // The one filter that looks at emptiness rather than at the value.
        "default" => {
            let empty = matches!(v, Value::Null) || plain(&v, loc).is_empty();
            if empty {
                args.first().cloned().unwrap_or(Value::Null)
            } else {
                v
            }
        }
        other => {
            return Err(Error::at(
                line,
                format!("unknown filter `{other}` (have: money, num, upper, lower, date, default)"),
            ))
        }
    };
    Ok(out)
}

/// Reformat an ISO `YYYY-MM-DD` (optionally with a time) using `dd`, `mm`,
/// `yyyy` placeholders. Anything that is not an ISO date is passed through
/// untouched: a template should not turn an unparsable value into a wrong one.
fn date(input: &str, fmt: &str) -> String {
    let head = input.split(['T', ' ']).next().unwrap_or(input);
    let parts: Vec<&str> = head.split('-').collect();
    if parts.len() != 3
        || parts[0].len() != 4
        || !head.chars().all(|c| c.is_ascii_digit() || c == '-')
    {
        return input.to_string();
    }
    fmt.replace("yyyy", parts[0])
        .replace("mm", parts[1])
        .replace("dd", parts[2])
}
