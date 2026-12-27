//! A [`Template`] as the JSON the designer edits, and back.
//!
//! The page holds the whole model and changes it freely — many objects at
//! once, undo as a list of models — and the engine reads it back as a
//! template. Expressions and texts with `{{ … }}` are strings here, because
//! that is what a person types. Reading is checked twice: here for the
//! shape, and by the parser itself, which reads the text the model writes
//! to, so the designer cannot save what the engine would refuse.

use primelayout_core::expr::Expr;
use primelayout_core::model::*;
use primelayout_core::parse::{self, MAX_EXPR_CHARS};
use primelayout_core::to_source;
use serde_json::{json, Value};

/// Why a model is not a template, and which object is to blame.
#[derive(Debug, Clone, Default)]
pub struct Problem {
    pub message: String,
    pub band: Option<usize>,
    pub item: Option<usize>,
    /// The data set, when that is where it is.
    pub set: Option<usize>,
    /// The subreport all of those are in, by name.
    pub report: Option<String>,
}

type Read<T> = Result<T, String>;

// --------------------------------------------------------------- to the page

pub fn to_json(t: &Template) -> Value {
    json!({
        "version": t.version.magic(),
        "leading": t.leading,
        "meta": t.meta.iter().map(|(k, v)| json!([k, text(v)])).collect::<Vec<_>>(),
        "metaComments": t.meta_comments,
        "fonts": t.fonts.iter().map(|f| json!({
            "id": f.id, "families": f.families, "style": f.style, "file": f.file,
            "comments": f.comments,
        })).collect::<Vec<_>>(),
        "styles": t.styles.iter().map(|(name, s)| json!({
            "name": name, "font": s.font, "size": s.size_pt, "color": s.color.to_hex(),
            "leading": s.leading, "align": align(s.align), "role": s.role.tag(),
            "comments": s.comments,
        })).collect::<Vec<_>>(),
        "page": {
            "w": t.page.w, "h": t.page.h, "keyword": t.page.size_keyword,
            "top": t.page.margin.top, "right": t.page.margin.right,
            "bottom": t.page.margin.bottom, "left": t.page.margin.left,
            "comments": t.page_comments,
        },
        "images": t.images.iter().map(|i| json!({
            "name": i.name, "data": &*i.data, "comments": i.comments,
        })).collect::<Vec<_>>(),
        "params": t.params.iter().map(param).collect::<Vec<_>>(),
        "data": t.data.iter().map(data_set).collect::<Vec<_>>(),
        "reports": t.reports.iter().map(|r| json!({
            "name": r.name, "comments": r.comments,
            "params": r.params.iter().map(param).collect::<Vec<_>>(),
            "data": r.data.iter().map(data_set).collect::<Vec<_>>(),
            "bands": r.bands.iter().map(band).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "bands": t.bands.iter().map(band).collect::<Vec<_>>(),
        "trailing": t.trailing,
    })
}

fn param(p: &Param) -> Value {
    json!({
        "name": p.name, "type": p.kind.keyword(), "label": p.label,
        "default": p.default_text(), "comments": p.comments,
    })
}

fn data_set(d: &DataSet) -> Value {
    json!({
        "name": d.name, "source": d.source.to_string(), "where": expr(&d.filter),
        "groups": d.groups.iter().map(|g| json!({
            "name": g.name, "by": g.by.to_string(), "order": g.order.keyword(),
            "orderBy": expr(&g.order_by), "first": expr(&g.first),
            "together": g.together, "repeat": g.repeat, "newPage": g.new_page,
        })).collect::<Vec<_>>(),
        "sort": d.sort.iter().map(|k| json!({
            "by": k.by.to_string(), "desc": k.desc,
        })).collect::<Vec<_>>(),
        "comments": d.comments,
    })
}

fn band(b: &Band) -> Value {
    json!({
        "kind": b.kind.keyword(), "group": b.group, "source": expr(&b.source), "over": expr(&b.over), "h": b.h,
        "fill": hex(b.fill), "when": expr(&b.when), "comments": b.comments,
        "items": b.items.iter().map(item).collect::<Vec<_>>(),
    })
}

fn item(it: &Item) -> Value {
    let mut v = match it {
        Item::Text {
            style,
            align: a,
            content,
            ..
        } => json!({ "kind": "text", "style": style, "align": a.map(align),
                     "content": text(content) }),
        Item::Row {
            style,
            header,
            cells,
            ..
        } => json!({
            "kind": "row", "style": style, "header": header,
            "cells": cells.iter().map(|c| json!({
                "w": c.w, "style": c.style, "align": c.align.map(align),
                "content": text(&c.content), "comments": c.comments,
            })).collect::<Vec<_>>(),
        }),
        Item::Rule {
            stroke_pt, color, ..
        } => json!({ "kind": "rule", "stroke": stroke_pt, "color": color.to_hex() }),
        Item::Space { h, .. } => json!({ "kind": "space", "h": h }),
        Item::Object(o) => object(o),
    };
    v["when"] = json!(it.when().map(ToString::to_string));
    v["comments"] = json!(it.comments());
    v
}

/// A placed text is a `box` here, so that a kind alone says whether an item
/// flows or is placed.
fn object(o: &Object) -> Value {
    let mut v = match &o.shape {
        Shape::Text(b) => json!({
            "kind": "box", "w": b.w, "h": b.h, "style": b.style, "font": b.font,
            "size": b.size_pt, "color": hex(b.color), "align": b.align.map(align),
            "valign": b.valign.keyword(), "fill": hex(b.fill), "content": text(&b.content),
        }),
        Shape::Line {
            x2,
            y2,
            stroke_pt,
            color,
        } => json!({
            "kind": "line", "x2": x2, "y2": y2, "stroke": stroke_pt, "color": color.to_hex(),
        }),
        Shape::Rect {
            w,
            h,
            stroke_pt,
            color,
            fill,
        } => json!({
            "kind": "rect", "w": w, "h": h, "stroke": stroke_pt, "color": color.to_hex(),
            "fill": hex(*fill),
        }),
        Shape::Image(i) => json!({
            "kind": "image", "w": i.w, "h": i.h, "src": i.src, "stretch": i.stretch,
            "align": align(i.align), "valign": i.valign.keyword(), "alt": expr(&i.alt),
            "content": text(&i.content),
        }),
        Shape::Barcode(b) => json!({
            "kind": "barcode", "w": b.w, "h": b.h, "type": b.symbology.keyword(),
            "color": b.color.to_hex(), "fill": hex(b.fill), "caption": b.caption,
            "style": b.style, "content": text(&b.content),
        }),
        Shape::Chart(c) => json!({
            "kind": "chart", "w": c.w, "h": c.h, "type": c.kind.keyword(),
            "source": expr(&c.source), "by": c.by.to_string(), "series": expr(&c.series),
            "values": c.values.iter().map(|v| json!({
                "of": v.of.to_string(), "name": text(&v.name), "comments": v.comments,
            })).collect::<Vec<_>>(),
            "order": c.order.map(Order::keyword), "first": expr(&c.first),
            "others": expr(&c.others), "stacked": c.stacked, "percent": c.percent,
            "labels": c.labels, "legend": c.legend.map(Legend::keyword),
            "colors": c.colors.iter().map(|c| c.to_hex()).collect::<Vec<_>>(),
            "fill": hex(c.fill), "style": c.style, "content": text(&c.title),
        }),
        Shape::Crosstab(c) => json!({
            "kind": "crosstab", "w": c.w, "h": c.h, "source": expr(&c.source),
            "rows": c.rows.iter().map(axis).collect::<Vec<_>>(),
            "columns": c.columns.iter().map(axis).collect::<Vec<_>>(),
            "values": c.values.iter().map(|v| json!({
                "of": v.of.to_string(), "name": text(&v.name),
                "share": v.share.map(Share::keyword), "comments": v.comments,
            })).collect::<Vec<_>>(),
            "cell": c.cell, "stretch": c.stretch, "style": c.style, "head": c.head,
            "totals": c.totals, "grid": c.grid.keyword(), "color": c.color.to_hex(),
            "fill": hex(c.fill), "headFill": hex(c.head_fill), "totalFill": hex(c.total_fill),
        }),
        Shape::Subreport(s) => json!({
            "kind": "subreport", "w": s.w, "h": s.h, "report": s.report,
            "data": expr(&s.data),
            "params": s.params.iter().map(|p| json!({
                "name": p.name, "of": p.of.to_string(), "comments": p.comments,
            })).collect::<Vec<_>>(),
        }),
    };
    v["x"] = json!(o.x);
    v["y"] = json!(o.y);
    v["grow"] = json!(o.grow);
    v
}

fn axis(a: &Axis) -> Value {
    json!({
        "by": a.by.to_string(), "orderBy": expr(&a.order_by), "order": a.order.keyword(),
        "first": expr(&a.first), "others": expr(&a.others), "total": expr(&a.total),
        "name": text(&a.name), "comments": a.comments,
    })
}

fn text(content: &[Segment]) -> String {
    let each = content.iter().map(|s| match s {
        Segment::Lit(l) => l.clone(),
        Segment::Expr(e) => format!("{{{{ {e} }}}}"),
    });
    each.collect()
}

fn expr(e: &Option<Expr>) -> Option<String> {
    e.as_ref().map(ToString::to_string)
}

fn hex(c: Option<Color>) -> Option<String> {
    c.map(Color::to_hex)
}

fn align(a: Align) -> &'static str {
    match a {
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
    }
}

// ------------------------------------------------------------- from the page

/// Read a model back, and check it the way a file is checked.
pub fn from_json(v: &Value) -> Result<Template, Problem> {
    let t = read(v)?;
    // Line numbers in this text mean nothing to someone looking at objects,
    // but they do say which one: the writer put each on a line of its own.
    let source = to_source(&t);
    parse::parse(&source).map_err(|e| Problem {
        message: e.message,
        ..locate(&source, e.line)
    })
}

/// Which band and item, or data set, a line of canonical source belongs to.
fn locate(source: &str, line: usize) -> Problem {
    let mut at = Problem::default();
    let (mut bands, mut sets) = (0, 0);
    let mut report = None;
    for l in source.lines().take(line) {
        if l.starts_with('@') && (report.is_some() || l.starts_with("@report ")) {
            report = l.strip_prefix("@report ").map(str::to_string);
            (bands, sets) = (0, 0);
        }
        // The sections of a subreport are one step further in.
        let l = match report {
            Some(_) => l.strip_prefix("  ").unwrap_or(l),
            None => l,
        };
        if l.starts_with('@') {
            at = Problem {
                report: report.clone(),
                ..Problem::default()
            };
            if l.starts_with("@band") {
                at.band = Some(bands);
                bands += 1;
            } else if l.starts_with("@data") {
                at.set = Some(sets);
                sets += 1;
            }
        } else if at.band.is_some() && l.starts_with("  ") {
            let own = !l.starts_with("   ") && !l.trim_start().starts_with("//");
            if own {
                at.item = Some(at.item.map_or(0, |i| i + 1));
            }
        }
    }
    at
}

fn read(v: &Value) -> Result<Template, Problem> {
    let plain = |message: String| Problem {
        message,
        ..Problem::default()
    };
    let (data, bands) = read_printed(v)?;
    let mut reports = Vec::new();
    // Work kept by a version of the page that had none.
    let all = v["reports"].as_array().map_or(&[][..], Vec::as_slice);
    for r in all {
        let name = word(r.get("name"), "a subreport's name").map_err(plain)?;
        let inside = |p: Problem| Problem {
            report: Some(name.clone()),
            ..p
        };
        let (data, bands) = read_printed(r).map_err(inside)?;
        let params = read_params(r).map_err(|m| inside(plain(m)))?;
        reports.push(Report {
            params,
            data,
            bands,
            line: 0,
            comments: comments(&r["comments"]).map_err(plain)?,
            name,
        });
    }
    let t = read_rest(v, data, bands).map_err(plain)?;
    Ok(Template { reports, ..t })
}

/// The data sets and bands of a template, or of a subreport.
fn read_printed(v: &Value) -> Result<(Vec<DataSet>, Vec<Band>), Problem> {
    let plain = |message: String| Problem {
        message,
        ..Problem::default()
    };
    let mut bands = Vec::new();
    for (i, b) in list(v, "bands").map_err(plain)?.iter().enumerate() {
        let mut items = Vec::new();
        for (j, it) in list(b, "items").map_err(plain)?.iter().enumerate() {
            items.push(read_item(it).map_err(|message| Problem {
                message,
                band: Some(i),
                item: Some(j),
                ..Problem::default()
            })?);
        }
        bands.push(read_band(b, items).map_err(|message| Problem {
            message,
            band: Some(i),
            ..Problem::default()
        })?);
    }
    let mut data = Vec::new();
    for (i, d) in list(v, "data").map_err(plain)?.iter().enumerate() {
        data.push(read_set(d).map_err(|message| Problem {
            message,
            set: Some(i),
            ..Problem::default()
        })?);
    }
    Ok((data, bands))
}

fn read_rest(v: &Value, data: Vec<DataSet>, bands: Vec<Band>) -> Read<Template> {
    let mut meta = Vec::new();
    for pair in list(v, "meta")? {
        let key = word(pair.get(0), "a `@meta` key")?;
        meta.push((key, segments(pair.get(1))?));
    }
    let mut fonts = Vec::new();
    for f in list(v, "fonts")? {
        let families = list(f, "families")?.iter();
        fonts.push(FontDecl {
            id: word(f.get("id"), "a font id")?,
            families: families.map(one_line).filter(|s| !s.is_empty()).collect(),
            style: one_line(&f["style"]),
            file: some_text(&f["file"]),
            line: 0,
            comments: comments(&f["comments"])?,
        });
    }
    let mut styles = std::collections::BTreeMap::new();
    for s in list(v, "styles")? {
        let name = word(s.get("name"), "a style name")?;
        let style = Style {
            font: word(s.get("font"), "a style's font")?,
            size_pt: number(s, "size")?,
            color: color(&s["color"])?.unwrap_or(Color::BLACK),
            leading: number(s, "leading")?,
            align: opt_align(&s["align"])?.unwrap_or_default(),
            role: role(&s["role"])?,
            comments: comments(&s["comments"])?,
        };
        if styles.insert(name.clone(), style).is_some() {
            return Err(format!("two styles are called `{name}`"));
        }
    }
    let mut images = Vec::new();
    for i in list(v, "images")? {
        images.push(ImageDecl {
            name: word(i.get("name"), "an image's name")?,
            data: one_line(&i["data"]).into(),
            line: 0,
            comments: comments(&i["comments"])?,
        });
    }
    let p = &v["page"];
    let keyword = ["A4", "A5", "Letter", "Legal"]
        .into_iter()
        .find(|k| p["keyword"].as_str() == Some(k));
    let version = v["version"].as_str().and_then(Version::parse);
    Ok(Template {
        version: version.ok_or("this is not a PrimeLayout model")?,
        leading: comments(&v["leading"])?,
        meta,
        meta_comments: comments(&v["metaComments"])?,
        fonts,
        styles,
        page: PageSetup {
            w: number(p, "w")?,
            h: number(p, "h")?,
            size_keyword: keyword,
            margin: Margin {
                top: number(p, "top")?,
                right: number(p, "right")?,
                bottom: number(p, "bottom")?,
                left: number(p, "left")?,
            },
        },
        page_comments: comments(&p["comments"])?,
        images,
        params: read_params(v)?,
        data,
        reports: Vec::new(),
        bands,
        trailing: comments(&v["trailing"])?,
    })
}

fn read_params(v: &Value) -> Read<Vec<Param>> {
    let mut params = Vec::new();
    for p in list(v, "params")? {
        let kind = one_line(&p["type"]);
        let mut param = Param {
            name: word(p.get("name"), "a parameter's name")?,
            kind: ParamKind::parse(&kind).ok_or_else(|| format!("unknown type `{kind}`"))?,
            label: some_text(&p["label"]),
            default: None,
            line: 0,
            comments: comments(&p["comments"])?,
        };
        param.default = param.value(&p["default"], 0).map_err(|e| e.message)?;
        params.push(param);
    }
    Ok(params)
}

fn read_set(d: &Value) -> Read<DataSet> {
    let name = word(d.get("name"), "a data set's name")?;
    let needed = |v: &Value, what: &str| {
        read_expr(v)?.ok_or_else(|| format!("{what} of `{name}` needs an expression"))
    };
    let mut groups = Vec::new();
    for g in list(d, "groups")? {
        let order = one_line(&g["order"]);
        groups.push(Group {
            name: word(g.get("name"), "a group's name")?,
            by: needed(&g["by"], "a group")?,
            order_by: read_expr(&g["orderBy"])?,
            first: read_expr(&g["first"])?,
            order: Order::parse(&order).ok_or_else(|| format!("unknown order `{order}`"))?,
            together: g["together"] == json!(true),
            repeat: g["repeat"] == json!(true),
            new_page: g["newPage"] == json!(true),
            line: 0,
        });
    }
    let mut sort = Vec::new();
    for k in list(d, "sort")? {
        sort.push(SortKey {
            by: needed(&k["by"], "a sort key")?,
            desc: k["desc"] == json!(true),
            line: 0,
        });
    }
    Ok(DataSet {
        source: needed(&d["source"], "the source")?,
        filter: read_expr(&d["where"])?,
        groups,
        sort,
        line: 0,
        comments: comments(&d["comments"])?,
        name,
    })
}

fn read_band(b: &Value, items: Vec<Item>) -> Read<Band> {
    let kind = one_line(&b["kind"]);
    let kind = BandKind::parse(&kind).ok_or_else(|| format!("unknown band `{kind}`"))?;
    Ok(Band {
        group: match kind.is_group() {
            true => Some(word(b.get("group"), "a section's group")?),
            false => None,
        },
        kind,
        source: read_expr(&b["source"])?,
        over: read_expr(&b["over"])?,
        h: opt_number(b, "h")?,
        fill: color(&b["fill"])?,
        when: read_expr(&b["when"])?,
        items,
        line: 0,
        comments: comments(&b["comments"])?,
    })
}

fn read_item(v: &Value) -> Read<Item> {
    let when = read_expr(&v["when"])?;
    let line = 0;
    let comments_ = comments(&v["comments"])?;
    let stroke = || number(v, "stroke");
    let ink = || Ok::<_, String>(color(&v["color"])?.unwrap_or(parse::RULE_COLOR));
    let shape = match v["kind"].as_str().unwrap_or_default() {
        "text" => {
            return Ok(Item::Text {
                style: style_ref(&v["style"])?,
                align: opt_align(&v["align"])?,
                content: segments(v.get("content"))?,
                when,
                line,
                comments: comments_,
            })
        }
        "row" => {
            let mut cells = Vec::new();
            for c in list(v, "cells")? {
                cells.push(CellDef {
                    w: number(c, "w")?,
                    style: style_ref(&c["style"])?,
                    align: opt_align(&c["align"])?,
                    content: segments(c.get("content"))?,
                    line,
                    comments: comments(&c["comments"])?,
                });
            }
            return Ok(Item::Row {
                style: style_ref(&v["style"])?,
                header: v["header"] == json!(true),
                cells,
                when,
                line,
                comments: comments_,
            });
        }
        "rule" => {
            return Ok(Item::Rule {
                stroke_pt: stroke()?,
                color: ink()?,
                when,
                line,
                comments: comments_,
            })
        }
        "space" => {
            return Ok(Item::Space {
                h: number(v, "h")?,
                when,
                line,
                comments: comments_,
            })
        }
        "box" => Shape::Text(TextBox {
            w: number(v, "w")?,
            h: number(v, "h")?,
            style: style_ref(&v["style"])?,
            font: style_ref(&v["font"])?,
            size_pt: opt_number(v, "size")?,
            color: color(&v["color"])?,
            align: opt_align(&v["align"])?,
            valign: valign(&v["valign"])?,
            fill: color(&v["fill"])?,
            content: segments(v.get("content"))?,
        }),
        "line" => Shape::Line {
            x2: number(v, "x2")?,
            y2: number(v, "y2")?,
            stroke_pt: stroke()?,
            color: ink()?,
        },
        "rect" => Shape::Rect {
            w: number(v, "w")?,
            h: number(v, "h")?,
            stroke_pt: stroke()?,
            color: ink()?,
            fill: color(&v["fill"])?,
        },
        "image" => Shape::Image(ImageBox {
            w: number(v, "w")?,
            h: number(v, "h")?,
            src: style_ref(&v["src"])?,
            content: segments(v.get("content"))?,
            stretch: v["stretch"] == json!(true),
            align: opt_align(&v["align"])?.unwrap_or_default(),
            valign: valign(&v["valign"])?,
            alt: read_expr(&v["alt"])?,
        }),
        "barcode" => {
            let kind = one_line(&v["type"]);
            Shape::Barcode(BarcodeBox {
                w: number(v, "w")?,
                h: number(v, "h")?,
                symbology: Symbology::parse(&kind)
                    .ok_or_else(|| format!("unknown barcode `{kind}`"))?,
                color: color(&v["color"])?.unwrap_or(Color::BLACK),
                fill: color(&v["fill"])?,
                caption: v["caption"] == json!(true),
                style: style_ref(&v["style"])?,
                content: segments(v.get("content"))?,
            })
        }
        "chart" => Shape::Chart(Box::new(read_chart(v)?)),
        "crosstab" => Shape::Crosstab(Box::new(read_crosstab(v, ink()?)?)),
        "subreport" => {
            let mut params = Vec::new();
            for p in list(v, "params")? {
                let name = word(p.get("name"), "a parameter's name")?;
                let of = read_expr(&p["of"])?;
                params.push(GivenParam {
                    of: of.ok_or_else(|| format!("the parameter `{name}` needs an expression"))?,
                    name,
                    line,
                    comments: comments(&p["comments"])?,
                });
            }
            Shape::Subreport(SubreportBox {
                w: number(v, "w")?,
                h: number(v, "h")?,
                report: word(v.get("report"), "a subreport's name")?,
                data: read_expr(&v["data"])?,
                params,
            })
        }
        other => return Err(format!("unknown object `{other}`")),
    };
    Ok(Item::Object(Object {
        x: number(v, "x")?,
        y: number(v, "y")?,
        shape,
        grow: v["grow"] == json!(true),
        when,
        line,
        comments: comments_,
    }))
}

fn read_crosstab(v: &Value, lines: Color) -> Read<CrosstabBox> {
    let axes = |key: &str| {
        list(v, key)?
            .iter()
            .map(read_axis)
            .collect::<Read<Vec<_>>>()
    };
    let mut values = Vec::new();
    for m in list(v, "values")? {
        let share = match some_text(&m["share"]) {
            Some(s) => Some(Share::parse(&s).ok_or_else(|| format!("unknown share `{s}`"))?),
            None => None,
        };
        values.push(CrossValue {
            of: read_expr(&m["of"])?.ok_or("a crosstab's value needs an expression")?,
            share,
            name: segments(m.get("name"))?,
            line: 0,
            comments: comments(&m["comments"])?,
        });
    }
    let grid = one_line(&v["grid"]);
    Ok(CrosstabBox {
        w: number(v, "w")?,
        h: number(v, "h")?,
        source: read_expr(&v["source"])?,
        rows: axes("rows")?,
        columns: axes("columns")?,
        values,
        cell: opt_number(v, "cell")?,
        stretch: v["stretch"] == json!(true),
        style: style_ref(&v["style"])?,
        head: style_ref(&v["head"])?,
        totals: style_ref(&v["totals"])?,
        grid: Grid::parse(&grid).ok_or_else(|| format!("unknown grid `{grid}`"))?,
        color: lines,
        fill: color(&v["fill"])?,
        head_fill: color(&v["headFill"])?,
        total_fill: color(&v["totalFill"])?,
    })
}

fn read_axis(v: &Value) -> Read<Axis> {
    let order = one_line(&v["order"]);
    Ok(Axis {
        by: read_expr(&v["by"])?.ok_or("a crosstab needs something to go by")?,
        order_by: read_expr(&v["orderBy"])?,
        order: Order::parse(&order).ok_or_else(|| format!("unknown order `{order}`"))?,
        first: read_expr(&v["first"])?,
        others: read_expr(&v["others"])?,
        total: read_expr(&v["total"])?,
        name: segments(v.get("name"))?,
        line: 0,
        comments: comments(&v["comments"])?,
    })
}

fn read_chart(v: &Value) -> Read<ChartBox> {
    let kind = one_line(&v["type"]);
    let keyword = |key: &str| some_text(&v[key]);
    let legend = match keyword("legend") {
        Some(l) => Some(Legend::parse(&l).ok_or_else(|| format!("unknown legend `{l}`"))?),
        None => None,
    };
    let order = match keyword("order") {
        Some(o) => Some(Order::parse(&o).ok_or_else(|| format!("unknown order `{o}`"))?),
        None => None,
    };
    let mut values = Vec::new();
    for m in list(v, "values")? {
        values.push(ChartValue {
            of: read_expr(&m["of"])?.ok_or("a chart's value needs an expression")?,
            name: segments(m.get("name"))?,
            line: 0,
            comments: comments(&m["comments"])?,
        });
    }
    let mut colors = Vec::new();
    for c in list(v, "colors")? {
        colors.extend(color(c)?);
    }
    let on = |key: &str| v[key] == json!(true);
    Ok(ChartBox {
        w: number(v, "w")?,
        h: number(v, "h")?,
        kind: ChartKind::parse(&kind).ok_or_else(|| format!("unknown chart `{kind}`"))?,
        source: read_expr(&v["source"])?,
        by: read_expr(&v["by"])?.ok_or("a chart needs something to group by")?,
        series: read_expr(&v["series"])?,
        values,
        order,
        first: read_expr(&v["first"])?,
        others: read_expr(&v["others"])?,
        stacked: on("stacked") || on("percent"),
        percent: on("percent"),
        labels: on("labels"),
        legend,
        colors,
        fill: color(&v["fill"])?,
        style: style_ref(&v["style"])?,
        title: segments(v.get("content"))?,
    })
}

// -------------------------------------------------------------------- pieces

fn list<'a>(v: &'a Value, key: &str) -> Read<&'a Vec<Value>> {
    v[key]
        .as_array()
        .ok_or_else(|| format!("the model has no `{key}`"))
}

fn number(v: &Value, key: &str) -> Read<f64> {
    opt_number(v, key)?.ok_or_else(|| format!("`{key}` needs a number"))
}

fn opt_number(v: &Value, key: &str) -> Read<Option<f64>> {
    match &v[key] {
        Value::Null => Ok(None),
        n => match n.as_f64() {
            // Larger than any paper, and printed in full by the writer.
            Some(n) if n.abs() <= 100_000.0 => Ok(Some(n)),
            _ => Err(format!("`{key}` is not a usable number")),
        },
    }
}

/// A string that goes on one line of the file, whatever was pasted into it.
fn one_line(v: &Value) -> String {
    let s = v.as_str().unwrap_or_default();
    let flat = s.chars().map(|c| if c.is_control() { ' ' } else { c });
    flat.collect::<String>().trim().to_string()
}

fn some_text(v: &Value) -> Option<String> {
    Some(one_line(v)).filter(|s| !s.is_empty())
}

/// A name: something other lines can refer to, so without spaces.
fn word(v: Option<&Value>, what: &str) -> Read<String> {
    let s = v.map(one_line).unwrap_or_default();
    if s.is_empty() || s.contains([' ', ':', '|', '{', '}', '@']) {
        return Err(format!("{what} must be one word, found `{s}`"));
    }
    Ok(s)
}

fn style_ref(v: &Value) -> Read<Option<String>> {
    match some_text(v) {
        Some(_) => word(Some(v), "a name").map(Some),
        None => Ok(None),
    }
}

fn segments(v: Option<&Value>) -> Read<Vec<Segment>> {
    parse::segments(&v.map(one_line).unwrap_or_default(), 0).map_err(|e| e.message)
}

fn read_expr(v: &Value) -> Read<Option<Expr>> {
    let Some(s) = some_text(v) else {
        return Ok(None);
    };
    if s.len() > MAX_EXPR_CHARS {
        return Err(format!(
            "expression longer than {MAX_EXPR_CHARS} characters"
        ));
    }
    let inner = s.strip_prefix("{{").and_then(|s| s.strip_suffix("}}"));
    primelayout_core::expr::parse(inner.unwrap_or(&s).trim(), 0)
        .map(Some)
        .map_err(|e| e.message)
}

fn color(v: &Value) -> Read<Option<Color>> {
    some_text(v)
        .map(|s| parse::color(&s, 0).map_err(|e| e.message))
        .transpose()
}

fn opt_align(v: &Value) -> Read<Option<Align>> {
    some_text(v)
        .map(|s| Align::parse(&s).ok_or_else(|| format!("unknown alignment `{s}`")))
        .transpose()
}

fn valign(v: &Value) -> Read<VAlign> {
    match some_text(v) {
        Some(a) => VAlign::parse(&a).ok_or_else(|| format!("unknown alignment `{a}`")),
        None => Ok(VAlign::default()),
    }
}

fn role(v: &Value) -> Read<Role> {
    let s = one_line(v);
    match s.strip_prefix('h').and_then(|n| n.parse().ok()) {
        Some(level @ 1..=6) => Ok(Role::Heading(level)),
        _ if s == "p" => Ok(Role::Paragraph),
        _ => Err(format!("unknown role `{s}`")),
    }
}

fn comments(v: &Value) -> Read<Comments> {
    let Some(lines) = v.as_array() else {
        return Ok(Comments::new());
    };
    let lines = lines.iter().map(one_line);
    let all: Comments = lines.filter(|c| !c.is_empty()).collect();
    match all.iter().find(|c| !c.starts_with("//")) {
        Some(c) => Err(format!("a comment starts with `//`, found `{c}`")),
        None => Ok(all),
    }
}
