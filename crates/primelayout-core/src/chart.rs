//! Charts: records in, shapes and labels out (SPEC §6.9).
//!
//! Everything is decided here, in millimetres inside the chart's box, so the
//! PDF, the HTML and the design surface only have to trace it and cannot
//! disagree. Two halves: [`read`] turns records into series of numbers, and
//! [`Sheet`] lays those out.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, TAU};

use serde_json::Value;

use crate::compile::resolve;
use crate::error::Result;
use crate::expr::{self, Expr, Filter, Scope};
use crate::format::{self, Locale};
use crate::measure::Faces;
use crate::model::*;
use crate::sets::how_many;

/// The colours series take, in this order: neighbours stay apart for colour
/// blind readers too. A series past the last is [`REST`].
const COLORS: [Color; 8] = [
    rgb(0x25, 0x7d, 0xe0),
    rgb(0xf4, 0x72, 0x30),
    rgb(0x00, 0xb8, 0x94),
    rgb(0xf2, 0xa6, 0x00),
    rgb(0xee, 0x7f, 0xac),
    rgb(0x00, 0x8a, 0x17),
    rgb(0x6a, 0x4c, 0xe2),
    rgb(0xec, 0x46, 0x47),
];
const REST: Color = rgb(0x9a, 0x9a, 0x9a);
const GRID: Color = rgb(0xe3, 0xe3, 0xe3);
const AXIS: Color = rgb(0xa8, 0xa8, 0xa8);
const WHITE: Color = rgb(0xff, 0xff, 0xff);

/// Marks one chart draws at most. More than this in a box on a page is a
/// solid block, and a slow one.
const MAX_MARKS: usize = 2000;

const HAIR: Mm = 0.2;
const LINE: Mm = 0.5;
/// Between marks that touch.
const GAP: Mm = 0.4;
/// Between a mark or a label and the next thing.
const SPACE: Mm = 1.2;
const WIDEST_BAR: Mm = 8.0;
const ROUND: Mm = 0.8;
const DOT: Mm = 0.9;
/// The least a plot is any use at, each way.
const LEAST: Mm = 8.0;

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r, g, b }
}

/// A chart ready to draw, in millimetres from its box's top left corner.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawn {
    /// Back to front; labels go over all of them.
    pub shapes: Vec<Mark>,
    pub labels: Vec<Label>,
    /// The chart in words: its title and every value.
    pub alt: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub path: Vec<Cmd>,
    /// Colour and opacity.
    pub fill: Option<(Color, f64)>,
    /// Colour and width in millimetres.
    pub stroke: Option<(Color, Mm)>,
    /// What this stands for, when it is a value.
    pub tip: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cmd {
    Move(Mm, Mm),
    Line(Mm, Mm),
    Cubic(Mm, Mm, Mm, Mm, Mm, Mm),
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// Where the text starts, and its baseline.
    pub x: Mm,
    pub y: Mm,
    /// Goes up the page instead of along it, turning about that point.
    pub up: bool,
    pub text: String,
    pub font: String,
    pub size_pt: f64,
    pub color: Color,
}

/// A chart and what is wrong with it even so; or nothing to draw; or why it
/// cannot be.
pub type Planned = std::result::Result<Option<(Drawn, Option<String>)>, String>;

/// Work a chart out. The outer error is the template's, the inner one this
/// data's.
pub fn plan(
    c: &ChartBox,
    style: &Style,
    scope: &Scope,
    faces: &Faces,
    line: usize,
) -> Result<Planned> {
    let data = match read(c, scope, line)? {
        Ok(d) => d,
        Err(message) => return Ok(Err(message)),
    };
    if data.names.is_empty() {
        return Ok(Ok(None));
    }
    let title = resolve(&c.title, scope, line)?.trim().to_string();
    let metrics = faces.metrics(&style.font, style.size_pt)?;
    let mut sheet = Sheet {
        c,
        data: &data,
        faces,
        style,
        locale: scope.locale,
        ascent: metrics.ascent,
        line: metrics.height(),
        out: Drawn::default(),
        taken: Vec::new(),
    };
    if let Err(message) = sheet.draw(&title)? {
        return Ok(Err(message));
    }
    let mut out = sheet.out;
    out.alt = data.words(&title);
    Ok(Ok(Some((out, data.fault))))
}

// ------------------------------------------------------------------ the data

struct Data {
    /// What the columns, points or slices are called.
    names: Vec<String>,
    /// Of each slice, which colour. It goes by the order records come in, not
    /// by that of the slices, so that two charts of the same things agree;
    /// `None` is what `others:` put together.
    hues: Vec<Option<usize>>,
    series: Vec<Series>,
    fault: Option<String>,
}

struct Series {
    name: String,
    /// One for each of `Data::names`; `None` where there is no number.
    values: Vec<Option<f64>>,
    /// The same, as they print.
    shown: Vec<String>,
}

/// Records that go together, in the order they were met.
struct Pile {
    name: String,
    /// Its place among the piles as they were made.
    met: usize,
    rows: Vec<Value>,
}

/// Put records in piles by what `key` comes to for each.
fn piles(rows: &[Value], key: &Expr, scope: &Scope, line: usize) -> Result<Vec<Pile>> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut piles: Vec<Pile> = Vec::new();
    for row in rows {
        let name = expr::eval_to_string(key, &scope.with_row(row), line)?;
        let i = *at.entry(name).or_insert_with_key(|name| {
            piles.push(Pile {
                name: name.trim().to_string(),
                met: piles.len(),
                rows: Vec::new(),
            });
            piles.len() - 1
        });
        piles[i].rows.push(row.clone());
    }
    Ok(piles)
}

/// A value's number, before the filters that only say how it prints.
pub(crate) fn split(e: &Expr) -> (Expr, &[Filter]) {
    let Expr::Pipe { value, filters } = e else {
        return (e.clone(), &[]);
    };
    // `default` changes the number, so one that comes first belongs to it.
    let own = filters.iter().take_while(|f| f.name == "default").count();
    let number = match own {
        0 => (**value).clone(),
        n => Expr::Pipe {
            value: value.clone(),
            filters: filters[..n].to_vec(),
        },
    };
    (number, &filters[own..])
}

/// What a chart or a crosstab measures of some records.
pub(crate) struct Measure<'a> {
    number: Expr,
    pub filters: &'a [Filter],
    line: usize,
}

impl<'a> Measure<'a> {
    pub fn new(e: &'a Expr, line: usize) -> Measure<'a> {
        let (number, filters) = split(e);
        Measure {
            number,
            filters,
            line,
        }
    }

    pub fn of(&self, rows: &[Value], scope: &Scope) -> Result<Option<f64>> {
        if rows.is_empty() {
            return Ok(None);
        }
        let v = expr::eval(&self.number, &over(rows, scope), self.line)?;
        Ok(expr::num_of(&v))
    }

    pub fn show(&self, v: Option<f64>, scope: &Scope) -> Result<String> {
        let Some(v) = v else {
            return Ok(String::new());
        };
        if self.filters.is_empty() {
            let decimals = if v.fract().abs() < 0.005 { 0 } else { 2 };
            return Ok(format::number(v, decimals, true, scope.locale));
        }
        let printed = Expr::Pipe {
            value: Box::new(Expr::Num(v)),
            filters: self.filters.to_vec(),
        };
        expr::eval_to_string(&printed, scope, self.line)
    }
}

/// What a value sees: its records, the first of them being `row`.
pub(crate) fn over<'s>(rows: &'s [Value], scope: &Scope<'s>) -> Scope<'s> {
    Scope {
        rows,
        row: rows.first(),
        // It knows rows by their address, and these are gone in a moment.
        totals: None,
        ..*scope
    }
}

fn read(c: &ChartBox, scope: &Scope, line: usize) -> Result<std::result::Result<Data, String>> {
    let source = c.source.as_ref();
    let source = source.map(|e| expr::rows_at(e, scope, line)).transpose()?;
    let rows: &[Value] = source.as_deref().unwrap_or(scope.rows);
    let measures: Vec<Measure> = c
        .values
        .iter()
        .map(|v| Measure::new(&v.of, v.line))
        .collect();

    let mut parts = piles(rows, &c.by, scope, line)?;
    if let Some(order) = c.order {
        let mut keyed = Vec::with_capacity(parts.len());
        for p in parts {
            keyed.push((measures[0].of(&p.rows, scope)?, p));
        }
        // What has no value goes last either way.
        keyed.sort_by(|(a, _), (b, _)| match (a, b) {
            (Some(a), Some(b)) if order == Order::Desc => b.total_cmp(a),
            (Some(a), Some(b)) => a.total_cmp(b),
            _ => a.is_none().cmp(&b.is_none()),
        });
        parts = keyed.into_iter().map(|(_, p)| p).collect();
    }
    let keep = how_many(c.first.as_ref(), scope, line)?;
    if parts.len() > keep {
        let rest = parts.split_off(keep);
        if let Some(others) = &c.others {
            parts.push(Pile {
                name: expr::eval_to_string(others, scope, line)?,
                met: usize::MAX,
                rows: rest.into_iter().flat_map(|p| p.rows).collect(),
            });
        }
    }

    let mut names = Vec::new();
    if let Some(by) = &c.series {
        names = piles(rows, by, scope, line)?
            .into_iter()
            .map(|p| p.name)
            .collect();
    } else {
        for v in &c.values {
            names.push(resolve(&v.name, scope, v.line)?.trim().to_string());
        }
    }
    let marks = parts.len().saturating_mul(names.len());
    if marks > MAX_MARKS {
        return Ok(Err(format!(
            "{marks} values are too many for one chart (at most {MAX_MARKS}): group them, or add `first:`"
        )));
    }
    let blank = |name: String| Series {
        name,
        values: Vec::new(),
        shown: Vec::new(),
    };
    let mut series: Vec<Series> = names.into_iter().map(blank).collect();
    for p in &parts {
        let mut values = Vec::with_capacity(series.len());
        match &c.series {
            Some(by) => {
                let inner = piles(&p.rows, by, scope, line)?;
                for s in &series {
                    let own = inner.iter().find(|i| i.name == s.name);
                    values.push(measures[0].of(own.map_or(&[], |i| &i.rows), scope)?);
                }
            }
            None => {
                for m in &measures {
                    values.push(m.of(&p.rows, scope)?);
                }
            }
        }
        for (i, v) in values.into_iter().enumerate() {
            let m = measures
                .get(i)
                .filter(|_| c.series.is_none())
                .unwrap_or(&measures[0]);
            series[i].shown.push(m.show(v, scope)?);
            series[i].values.push(v);
        }
    }

    let mut met: Vec<usize> = parts.iter().map(|p| p.met).collect();
    met.sort_unstable();
    let hue = |p: &Pile| {
        met.binary_search(&p.met)
            .ok()
            .filter(|_| p.met != usize::MAX)
    };
    let hues: Vec<Option<usize>> = parts.iter().map(hue).collect();

    let round = c.kind.is_round();
    let colored = if round {
        hues.iter().flatten().count()
    } else {
        series.len()
    };
    let below = series
        .iter()
        .flat_map(|s| &s.values)
        .flatten()
        .any(|v| *v < 0.0);
    let fault = if colored > COLORS.len() {
        Some(format!(
            "the chart has {colored} colours to tell apart and {} to do it with: \
             the ones past those are all grey (add `first:`)",
            COLORS.len()
        ))
    } else if round && below {
        Some("negative values have no slice, and are left out".to_string())
    } else {
        None
    };
    Ok(Ok(Data {
        hues,
        names: parts.into_iter().map(|p| p.name).collect(),
        series,
        fault,
    }))
}

impl Data {
    fn words(&self, title: &str) -> String {
        let mut out = title.to_string();
        if !out.is_empty() {
            out.push_str(". ");
        }
        for (i, name) in self.names.iter().enumerate() {
            if i > 0 {
                out.push_str("; ");
            }
            let values = self.series.iter().filter(|s| s.values[i].is_some());
            let values: Vec<String> = values
                .map(|s| match self.series.len() {
                    1 => s.shown[i].clone(),
                    _ => format!("{} {}", s.name, s.shown[i]),
                })
                .collect();
            out.push_str(&format!("{name}: {}", values.join(", ")));
        }
        out
    }

    fn tip(&self, s: usize, i: usize) -> String {
        let (name, series) = (&self.names[i], &self.series[s]);
        match self.series.len() {
            1 => format!("{name}: {}", series.shown[i]),
            _ => format!("{name}, {}: {}", series.name, series.shown[i]),
        }
    }
}

// --------------------------------------------------------------- the drawing

/// Left, top, right, bottom.
#[derive(Debug, Clone, Copy)]
struct Area {
    l: Mm,
    t: Mm,
    r: Mm,
    b: Mm,
}

impl Area {
    fn w(&self) -> Mm {
        self.r - self.l
    }

    fn h(&self) -> Mm {
        self.b - self.t
    }

    fn meets(&self, o: &Area) -> bool {
        let touch = 0.05;
        self.l + touch < o.r && o.l + touch < self.r && self.t + touch < o.b && o.t + touch < self.b
    }
}

/// Round numbers that cover what is drawn.
struct Ticks {
    at: Vec<f64>,
    decimals: usize,
}

impl Ticks {
    fn new(lo: f64, hi: f64, about: usize) -> Ticks {
        let hi = if hi > lo { hi } else { lo + 1.0 };
        let rough = (hi - lo) / about.max(1) as f64;
        let ten = 10f64.powf(rough.log10().floor());
        let steps = [1.0, 2.0, 2.5, 5.0, 10.0];
        let step = steps.into_iter().find(|s| s * ten >= rough * 0.999);
        let step = step.unwrap_or(10.0);
        let decimals = -(ten.log10().round()) + if step == 2.5 { 1.0 } else { 0.0 };
        let step = step * ten;
        let (from, to) = ((lo / step + 1e-9).floor(), (hi / step - 1e-9).ceil());
        let count = ((to - from) as usize).min(50);
        Ticks {
            at: (0..=count).map(|i| (from + i as f64) * step).collect(),
            decimals: decimals.clamp(0.0, 9.0) as usize,
        }
    }

    fn ends(&self) -> (f64, f64) {
        (self.at[0], self.at[self.at.len() - 1])
    }
}

/// Whether a stack grows up or down from a value.
fn side(v: f64) -> usize {
    usize::from(v < 0.0)
}

struct Sheet<'a> {
    c: &'a ChartBox,
    data: &'a Data,
    faces: &'a Faces<'a>,
    style: &'a Style,
    locale: Locale,
    ascent: Mm,
    /// How tall a line of text is.
    line: Mm,
    out: Drawn,
    /// Where bars and value labels already are.
    taken: Vec<Area>,
}

impl Sheet<'_> {
    fn draw(&mut self, title: &str) -> Result<std::result::Result<(), String>> {
        let mut area = Area {
            l: 0.0,
            t: 0.0,
            r: self.c.w,
            b: self.c.h,
        };
        if !title.is_empty() {
            let size = self.style.size_pt * 1.25;
            let m = self.faces.metrics(&self.style.font, size)?;
            let text = self.fit(title, size, area.w())?;
            self.label(text, 0.0, m.ascent, size, self.style.color);
            area.t = m.height() + SPACE;
        }
        self.legend(&mut area)?;
        if area.w() < LEAST || area.h() < LEAST {
            return Ok(Err("the box is too small for the chart".to_string()));
        }
        match self.c.kind {
            ChartKind::Pie | ChartKind::Donut => self.round(area)?,
            _ => return self.against_axis(area),
        }
        Ok(Ok(()))
    }

    // ------------------------------------------------------------- pieces

    fn width(&self, text: &str) -> Result<Mm> {
        self.faces.width(&self.style.font, self.style.size_pt, text)
    }

    /// The text, or as much of it as `room` takes and an ellipsis.
    fn fit(&self, text: &str, size: f64, room: Mm) -> Result<String> {
        let font = &self.style.font;
        if self.faces.width(font, size, text)? <= room {
            return Ok(text.to_string());
        }
        let dots = match self.faces.missing(font, "…")?.is_empty() {
            true => "…",
            false => "...",
        };
        let mut room = room - self.faces.width(font, size, dots)?;
        let mut kept = String::new();
        for (c, g) in text.chars().zip(self.faces.shape(font, size, text)?) {
            room -= g.advance;
            if room < 0.0 {
                break;
            }
            kept.push(c);
        }
        Ok(match kept.trim_end() {
            "" => String::new(),
            kept => format!("{kept}{dots}"),
        })
    }

    fn label(&mut self, text: String, x: Mm, y: Mm, size_pt: f64, color: Color) {
        if !text.is_empty() {
            self.out.labels.push(Label {
                x: tidy(x),
                y: tidy(y),
                up: false,
                text,
                font: self.style.font.clone(),
                size_pt,
                color,
            });
        }
    }

    /// A line of text in the chart's own size, `share` of its width to the
    /// left of `x` and its middle at `y`.
    fn text(&mut self, text: &str, x: Mm, y: Mm, share: f64, color: Color) -> Result<()> {
        let x = x - self.width(text)? * share;
        let y = y - self.line / 2.0 + self.ascent;
        self.label(text.to_string(), x, y, self.style.size_pt, color);
        Ok(())
    }

    /// A value's label, unless it would run into another or out of the box.
    fn value(&mut self, text: &str, x: Mm, y: Mm, share: f64) -> Result<()> {
        let w = self.width(text)?;
        // One in the middle of a mark at the edge can move over a little.
        let x = match share == 0.5 && w <= self.c.w {
            true => x.min(self.c.w - w / 2.0).max(w / 2.0),
            false => x,
        };
        let l = x - w * share;
        let half = self.line / 2.0;
        let own = Area {
            l,
            t: y - half,
            r: l + w,
            b: y + half,
        };
        let out = l < -0.01 || own.r > self.c.w + 0.01 || own.t < -0.01 || own.b > self.c.h + 0.01;
        if out || self.taken.iter().any(|o| o.meets(&own)) {
            return Ok(());
        }
        self.taken.push(own);
        self.text(text, x, y, share, self.style.color)
    }

    fn mark(
        &mut self,
        path: Vec<Cmd>,
        fill: Option<(Color, f64)>,
        stroke: Option<(Color, Mm)>,
        tip: String,
    ) {
        let path = path.into_iter().map(Cmd::tidy).collect();
        self.out.shapes.push(Mark {
            path,
            fill,
            stroke,
            tip,
        });
    }

    fn segment(&mut self, from: (Mm, Mm), to: (Mm, Mm), color: Color) {
        let path = vec![Cmd::Move(from.0, from.1), Cmd::Line(to.0, to.1)];
        self.mark(path, None, Some((color, HAIR)), String::new());
    }

    /// Of a series, or of a slice.
    fn color(&self, i: usize) -> Color {
        let i = match self.c.kind.is_round() {
            true => self.data.hues[i].unwrap_or(usize::MAX),
            false => i,
        };
        let standard = COLORS.get(i).copied().unwrap_or(REST);
        self.c.colors.get(i).copied().unwrap_or(standard)
    }

    /// What is behind the chart, which is what separates marks that touch.
    fn ground(&self) -> Color {
        self.c.fill.unwrap_or(WHITE)
    }

    // ------------------------------------------------------------- legend

    fn legend(&mut self, area: &mut Area) -> Result<()> {
        let round = self.c.kind.is_round();
        let entries: Vec<String> = match round {
            // Beside its slice there is only room for its share.
            true => {
                let s = &self.data.series[0];
                let each = self.data.names.iter().zip(&s.shown);
                each.map(|(name, shown)| match self.c.labels && !shown.is_empty() {
                    true => format!("{name}  {shown}"),
                    false => name.clone(),
                })
                .collect()
            }
            false => self.data.series.iter().map(|s| s.name.clone()).collect(),
        };
        let place = self.c.legend.unwrap_or(match (round, entries.len()) {
            (true, _) => Legend::Right,
            (false, 1) => Legend::None,
            _ => Legend::Bottom,
        });
        let box_ = self.ascent * 0.8;
        let before = box_ + SPACE;
        let step = self.line * 1.25;
        let mut at: Vec<(Mm, Mm, String)> = Vec::new();
        match place {
            Legend::None => return Ok(()),
            Legend::Right => {
                let room = area.w() * 0.45 - before;
                let mut widest: Mm = 0.0;
                let fits = (area.h() / step).floor().max(1.0) as usize;
                for e in entries.iter().take(fits) {
                    let text = self.fit(e, self.style.size_pt, room)?;
                    widest = widest.max(self.width(&text)?);
                    at.push((0.0, 0.0, text));
                }
                let l = area.r - widest - before;
                let top = area.t + (area.h() - step * at.len() as f64) / 2.0;
                for (i, e) in at.iter_mut().enumerate() {
                    (e.0, e.1) = (l, top + step * (i as f64 + 0.5));
                }
                area.r = l - 3.0 * SPACE;
            }
            Legend::Top | Legend::Bottom => {
                let (mut x, mut row) = (area.l, 0usize);
                let most = (area.h() * 0.4 / step).floor().max(1.0) as usize;
                for e in &entries {
                    let text = self.fit(e, self.style.size_pt, area.w() - before)?;
                    let w = before + self.width(&text)?;
                    if x > area.l && x + w > area.r {
                        (x, row) = (area.l, row + 1);
                    }
                    if row >= most {
                        break;
                    }
                    at.push((x, step * (row as f64 + 0.5), text));
                    x += w + 3.0 * SPACE;
                }
                let tall = step * at.last().map_or(0.0, |(_, y, _)| (y / step).ceil());
                let top = match place {
                    Legend::Top => area.t,
                    _ => area.b - tall,
                };
                at.iter_mut().for_each(|e| e.1 += top);
                match place {
                    Legend::Top => area.t += tall + SPACE,
                    _ => area.b -= tall + SPACE,
                }
            }
        }
        for (i, (x, y, text)) in at.into_iter().enumerate() {
            let half = box_ / 2.0;
            let swatch = Area {
                l: x,
                t: y - half,
                r: x + box_,
                b: y + half,
            };
            self.mark(
                rect(swatch),
                Some((self.color(i), 1.0)),
                None,
                String::new(),
            );
            self.text(&text, x + before, y, 0.0, self.style.color)?;
        }
        Ok(())
    }

    // ---------------------------------------------------- against an axis

    /// The values as drawn: shares of a hundred when that is asked.
    fn heights(&self) -> Vec<Vec<Option<f64>>> {
        let mut all: Vec<Vec<Option<f64>>> =
            self.data.series.iter().map(|s| s.values.clone()).collect();
        if self.c.percent {
            for i in 0..self.data.names.len() {
                let whole: f64 = all.iter().filter_map(|s| s[i]).map(f64::abs).sum();
                for v in all.iter_mut().filter_map(|s| s[i].as_mut()) {
                    *v = if whole > 0.0 { *v / whole * 100.0 } else { 0.0 };
                }
            }
        }
        all
    }

    fn range(&self, all: &[Vec<Option<f64>>]) -> (f64, f64) {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for i in 0..self.data.names.len() {
            let mut stack = [0.0; 2];
            for v in all.iter().filter_map(|s| s[i]) {
                let end = match self.c.stacked {
                    true => {
                        stack[side(v)] += v;
                        stack[side(v)]
                    }
                    false => v,
                };
                (lo, hi) = (lo.min(end), hi.max(end));
            }
        }
        if lo > hi {
            return (0.0, 1.0);
        }
        // A bar is as long as its value, so it starts from nothing. A line
        // can start higher up, when all it does happens there.
        let high_up = self.c.kind == ChartKind::Line && lo > 0.0 && hi - lo < lo * 0.5 && hi > lo;
        if high_up {
            return (lo, hi);
        }
        (lo.min(0.0), hi.max(0.0))
    }

    fn against_axis(&mut self, area: Area) -> Result<std::result::Result<(), String>> {
        let lying = self.c.kind == ChartKind::Bar;
        let all = self.heights();
        let (lo, hi) = self.range(&all);
        if !(hi - lo).is_finite() || hi.abs().max(lo.abs()) > 1e18 {
            return Ok(Err("the values are too large to draw".to_string()));
        }
        let count = self.data.names.len();
        let ink = self.style.color;
        let mut plot = area;

        // The names first when they are beside the plot, so that the axis
        // knows how long it is.
        let mut names: Vec<String> = Vec::new();
        if lying {
            let mut widest: Mm = 0.0;
            for name in &self.data.names {
                let text = self.fit(name, self.style.size_pt, area.w() * 0.35)?;
                widest = widest.max(self.width(&text)?);
                names.push(text);
            }
            plot.l += widest + SPACE;
            plot.b -= self.line + SPACE;
        }

        let shown = self.data.series.iter().flat_map(|s| &s.shown);
        let mut longest: Mm = 0.0;
        if self.c.labels && !self.c.stacked {
            for s in shown {
                longest = longest.max(self.width(s)?);
            }
        }
        let unit = if self.c.percent { "%" } else { "" };
        let print = |t: &Ticks, v: f64| {
            let number = format::number(v, t.decimals, true, self.locale);
            format!("{number}{unit}")
        };
        let mut ticks = Ticks::new(lo, hi, (area.h() / 10.0).clamp(2.0, 6.0) as usize);
        if lying {
            // As many as fit side by side.
            for about in (1..=6).rev() {
                ticks = Ticks::new(lo, hi, about);
                let mut widest: Mm = 0.0;
                for v in &ticks.at {
                    widest = widest.max(self.width(&print(&ticks, *v))?);
                }
                if (widest + 2.0 * SPACE) * ticks.at.len() as f64 <= plot.w() {
                    break;
                }
            }
        }
        let texts: Vec<String> = ticks.at.iter().map(|v| print(&ticks, *v)).collect();
        let mut fitted = Vec::with_capacity(texts.len());
        let mut widest: Mm = 0.0;
        for t in &texts {
            let t = self.fit(t, self.style.size_pt, area.w() * 0.35)?;
            widest = widest.max(self.width(&t)?);
            fitted.push(t);
        }

        // Room for labels past the ends of the longest marks.
        let (past, before) = (
            longest + SPACE,
            if lo < 0.0 { longest + SPACE } else { 0.0 },
        );
        let mut wrapped = Wrapped::default();
        if lying {
            plot.r -= if longest > 0.0 { past } else { widest / 2.0 };
            plot.l += if longest > 0.0 { before } else { 0.0 };
        } else {
            plot.l += widest + SPACE;
            plot.t += self.line / 2.0;
            let half = plot.w() / count as f64 / 2.0;
            if longest > 0.0 && self.data.series.len() > 1 && self.c.kind != ChartKind::Column {
                // Values go to the right of where the lines end.
                plot.r -= (longest + DOT + SPACE - half).max(0.0);
            }
            wrapped = self.under(plot.w() / count as f64, area.h() * 0.4)?;
            plot.b -= wrapped.tall + SPACE;
            let several = self.c.kind != ChartKind::Column && self.data.series.len() > 1;
            if longest > 0.0 && !several {
                plot.t += self.line / 2.0;
                plot.b -= if lo < 0.0 { self.line } else { 0.0 };
            }
        }
        if plot.w() < LEAST || plot.h() < LEAST {
            return Ok(Err("the box is too small for the chart".to_string()));
        }

        let (from, to) = ticks.ends();
        let axis = Axis {
            lying,
            plot,
            from,
            to,
            count,
        };
        for (v, text) in ticks.at.iter().zip(&fitted) {
            let at = axis.along(*v);
            if lying {
                self.segment((at, plot.t), (at, plot.b), GRID);
                self.text(text, at, area.b - self.line / 2.0, 0.5, ink)?;
            } else {
                self.segment((plot.l, at), (plot.r, at), GRID);
                self.text(text, area.l + widest, at, 1.0, ink)?;
            }
        }
        for (i, name) in names.iter().enumerate() {
            let every = (self.line / axis.slot()).ceil().max(1.0) as usize;
            if i % every == 0 {
                let right = plot.l
                    - if lo < 0.0 && longest > 0.0 {
                        before
                    } else {
                        0.0
                    };
                self.text(name, right - SPACE, axis.middle(i), 1.0, ink)?;
            }
        }
        let top = area.b - wrapped.tall;
        for (i, line, text) in wrapped.texts {
            if wrapped.up {
                let x = axis.middle(i) - self.line / 2.0 + self.ascent;
                let y = top + self.width(&text)?;
                self.label(text, x, y, self.style.size_pt, ink);
                self.out
                    .labels
                    .last_mut()
                    .into_iter()
                    .for_each(|l| l.up = true);
                continue;
            }
            // The first and the last can be wider than their slot.
            let half = self.width(&text)? / 2.0;
            let x = axis.middle(i).min(area.r - half).max(area.l + half);
            self.text(&text, x, top + self.line * (line as f64 + 0.5), 0.5, ink)?;
        }

        match self.c.kind {
            ChartKind::Column | ChartKind::Bar => self.bars(&axis, &all)?,
            _ => self.lines(&axis, &all)?,
        }
        if from <= 0.0 && to >= 0.0 {
            let zero = axis.along(0.0);
            match lying {
                true => self.segment((zero, plot.t), (zero, plot.b), AXIS),
                false => self.segment((plot.l, zero), (plot.r, zero), AXIS),
            }
        }
        Ok(Ok(()))
    }

    /// The names that go under slots `slot` wide: on up to three lines, or,
    /// where a word does not fit, turned upwards. Along a line they are dates
    /// and numbers more often than not, which read with some left out.
    fn under(&self, slot: Mm, most: Mm) -> Result<Wrapped> {
        let names = &self.data.names;
        let (font, size) = (&self.style.font, self.style.size_pt);
        let room = slot - SPACE;
        let (mut whole, mut widest): (Mm, Mm) = (0.0, 0.0);
        for name in names {
            widest = widest.max(self.width(name)?);
            for word in name.split(' ') {
                whole = whole.max(self.width(word)?);
            }
        }
        let mut out = Wrapped {
            tall: self.line,
            ..Wrapped::default()
        };
        let lines = ((most / self.line) as usize).clamp(1, 3);
        if whole <= room {
            for (i, name) in names.iter().enumerate() {
                let chars: Vec<char> = name.chars().collect();
                let spans = self.faces.wrap(font, size, name, room)?;
                for (k, s) in spans.iter().take(lines).enumerate() {
                    // What is left goes on the last one, cut.
                    let end = if k + 1 == lines { chars.len() } else { s.end };
                    let text: String = chars[s.start..end].iter().collect();
                    out.texts.push((i, k, self.fit(&text, size, room)?));
                    out.tall = out.tall.max(self.line * (k + 1) as f64);
                }
            }
            return Ok(out);
        }
        let along = matches!(self.c.kind, ChartKind::Line | ChartKind::Area);
        if !along && slot >= self.line {
            out.up = true;
            out.tall = widest.min(most);
            for (i, name) in names.iter().enumerate() {
                out.texts.push((i, 0, self.fit(name, size, most)?));
            }
            return Ok(out);
        }
        let every = ((widest + SPACE) / slot).ceil().max(1.0) as usize;
        for (i, name) in names.iter().enumerate().step_by(every) {
            let text = self.fit(name, size, slot * every as f64 - SPACE)?;
            out.texts.push((i, 0, text));
        }
        Ok(out)
    }

    fn bars(&mut self, axis: &Axis, all: &[Vec<Option<f64>>]) -> Result<()> {
        let side_by_side = if self.c.stacked { 1 } else { all.len() };
        let n = side_by_side as f64;
        let slot = axis.slot() * if self.c.labels { 0.86 } else { 0.76 };
        let gap = GAP.min(slot / n * 0.15);
        // Wide enough for what is printed in it or over it, if there is room.
        let mut widest = WIDEST_BAR;
        if self.c.labels && !self.c.percent && !axis.lying {
            for text in self.data.series.iter().flat_map(|s| &s.shown) {
                widest = widest.max(self.width(text)? + 1.0);
            }
        }
        let thick = ((slot - gap * (n - 1.0)) / n).min(widest);
        let wide = thick * n + gap * (n - 1.0);
        // Printed once every bar is there, so that none is printed over one.
        let mut over = Vec::new();
        for i in 0..self.data.names.len() {
            let start = axis.middle(i) - wide / 2.0;
            let last = |s: usize| {
                let v = all[s][i].unwrap_or(0.0);
                !(s + 1..all.len())
                    .any(|o| all[o][i].is_some_and(|o| o != 0.0 && side(o) == side(v)))
            };
            let mut stack = [0.0; 2];
            for (s, values) in all.iter().enumerate() {
                let Some(v) = values[i].filter(|v| *v != 0.0) else {
                    continue;
                };
                let across = match self.c.stacked {
                    true => start,
                    false => start + s as f64 * (thick + gap),
                };
                let base = if self.c.stacked { stack[side(v)] } else { 0.0 };
                stack[side(v)] = base + v;
                let (mut a, b) = (axis.along(base), axis.along(base + v));
                if base != 0.0 && (b - a).abs() > 2.0 * GAP {
                    a += GAP.copysign(b - a);
                }
                let end = !self.c.stacked || last(s);
                let path = axis.bar(across, thick, a, b, if end { ROUND } else { 0.0 });
                let color = self.color(s);
                self.mark(path, Some((color, 1.0)), None, self.data.tip(s, i));
                if !self.c.labels {
                    continue;
                }
                let mid = across + thick / 2.0;
                if self.c.stacked {
                    let text = match self.c.percent {
                        true => format!("{}%", format::number(v, 0, false, self.locale)),
                        false => self.data.series[s].shown[i].clone(),
                    };
                    let (w, h) = (self.width(&text)? + 1.0, self.line);
                    let (along, wide) = if axis.lying { (w, h) } else { (h, w) };
                    if (b - a).abs() >= along && thick >= wide {
                        let (x, y) = axis.at((a + b) / 2.0, mid);
                        self.text(&text, x, y, 0.5, over_color(color))?;
                    }
                    continue;
                }
                let (from, to) = (axis.at(a, across), axis.at(b, across + thick));
                self.taken.push(Area {
                    l: from.0.min(to.0),
                    t: from.1.min(to.1),
                    r: from.0.max(to.0),
                    b: from.1.max(to.1),
                });
                over.push((self.data.series[s].shown[i].clone(), b, mid, v < 0.0));
            }
        }
        let half = self.line / 2.0;
        for (text, end, mid, down) in over {
            let away = if down { -1.0 } else { 1.0 };
            if axis.lying {
                let share = if down { 1.0 } else { 0.0 };
                self.value(&text, end + away * SPACE / 2.0, mid, share)?;
            } else {
                self.value(&text, mid, end - away * half, 0.5)?;
            }
        }
        Ok(())
    }

    fn lines(&mut self, axis: &Axis, all: &[Vec<Option<f64>>]) -> Result<()> {
        let count = self.data.names.len();
        let area = self.c.kind == ChartKind::Area;
        let zero = axis.along(0.0f64.clamp(axis.from, axis.to));
        let mut under = vec![0.0; count];
        let mut tops: Vec<Vec<Option<(Mm, Mm)>>> = Vec::with_capacity(all.len());
        for (s, values) in all.iter().enumerate() {
            let color = self.color(s);
            if self.c.stacked {
                // A hole in one layer would leave those over it in the air.
                let low: Vec<(Mm, Mm)> = (0..count)
                    .map(|i| (axis.middle(i), axis.along(under[i])))
                    .collect();
                for (u, v) in under.iter_mut().zip(values) {
                    *u += v.unwrap_or(0.0);
                }
                let high: Vec<(Mm, Mm)> = (0..count)
                    .map(|i| (axis.middle(i), axis.along(under[i])))
                    .collect();
                let around = high.iter().chain(low.iter().rev()).copied();
                let name = self.data.series[s].name.clone();
                self.mark(
                    polygon(around),
                    Some((color, 0.85)),
                    Some((self.ground(), GAP)),
                    name,
                );
                tops.push(high.into_iter().map(Some).collect());
                continue;
            }
            let points: Vec<Option<(Mm, Mm)>> = values
                .iter()
                .enumerate()
                .map(|(i, v)| v.map(|v| (axis.middle(i), axis.along(v))))
                .collect();
            for run in points.split(Option::is_none).filter(|r| r.len() > 1) {
                let run: Vec<(Mm, Mm)> = run.iter().flatten().copied().collect();
                if area {
                    let ends = [(run[run.len() - 1].0, zero), (run[0].0, zero)];
                    let around = run.iter().copied().chain(ends);
                    self.mark(polygon(around), Some((color, 0.15)), None, String::new());
                }
                self.mark(open(&run), None, Some((color, LINE)), String::new());
            }
            tops.push(points);
        }
        for (s, points) in tops.iter().enumerate() {
            let color = self.color(s);
            let roomy = axis.slot() >= 5.0 * DOT;
            for (i, p) in points.iter().enumerate() {
                let Some((x, y)) = *p else { continue };
                let beside =
                    |j: Option<usize>| j.and_then(|j| points.get(j)).is_some_and(Option::is_some);
                let alone = !beside(i.checked_sub(1)) && !beside(Some(i + 1));
                if self.c.stacked || !(roomy || alone) {
                    continue;
                }
                let ring = Some((self.ground(), GAP));
                self.mark(
                    circle(x, y, DOT + GAP / 2.0),
                    Some((color, 1.0)),
                    ring,
                    self.data.tip(s, i),
                );
            }
        }
        if !self.c.labels || self.c.stacked {
            return Ok(());
        }
        let rise = DOT + GAP + self.line / 2.0;
        if let [points] = tops.as_slice() {
            for (i, p) in points.iter().enumerate() {
                let Some((x, y)) = *p else { continue };
                // On the side the line does not leave by.
                let beside = [i.checked_sub(1), Some(i + 1)].into_iter().flatten();
                let beside = beside.filter_map(|j| points.get(j).copied().flatten());
                let slope: Mm = beside.map(|(_, other)| other - y).sum();
                let y = if slope < 0.0 { y + rise } else { y - rise };
                let text = self.data.series[0].shown[i].clone();
                self.value(&text, x, y, 0.5)?;
            }
            return Ok(());
        }
        // Several lines have room for one value each: where they end.
        for (s, points) in tops.iter().enumerate() {
            let last = points.iter().enumerate().rev();
            let mut last = last.filter_map(|(i, p)| p.map(|p| (i, p)));
            if let Some((i, (x, y))) = last.next() {
                let text = self.data.series[s].shown[i].clone();
                self.value(&text, x + DOT + SPACE, y, 0.0)?;
            }
        }
        Ok(())
    }

    // -------------------------------------------------------------- round

    fn round(&mut self, area: Area) -> Result<()> {
        let values: Vec<f64> = {
            let own = &self.data.series[0].values;
            own.iter().map(|v| v.unwrap_or(0.0).max(0.0)).collect()
        };
        let whole: f64 = values.iter().sum();
        if whole <= 0.0 || !whole.is_finite() {
            return Ok(());
        }
        let shares: Vec<f64> = values.iter().map(|v| v / whole).collect();
        let locale = self.locale;
        let print = |s: f64| format!("{}%", format::number(s * 100.0, 1, false, locale));
        let mut widest: Mm = 0.0;
        if self.c.labels {
            for s in &shares {
                widest = widest.max(self.width(&print(*s))?);
            }
        }
        let edge = match self.c.labels {
            true => (widest + SPACE, self.line + SPACE),
            false => (0.0, 0.0),
        };
        let r = (area.w() / 2.0 - edge.0)
            .min(area.h() / 2.0 - edge.1)
            .max(LEAST / 4.0);
        let (cx, cy) = ((area.l + area.r) / 2.0, (area.t + area.b) / 2.0);
        let inner = if self.c.kind == ChartKind::Donut {
            r * 0.6
        } else {
            0.0
        };
        let several = values.iter().filter(|v| **v > 0.0).count() > 1;
        let gap = several.then(|| (self.ground(), GAP));
        let mut turn = 0.0;
        for (i, share) in shares.iter().enumerate().filter(|(_, s)| **s > 0.0) {
            let (from, to) = (turn, turn + share);
            turn = to;
            let path = slice((cx, cy), r, inner, from, to);
            let tip = format!("{} ({})", self.data.tip(0, i), print(*share));
            self.mark(path, Some((self.color(i), 1.0)), gap, tip);
            if self.c.labels {
                let a = (from + to) / 2.0 * TAU - FRAC_PI_2;
                let (dx, dy) = (a.cos(), a.sin());
                let x = cx + dx * (r + SPACE);
                let y = cy + dy * (r + SPACE * 0.6 + self.line / 2.0);
                // Left of the pie it ends at the edge, right it starts there.
                self.value(&print(*share), x, y, (1.0 - dx) / 2.0)?;
            }
        }
        Ok(())
    }
}

/// Names under the axis, by slot and by line.
#[derive(Default)]
struct Wrapped {
    tall: Mm,
    /// They go up the page.
    up: bool,
    texts: Vec<(usize, usize, String)>,
}

/// Where values and slots are. `along` is the direction values grow in.
struct Axis {
    /// Bars lie down: values go to the right and slots downwards.
    lying: bool,
    plot: Area,
    from: f64,
    to: f64,
    count: usize,
}

impl Axis {
    fn along(&self, v: f64) -> Mm {
        let share = (v - self.from) / (self.to - self.from);
        match self.lying {
            true => self.plot.l + share * self.plot.w(),
            false => self.plot.b - share * self.plot.h(),
        }
    }

    fn slot(&self) -> Mm {
        let whole = if self.lying {
            self.plot.h()
        } else {
            self.plot.w()
        };
        whole / self.count as f64
    }

    fn middle(&self, i: usize) -> Mm {
        let start = if self.lying { self.plot.t } else { self.plot.l };
        start + self.slot() * (i as f64 + 0.5)
    }

    /// A point by where it is along the values and across the slots.
    fn at(&self, along: Mm, across: Mm) -> (Mm, Mm) {
        match self.lying {
            true => (along, across),
            false => (across, along),
        }
    }

    /// From `a` to `b`, with the corners at `b` rounded.
    fn bar(&self, across: Mm, thick: Mm, a: Mm, b: Mm, round: Mm) -> Vec<Cmd> {
        let r = round.min(thick / 2.0).min((b - a).abs());
        let back = r.copysign(a - b);
        let far = across + thick;
        // How far a cubic's handles go to look like a quarter circle.
        let k = 1.0 - 0.5523;
        let p = |along, across| self.at(along, across);
        let mv = |(x, y)| Cmd::Move(x, y);
        let ln = |(x, y)| Cmd::Line(x, y);
        let cv = |(a, b), (c, d), (e, f)| Cmd::Cubic(a, b, c, d, e, f);
        if r <= 0.0 {
            return vec![
                mv(p(a, across)),
                ln(p(b, across)),
                ln(p(b, far)),
                ln(p(a, far)),
                Cmd::Close,
            ];
        }
        vec![
            mv(p(a, across)),
            ln(p(b + back, across)),
            cv(
                p(b + back * k, across),
                p(b, across + r * k),
                p(b, across + r),
            ),
            ln(p(b, far - r)),
            cv(p(b, far - r * k), p(b + back * k, far), p(b + back, far)),
            ln(p(a, far)),
            Cmd::Close,
        ]
    }
}

impl Cmd {
    fn tidy(self) -> Cmd {
        match self {
            Cmd::Move(x, y) => Cmd::Move(tidy(x), tidy(y)),
            Cmd::Line(x, y) => Cmd::Line(tidy(x), tidy(y)),
            Cmd::Cubic(a, b, c, d, e, f) => {
                Cmd::Cubic(tidy(a), tidy(b), tidy(c), tidy(d), tidy(e), tidy(f))
            }
            Cmd::Close => Cmd::Close,
        }
    }
}

/// To a tenth of a micron: sines differ past that between machines, and the
/// same report has to be the same file.
fn tidy(v: Mm) -> Mm {
    (v * 1e4).round() / 1e4
}

/// Black or white, whichever reads better on `c`.
fn over_color(c: Color) -> Color {
    let part = |v: u8| (f64::from(v) / 255.0).powf(2.2);
    let light = 0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b);
    if light > 0.3 {
        rgb(0x19, 0x19, 0x19)
    } else {
        WHITE
    }
}

fn open(points: &[(Mm, Mm)]) -> Vec<Cmd> {
    let mut path = Vec::with_capacity(points.len() + 1);
    for (x, y) in points {
        path.push(match path.is_empty() {
            true => Cmd::Move(*x, *y),
            false => Cmd::Line(*x, *y),
        });
    }
    path
}

fn polygon(points: impl Iterator<Item = (Mm, Mm)>) -> Vec<Cmd> {
    let mut path = open(&points.collect::<Vec<_>>());
    path.push(Cmd::Close);
    path
}

fn rect(a: Area) -> Vec<Cmd> {
    polygon([(a.l, a.t), (a.r, a.t), (a.r, a.b), (a.l, a.b)].into_iter())
}

fn circle(x: Mm, y: Mm, r: Mm) -> Vec<Cmd> {
    slice((x, y), r, 0.0, 0.0, 1.0)
}

/// Part of a disc or of a ring, by shares of a turn clockwise from the top.
fn slice((cx, cy): (Mm, Mm), r: Mm, inner: Mm, from: f64, to: f64) -> Vec<Cmd> {
    let at = |r: Mm, turn: f64| {
        let a = turn * TAU - FRAC_PI_2;
        (cx + r * a.cos(), cy + r * a.sin())
    };
    let whole = to - from >= 1.0 - 1e-9;
    let mut path = Vec::new();
    let (x, y) = at(r, from);
    path.push(Cmd::Move(x, y));
    arc(&mut path, (cx, cy), r, from, to);
    if whole {
        path.push(Cmd::Close);
    }
    if inner > 0.0 {
        let (x, y) = at(inner, to);
        path.push(if whole {
            Cmd::Move(x, y)
        } else {
            Cmd::Line(x, y)
        });
        // Backwards, so that it is a hole.
        arc(&mut path, (cx, cy), inner, to, from);
        path.push(Cmd::Close);
    } else if !whole {
        path.push(Cmd::Line(cx, cy));
        path.push(Cmd::Close);
    }
    path
}

/// On from where the path is, an eighth of a turn at a time at most.
fn arc(path: &mut Vec<Cmd>, (cx, cy): (Mm, Mm), r: Mm, from: f64, to: f64) {
    let steps = ((to - from).abs() * 8.0).ceil().max(1.0) as usize;
    let each = (to - from) * TAU / steps as f64;
    let k = 4.0 / 3.0 * (each / 4.0).tan() * r;
    for i in 0..steps {
        let a = from * TAU - FRAC_PI_2 + each * i as f64;
        let b = a + each;
        let ((sa, ca), (sb, cb)) = (a.sin_cos(), b.sin_cos());
        path.push(Cmd::Cubic(
            cx + r * ca - k * sa,
            cy + r * sa + k * ca,
            cx + r * cb + k * sb,
            cy + r * sb - k * cb,
            cx + r * cb,
            cy + r * sb,
        ));
    }
}

/// The path as SVG writes it.
pub fn svg_path(path: &[Cmd]) -> String {
    use std::fmt::Write as _;
    let mut d = String::new();
    let n = |v: Mm| {
        let s = format!("{v:.3}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" {
            "0".to_string()
        } else {
            s.to_string()
        }
    };
    for c in path {
        let _ = match c {
            Cmd::Move(x, y) => write!(d, "M{} {}", n(*x), n(*y)),
            Cmd::Line(x, y) => write!(d, "L{} {}", n(*x), n(*y)),
            Cmd::Cubic(a, b, c, e, x, y) => write!(
                d,
                "C{} {} {} {} {} {}",
                n(*a),
                n(*b),
                n(*c),
                n(*e),
                n(*x),
                n(*y)
            ),
            Cmd::Close => write!(d, "Z"),
        };
    }
    d
}

/// How a chart's text looks when it names no style: small, because it goes
/// with the picture and not with the text around it.
pub fn small(style: &Style) -> Style {
    Style {
        size_pt: style.size_pt.min(8.0),
        ..style.clone()
    }
}
