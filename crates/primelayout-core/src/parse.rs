//! Parser for `.plyt` templates.
//!
//! The grammar: a magic line, `@section` at column 0, two-space
//! indentation, `key: value`, `//` comments. That is not homage — a person
//! who edits the output can already read the input, and one lexical shape
//! across the pipeline is one less thing to hold.

use std::collections::BTreeMap;

use crate::error::{Error, Result};
use crate::expr::{self, Expr};
use crate::model::*;
use crate::picture;

/// Limits (SPEC §9). A template can arrive from a customer and JSON always
/// comes from somewhere else, so the parser bounds its own work rather than
/// trusting its input to be reasonable.
pub const MAX_TEMPLATE_BYTES: usize = 4 << 20;
pub const MAX_LEVELS: usize = 8;
pub const MAX_EXPR_CHARS: usize = 4096;
pub const MAX_CELLS: usize = 64;
/// Values and colours of one chart.
const MAX_COLORS: usize = 8;
/// Levels and values of one crosstab.
const MAX_ROW_LEVELS: usize = 4;
const MAX_COLUMN_LEVELS: usize = 3;
const MAX_CROSS_VALUES: usize = 8;
pub const MAX_OBJECTS: usize = 1024;
pub const MAX_IMAGES: usize = 64;
pub const MAX_PARAMS: usize = 64;
pub const MAX_DATA_SETS: usize = 16;
pub const MAX_REPORTS: usize = 32;
pub const MAX_GROUPS: usize = 8;
pub const MAX_SORT_KEYS: usize = 8;

/// What a `rule` with no `stroke:` and no `color:` draws — a hairline the
/// eye reads as a separator rather than a border.
///
/// Public because the template writer has to know them: a default it cannot
/// see is a default it writes back out, and `rule` would grow two attributes
/// every time a template made a round trip.
pub const RULE_STROKE_PT: f64 = 0.4;
pub const RULE_COLOR: Color = Color {
    r: 0xbb,
    g: 0xbb,
    b: 0xbb,
};

/// The four styles a `@font` may ask for. Weights beyond bold and widths are
/// SPEC §10 territory: matching them properly means a real font-matching
/// algorithm, not a longer list.
const STYLES: [&str; 4] = ["regular", "bold", "italic", "bold-italic"];

/// One source line that carries something: its number, its indent level
/// (in two-space steps) and its text with the indent removed.
#[derive(Debug, Clone, Copy)]
struct Ln<'a> {
    no: usize,
    level: usize,
    text: &'a str,
}

pub fn parse(src: &str) -> Result<Template> {
    if src.len() > MAX_TEMPLATE_BYTES {
        return Err(Error::new(format!(
            "template is {} bytes; the limit is {MAX_TEMPLATE_BYTES}",
            src.len()
        )));
    }
    let Lexed {
        lines,
        above,
        trailing,
    } = lex(src)?;

    let newest = Version::V0_2.magic();
    let Some((first, lines)) = lines.split_first() else {
        return Err(Error::new(format!("empty template: expected `{newest}`")));
    };
    let Some(version) = Version::parse(first.text).filter(|_| first.level == 0) else {
        return Err(Error::at(
            first.no,
            format!("first line must be `{newest}`, found `{}`", first.text),
        ));
    };

    let mut t = Template {
        version,
        leading: comments_at(&above, first.no),
        meta: Vec::new(),
        meta_comments: Comments::new(),
        fonts: Vec::new(),
        styles: BTreeMap::new(),
        page: PageSetup::default(),
        page_comments: Comments::new(),
        images: Vec::new(),
        params: Vec::new(),
        data: Vec::new(),
        reports: Vec::new(),
        bands: Vec::new(),
        trailing: trailing.iter().map(|s| s.to_string()).collect(),
    };
    let mut seen_page = false;
    let mut meta_line = 0;

    for section in sections(lines) {
        let section = section?;
        let (line, name, args) = (section.line, section.name, section.args);
        let body = &section.body;
        match name {
            "meta" => {
                t.meta_comments = section_comments(&above, line, body);
                meta_line = line;
                meta(body, &mut t)?
            }
            "font" => {
                let comments = section_comments(&above, line, body);
                t.fonts.push(font(line, args, body, comments)?)
            }
            "style" => {
                let comments = section_comments(&above, line, body);
                let (id, st) = style(line, args, body, comments)?;
                if t.styles.insert(id.clone(), st).is_some() {
                    return Err(Error::at(line, format!("duplicate `@style {id}`")));
                }
            }
            "page" => {
                if seen_page {
                    return Err(Error::at(line, "a template has exactly one `@page`"));
                }
                seen_page = true;
                t.page_comments = section_comments(&above, line, body);
                t.page = page(body)?;
            }
            "image" => {
                let i = image(line, args, body, section_comments(&above, line, body))?;
                if t.image(&i.name).is_some() {
                    return Err(Error::at(line, format!("duplicate `@image {}`", i.name)));
                }
                t.images.push(i);
                at_most(t.images.len(), MAX_IMAGES, "`@image`s", line)?;
            }
            "report" => {
                let r = report(line, args, body, &above)?;
                if t.report(&r.name).is_some() {
                    return Err(Error::at(line, format!("duplicate `@report {}`", r.name)));
                }
                t.reports.push(r);
                at_most(t.reports.len(), MAX_REPORTS, "`@report`s", line)?;
            }
            "param" | "data" | "band" => {
                let own = (&mut t.params, &mut t.data, &mut t.bands);
                printed(&section, &above, own)?
            }
            other => {
                return Err(Error::at(
                    line,
                    format!(
                        "unknown section `@{other}` (have: meta, font, style, page, image, \
                         param, data, report, band)"
                    ),
                ))
            }
        }
    }

    check(&t, meta_line)?;
    for r in &t.reports {
        check(&t.inside(r, 0.0), 0)?;
    }
    if t.version == Version::V0_1 {
        if let Some((line, what)) = t.newer_feature() {
            let line = if line == 0 { meta_line } else { line };
            return Err(Error::at(
                line,
                format!("{what} need the first line to be `{newest}`"),
            ));
        }
    }
    Ok(t)
}

/// A section: its `@name args` line, and every line indented under it.
struct Section<'a> {
    line: usize,
    name: &'a str,
    args: &'a str,
    body: Vec<Ln<'a>>,
}

fn sections<'a, 's>(lines: &'s [Ln<'a>]) -> impl Iterator<Item = Result<Section<'a>>> + 's {
    let mut rest = lines;
    std::iter::from_fn(move || {
        let (head, under) = rest.split_first()?;
        if head.level != 0 {
            return Some(Err(Error::at(head.no, "expected a section at column 0")));
        }
        let Some(words) = head.text.strip_prefix('@') else {
            let message = format!(
                "expected a section (`@meta`, `@font`, …), found `{}`",
                head.text
            );
            return Some(Err(Error::at(head.no, message)));
        };
        let end = under.iter().position(|l| l.level == 0);
        let (body, after) = under.split_at(end.unwrap_or(under.len()));
        rest = after;
        let (name, args) = split_word(words);
        Some(Ok(Section {
            line: head.no,
            name,
            args,
            body: body.to_vec(),
        }))
    })
}

/// The sections a template and its subreports both have.
fn printed(
    s: &Section<'_>,
    above: &Trivia<'_>,
    (params, data, bands): (&mut Vec<Param>, &mut Vec<DataSet>, &mut Vec<Band>),
) -> Result<()> {
    let line = s.line;
    match s.name {
        "param" => {
            let p = param(
                line,
                s.args,
                &s.body,
                section_comments(above, line, &s.body),
            )?;
            if params.iter().any(|o| o.name == p.name) {
                return Err(Error::at(line, format!("duplicate `@param {}`", p.name)));
            }
            params.push(p);
            at_most(params.len(), MAX_PARAMS, "`@param`s", line)
        }
        "data" => {
            let d = data_set(
                line,
                s.args,
                &s.body,
                section_comments(above, line, &s.body),
            )?;
            if data.iter().any(|o| o.name == d.name) {
                return Err(Error::at(line, format!("duplicate `@data {}`", d.name)));
            }
            data.push(d);
            at_most(data.len(), MAX_DATA_SETS, "`@data`s", line)
        }
        // A band's body is made of items, which take their own comments; the
        // other sections are made of keys, which cannot.
        _ => {
            bands.push(band(
                line,
                s.args,
                &s.body,
                comments_at(above, line),
                above,
            )?);
            Ok(())
        }
    }
}

/// `@report lines`, with sections of its own one step further in.
fn report(line: usize, args: &str, body: &[Ln<'_>], above: &Trivia<'_>) -> Result<Report> {
    let mut r = Report {
        name: name(args, "`@report`", line)?,
        params: Vec::new(),
        data: Vec::new(),
        bands: Vec::new(),
        line,
        comments: comments_at(above, line),
    };
    let inner: Vec<Ln> = body
        .iter()
        .map(|l| Ln {
            level: l.level - 1,
            ..*l
        })
        .collect();
    for s in sections(&inner) {
        let s = s?;
        if !["param", "data", "band"].contains(&s.name) {
            let message = format!(
                "`@{}` cannot be in a `@report`, which has only param, data and band: \
                 the page, fonts, styles and images are the template's",
                s.name
            );
            return Err(Error::at(s.line, message));
        }
        printed(&s, above, (&mut r.params, &mut r.data, &mut r.bands))?;
        let Some(b) = r.bands.last().filter(|_| s.name == "band") else {
            continue;
        };
        if b.kind.is_furniture() {
            let message = format!(
                "a `@report` has no `{}`: it prints on the pages of the report around it",
                b.kind.keyword()
            );
            return Err(Error::at(s.line, message));
        }
        let nested = b.items.iter().find(|i| {
            matches!(
                i,
                Item::Object(Object {
                    shape: Shape::Subreport(_),
                    ..
                })
            )
        });
        if let Some(i) = nested {
            let message = "a `subreport` cannot have another inside";
            return Err(Error::at(i.line(), message));
        }
    }
    Ok(r)
}

/// The significant lines, the comments above each of them, and the comments
/// at the end with nothing left to belong to.
struct Lexed<'a> {
    lines: Vec<Ln<'a>>,
    above: Trivia<'a>,
    trailing: Vec<&'a str>,
}

/// Set comments aside, drop blank lines, and turn indentation into levels.
fn lex(src: &str) -> Result<Lexed<'_>> {
    let mut lines = Vec::new();
    let mut above: Trivia = BTreeMap::new();
    let mut pending: Vec<&str> = Vec::new();
    for (i, raw) in src.lines().enumerate() {
        let no = i + 1;
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if line.trim().is_empty() {
            continue;
        }
        if line.contains('\t') {
            return Err(Error::at(
                no,
                "tabs are not indentation; use two spaces per level",
            ));
        }
        let spaces = line.len() - line.trim_start_matches(' ').len();
        let text = &line[spaces..];
        // A comment waits for the line it is about. A blank line between
        // the two does not break the pair: a header block with a gap under
        // it is still the header block of what follows.
        if text.starts_with("//") {
            pending.push(text.trim_end());
            continue;
        }
        if spaces % 2 != 0 {
            return Err(Error::at(
                no,
                format!("indentation must be a multiple of two spaces, found {spaces}"),
            ));
        }
        let level = spaces / 2;
        if level > MAX_LEVELS {
            return Err(Error::at(no, format!("indented past {MAX_LEVELS} levels")));
        }
        if !pending.is_empty() {
            above.insert(no, std::mem::take(&mut pending));
        }
        lines.push(Ln {
            no,
            level,
            text: text.trim_end(),
        });
    }
    Ok(Lexed {
        lines,
        above,
        trailing: pending,
    })
}

/// The comment block standing above a line, by that line's number. Kept to
/// one side rather than on [`Ln`] so that stays `Copy` and the section
/// walkers can keep passing lines around by value.
type Trivia<'a> = BTreeMap<usize, Vec<&'a str>>;

/// Comments standing above `line`.
fn comments_at(above: &Trivia<'_>, line: usize) -> Comments {
    above
        .get(&line)
        .map(|c| c.iter().map(|s| s.to_string()).collect())
        .unwrap_or_default()
}

/// A section's own comments, plus any that stood between its keys.
///
/// A `key: value` is not a node, so a comment above one has nothing of its
/// own to belong to and joins the section's block instead. It keeps the
/// words and loses the position, which beats keeping neither.
fn section_comments(above: &Trivia<'_>, head: usize, body: &[Ln<'_>]) -> Comments {
    let mut c = comments_at(above, head);
    for l in body {
        c.extend(comments_at(above, l.no));
    }
    c
}

fn split_word(s: &str) -> (&str, &str) {
    let s = s.trim();
    match s.split_once(' ') {
        Some((a, b)) => (a, b.trim()),
        None => (s, ""),
    }
}

/// `key: value`, where the value keeps its inner spacing.
fn key_value(l: &Ln<'_>) -> Result<(String, String)> {
    let Some((k, v)) = l.text.split_once(':') else {
        return Err(Error::at(
            l.no,
            format!("expected `key: value`, found `{}`", l.text),
        ));
    };
    Ok((k.trim().to_string(), v.trim().to_string()))
}

fn meta(body: &[Ln<'_>], t: &mut Template) -> Result<()> {
    for l in body {
        let (k, v) = key_value(l)?;
        t.meta.push((k, segments(&v, l.no)?));
    }
    Ok(())
}

fn font(line: usize, id: &str, body: &[Ln<'_>], comments: Comments) -> Result<FontDecl> {
    if id.is_empty() {
        return Err(Error::at(line, "`@font` needs an id: `@font body`"));
    }
    let mut f = FontDecl {
        id: id.to_string(),
        families: Vec::new(),
        style: "regular".to_string(),
        file: None,
        line,
        comments,
    };
    for l in body {
        let (k, v) = key_value(l)?;
        match k.as_str() {
            // `family: Inter, Arial, DejaVu Sans` — tried in order.
            "family" => {
                f.families = v
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            }
            "style" => f.style = v,
            "file" => f.file = Some(v),
            other => return Err(Error::at(l.no, format!("unknown `@font` key `{other}`"))),
        }
    }
    if !STYLES.contains(&f.style.as_str()) {
        return Err(Error::at(
            line,
            format!(
                "unknown font style `{}` (have: {})",
                f.style,
                STYLES.join(", ")
            ),
        ));
    }
    // A font with neither key names itself: `@font Inter` is the family.
    if f.families.is_empty() {
        f.families = vec![f.id.clone()];
    }
    Ok(f)
}

fn style(line: usize, id: &str, body: &[Ln<'_>], comments: Comments) -> Result<(String, Style)> {
    if id.is_empty() {
        return Err(Error::at(line, "`@style` needs a name: `@style h1`"));
    }
    let mut s = Style {
        comments,
        ..Style::default()
    };
    for l in body {
        let (k, v) = key_value(l)?;
        match k.as_str() {
            "font" => s.font = v,
            "size" => s.size_pt = points(&v, l.no)?,
            "color" => s.color = color(&v, l.no)?,
            "leading" => {
                s.leading = v.parse().map_err(|_| {
                    Error::at(l.no, format!("`leading:` wants a number, found `{v}`"))
                })?
            }
            "align" => {
                s.align = Align::parse(&v)
                    .ok_or_else(|| Error::at(l.no, format!("unknown alignment `{v}`")))?
            }
            "role" => {
                s.role = match v.as_str() {
                    "p" | "paragraph" => Role::Paragraph,
                    "h1" => Role::Heading(1),
                    "h2" => Role::Heading(2),
                    "h3" => Role::Heading(3),
                    "h4" => Role::Heading(4),
                    "h5" => Role::Heading(5),
                    "h6" => Role::Heading(6),
                    other => {
                        return Err(Error::at(
                            l.no,
                            format!("unknown role `{other}` (p, h1…h6)"),
                        ))
                    }
                }
            }
            other => return Err(Error::at(l.no, format!("unknown `@style` key `{other}`"))),
        }
    }
    if s.font.is_empty() {
        return Err(Error::at(line, format!("`@style {id}` needs a `font:`")));
    }
    Ok((id.to_string(), s))
}

fn page(body: &[Ln<'_>]) -> Result<PageSetup> {
    let mut p = PageSetup::default();
    for l in body {
        let (k, v) = key_value(l)?;
        match k.as_str() {
            "size" => {
                let (w, h, kw) = page_size(&v, l.no)?;
                p.w = w;
                p.h = h;
                p.size_keyword = kw;
            }
            "margin" => p.margin = margin(&v, l.no)?,
            other => return Err(Error::at(l.no, format!("unknown `@page` key `{other}`"))),
        }
    }
    Ok(p)
}

fn at_most(n: usize, max: usize, what: &str, line: usize) -> Result<()> {
    match n > max {
        true => Err(Error::at(
            line,
            format!("a template takes at most {max} {what}"),
        )),
        false => Ok(()),
    }
}

/// The name after `@param`, `@data` or `group:`, which expressions use after
/// a dot.
fn name(s: &str, what: &str, line: usize) -> Result<String> {
    if expr::is_plain_key(s) {
        return Ok(s.to_string());
    }
    Err(Error::at(
        line,
        format!("{what} needs a name of letters, digits, `_` and `-`, found `{s}`"),
    ))
}

/// `data:` may be written on as many lines as it takes.
fn image(line: usize, args: &str, body: &[Ln<'_>], comments: Comments) -> Result<ImageDecl> {
    let name = name(args, "`@image`", line)?;
    let mut data = String::new();
    for l in body {
        let (k, v) = key_value(l)?;
        match k.as_str() {
            "data" => data.push_str(&v),
            other => return Err(Error::at(l.no, format!("unknown `@image` key `{other}`"))),
        }
    }
    let data = picture::packed(&data);
    picture::read(&data).map_err(|e| Error::at(line, format!("image `{name}`: {e}")))?;
    Ok(ImageDecl {
        name,
        data: data.into(),
        line,
        comments,
    })
}

fn param(line: usize, args: &str, body: &[Ln<'_>], comments: Comments) -> Result<Param> {
    let mut p = Param {
        name: name(args, "`@param`", line)?,
        kind: ParamKind::default(),
        label: None,
        default: None,
        line,
        comments,
    };
    let mut default = None;
    for l in body {
        let (k, v) = key_value(l)?;
        match k.as_str() {
            "type" => {
                p.kind = ParamKind::parse(&v).ok_or_else(|| {
                    let known = ParamKind::ALL.map(ParamKind::keyword).join(", ");
                    Error::at(l.no, format!("unknown type `{v}` (have: {known})"))
                })?
            }
            "label" => p.label = Some(v).filter(|v| !v.is_empty()),
            "default" => default = Some((v, l.no)),
            other => return Err(Error::at(l.no, format!("unknown `@param` key `{other}`"))),
        }
    }
    // Read last, because `type:` may come after it.
    if let Some((v, no)) = default {
        p.default = p.value(&serde_json::Value::String(v), no)?;
    }
    Ok(p)
}

fn data_set(line: usize, args: &str, body: &[Ln<'_>], comments: Comments) -> Result<DataSet> {
    let name = name(args, "`@data`", line)?;
    let (mut source, mut filter) = (None, None);
    let (mut groups, mut sort) = (Vec::new(), Vec::new());
    for l in body {
        let (k, v) = key_value(l)?;
        let twice = match k.as_str() {
            "source" => source.replace(expr_of(&v, l.no)?).is_some(),
            "where" => filter.replace(expr_of(&v, l.no)?).is_some(),
            "group" => {
                groups.push(group(&v, l.no)?);
                false
            }
            "sort" => {
                sort.push(sort_key(&v, l.no)?);
                false
            }
            other => return Err(Error::at(l.no, format!("unknown `@data` key `{other}`"))),
        };
        if twice {
            return Err(Error::at(l.no, format!("`{k}:` is there twice")));
        }
        for (n, max, what) in [
            (groups.len(), MAX_GROUPS, "groups"),
            (sort.len(), MAX_SORT_KEYS, "sort keys"),
        ] {
            if n > max {
                return Err(Error::at(
                    l.no,
                    format!("a data set takes at most {max} {what}"),
                ));
            }
        }
    }
    let source = source.ok_or_else(|| {
        Error::at(
            line,
            format!("`@data {name}` needs a `source:`, like `source: {{{{ doc.lines }}}}`"),
        )
    })?;
    Ok(DataSet {
        name,
        source,
        filter,
        groups,
        sort,
        line,
        comments,
    })
}

/// `region by:{{ row.region }} desc together`.
fn group(v: &str, line: usize) -> Result<Group> {
    let (word, rest) = split_word(v);
    let name = name(word, "`group:`", line)?;
    let attrs = Attrs::parse(rest, line)?;
    attrs.reject_unknown(&["by", "order", "first"], line)?;
    let Some(by) = attrs.expr("by", line)? else {
        return Err(Error::at(
            line,
            format!("`group: {name}` needs a `by:`, like `by:{{{{ row.city }}}}`"),
        ));
    };
    let mut order = None;
    for f in &attrs.flags {
        if let Some(o) = Order::parse(f) {
            if order.replace(o).is_some() {
                return Err(Error::at(line, "one of `asc`, `desc` and `unsorted`"));
            }
        } else if !["together", "repeat", "new-page"].contains(&f.as_str()) {
            return Err(Error::at(
                line,
                format!(
                    "unknown flag `{f}` (have: asc, desc, unsorted, together, repeat, new-page)"
                ),
            ));
        }
    }
    let order_by = attrs.expr("order", line)?;
    if order_by.is_some() && order == Some(Order::Unsorted) {
        let message = "`order:` puts the groups in order, and `unsorted` leaves them as they come";
        return Err(Error::at(line, message));
    }
    Ok(Group {
        name,
        by,
        order_by,
        first: attrs.expr("first", line)?,
        order: order.unwrap_or_default(),
        together: attrs.flag("together"),
        repeat: attrs.flag("repeat"),
        new_page: attrs.flag("new-page"),
        line,
    })
}

/// `{{ row.date }} desc`.
fn sort_key(v: &str, line: usize) -> Result<SortKey> {
    let mut parts = tokens(v).into_iter();
    let by = expr_of(&parts.next().unwrap_or_default(), line)?;
    let desc = match parts.next().as_deref() {
        None | Some("asc") => false,
        Some("desc") => true,
        Some(f) => {
            return Err(Error::at(
                line,
                format!("unknown flag `{f}` after the key (have: asc, desc); a key with spaces goes in `{{{{ … }}}}`"),
            ))
        }
    };
    match parts.next() {
        Some(f) => Err(Error::at(line, format!("unknown flag `{f}` after the key"))),
        None => Ok(SortKey { by, desc, line }),
    }
}

/// The usual paper keywords, plus `<w> <h>` in explicit lengths.
fn page_size(v: &str, line: usize) -> Result<(Mm, Mm, Option<&'static str>)> {
    let known = [
        ("a4", 210.0, 297.0, "A4"),
        ("a5", 148.0, 210.0, "A5"),
        ("letter", 215.9, 279.4, "Letter"),
        ("legal", 215.9, 355.6, "Legal"),
    ];
    let lower = v.to_ascii_lowercase();
    if let Some((_, w, h, kw)) = known.iter().find(|(k, ..)| *k == lower) {
        return Ok((*w, *h, Some(*kw)));
    }
    let parts: Vec<&str> = v.split_whitespace().collect();
    if parts.len() == 2 {
        return Ok((length(parts[0], line)?, length(parts[1], line)?, None));
    }
    Err(Error::at(
        line,
        format!("`size:` wants A4, A5, Letter, Legal or two lengths, found `{v}`"),
    ))
}

/// One length for all four sides, or `top right bottom left`.
fn margin(v: &str, line: usize) -> Result<Margin> {
    let parts: Vec<&str> = v.split_whitespace().collect();
    let m = match parts.len() {
        1 => Margin::uniform(length(parts[0], line)?),
        4 => Margin {
            top: length(parts[0], line)?,
            right: length(parts[1], line)?,
            bottom: length(parts[2], line)?,
            left: length(parts[3], line)?,
        },
        _ => {
            return Err(Error::at(
                line,
                "`margin:` wants one length or four (top right bottom left)",
            ))
        }
    };
    Ok(m)
}

fn band(
    line: usize,
    args: &str,
    body: &[Ln<'_>],
    comments: Comments,
    above: &Trivia<'_>,
) -> Result<Band> {
    let (kind_word, rest) = split_word(args);
    let kind = BandKind::parse(kind_word).ok_or_else(|| {
        Error::at(
            line,
            format!(
                "unknown band `{kind_word}` (report-header, page-header, group-header, \
                 detail, group-footer, page-footer, report-footer)"
            ),
        )
    })?;
    let (group, rest) = match kind.is_group() {
        true => {
            let (g, rest) = split_word(rest);
            if g.is_empty() || g.contains(':') {
                return Err(Error::at(
                    line,
                    format!("which group? `@band {kind_word} <name>`"),
                ));
            }
            (Some(g.to_string()), rest)
        }
        false => (None, rest),
    };
    let attrs = Attrs::parse(rest, line)?;
    attrs.reject_unknown(&["source", "over", "h", "fill", "when"], line)?;
    if group.is_some() && (attrs.get("source").is_some() || attrs.get("over").is_some()) {
        return Err(Error::at(
            line,
            "a group band totals its own group: it takes no `source:` and no `over:`",
        ));
    }
    let source = match attrs.get("source") {
        Some(v) => Some(expr_of(v, line)?),
        None => None,
    };
    // Iterating an array is also totalling it; saying it twice is noise.
    let over = match attrs.get("over") {
        Some(v) => Some(expr_of(v, line)?),
        None => source.clone(),
    };
    let h = attrs.length("h", line)?;
    if h.is_some_and(|h| h <= 0.0) {
        return Err(Error::at(line, "a band's `h:` must be more than zero"));
    }
    let fill = attrs.color("fill", line)?;
    if fill.is_some() && h.is_none() {
        return Err(Error::at(
            line,
            "`fill:` needs a height to fill: give the band an `h:`",
        ));
    }

    let mut items = Vec::new();
    let mut i = 0;
    while i < body.len() {
        let l = body[i];
        if l.level != 1 {
            return Err(Error::at(l.no, "a band's items are indented two spaces"));
        }
        // A `row` owns the `cell` lines indented under it.
        let mut children = Vec::new();
        let mut j = i + 1;
        while j < body.len() && body[j].level > 1 {
            children.push(body[j]);
            j += 1;
        }
        items.push(match h {
            Some(h) => Item::Object(object(&l, &children, above, h)?),
            None => item(&l, &children, above)?,
        });
        i = j;
    }
    if h.is_some() && items.len() > MAX_OBJECTS {
        return Err(Error::at(
            line,
            format!("a band takes at most {MAX_OBJECTS} objects"),
        ));
    }

    Ok(Band {
        kind,
        group,
        source,
        over,
        h,
        fill,
        when: attrs.expr("when", line)?,
        items,
        line,
        comments,
    })
}

fn item(l: &Ln<'_>, children: &[Ln<'_>], above: &Trivia<'_>) -> Result<Item> {
    let (head, text) = split_text(l.text);
    let (word, rest) = split_word(head);
    let attrs = Attrs::parse(rest, l.no)?;
    let comments = comments_at(above, l.no);
    if matches!(word, "line" | "rect") || attrs.get("at").is_some() {
        return Err(Error::at(
            l.no,
            "placing something with `at:` needs a band with a height, like `h:40mm`",
        ));
    }
    let when = attrs.expr("when", l.no)?;

    match word {
        "text" => {
            attrs.reject_unknown(&["style", "align", "when"], l.no)?;
            if !children.is_empty() {
                return Err(Error::at(children[0].no, "`text` takes no nested lines"));
            }
            Ok(Item::Text {
                style: attrs.get("style").map(str::to_string),
                align: attrs.align(l.no)?,
                content: segments(text.unwrap_or(""), l.no)?,
                when,
                line: l.no,
                comments,
            })
        }
        "row" => {
            attrs.reject_unknown(&["style", "when"], l.no)?;
            let mut cells = Vec::new();
            for c in children {
                if c.level != 2 {
                    return Err(Error::at(c.no, "a row's cells are indented four spaces"));
                }
                cells.push(cell(c, above)?);
            }
            if cells.is_empty() {
                return Err(Error::at(l.no, "`row` needs at least one `cell`"));
            }
            if cells.len() > MAX_CELLS {
                return Err(Error::at(
                    l.no,
                    format!("a row takes at most {MAX_CELLS} cells"),
                ));
            }
            Ok(Item::Row {
                style: attrs.get("style").map(str::to_string),
                header: attrs.flag("header"),
                cells,
                when,
                line: l.no,
                comments,
            })
        }
        "rule" => {
            attrs.reject_unknown(&["stroke", "color", "when"], l.no)?;
            Ok(Item::Rule {
                stroke_pt: attrs.points("stroke", l.no)?.unwrap_or(RULE_STROKE_PT),
                color: attrs.color("color", l.no)?.unwrap_or(RULE_COLOR),
                when,
                line: l.no,
                comments,
            })
        }
        "space" => {
            // `space 4mm` reads better than `space h:4mm`; both work.
            attrs.reject_unknown(&["h", "when"], l.no)?;
            let h = match attrs.length("h", l.no)? {
                Some(h) => h,
                None => length(&attrs.flags.join(" "), l.no)?,
            };
            Ok(Item::Space {
                h,
                when,
                line: l.no,
                comments,
            })
        }
        other => Err(Error::at(
            l.no,
            format!("unknown item `{other}` (text, row, rule, space)"),
        )),
    }
}

/// One object of a free-placement band that is `band_h` tall.
fn object(l: &Ln<'_>, children: &[Ln<'_>], above: &Trivia<'_>, band_h: Mm) -> Result<Object> {
    let (head, text) = split_text(l.text);
    let (word, rest) = split_word(head);
    let attrs = Attrs::parse(rest, l.no)?;
    let known: &[&str] = match word {
        "text" => &[
            "at",
            "size",
            "style",
            "font",
            "font-size",
            "color",
            "align",
            "valign",
            "fill",
            "when",
        ],
        "line" => &["at", "to", "stroke", "color", "when"],
        "rect" => &["at", "size", "stroke", "color", "fill", "when"],
        "image" => &["at", "size", "src", "fit", "align", "valign", "alt", "when"],
        "barcode" => &["at", "size", "type", "style", "color", "fill", "when"],
        "chart" => &[
            "at", "size", "type", "source", "by", "series", "first", "others", "legend", "colors",
            "style", "fill", "when",
        ],
        "crosstab" => &[
            "at",
            "size",
            "source",
            "cell",
            "style",
            "head",
            "totals",
            "grid",
            "color",
            "fill",
            "head-fill",
            "total-fill",
            "when",
        ],
        "subreport" => &["at", "size", "report", "data", "when"],
        "row" | "rule" | "space" => {
            return Err(Error::at(
                l.no,
                format!(
                    "`{word}` flows down a band without `h:`; this one has a height, \
                     and takes objects placed with `at:` (text, line, rect, image, barcode, chart, \
                     crosstab, subreport)"
                ),
            ))
        }
        other => {
            return Err(Error::at(
                l.no,
                format!(
                    "unknown object `{other}` (text, line, rect, image, barcode, chart, crosstab, \
                     subreport)"
                ),
            ))
        }
    };
    attrs.reject_unknown(known, l.no)?;
    let flags: &[&str] = match word {
        "image" | "subreport" => &[],
        "barcode" => &["caption"],
        "chart" => &["asc", "desc", "stacked", "percent", "labels"],
        "crosstab" => &["stretch"],
        _ => &["grow"],
    };
    if let Some(flag) = attrs.flags.iter().find(|f| !flags.contains(&f.as_str())) {
        let have = match flags.first() {
            Some(_) => format!("have: {}", flags.join(", ")),
            None => "it takes none".to_string(),
        };
        return Err(Error::at(
            l.no,
            format!("unknown flag `{flag}` on `{word}` ({have})"),
        ));
    }
    if let Some(child) = children
        .first()
        .filter(|_| !matches!(word, "chart" | "crosstab" | "subreport"))
    {
        return Err(Error::at(
            child.no,
            format!("`{word}` takes no nested lines"),
        ));
    }

    let (x, y) = attrs.pair("at", l.no)?;
    let size = || -> Result<(Mm, Mm)> {
        let (w, h) = attrs.pair("size", l.no)?;
        if w <= 0.0 || h <= 0.0 {
            return Err(Error::at(l.no, "`size:` must be more than zero both ways"));
        }
        Ok((w, h))
    };
    let stroke_pt = attrs.points("stroke", l.no)?.unwrap_or(RULE_STROKE_PT);
    if stroke_pt < 0.0 {
        return Err(Error::at(l.no, "`stroke:` cannot be negative"));
    }
    let color = attrs.color("color", l.no)?;

    let shape = match word {
        "text" => {
            let (w, h) = size()?;
            let size_pt = attrs.points("font-size", l.no)?;
            if size_pt.is_some_and(|s| s <= 0.0) {
                return Err(Error::at(l.no, "`font-size:` must be more than zero"));
            }
            Shape::Text(TextBox {
                w,
                h,
                style: attrs.get("style").map(str::to_string),
                font: attrs.get("font").map(str::to_string),
                size_pt,
                color,
                align: attrs.align(l.no)?,
                valign: attrs.valign(l.no)?,
                fill: attrs.color("fill", l.no)?,
                content: segments(text.unwrap_or(""), l.no)?,
            })
        }
        "line" => {
            let (x2, y2) = attrs.pair("to", l.no)?;
            Shape::Line {
                x2,
                y2,
                stroke_pt,
                color: color.unwrap_or(RULE_COLOR),
            }
        }
        "image" => {
            let (w, h) = size()?;
            let src = attrs.get("src").map(str::to_string);
            let content = segments(text.unwrap_or(""), l.no)?;
            if src.is_some() && !content.is_empty() {
                let message = "an image is either `src:` or what comes after `|`, not both";
                return Err(Error::at(l.no, message));
            }
            Shape::Image(ImageBox {
                w,
                h,
                src,
                content,
                stretch: match attrs.get("fit") {
                    None | Some("contain") => false,
                    Some("stretch") => true,
                    Some(v) => {
                        let message = format!("unknown `fit:` `{v}` (contain, stretch)");
                        return Err(Error::at(l.no, message));
                    }
                },
                align: attrs.align(l.no)?.unwrap_or_default(),
                valign: attrs.valign(l.no)?,
                alt: attrs.expr("alt", l.no)?,
            })
        }
        "barcode" => {
            let (w, h) = size()?;
            Shape::Barcode(BarcodeBox {
                w,
                h,
                symbology: match attrs.get("type") {
                    Some(v) => Symbology::parse(v).ok_or_else(|| {
                        let known = Symbology::ALL.map(Symbology::keyword).join(", ");
                        Error::at(l.no, format!("unknown barcode `{v}` (have: {known})"))
                    })?,
                    None => Symbology::default(),
                },
                color: color.unwrap_or(Color::BLACK),
                fill: attrs.color("fill", l.no)?,
                caption: attrs.flag("caption"),
                style: attrs.get("style").map(str::to_string),
                content: segments(text.unwrap_or(""), l.no)?,
            })
        }
        "chart" => {
            let title = segments(text.unwrap_or(""), l.no)?;
            Shape::Chart(Box::new(chart(
                l.no,
                &attrs,
                size()?,
                title,
                children,
                above,
            )?))
        }
        "crosstab" => {
            if text.is_some_and(|t| !t.is_empty()) {
                let message = "a `crosstab` has no text of its own: put a `text` over it";
                return Err(Error::at(l.no, message));
            }
            let c = crosstab(l.no, &attrs, size()?, children, above)?;
            Shape::Crosstab(Box::new(c))
        }
        "subreport" => {
            if text.is_some_and(|t| !t.is_empty()) {
                let message = "a `subreport` has no text of its own: put a `text` over it";
                return Err(Error::at(l.no, message));
            }
            Shape::Subreport(subreport(l.no, &attrs, size()?, children, above)?)
        }
        _ => {
            let (w, h) = size()?;
            Shape::Rect {
                w,
                h,
                stroke_pt,
                color: color.unwrap_or(RULE_COLOR),
                fill: attrs.color("fill", l.no)?,
            }
        }
    };
    let o = Object {
        x,
        y,
        shape,
        grow: attrs.flag("grow"),
        when: attrs.expr("when", l.no)?,
        line: l.no,
        comments: comments_at(above, l.no),
    };
    let (top, bottom) = o.extent();
    // The slack is for points: 72pt of object fit in 25.4mm of band.
    if top < 0.0 || bottom > band_h + 1e-6 {
        return Err(Error::at(
            l.no,
            format!(
                "`{word}` reaches from {top}mm to {bottom}mm, outside its band, which is \
                 {band_h}mm tall"
            ),
        ));
    }
    Ok(o)
}

fn subreport(
    no: usize,
    attrs: &Attrs,
    (w, h): (Mm, Mm),
    children: &[Ln<'_>],
    above: &Trivia<'_>,
) -> Result<SubreportBox> {
    let Some(report) = attrs.get("report") else {
        let message = "a `subreport` needs a `report:`, the name of an `@report`";
        return Err(Error::at(no, message));
    };
    let mut params: Vec<GivenParam> = Vec::new();
    for c in children {
        let (word, rest) = split_word(c.text);
        if word != "param" || c.level != 2 {
            let message = "under a `subreport` go lines like `param city of:{{ row.city }}`, \
                           indented two spaces from it";
            return Err(Error::at(c.no, message));
        }
        let (word, rest) = split_word(rest);
        let name = name(word, "`param`", c.no)?;
        let attrs = Attrs::parse(rest, c.no)?;
        attrs.reject_unknown(&["of"], c.no)?;
        if let Some(flag) = attrs.flags.first() {
            return Err(Error::at(c.no, format!("unknown flag `{flag}` on `param`")));
        }
        let Some(of) = attrs.expr("of", c.no)? else {
            let message = format!("`param {name}` needs an `of:`, like `of:{{{{ row.city }}}}`");
            return Err(Error::at(c.no, message));
        };
        if params.iter().any(|p| p.name == name) {
            return Err(Error::at(c.no, format!("`param {name}` is here twice")));
        }
        params.push(GivenParam {
            name,
            of,
            line: c.no,
            comments: comments_at(above, c.no),
        });
    }
    Ok(SubreportBox {
        w,
        h,
        report: report.to_string(),
        data: attrs.expr("data", no)?,
        params,
    })
}

fn chart(
    no: usize,
    attrs: &Attrs,
    (w, h): (Mm, Mm),
    title: Vec<Segment>,
    children: &[Ln<'_>],
    above: &Trivia<'_>,
) -> Result<ChartBox> {
    let kind = match attrs.get("type") {
        Some(v) => ChartKind::parse(v).ok_or_else(|| {
            let known = ChartKind::ALL.map(ChartKind::keyword).join(", ");
            Error::at(no, format!("unknown chart `{v}` (have: {known})"))
        })?,
        None => ChartKind::default(),
    };
    let legend = match attrs.get("legend") {
        Some(v) => Some(Legend::parse(v).ok_or_else(|| {
            let known = Legend::ALL.map(Legend::keyword).join(", ");
            Error::at(no, format!("unknown `legend:` `{v}` (have: {known})"))
        })?),
        None => None,
    };
    let Some(by) = attrs.expr("by", no)? else {
        let message = "a `chart` needs a `by:`, like `by:{{ row.city }}`";
        return Err(Error::at(no, message));
    };
    let order = match (attrs.flag("asc"), attrs.flag("desc")) {
        (true, true) => return Err(Error::at(no, "one of `asc` and `desc`")),
        (true, false) => Some(Order::Asc),
        (false, true) => Some(Order::Desc),
        (false, false) => None,
    };
    let colors = match attrs.get("colors") {
        Some(v) => v.split(',').map(|c| color(c, no)).collect::<Result<_>>()?,
        None => Vec::new(),
    };
    let values: Vec<ChartValue> = children
        .iter()
        .map(|c| chart_value(c, above))
        .collect::<Result<_>>()?;
    let c = ChartBox {
        w,
        h,
        kind,
        source: attrs.expr("source", no)?,
        by,
        series: attrs.expr("series", no)?,
        values,
        order,
        first: attrs.expr("first", no)?,
        others: attrs.expr("others", no)?,
        stacked: attrs.flag("stacked") || attrs.flag("percent"),
        percent: attrs.flag("percent"),
        labels: attrs.flag("labels"),
        legend,
        colors,
        fill: attrs.color("fill", no)?,
        style: attrs.get("style").map(str::to_string),
        title,
    };
    let several = c.values.len() > 1;
    let wrong = if c.values.is_empty() {
        "a `chart` needs a value under it, like `value of:{{ sum(row.amount) }}`"
    } else if c.values.len() > MAX_COLORS || c.colors.len() > MAX_COLORS {
        "a `chart` takes at most 8 values and 8 colours"
    } else if several && c.series.is_some() {
        "a `chart` with a `series:` takes one value"
    } else if c.kind.is_round() && (several || c.series.is_some()) {
        "a pie or a donut is of one value, and has no `series:`"
    } else if c.stacked && !matches!(c.kind, ChartKind::Column | ChartKind::Bar | ChartKind::Area) {
        "only columns, bars and areas are `stacked` or `percent`"
    } else if c.others.is_some() && c.first.is_none() {
        "`others:` names what is left out by a `first:`"
    } else {
        return Ok(c);
    };
    Err(Error::at(no, wrong))
}

fn crosstab(
    no: usize,
    attrs: &Attrs,
    (w, h): (Mm, Mm),
    children: &[Ln<'_>],
    above: &Trivia<'_>,
) -> Result<CrosstabBox> {
    let grid = match attrs.get("grid") {
        Some(v) => Grid::parse(v).ok_or_else(|| {
            let known = Grid::ALL.map(Grid::keyword).join(", ");
            Error::at(no, format!("unknown `grid:` `{v}` (have: {known})"))
        })?,
        None => Grid::default(),
    };
    let name = |key: &str| attrs.get(key).map(str::to_string);
    let mut c = CrosstabBox {
        w,
        h,
        source: attrs.expr("source", no)?,
        rows: Vec::new(),
        columns: Vec::new(),
        values: Vec::new(),
        cell: attrs.length("cell", no)?,
        stretch: attrs.flag("stretch"),
        style: name("style"),
        head: name("head"),
        totals: name("totals"),
        grid,
        color: attrs.color("color", no)?.unwrap_or(RULE_COLOR),
        fill: attrs.color("fill", no)?,
        head_fill: attrs.color("head-fill", no)?,
        total_fill: attrs.color("total-fill", no)?,
    };
    for l in children {
        let (head, text) = split_text(l.text);
        let (word, rest) = split_word(head);
        let attrs = Attrs::parse(rest, l.no)?;
        let name = segments(text.unwrap_or(""), l.no)?;
        match word {
            "row" => c.rows.push(axis(word, l.no, &attrs, name, above)?),
            "column" if name.is_empty() => c.columns.push(axis(word, l.no, &attrs, name, above)?),
            "column" => {
                let message = "a `column` has no name to print: it takes nothing after a `|`";
                return Err(Error::at(l.no, message));
            }
            "value" => c.values.push(cross_value(l.no, &attrs, name, above)?),
            _ => {
                let message = format!("expected `row`, `column` or `value`, found `{word}`");
                return Err(Error::at(l.no, message));
            }
        }
    }
    let wrong = if c.rows.is_empty() {
        "a `crosstab` needs a `row` under it, like `row by:{{ row.city }}`"
    } else if c.values.is_empty() {
        "a `crosstab` needs a `value` under it, like `value of:{{ sum(row.amount) }}`"
    } else if c.rows.len() > MAX_ROW_LEVELS {
        "a `crosstab` takes at most 4 levels of rows"
    } else if c.columns.len() > MAX_COLUMN_LEVELS {
        "a `crosstab` takes at most 3 levels of columns"
    } else if c.values.len() > MAX_CROSS_VALUES {
        "a `crosstab` takes at most 8 values"
    } else {
        return Ok(c);
    };
    Err(Error::at(no, wrong))
}

fn axis(
    word: &str,
    no: usize,
    attrs: &Attrs,
    name: Vec<Segment>,
    above: &Trivia<'_>,
) -> Result<Axis> {
    attrs.reject_unknown(&["by", "order", "first", "others", "total"], no)?;
    let Some(by) = attrs.expr("by", no)? else {
        let message = format!("a `{word}` needs a `by:`, like `{word} by:{{{{ row.city }}}}`");
        return Err(Error::at(no, message));
    };
    let mut order = None;
    for f in &attrs.flags {
        let Some(o) = Order::parse(f) else {
            let message = format!("unknown flag `{f}` (have: asc, desc, unsorted)");
            return Err(Error::at(no, message));
        };
        if order.replace(o).is_some() {
            return Err(Error::at(no, "one of `asc`, `desc` and `unsorted`"));
        }
    }
    let a = Axis {
        by,
        order_by: attrs.expr("order", no)?,
        order: order.unwrap_or_default(),
        first: attrs.expr("first", no)?,
        others: attrs.expr("others", no)?,
        total: attrs.expr("total", no)?,
        name,
        line: no,
        comments: comments_at(above, no),
    };
    let own = [Some(&a.by), a.order_by.as_ref(), a.total.as_ref()];
    let wrong = if own.into_iter().flatten().any(Expr::is_running) {
        "a crosstab has no running totals"
    } else if a.order_by.is_some() && a.order == Order::Unsorted {
        "`order:` puts them in order, and `unsorted` leaves them as they come"
    } else if a.others.is_some() && a.first.is_none() {
        "`others:` names what is left out by a `first:`"
    } else {
        return Ok(a);
    };
    Err(Error::at(no, wrong))
}

fn cross_value(
    no: usize,
    attrs: &Attrs,
    name: Vec<Segment>,
    above: &Trivia<'_>,
) -> Result<CrossValue> {
    attrs.reject_unknown(&["of", "share"], no)?;
    let Some(of) = attrs.expr("of", no)?.filter(|_| attrs.flags.is_empty()) else {
        let message = "`value` is written `value of:{{ sum(row.amount) }} | Name`";
        return Err(Error::at(no, message));
    };
    if of.is_running() {
        return Err(Error::at(no, "a crosstab has no running totals"));
    }
    let share = match attrs.get("share") {
        Some(v) => Some(Share::parse(v).ok_or_else(|| {
            let known = Share::ALL.map(Share::keyword).join(", ");
            Error::at(no, format!("unknown `share:` `{v}` (have: {known})"))
        })?),
        None => None,
    };
    Ok(CrossValue {
        of,
        share,
        name,
        line: no,
        comments: comments_at(above, no),
    })
}

fn chart_value(l: &Ln<'_>, above: &Trivia<'_>) -> Result<ChartValue> {
    let (head, text) = split_text(l.text);
    let (word, rest) = split_word(head);
    if word != "value" {
        return Err(Error::at(l.no, format!("expected `value`, found `{word}`")));
    }
    let attrs = Attrs::parse(rest, l.no)?;
    attrs.reject_unknown(&["of"], l.no)?;
    let Some(of) = attrs.expr("of", l.no)?.filter(|_| attrs.flags.is_empty()) else {
        let message = "`value` is written `value of:{{ sum(row.amount) }} | Name`";
        return Err(Error::at(l.no, message));
    };
    if of.is_running() {
        return Err(Error::at(l.no, "a chart has no running totals"));
    }
    Ok(ChartValue {
        of,
        name: segments(text.unwrap_or(""), l.no)?,
        line: l.no,
        comments: comments_at(above, l.no),
    })
}

fn cell(l: &Ln<'_>, above: &Trivia<'_>) -> Result<CellDef> {
    let (head, text) = split_text(l.text);
    let (word, rest) = split_word(head);
    if word != "cell" {
        return Err(Error::at(l.no, format!("expected `cell`, found `{word}`")));
    }
    let attrs = Attrs::parse(rest, l.no)?;
    attrs.reject_unknown(&["w", "style", "align"], l.no)?;
    let Some(w) = attrs.get("w") else {
        return Err(Error::at(l.no, "`cell` needs a width: `cell w:40mm | …`"));
    };
    Ok(CellDef {
        w: length(w, l.no)?,
        style: attrs.get("style").map(str::to_string),
        align: attrs.align(l.no)?,
        content: segments(text.unwrap_or(""), l.no)?,
        line: l.no,
        comments: comments_at(above, l.no),
    })
}

// ------------------------------------------------------------------- pieces

/// Split an item line at the first `|` that is not inside `{{ … }}`. The
/// left side is attributes, the right side is the text to draw.
fn split_text(s: &str) -> (&str, Option<&str>) {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"{{") {
            depth += 1;
            i += 2;
            continue;
        }
        if bytes[i..].starts_with(b"}}") {
            depth = depth.saturating_sub(1);
            i += 2;
            continue;
        }
        if bytes[i] == b'|' && depth == 0 {
            let (head, tail) = s.split_at(i);
            return (head.trim_end(), Some(tail[1..].trim()));
        }
        i += 1;
    }
    (s, None)
}

/// Split a text line into literals and `{{ … }}` expressions.
///
/// Public because a designer builds content from what someone typed into a
/// property box, which is the same text this reads out of a file.
pub fn segments(s: &str, line: usize) -> Result<Vec<Segment>> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(open) = rest.find("{{") {
        if open > 0 {
            out.push(Segment::Lit(rest[..open].to_string()));
        }
        let after = &rest[open + 2..];
        let Some(close) = after.find("}}") else {
            return Err(Error::at(line, "unclosed `{{` in text"));
        };
        let source = after[..close].trim();
        out.push(Segment::Expr(expression(source, line)?));
        rest = &after[close + 2..];
    }
    if !rest.is_empty() {
        out.push(Segment::Lit(rest.to_string()));
    }
    Ok(out)
}

pub(crate) fn expression(source: &str, line: usize) -> Result<Expr> {
    if source.len() > MAX_EXPR_CHARS {
        return Err(Error::at(
            line,
            format!("expression longer than {MAX_EXPR_CHARS} characters"),
        ));
    }
    expr::parse(source, line)
}

fn expr_of(v: &str, line: usize) -> Result<Expr> {
    // `source:{{ doc.lines }}` and `source:doc.lines` mean the same thing;
    // the braces are habit from the text lines and are allowed, not required.
    let inner = v
        .trim()
        .strip_prefix("{{")
        .and_then(|s| s.strip_suffix("}}"))
        .unwrap_or(v)
        .trim();
    expression(inner, line)
}

/// `key:value` tokens plus bare flags, with `{{ … }}` kept intact.
struct Attrs {
    map: BTreeMap<String, String>,
    flags: Vec<String>,
}

impl Attrs {
    fn parse(s: &str, line: usize) -> Result<Attrs> {
        let mut map = BTreeMap::new();
        let mut flags = Vec::new();
        for tok in tokens(s) {
            match tok.split_once(':') {
                Some((k, v)) if !k.is_empty() => {
                    if map.insert(k.to_string(), v.to_string()).is_some() {
                        return Err(Error::at(line, format!("duplicate attribute `{k}`")));
                    }
                }
                _ => flags.push(tok),
            }
        }
        Ok(Attrs { map, flags })
    }

    fn get(&self, k: &str) -> Option<&str> {
        self.map.get(k).map(String::as_str)
    }

    fn flag(&self, k: &str) -> bool {
        self.flags.iter().any(|f| f == k)
    }

    fn align(&self, line: usize) -> Result<Option<Align>> {
        match self.get("align") {
            Some(v) => Align::parse(v)
                .map(Some)
                .ok_or_else(|| Error::at(line, format!("unknown alignment `{v}`"))),
            None => Ok(None),
        }
    }

    fn valign(&self, line: usize) -> Result<VAlign> {
        let Some(v) = self.get("valign") else {
            return Ok(VAlign::default());
        };
        VAlign::parse(v).ok_or_else(|| {
            let message = format!("unknown `valign:` `{v}` (top, middle, bottom)");
            Error::at(line, message)
        })
    }

    fn length(&self, k: &str, line: usize) -> Result<Option<Mm>> {
        self.get(k).map(|v| length(v, line)).transpose()
    }

    fn points(&self, k: &str, line: usize) -> Result<Option<f64>> {
        self.get(k).map(|v| points(v, line)).transpose()
    }

    fn color(&self, k: &str, line: usize) -> Result<Option<Color>> {
        self.get(k).map(|v| color(v, line)).transpose()
    }

    fn expr(&self, k: &str, line: usize) -> Result<Option<Expr>> {
        self.get(k).map(|v| expr_of(v, line)).transpose()
    }

    /// A required `key:<length>,<length>`.
    fn pair(&self, k: &str, line: usize) -> Result<(Mm, Mm)> {
        match self.get(k).and_then(|v| v.split_once(',')) {
            Some((a, b)) => Ok((length(a, line)?, length(b, line)?)),
            None => Err(Error::at(
                line,
                format!("expected two lengths, like `{k}:10mm,5mm`"),
            )),
        }
    }

    fn reject_unknown(&self, known: &[&str], line: usize) -> Result<()> {
        for k in self.map.keys() {
            if !known.contains(&k.as_str()) {
                return Err(Error::at(
                    line,
                    format!("unknown attribute `{k}` (have: {})", known.join(", ")),
                ));
            }
        }
        Ok(())
    }
}

/// Whitespace-separated tokens, except inside `{{ … }}`.
fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0usize;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' && chars.peek() == Some(&'{') {
            chars.next();
            depth += 1;
            cur.push_str("{{");
            continue;
        }
        if c == '}' && chars.peek() == Some(&'}') {
            chars.next();
            depth = depth.saturating_sub(1);
            cur.push_str("}}");
            continue;
        }
        if c.is_whitespace() && depth == 0 {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// A length in `mm` or `pt`, returned in millimetres.
pub fn length(s: &str, line: usize) -> Result<Mm> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("mm") {
        return number(v, s, line);
    }
    if let Some(v) = s.strip_suffix("pt") {
        return Ok(number(v, s, line)? * MM_PER_PT);
    }
    Err(Error::at(line, format!("`{s}` needs a unit: mm or pt")))
}

/// A length in points — font sizes and stroke widths stay in pt, because
/// that is how type sizes and strokes are usually given.
pub fn points(s: &str, line: usize) -> Result<f64> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("pt") {
        return number(v, s, line);
    }
    if let Some(v) = s.strip_suffix("mm") {
        return Ok(number(v, s, line)? / MM_PER_PT);
    }
    Err(Error::at(line, format!("`{s}` needs a unit: pt or mm")))
}

fn number(v: &str, whole: &str, line: usize) -> Result<f64> {
    let n: f64 = v
        .trim()
        .parse()
        .map_err(|_| Error::at(line, format!("`{whole}` is not a number with a unit")))?;
    if !n.is_finite() {
        return Err(Error::at(line, format!("`{whole}` is not a finite length")));
    }
    Ok(n)
}

pub fn color(s: &str, line: usize) -> Result<Color> {
    let hex = s.trim().strip_prefix('#').unwrap_or("");
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(Error::at(
            line,
            format!("`{s}` is not a colour like `#3366cc`"),
        ));
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0);
    Ok(Color {
        r: byte(0),
        g: byte(2),
        b: byte(4),
    })
}

/// Cross-checks that need the whole template: references resolve, and the
/// per-page bands are unique.
fn check(t: &Template, meta_line: usize) -> Result<()> {
    if t.fonts.is_empty() {
        return Err(Error::new("a template needs at least one `@font`"));
    }
    if t.styles.is_empty() {
        return Err(Error::new("a template needs at least one `@style`"));
    }
    for (name, s) in &t.styles {
        if !t.fonts.iter().any(|f| f.id == s.font) {
            return Err(Error::new(format!(
                "`@style {name}` uses font `{}`, which no `@font` declares",
                s.font
            )));
        }
    }
    for kind in [BandKind::PageHeader, BandKind::PageFooter] {
        if t.bands.iter().filter(|b| b.kind == kind).count() > 1 {
            return Err(Error::new(format!(
                "at most one `@band {}`: it is the furniture of every page",
                kind.keyword()
            )));
        }
    }
    for b in &t.bands {
        if b.source.is_some() && b.kind != BandKind::Detail {
            return Err(Error::at(
                b.line,
                format!(
                    "`source:` belongs on a `detail` band, not on `{}`",
                    b.kind.keyword()
                ),
            ));
        }
        let mut crosstab = false;
        let subreport = b.items.iter().any(|i| {
            matches!(
                i,
                Item::Object(Object {
                    shape: Shape::Subreport(_),
                    ..
                })
            )
        });
        for item in &b.items {
            let mut named = Vec::new();
            match item {
                Item::Text { style, .. } => named.push((style.clone(), item.line())),
                Item::Row { style, cells, .. } => {
                    named.push((style.clone(), item.line()));
                    for c in cells {
                        named.push((c.style.clone(), c.line));
                    }
                }
                Item::Object(Object {
                    shape: Shape::Text(b),
                    line,
                    ..
                }) => {
                    named.push((b.style.clone(), *line));
                    if let Some(font) = &b.font {
                        if !t.fonts.iter().any(|f| f.id == *font) {
                            return Err(Error::at(*line, format!("unknown font `{font}`")));
                        }
                    }
                }
                Item::Object(Object {
                    shape: Shape::Barcode(b),
                    line,
                    ..
                }) => named.push((b.style.clone(), *line)),
                Item::Object(Object {
                    shape: Shape::Chart(c),
                    line,
                    ..
                }) => named.push((c.style.clone(), *line)),
                Item::Object(Object {
                    shape: Shape::Crosstab(c),
                    line,
                    ..
                }) => {
                    if b.kind.is_furniture() {
                        let message = format!(
                            "a `crosstab` is as long as its data, and cannot be in a `{}`",
                            b.kind.keyword()
                        );
                        return Err(Error::at(*line, message));
                    }
                    if std::mem::replace(&mut crosstab, true) {
                        let message = "a band takes one `crosstab`: put the other in its own";
                        return Err(Error::at(*line, message));
                    }
                    if subreport {
                        let message = "a `crosstab` and a `subreport` are both as long as their \
                                       data: put each in a band of its own";
                        return Err(Error::at(*line, message));
                    }
                    let own = [&c.style, &c.head, &c.totals];
                    named.extend(own.map(|s| (s.clone(), *line)));
                }
                Item::Object(Object {
                    shape: Shape::Subreport(s),
                    line,
                    ..
                }) => {
                    if b.kind.is_furniture() {
                        let message = format!(
                            "a `subreport` is as long as its data, and cannot be in a `{}`",
                            b.kind.keyword()
                        );
                        return Err(Error::at(*line, message));
                    }
                    let Some(r) = t.report(&s.report) else {
                        let message = format!("there is no `@report {}`", s.report);
                        return Err(Error::at(*line, message));
                    };
                    let known = |p: &&GivenParam| !r.params.iter().any(|o| o.name == p.name);
                    if let Some(p) = s.params.iter().find(known) {
                        let message = format!("`@report {}` has no `@param {}`", r.name, p.name);
                        return Err(Error::at(p.line, message));
                    }
                }
                Item::Object(Object {
                    shape: Shape::Image(ImageBox { src: Some(src), .. }),
                    line,
                    ..
                }) if t.image(src).is_none() => {
                    return Err(Error::at(*line, format!("there is no `@image {src}`")));
                }
                _ => {}
            }
            for (style, line) in named.into_iter().flat_map(|(s, l)| s.map(|s| (s, l))) {
                if !t.styles.contains_key(&style) {
                    return Err(Error::at(line, format!("unknown style `{style}`")));
                }
            }
        }
    }
    check_names(t, meta_line)
}

/// Every parameter, data set and group something refers to is declared.
fn check_names(t: &Template, meta_line: usize) -> Result<()> {
    let mut groups: Vec<&str> = Vec::new();
    for (i, d) in t.data.iter().enumerate() {
        for g in &d.groups {
            if groups.contains(&g.name.as_str()) {
                return Err(Error::at(
                    g.line,
                    format!("two groups are called `{}`", g.name),
                ));
            }
            groups.push(&g.name);
        }
        // Above, so that a data set cannot end up made of itself.
        let mut bad = Ok(());
        let mut look = |line: usize, e: &Expr| {
            e.each_name(&mut |root, name| {
                let known = t.data[..i].iter().any(|d| Some(d.name.as_str()) == name);
                if root == expr::Root::Data && !known && bad.is_ok() {
                    let name = name.unwrap_or("…");
                    bad = Err(Error::at(line, format!("there is no `@data {name}` above")));
                }
            });
        };
        look(d.line, &d.source);
        d.filter.iter().for_each(|e| look(d.line, e));
        for g in &d.groups {
            let all = [Some(&g.by), g.order_by.as_ref(), g.first.as_ref()];
            all.into_iter().flatten().for_each(|e| look(g.line, e));
        }
        d.sort.iter().for_each(|k| look(k.line, &k.by));
        bad?;
    }
    for b in &t.bands {
        if let Some(g) = b.group.as_ref().filter(|g| !groups.contains(&g.as_str())) {
            return Err(Error::at(
                b.line,
                format!("there is no group `{g}` in any `@data`"),
            ));
        }
    }

    let mut bad = Ok(());
    let mut look = |line: usize, e: &Expr| {
        e.each_name(&mut |root, name| {
            let Some(name) = name else {
                if bad.is_ok() {
                    let root = root.keyword();
                    let message = format!("`{root}` needs a name after it, like `{root}.name`");
                    bad = Err(Error::at(line, message));
                }
                return;
            };
            let missing = match root {
                expr::Root::Param if !t.params.iter().any(|p| p.name == name) => {
                    format!("there is no `@param {name}`")
                }
                expr::Root::Data if t.data_set(name).is_none() => {
                    format!("there is no `@data {name}`")
                }
                expr::Root::Group if !groups.contains(&name) => {
                    format!("there is no group `{name}` in any `@data`")
                }
                _ => return,
            };
            if bad.is_ok() {
                bad = Err(Error::at(line, missing));
            }
        });
    };
    for (_, segs) in &t.meta {
        for s in segs {
            if let Segment::Expr(e) = s {
                look(meta_line, e);
            }
        }
    }
    t.each_expr(&mut look);
    bad
}
