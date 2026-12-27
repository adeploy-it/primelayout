//! The values a report is run with (SPEC §4.4).

use serde_json::{Map, Value};

use crate::error::{Error, Result};
use crate::expr::num_of;
use crate::model::{Param, ParamKind, Template};

/// What every declared parameter comes to: the value given for it, its
/// default, or null. `given` is an object with a key for each, or null.
pub fn resolve(t: &Template, given: &Value) -> Result<Value> {
    let none = Map::new();
    let given = match given {
        Value::Null => &none,
        Value::Object(o) => o,
        _ => return Err(Error::new("the parameters must be an object, one key each")),
    };
    if let Some(name) = given
        .keys()
        .find(|k| !t.params.iter().any(|p| p.name == **k))
    {
        return Err(Error::new(format!("there is no `@param {name}`")));
    }
    let mut out = Map::new();
    for p in &t.params {
        let value = match given.get(&p.name) {
            Some(v) => p.value(v, p.line)?,
            None => None,
        };
        let value = value.or_else(|| p.default.clone());
        out.insert(p.name.clone(), value.unwrap_or(Value::Null));
    }
    Ok(Value::Object(out))
}

impl Param {
    /// One value as its parameter's kind. A form hands everything over as text,
    /// and an empty field is no value.
    pub fn value(&self, v: &Value, line: usize) -> Result<Option<Value>> {
        if v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty()) {
            return Ok(None);
        }
        let text = v.as_str().map(str::trim);
        let (read, wants) = match self.kind {
            ParamKind::Text => (
                match v {
                    Value::String(_) => Some(v.clone()),
                    Value::Number(n) => Some(Value::String(n.to_string())),
                    _ => None,
                },
                "a text",
            ),
            ParamKind::Number => (
                num_of(v)
                    .and_then(serde_json::Number::from_f64)
                    .map(Value::Number),
                "a number, like 1000.50",
            ),
            ParamKind::Date => (
                text.filter(|s| is_date(s)).map(Value::from),
                "a date, like 2026-01-31",
            ),
            ParamKind::YesNo => (
                match (v, text) {
                    (Value::Bool(b), _) => Some(Value::Bool(*b)),
                    (_, Some("true")) => Some(Value::Bool(true)),
                    (_, Some("false")) => Some(Value::Bool(false)),
                    _ => None,
                },
                "`true` or `false`",
            ),
        };
        match read {
            Some(v) => Ok(Some(v)),
            None => Err(Error::at(
                line,
                format!("the parameter `{}` wants {wants}", self.name),
            )),
        }
    }
}

/// `YYYY-MM-DD`, and a day that exists.
fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    let shape = b.len() == 10
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        });
    if !shape {
        return false;
    }
    let part = |r: std::ops::Range<usize>| s[r].parse::<u32>().unwrap_or(0);
    let (y, m, d) = (part(0..4), part(5..7), part(8..10));
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    (1..=days).contains(&d)
}
