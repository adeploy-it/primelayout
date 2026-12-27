//! Data sets: the records a report prints, filtered, in order and in groups
//! (SPEC §4.5).

use std::cmp::Ordering;
use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::error::{Error, Result};
use crate::expr::{self, Expr, Scope, Totals};
use crate::format::plain;
use crate::model::{DataSet, Group, Order, Template};

/// Every data set of a template, ready to print.
#[derive(Debug, Default)]
pub struct Sets {
    /// An object with an array for each, which is what `data.name` reads.
    pub rows: Value,
    pub groups: HashMap<String, Vec<Node>>,
}

/// One group: the records it holds, as a range of its set's, and the groups
/// inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// Its key, as text would show it.
    pub label: String,
    pub start: usize,
    pub end: usize,
    pub inner: Vec<Node>,
}

impl Sets {
    /// The records of a set; none when there is no such set.
    pub fn rows_of(&self, name: &str) -> &[Value] {
        let rows = self.rows.get(name).and_then(Value::as_array);
        rows.map_or(&[], Vec::as_slice)
    }

    pub fn groups_of(&self, name: &str) -> &[Node] {
        self.groups.get(name).map_or(&[], Vec::as_slice)
    }
}

/// Work out every data set, in the order declared. `base` has the document,
/// the parameters and the locale.
pub fn resolve(t: &Template, base: &Scope) -> Result<Sets> {
    let mut sets = Sets {
        rows: Value::Object(Map::new()),
        ..Sets::default()
    };
    for d in &t.data {
        let (rows, groups) = one(
            d,
            &Scope {
                data: &sets.rows,
                ..*base
            },
        )?;
        sets.rows[d.name.as_str()] = Value::Array(rows);
        sets.groups.insert(d.name.clone(), groups);
    }
    Ok(sets)
}

fn one(d: &DataSet, base: &Scope) -> Result<(Vec<Value>, Vec<Node>)> {
    let all = expr::rows_at(&d.source, base, d.line)?;
    let totals = Totals::default();
    let scope = Scope {
        rows: &all,
        totals: Some(&totals),
        ..*base
    };
    let mut kept: Vec<&Value> = Vec::new();
    for row in all.iter() {
        let keep = match &d.filter {
            Some(e) => expr::eval_condition(e, &scope.with_row(row), d.line)?,
            None => true,
        };
        if keep {
            kept.push(row);
        }
    }

    // Keys are worked out once per record, not once per comparison.
    let by = d.groups.iter().map(|g| (&g.by, g.line));
    let by = by.chain(d.sort.iter().map(|k| (&k.by, k.line)));
    let mut keys: Vec<Vec<Key>> = Vec::with_capacity(d.groups.len() + d.sort.len());
    for (e, line) in by {
        let column = kept
            .iter()
            .map(|row| Ok(Key::new(expr::eval(e, &scope.with_row(row), line)?)))
            .collect::<Result<Vec<Key>>>()?;
        keys.push(column);
    }

    let (groups, sort) = keys.split_at(d.groups.len());
    let arranger = Arranger {
        d,
        groups,
        sort,
        kept: &kept,
        scope: &scope,
    };
    let (order, nodes) = arranger.arrange((0..kept.len()).collect(), 0)?;
    Ok((order.iter().map(|&i| kept[i].clone()).collect(), nodes))
}

struct Arranger<'a> {
    d: &'a DataSet,
    /// By level, then by record.
    groups: &'a [Vec<Key>],
    sort: &'a [Vec<Key>],
    kept: &'a [&'a Value],
    scope: &'a Scope<'a>,
}

impl Arranger<'_> {
    /// Put the records of one group in order, from `level` inwards, and say
    /// where in it the groups inside are. Goes as deep as there are groups.
    fn arrange(&self, mut order: Vec<usize>, level: usize) -> Result<(Vec<usize>, Vec<Node>)> {
        let Some(keys) = self.groups.get(level) else {
            order.sort_by(|&a, &b| {
                let by = self.d.sort.iter().zip(self.sort);
                by.map(|(k, keys)| directed(keys[a].cmp(&keys[b]), k.desc))
                    .find(|o| o.is_ne())
                    .unwrap_or(Ordering::Equal)
            });
            return Ok((order, Vec::new()));
        };
        let group = &self.d.groups[level];
        if group.order != Order::Unsorted {
            // Groups that go by something else are in the order of their
            // keys where that says the same of two of them.
            let desc = group.order == Order::Desc && group.order_by.is_none();
            order.sort_by(|&a, &b| directed(keys[a].cmp(&keys[b]), desc));
        }
        let mut parts = Vec::new();
        let mut start = 0;
        while start < order.len() {
            let key = &keys[order[start]].value;
            let run = order[start..]
                .iter()
                .take_while(|&&i| expr::same(key, &keys[i].value));
            let end = start + run.count().max(1);
            let (records, inner) = self.arrange(order[start..end].to_vec(), level + 1)?;
            parts.push(Part {
                label: plain(key, self.scope.locale),
                place: self.place(group, &records)?,
                records,
                inner,
            });
            start = end;
        }
        if group.order_by.is_some() {
            parts.sort_by(|a, b| directed(a.place.cmp(&b.place), group.order == Order::Desc));
        }
        let outside = Scope {
            row: None,
            ..*self.scope
        };
        parts.truncate(how_many(group.first.as_ref(), &outside, group.line)?);

        let (mut order, mut nodes) = (Vec::new(), Vec::new());
        for mut p in parts {
            let start = order.len();
            shift(&mut p.inner, start);
            order.extend(p.records);
            nodes.push(Node {
                label: p.label,
                start,
                end: order.len(),
                inner: p.inner,
            });
        }
        Ok((order, nodes))
    }

    /// What a group is put in order by, over the records it has.
    fn place(&self, group: &Group, records: &[usize]) -> Result<Key> {
        let Some(e) = &group.order_by else {
            return Ok(Key::new(Value::Null));
        };
        let rows: Vec<Value> = records.iter().map(|&i| self.kept[i].clone()).collect();
        let scope = Scope {
            rows: &rows,
            row: rows.first(),
            // These rows are gone in a moment, and others will have their
            // address.
            totals: None,
            ..*self.scope
        };
        Ok(Key::new(expr::eval(e, &scope, group.line)?))
    }
}

/// What a `first:` keeps. Without one, or with a parameter left empty, it is
/// everything.
pub(crate) fn how_many(first: Option<&Expr>, scope: &Scope, line: usize) -> Result<usize> {
    let Some(e) = first else {
        return Ok(usize::MAX);
    };
    let v = expr::eval(e, scope, line)?;
    match expr::num_of(&v) {
        Some(n) if n >= 1.0 => Ok(n as usize),
        None if expr::is_missing(&v) => Ok(usize::MAX),
        _ => Err(Error::at(line, "`first:` wants a number from 1 up")),
    }
}

/// A group while its place among the others is being decided.
struct Part {
    label: String,
    place: Key,
    records: Vec<usize>,
    /// Counting from the group's own first record.
    inner: Vec<Node>,
}

/// Goes as deep as there are groups.
fn shift(nodes: &mut [Node], by: usize) {
    for n in nodes {
        n.start += by;
        n.end += by;
        shift(&mut n.inner, by);
    }
}

pub(crate) fn directed(o: Ordering, desc: bool) -> Ordering {
    match desc {
        true => o.reverse(),
        false => o,
    }
}

/// A value with what it takes to order it against any other. The order is
/// total, which `<` between two expressions is not: `sort_by` needs that.
#[derive(Debug, Clone)]
pub(crate) struct Key {
    value: Value,
    rank: u8,
    number: f64,
    folded: String,
}

impl Key {
    pub fn new(value: Value) -> Key {
        let number = expr::num_of(&value);
        let rank = match &value {
            v if expr::is_missing(v) => 0,
            _ if number.is_some() => 1,
            Value::String(_) => 2,
            Value::Bool(_) => 3,
            Value::Array(_) => 4,
            _ => 5,
        };
        let folded = match &value {
            Value::String(s) if rank == 2 => s.chars().filter_map(fold).collect(),
            Value::Bool(_) | Value::Array(_) | Value::Object(_) => value.to_string(),
            _ => String::new(),
        };
        Key {
            value,
            rank,
            // Adding zero makes -0 and 0 the same.
            number: number.unwrap_or(0.0) + 0.0,
            folded,
        }
    }

    pub fn cmp(&self, o: &Key) -> Ordering {
        let missing = self.rank == 0 && o.rank == 0;
        self.rank
            .cmp(&o.rank)
            .then(self.number.total_cmp(&o.number))
            .then_with(|| self.folded.cmp(&o.folded))
            // `7` and `'007'` are the same number, and must still have one
            // order; so must `Ancona` and `Àncona`.
            .then_with(|| match missing {
                true => Ordering::Equal,
                false => self.value.as_str().cmp(&o.value.as_str()),
            })
    }
}

/// A letter as an index files it: lower case, without its accent. What is
/// not a Latin letter files as itself.
fn fold(c: char) -> Option<char> {
    let c = c.to_lowercase().next().unwrap_or(c);
    Some(match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ĺ' | 'ļ' | 'ľ' | 'ł' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ř' => 'r',
        'ś' | 'ş' | 'š' | 'ș' | 'ß' => 's',
        'ţ' | 'ť' | 'ț' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        // An accent written as a character of its own.
        '\u{300}'..='\u{36f}' => return None,
        c => c,
    })
}
