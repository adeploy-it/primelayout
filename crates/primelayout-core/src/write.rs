//! Writing a [`Template`] back out as `.plyt` source.
//!
//! The inverse of [`parse`](crate::parse), and the reason a graphical editor
//! can exist at all: the editor works on the model, and this turns the model
//! back into the file the CLI reads.
//!
//! Canonical, not faithful. Two templates that parse to the same model write
//! out byte-identical: sections in a fixed order, styles alphabetical, one
//! spelling per value, defaults left unsaid. That is the `gofmt` trade — a
//! person's own spacing is not preserved, and in exchange a template edited
//! in a designer and one edited by hand converge on the same text instead of
//! churning the diff every time the other tool touches it.
//!
//! Comments do survive: each one belongs to the node it stands above, so it
//! is written back above that node wherever the node has moved to. The one
//! exception is a comment inside a section body, between two `key: value`
//! lines — a key is not a node, so it joins the section's own block and
//! comes back above the header instead of where it sat. See [`Comments`].
//!
//! What it writes always parses back to the model it was given, which is the
//! property `tests/write.rs` pins: emitting is a fixed point.

use std::fmt::Write as _;

use crate::expr::Expr;
use crate::model::{
    Align, Axis, Band, BarcodeBox, CellDef, ChartBox, Color, CrosstabBox, DataSet, FontDecl, Grid,
    ImageBox, ImageDecl, Item, Object, Order, PageSetup, Param, ParamKind, Report, Segment, Shape,
    Style, Symbology, Template, TextBox, VAlign, Version,
};
use crate::parse::{RULE_COLOR, RULE_STROKE_PT};

/// Serialise a template as `.plyt` source.
pub fn to_source(t: &Template) -> String {
    let mut s = String::new();
    comments(&mut s, "", &t.leading);
    // An editor may have added something the declared version did not have.
    let version = match t.newer_feature() {
        Some(_) => Version::V0_2,
        None => t.version,
    };
    s.push_str(version.magic());
    s.push('\n');

    // An empty `@meta` still earns its header when something was written
    // above it, because dropping the section would drop the comment with it.
    if !t.meta.is_empty() || !t.meta_comments.is_empty() {
        s.push('\n');
        comments(&mut s, "", &t.meta_comments);
        s.push_str("@meta\n");
        for (k, v) in &t.meta {
            let _ = writeln!(s, "  {k}: {}", text(v));
        }
    }
    for f in &t.fonts {
        font(&mut s, f);
    }
    for (name, st) in &t.styles {
        style(&mut s, name, st);
    }
    page(&mut s, &t.page, &t.page_comments);
    for i in &t.images {
        image_decl(&mut s, i);
    }
    for p in &t.params {
        param(&mut s, p);
    }
    for d in &t.data {
        data_set(&mut s, d);
    }
    for r in &t.reports {
        report(&mut s, r);
    }
    for b in &t.bands {
        band(&mut s, b);
    }
    // Comments at the end of a file have nothing under them to belong to,
    // which is the only reason they are held apart from everything else.
    if !t.trailing.is_empty() {
        s.push('\n');
        comments(&mut s, "", &t.trailing);
    }
    s
}

/// A block of comments at one indent. They are stored verbatim, `//` and
/// all, so writing one back is a matter of putting the indent in front of it.
fn comments(s: &mut String, indent: &str, block: &[String]) {
    for c in block {
        let _ = writeln!(s, "{indent}{c}");
    }
}

fn font(s: &mut String, f: &FontDecl) {
    s.push('\n');
    comments(s, "", &f.comments);
    let _ = writeln!(s, "@font {}", f.id);
    // `@font Inter` already names its family; the parser fills that in, so
    // writing it back would be the emitter arguing with itself.
    if f.families.len() != 1 || f.families[0] != f.id {
        let _ = writeln!(s, "  family: {}", f.families.join(", "));
    }
    if f.style != "regular" {
        let _ = writeln!(s, "  style: {}", f.style);
    }
    if let Some(path) = &f.file {
        let _ = writeln!(s, "  file: {path}");
    }
}

fn style(s: &mut String, name: &str, st: &Style) {
    let d = Style::default();
    s.push('\n');
    comments(s, "", &st.comments);
    let _ = writeln!(s, "@style {name}");
    // The one key with no default: a style without a font does not parse.
    let _ = writeln!(s, "  font: {}", st.font);
    if st.size_pt != d.size_pt {
        let _ = writeln!(s, "  size: {}pt", num(st.size_pt));
    }
    if !same_color(st.color, d.color) {
        let _ = writeln!(s, "  color: {}", hex(st.color));
    }
    if st.leading != d.leading {
        let _ = writeln!(s, "  leading: {}", num(st.leading));
    }
    if st.align != d.align {
        let _ = writeln!(s, "  align: {}", align(st.align));
    }
    if st.role != d.role {
        let _ = writeln!(s, "  role: {}", st.role.tag());
    }
}

fn page(s: &mut String, p: &PageSetup, block: &[String]) {
    s.push('\n');
    comments(s, "", block);
    s.push_str("@page\n");
    match p.size_keyword {
        Some(kw) => {
            let _ = writeln!(s, "  size: {kw}");
        }
        None => {
            let _ = writeln!(s, "  size: {}mm {}mm", num(p.w), num(p.h));
        }
    }
    let m = &p.margin;
    if m.top == m.right && m.right == m.bottom && m.bottom == m.left {
        let _ = writeln!(s, "  margin: {}mm", num(m.top));
    } else {
        let _ = writeln!(
            s,
            "  margin: {}mm {}mm {}mm {}mm",
            num(m.top),
            num(m.right),
            num(m.bottom),
            num(m.left)
        );
    }
}

/// Characters of base64 per line: a picture is never read, but the file it
/// is in is, and a diff that says "one line changed" about a megabyte is one
/// no tool shows.
const DATA_WIDTH: usize = 100;

fn image_decl(s: &mut String, i: &ImageDecl) {
    s.push('\n');
    comments(s, "", &i.comments);
    let _ = writeln!(s, "@image {}", i.name);
    let mut rest = &*i.data;
    while !rest.is_empty() {
        let (line, tail) = rest.split_at_checked(DATA_WIDTH).unwrap_or((rest, ""));
        let _ = writeln!(s, "  data: {line}");
        rest = tail;
    }
}

fn param(s: &mut String, p: &Param) {
    s.push('\n');
    comments(s, "", &p.comments);
    let _ = writeln!(s, "@param {}", p.name);
    if p.kind != ParamKind::default() {
        let _ = writeln!(s, "  type: {}", p.kind.keyword());
    }
    if let Some(label) = &p.label {
        let _ = writeln!(s, "  label: {label}");
    }
    if let Some(v) = p.default_text() {
        let _ = writeln!(s, "  default: {v}");
    }
}

fn data_set(s: &mut String, d: &DataSet) {
    s.push('\n');
    comments(s, "", &d.comments);
    let _ = writeln!(s, "@data {}", d.name);
    let _ = writeln!(s, "  source: {{{{ {} }}}}", d.source);
    if let Some(e) = &d.filter {
        let _ = writeln!(s, "  where: {{{{ {e} }}}}");
    }
    for g in &d.groups {
        let _ = write!(s, "  group: {} by:{{{{ {} }}}}", g.name, g.by);
        if let Some(e) = &g.order_by {
            let _ = write!(s, " order:{{{{ {e} }}}}");
        }
        if g.order != Order::default() {
            let _ = write!(s, " {}", g.order.keyword());
        }
        match &g.first {
            Some(Expr::Num(n)) => drop(write!(s, " first:{n}")),
            Some(e) => drop(write!(s, " first:{{{{ {e} }}}}")),
            None => {}
        }
        for (on, flag) in [
            (g.together, "together"),
            (g.repeat, "repeat"),
            (g.new_page, "new-page"),
        ] {
            if on {
                let _ = write!(s, " {flag}");
            }
        }
        s.push('\n');
    }
    for k in &d.sort {
        let desc = if k.desc { " desc" } else { "" };
        let _ = writeln!(s, "  sort: {{{{ {} }}}}{desc}", k.by);
    }
}

/// Its sections are written as the template's are, one step further in.
fn report(s: &mut String, r: &Report) {
    s.push('\n');
    comments(s, "", &r.comments);
    let _ = write!(s, "@report {}", r.name);
    let mut inner = String::new();
    r.params.iter().for_each(|p| param(&mut inner, p));
    r.data.iter().for_each(|d| data_set(&mut inner, d));
    r.bands.iter().for_each(|b| band(&mut inner, b));
    // Each starts with a blank line, which the first of them does not need.
    for l in inner.trim().lines() {
        s.push('\n');
        if !l.is_empty() {
            let _ = write!(s, "  {l}");
        }
    }
    s.push('\n');
}

fn band(s: &mut String, b: &Band) {
    s.push('\n');
    comments(s, "", &b.comments);
    let _ = write!(s, "@band {}", b.kind.keyword());
    if let Some(g) = &b.group {
        let _ = write!(s, " {g}");
    }
    if let Some(src) = &b.source {
        let _ = write!(s, " source:{{{{ {src} }}}}");
    }
    // `over:` defaults to `source:`, so a band that totals the rows it walks
    // says it once. The other direction — `over: None` beside a `source:` —
    // has no spelling in the grammar and normalises to the default here.
    if b.over.is_some() && b.over != b.source {
        if let Some(over) = &b.over {
            let _ = write!(s, " over:{{{{ {over} }}}}");
        }
    }
    if let Some(h) = b.h {
        let _ = write!(s, " h:{}mm", num(h));
    }
    color_attr(s, "fill", b.fill);
    when(s, b.when.as_ref());
    s.push('\n');
    for it in &b.items {
        item(s, it);
    }
}

fn item(s: &mut String, it: &Item) {
    comments(s, "  ", it.comments());
    match it {
        Item::Text {
            style,
            align: a,
            content,
            ..
        } => {
            s.push_str("  text");
            attrs(s, None, style.as_deref(), *a);
            when(s, it.when());
            content_tail(s, content);
            s.push('\n');
        }
        Item::Row {
            style,
            header,
            cells,
            ..
        } => {
            s.push_str("  row");
            if *header {
                s.push_str(" header");
            }
            attrs(s, None, style.as_deref(), None);
            when(s, it.when());
            s.push('\n');
            for c in cells {
                cell(s, c);
            }
        }
        Item::Rule {
            stroke_pt, color, ..
        } => {
            s.push_str("  rule");
            stroke(s, *stroke_pt, *color);
            when(s, it.when());
            s.push('\n');
        }
        // `space 4mm` rather than `space h:4mm`: both parse, one reads.
        Item::Space { h, .. } => {
            let _ = write!(s, "  space {}mm", num(*h));
            when(s, it.when());
            s.push('\n');
        }
        Item::Object(o) => object(s, o),
    }
}

/// Where it is and how big first, then how it looks, then when it prints.
fn object(s: &mut String, o: &Object) {
    let keyword = match &o.shape {
        Shape::Text(_) => "text",
        Shape::Line { .. } => "line",
        Shape::Rect { .. } => "rect",
        Shape::Image(_) => "image",
        Shape::Barcode(_) => "barcode",
        Shape::Chart(_) => "chart",
        Shape::Crosstab(_) => "crosstab",
        Shape::Subreport(_) => "subreport",
    };
    let _ = write!(s, "  {keyword} at:{}mm,{}mm", num(o.x), num(o.y));
    match &o.shape {
        Shape::Text(t) => {
            let _ = write!(s, " size:{}mm,{}mm", num(t.w), num(t.h));
            text_box(s, t);
        }
        Shape::Line {
            x2,
            y2,
            stroke_pt,
            color,
        } => {
            let _ = write!(s, " to:{}mm,{}mm", num(*x2), num(*y2));
            stroke(s, *stroke_pt, *color);
        }
        Shape::Rect {
            w,
            h,
            stroke_pt,
            color,
            fill,
        } => {
            let _ = write!(s, " size:{}mm,{}mm", num(*w), num(*h));
            stroke(s, *stroke_pt, *color);
            color_attr(s, "fill", *fill);
        }
        Shape::Image(i) => {
            let _ = write!(s, " size:{}mm,{}mm", num(i.w), num(i.h));
            image_box(s, i);
        }
        Shape::Barcode(b) => {
            let _ = write!(s, " size:{}mm,{}mm", num(b.w), num(b.h));
            barcode(s, b);
        }
        Shape::Chart(c) => {
            let _ = write!(s, " size:{}mm,{}mm", num(c.w), num(c.h));
            chart(s, c);
        }
        Shape::Crosstab(c) => {
            let _ = write!(s, " size:{}mm,{}mm", num(c.w), num(c.h));
            crosstab(s, c);
        }
        Shape::Subreport(r) => {
            let _ = write!(s, " size:{}mm,{}mm report:{}", num(r.w), num(r.h), r.report);
            expr_attr(s, "data", &r.data);
        }
    }
    let grows = !matches!(
        o.shape,
        Shape::Image(_)
            | Shape::Barcode(_)
            | Shape::Chart(_)
            | Shape::Crosstab(_)
            | Shape::Subreport(_)
    );
    if o.grow && grows {
        s.push_str(" grow");
    }
    when(s, o.when.as_ref());
    match &o.shape {
        Shape::Text(TextBox { content, .. })
        | Shape::Image(ImageBox { content, .. })
        | Shape::Barcode(BarcodeBox { content, .. }) => content_tail(s, content),
        Shape::Chart(c) => content_tail(s, &c.title),
        Shape::Line { .. } | Shape::Rect { .. } | Shape::Crosstab(_) | Shape::Subreport(_) => {}
    }
    s.push('\n');
    if let Shape::Subreport(r) = &o.shape {
        for p in &r.params {
            comments(s, "    ", &p.comments);
            let _ = writeln!(s, "    param {} of:{{{{ {} }}}}", p.name, p.of);
        }
    }
    if let Shape::Crosstab(c) = &o.shape {
        c.rows.iter().for_each(|a| axis(s, "row", a));
        c.columns.iter().for_each(|a| axis(s, "column", a));
        for v in &c.values {
            comments(s, "    ", &v.comments);
            let _ = write!(s, "    value of:{{{{ {} }}}}", v.of);
            if let Some(share) = v.share {
                let _ = write!(s, " share:{}", share.keyword());
            }
            content_tail(s, &v.name);
            s.push('\n');
        }
    }
    if let Shape::Chart(c) = &o.shape {
        for v in &c.values {
            comments(s, "    ", &v.comments);
            let _ = write!(s, "    value of:{{{{ {} }}}}", v.of);
            content_tail(s, &v.name);
            s.push('\n');
        }
    }
}

fn crosstab(s: &mut String, c: &CrosstabBox) {
    expr_attr(s, "source", &c.source);
    if let Some(w) = c.cell {
        let _ = write!(s, " cell:{}mm", num(w));
    }
    if c.stretch {
        s.push_str(" stretch");
    }
    let styles = [
        ("style", &c.style),
        ("head", &c.head),
        ("totals", &c.totals),
    ];
    for (key, style) in styles {
        if let Some(style) = style {
            let _ = write!(s, " {key}:{style}");
        }
    }
    if c.grid != Grid::default() {
        let _ = write!(s, " grid:{}", c.grid.keyword());
    }
    if !same_color(c.color, RULE_COLOR) {
        color_attr(s, "color", Some(c.color));
    }
    color_attr(s, "fill", c.fill);
    color_attr(s, "head-fill", c.head_fill);
    color_attr(s, "total-fill", c.total_fill);
}

fn axis(s: &mut String, word: &str, a: &Axis) {
    comments(s, "    ", &a.comments);
    let _ = write!(s, "    {word} by:{{{{ {} }}}}", a.by);
    expr_attr(s, "order", &a.order_by);
    if a.order != Order::default() {
        let _ = write!(s, " {}", a.order.keyword());
    }
    expr_attr(s, "first", &a.first);
    expr_attr(s, "others", &a.others);
    expr_attr(s, "total", &a.total);
    content_tail(s, &a.name);
    s.push('\n');
}

fn expr_attr(s: &mut String, key: &str, e: &Option<Expr>) {
    if let Some(e) = e {
        let _ = write!(s, " {key}:{{{{ {e} }}}}");
    }
}

fn chart(s: &mut String, c: &ChartBox) {
    let _ = write!(s, " type:{}", c.kind.keyword());
    expr_attr(s, "source", &c.source);
    let _ = write!(s, " by:{{{{ {} }}}}", c.by);
    expr_attr(s, "series", &c.series);
    if let Some(order) = c.order {
        let _ = write!(s, " {}", order.keyword());
    }
    expr_attr(s, "first", &c.first);
    expr_attr(s, "others", &c.others);
    // A stack of shares is a stack already.
    if c.percent {
        s.push_str(" percent");
    } else if c.stacked {
        s.push_str(" stacked");
    }
    if c.labels {
        s.push_str(" labels");
    }
    if let Some(legend) = c.legend {
        let _ = write!(s, " legend:{}", legend.keyword());
    }
    if !c.colors.is_empty() {
        let colors: Vec<String> = c.colors.iter().map(|c| hex(*c)).collect();
        let _ = write!(s, " colors:{}", colors.join(","));
    }
    if let Some(style) = &c.style {
        let _ = write!(s, " style:{style}");
    }
    color_attr(s, "fill", c.fill);
}

fn image_box(s: &mut String, i: &ImageBox) {
    if let Some(src) = &i.src {
        let _ = write!(s, " src:{src}");
    }
    if i.stretch {
        s.push_str(" fit:stretch");
    }
    if i.align != Align::default() {
        let _ = write!(s, " align:{}", align(i.align));
    }
    if i.valign != VAlign::default() {
        let _ = write!(s, " valign:{}", i.valign.keyword());
    }
    if let Some(alt) = &i.alt {
        let _ = write!(s, " alt:{{{{ {alt} }}}}");
    }
}

fn barcode(s: &mut String, b: &BarcodeBox) {
    if b.symbology != Symbology::default() {
        let _ = write!(s, " type:{}", b.symbology.keyword());
    }
    if b.caption {
        s.push_str(" caption");
    }
    if let Some(style) = &b.style {
        let _ = write!(s, " style:{style}");
    }
    if !same_color(b.color, Color::BLACK) {
        color_attr(s, "color", Some(b.color));
    }
    color_attr(s, "fill", b.fill);
}

fn text_box(s: &mut String, t: &TextBox) {
    if let Some(style) = &t.style {
        let _ = write!(s, " style:{style}");
    }
    if let Some(font) = &t.font {
        let _ = write!(s, " font:{font}");
    }
    if let Some(size) = t.size_pt {
        let _ = write!(s, " font-size:{}pt", num(size));
    }
    color_attr(s, "color", t.color);
    if let Some(a) = t.align {
        let _ = write!(s, " align:{}", align(a));
    }
    if t.valign != VAlign::default() {
        let _ = write!(s, " valign:{}", t.valign.keyword());
    }
    color_attr(s, "fill", t.fill);
}

fn stroke(s: &mut String, stroke_pt: f64, color: Color) {
    if stroke_pt != RULE_STROKE_PT {
        let _ = write!(s, " stroke:{}pt", num(stroke_pt));
    }
    if !same_color(color, RULE_COLOR) {
        color_attr(s, "color", Some(color));
    }
}

fn color_attr(s: &mut String, key: &str, c: Option<Color>) {
    if let Some(c) = c {
        let _ = write!(s, " {key}:{}", hex(c));
    }
}

fn when(s: &mut String, e: Option<&Expr>) {
    if let Some(e) = e {
        let _ = write!(s, " when:{{{{ {e} }}}}");
    }
}

fn cell(s: &mut String, c: &CellDef) {
    comments(s, "    ", &c.comments);
    s.push_str("    cell");
    attrs(s, Some(c.w), c.style.as_deref(), c.align);
    content_tail(s, &c.content);
    s.push('\n');
}

/// The `w:`/`style:`/`align:` run an item or cell carries, in the order the
/// examples are written in — width first, then which style, then where.
fn attrs(s: &mut String, w: Option<f64>, style: Option<&str>, a: Option<Align>) {
    if let Some(w) = w {
        let _ = write!(s, " w:{}mm", num(w));
    }
    if let Some(style) = style {
        let _ = write!(s, " style:{style}");
    }
    if let Some(a) = a {
        let _ = write!(s, " align:{}", align(a));
    }
}

/// The ` | …` half of an item line. Empty content writes no bar: `split_text`
/// only looks for one when there is something on the right of it.
fn content_tail(s: &mut String, content: &[Segment]) {
    if content.is_empty() {
        return;
    }
    let _ = write!(s, " | {}", text(content));
}

fn text(content: &[Segment]) -> String {
    let mut s = String::new();
    for seg in content {
        match seg {
            Segment::Lit(l) => s.push_str(l),
            Segment::Expr(e) => {
                let _ = write!(s, "{{{{ {e} }}}}");
            }
        }
    }
    s
}

/// A number as short as it can be written and still read back identically.
///
/// `{}` on an `f64` prints the shortest decimal that round-trips, which is
/// the guarantee an emitter surviving `parse → write → parse` needs — and it
/// prints `10`, not `10.0`. It matters more than it looks: `length` converts
/// `pt` into `mm`, so a `2pt` space comes back as a millimetre value with no
/// short spelling, and has to be written in full to still mean the same.
fn num(v: f64) -> String {
    format!("{v}")
}

fn hex(c: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

fn same_color(a: Color, b: Color) -> bool {
    (a.r, a.g, a.b) == (b.r, b.g, b.b)
}

fn align(a: Align) -> &'static str {
    match a {
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
    }
}
