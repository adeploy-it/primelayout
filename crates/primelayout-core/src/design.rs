//! Questions a designer has that laying a report out does not answer: what
//! would this field show, what does this expression come to, and what does a
//! flowing band look like as placed objects.

use std::borrow::Cow;

use serde_json::{json, Value};

use crate::barcode;
use crate::chart;
use crate::compile::{self, resolve, Input};
use crate::crosstab::{self, Cursor};
use crate::error::{Error, Result};
use crate::expr::{self, Scope};
use crate::format::plain;
use crate::html::page_svg;
use crate::measure::{Faces, FontStore};
use crate::model::*;
use crate::out::modules_path;

/// What each item of each band shows for the first record: one text for
/// most items, one per cell for a row, none for what draws no text, and for
/// a barcode what [`bars`] says, for a chart what [`picture`] does and for a
/// crosstab what [`table`] does, and for a subreport what [`nested`] does.
///
/// Lenient where a render is strict: the design surface has to show
/// something while a template is half written, so an expression that fails
/// is an empty sample.
pub fn samples(
    t: &Template,
    data: &Value,
    given: &Value,
    fonts: &FontStore,
) -> Result<Vec<Vec<Vec<String>>>> {
    let input = Input::new(t, data, given)?;
    let faces = fonts.faces()?;
    Ok(t.bands
        .iter()
        .map(|b| {
            let first = First::of(t, b, &input, data);
            let scope = first.scope(&input, data);
            let show = |c: &[Segment]| resolve(c, &scope, 0).unwrap_or_default();
            b.items
                .iter()
                .map(|it| match it {
                    Item::Text { content, .. } => vec![show(content)],
                    Item::Row { cells, .. } => cells.iter().map(|c| show(&c.content)).collect(),
                    Item::Object(Object { shape, .. }) => match shape {
                        Shape::Text(b) => vec![show(&b.content)],
                        Shape::Image(i) => vec![show(&i.content)],
                        Shape::Barcode(b) => bars(b.symbology, &show(&b.content)),
                        Shape::Chart(c) => picture(t, c, &scope, &faces),
                        Shape::Crosstab(c) => table(t, c, &scope, &faces),
                        Shape::Subreport(s) => nested(t, s, &scope, fonts),
                        Shape::Line { .. } | Shape::Rect { .. } => Vec::new(),
                    },
                    Item::Rule { .. } | Item::Space { .. } => Vec::new(),
                })
                .collect()
        })
        .collect())
}

/// A chart as the surface draws it: its shapes and labels as JSON. One that
/// cannot be made is nothing and why.
fn picture(t: &Template, c: &ChartBox, scope: &Scope, faces: &Faces) -> Vec<String> {
    let named = t.style_or_default(c.style.as_deref());
    let style = match c.style {
        None => chart::small(&named),
        Some(_) => named.clone(),
    };
    let drawn = match chart::plan(c, &style, scope, faces, 0) {
        Ok(Ok(Some((drawn, _)))) => drawn,
        Ok(Ok(None)) => return vec![String::new()],
        Ok(Err(message)) => return vec![String::new(), message],
        Err(e) => return vec![String::new(), e.message],
    };
    let shapes = drawn.shapes.iter().map(|m| {
        json!({
            "d": chart::svg_path(&m.path),
            "fill": m.fill.map_or("none".to_string(), |(c, _)| c.to_hex()),
            "opacity": m.fill.map_or(1.0, |(_, o)| o),
            "stroke": m.stroke.map_or("none".to_string(), |(c, _)| c.to_hex()),
            "width": m.stroke.map_or(0.0, |(_, w)| w),
        })
    });
    let labels = drawn.labels.iter().map(|l| {
        json!({
            "x": l.x, "y": l.y, "up": l.up, "text": l.text, "font": l.font,
            "size": l.size_pt * MM_PER_PT, "color": l.color.to_hex(),
        })
    });
    let all = json!({
        "shapes": shapes.collect::<Vec<_>>(),
        "labels": labels.collect::<Vec<_>>(),
    });
    vec![all.to_string()]
}

/// A crosstab as the surface draws it, in the same words as a chart: as much
/// as its box holds, and how tall all of it is.
fn table(t: &Template, c: &CrosstabBox, scope: &Scope, faces: &Faces) -> Vec<String> {
    let cell = match c.style.as_deref() {
        None => chart::small(&t.style_or_default(None)),
        named => t.style_or_default(named),
    };
    let or_cell = |named: &Option<String>| match named {
        None => cell.clone(),
        named => t.style_or_default(named.as_deref()),
    };
    let styles = crosstab::Styles {
        head: or_cell(&c.head),
        total: or_cell(&c.totals),
        cell: cell.clone(),
    };
    let whole = match crosstab::plan(c, &styles, scope, faces, 0) {
        Ok(Ok(Some(whole))) => whole,
        Ok(Ok(None)) => return vec![String::new()],
        Ok(Err(message)) => return vec![String::new(), message],
        Err(e) => return vec![String::new(), e.message],
    };
    let (piece, _) = whole.piece(Cursor::default(), c.h);
    let fills = piece.fills.iter().map(|([x, y, w, h], fill)| {
        json!({
            "d": format!("M{x:.3} {y:.3}h{w:.3}v{h:.3}h-{w:.3}z"), "fill": fill.to_hex(),
            "opacity": 1.0, "stroke": "none", "width": 0.0,
        })
    });
    let lines = piece.lines.iter().map(|([x1, y1, x2, y2], w)| {
        json!({
            "d": format!("M{x1:.3} {y1:.3}L{x2:.3} {y2:.3}"), "fill": "none", "opacity": 1.0,
            "stroke": c.color.to_hex(), "width": w,
        })
    });
    let mut labels = Vec::new();
    for r in &piece.rows {
        for l in &r.texts {
            let chars = r.cells[l.cell].chars().skip(l.start).take(l.end - l.start);
            labels.push(json!({
                "x": l.x, "y": r.y + l.y, "up": false, "text": chars.collect::<String>(),
                "font": l.font, "size": l.size_pt * MM_PER_PT, "color": l.color.to_hex(),
            }));
        }
    }
    let all = json!({
        "shapes": fills.chain(lines).collect::<Vec<_>>(), "labels": labels,
        "tall": whole.height(),
    });
    vec![all.to_string()]
}

/// A subreport as the surface draws it: as much as its box holds, as SVG,
/// and how tall all of it is, or nothing when no page is.
fn nested(t: &Template, s: &SubreportBox, scope: &Scope, fonts: &FontStore) -> Vec<String> {
    let (out, tall) = match compile::sketch(t, s, scope, fonts, t.page.h) {
        Ok(Some(drawn)) => drawn,
        Ok(None) => return vec![String::new()],
        Err(e) => return vec![String::new(), e.message],
    };
    let all = json!({
        "svg": page_svg(&out, 0).unwrap_or_default(),
        "tall": tall.is_finite().then_some(tall),
    });
    vec![all.to_string()]
}

/// A barcode as the surface draws it: the value, how many modules wide and
/// tall it is, and their path. One that cannot be made is its value and why.
fn bars(kind: Symbology, value: &str) -> Vec<String> {
    if value.is_empty() {
        return vec![String::new()];
    }
    match barcode::encode(kind, value) {
        Ok(s) => vec![
            s.text,
            s.w.to_string(),
            s.h.to_string(),
            modules_path(&s.dark),
        ],
        Err(message) => vec![value.to_string(), message],
    }
}

/// A subreport as a template of its own, with what it is given the first
/// time it prints: its document, when that is not the report's, and its
/// parameters. One that prints nowhere is as wide as the page.
pub struct Inside {
    pub template: Template,
    pub data: Option<Value>,
    pub given: Value,
}

pub fn inside(t: &Template, data: &Value, given: &Value, name: &str) -> Result<Inside> {
    let Some(r) = t.report(name) else {
        return Err(Error::new(format!("there is no `@report {name}`")));
    };
    let mut uses = t.bands.iter().flat_map(|b| {
        b.items.iter().filter_map(move |i| match i {
            Item::Object(Object {
                shape: Shape::Subreport(s),
                line,
                ..
            }) if s.report == name => Some((b, s, *line)),
            _ => None,
        })
    });
    let Some((band, s, line)) = uses.next() else {
        return Ok(Inside {
            template: t.inside(r, t.page.content_width()),
            data: None,
            given: Value::Null,
        });
    };
    let input = Input::new(t, data, given)?;
    let first = First::of(t, band, &input, data);
    let (given, data) = compile::asked(s, &first.scope(&input, data), line)?;
    let mut template = t.inside(r, s.w);
    // Numbers read as they do around it.
    let reads = |(k, _): &&(String, Vec<Segment>)| k == "locale" || k == "lang";
    template.meta = t.meta.iter().filter(reads).cloned().collect();
    Ok(Inside {
        template,
        data,
        given,
    })
}

/// Where an expression being tried belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// Outside any band.
    Report,
    Band(usize),
    /// In a `@data`: its filter, a group or a sort key.
    Set(usize),
}

/// What an expression comes to for the first record of where it belongs.
pub fn probe(t: &Template, data: &Value, given: &Value, at: At, source: &str) -> Result<String> {
    let e = crate::parse::expression(source, 0)?;
    if let Some((i, d)) = match at {
        At::Set(i) => t.data.get(i).map(|d| (i, d)),
        _ => None,
    } {
        // Only what is declared above: that is all a data set can see, and
        // the set itself may be what is being mended.
        let mut above = t.clone();
        above.data.truncate(i);
        let input = Input::new(&above, data, given)?;
        let base = input.scope(data);
        let rows = expr::rows_at(&d.source, &base, d.line)?;
        let scope = Scope {
            rows: &rows,
            row: Some(rows.first().unwrap_or(&Value::Null)),
            ..base
        };
        return Ok(plain(&expr::eval(&e, &scope, 0)?, input.locale));
    }
    let input = Input::new(t, data, given)?;
    let first = match at {
        At::Band(i) if i < t.bands.len() => First::of(t, &t.bands[i], &input, data),
        _ => First::default(),
    };
    let v = expr::eval(&e, &first.scope(&input, data), 0)?;
    Ok(plain(&v, input.locale))
}

/// What the first instance of a band sees.
#[derive(Default)]
struct First<'a> {
    rows: Cow<'a, [Value]>,
    /// A band that iterates something empty still gets a record, a null one:
    /// its fields are blank, not an error.
    row: Option<Value>,
    groups: Vec<(&'a str, &'a [Value])>,
    /// Where running totals have got to: the record above, or the last of
    /// the rows in a band that has none.
    reached: Vec<&'a Value>,
}

impl<'a> First<'a> {
    fn of(t: &'a Template, b: &Band, input: &'a Input, data: &'a Value) -> First<'a> {
        let base = input.scope(data);
        let get = |e: &Option<expr::Expr>| {
            let rows = e.as_ref().map(|e| expr::rows_at(e, &base, 0));
            rows.and_then(|r| r.ok()).unwrap_or_default()
        };
        let mut groups = Vec::new();
        if let Some(set) = t.set_of(b) {
            // A group band sees its own group and those around it.
            let depth = match b.group.as_ref().and_then(|g| t.group(g)) {
                Some((_, level)) => level + 1,
                None => set.groups.len(),
            };
            let all = input.sets.rows_of(&set.name);
            let mut nodes = input.sets.groups_of(&set.name);
            for g in &set.groups[..depth] {
                let rows = nodes.first().map_or(&[][..], |n| &all[n.start..n.end]);
                groups.push((g.name.as_str(), rows));
                nodes = nodes.first().map_or(&[], |n| &n.inner);
            }
        }
        if b.kind.is_group() {
            let rows = groups.last().map_or(&[][..], |(_, rows)| rows);
            let row = match b.kind {
                BandKind::GroupFooter => rows.last(),
                _ => rows.first(),
            };
            return First {
                row: Some(row.cloned().unwrap_or(Value::Null)),
                rows: Cow::Borrowed(rows),
                reached: row.into_iter().collect(),
                groups,
            };
        }
        let source = b.source.is_some().then(|| get(&b.source));
        let over = get(&b.over);
        let at = match (&source, &over) {
            (Some(Cow::Borrowed(rows)), _) => rows.first(),
            (None, Cow::Borrowed(rows)) => rows.last(),
            _ => None,
        };
        First {
            rows: over,
            reached: at.into_iter().collect(),
            row: source.map(|r| r.first().cloned().unwrap_or(Value::Null)),
            groups,
        }
    }

    fn scope<'s>(&'s self, input: &'s Input, data: &'s Value) -> Scope<'s> {
        Scope {
            rows: &self.rows,
            row: self.row.as_ref(),
            groups: &self.groups,
            reached: &self.reached,
            ..input.scope(data)
        }
    }
}

/// Turn a flowing band into a placed one that prints the same: every item
/// becomes an object where it was, tall enough for one line and free to
/// grow, so what is under it still moves down when a text wraps.
///
/// Two things do not carry over, because a placed band cannot say them: the
/// band no longer splits across pages, and an item that prints nothing
/// leaves its space.
pub fn place(t: &mut Template, band: usize, fonts: &FontStore) -> Result<()> {
    let faces = fonts.faces()?;
    let width = t.page.content_width();
    let Some(b) = t.bands.get(band) else {
        return Err(Error::new(format!("there is no band {}", band + 1)));
    };
    if b.h.is_some() {
        return Err(Error::at(b.line, "this band is already placed"));
    }

    let mut y = 0.0;
    let mut items = Vec::new();
    for item in &b.items {
        let mut comments = item.comments().clone();
        let mut push = |x: Mm, y: Mm, shape: Shape, grow: bool| {
            items.push(Item::Object(Object {
                x,
                y,
                shape,
                grow,
                when: item.when().cloned(),
                line: 0,
                comments: std::mem::take(&mut comments),
            }))
        };
        match item {
            Item::Text {
                style,
                align,
                content,
                ..
            } => {
                let h = line_height(t, &faces, style.as_ref())?;
                let text = TextBox {
                    w: width,
                    h,
                    style: style.clone(),
                    align: *align,
                    content: content.clone(),
                    ..TextBox::default()
                };
                push(0.0, y, Shape::Text(text), true);
                y += h;
            }
            Item::Row { style, cells, .. } => {
                let mut h: Mm = 0.0;
                for c in cells {
                    h = h.max(line_height(t, &faces, c.style.as_ref().or(style.as_ref()))?);
                }
                let mut x = 0.0;
                for c in cells {
                    let text = TextBox {
                        w: c.w,
                        h,
                        style: c.style.clone().or_else(|| style.clone()),
                        align: c.align,
                        content: c.content.clone(),
                        ..TextBox::default()
                    };
                    push(x, y, Shape::Text(text), true);
                    x += c.w;
                }
                y += h;
            }
            Item::Rule {
                stroke_pt, color, ..
            } => {
                let thick = stroke_pt * MM_PER_PT;
                let mid = y + thick / 2.0;
                let line = Shape::Line {
                    x2: width,
                    y2: mid,
                    stroke_pt: *stroke_pt,
                    color: *color,
                };
                push(0.0, mid, line, false);
                y += thick;
            }
            Item::Space { h, .. } => y += h,
            Item::Object(_) => {}
        }
    }
    let b = &mut t.bands[band];
    // A band of nothing still needs a height to be a placed one.
    b.h = Some(if y > 0.0 { y } else { 10.0 });
    b.items = items;
    Ok(())
}

fn line_height(t: &Template, faces: &Faces, style: Option<&String>) -> Result<Mm> {
    let style = t.style_or_default(style.map(String::as_str));
    Ok(faces.metrics(&style.font, style.size_pt)?.height())
}
