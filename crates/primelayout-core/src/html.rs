//! Drawing [`Out`] as HTML.
//!
//! One self-contained page: the fonts the report embeds become `@font-face`
//! rules, and each report page becomes an inline SVG sized in millimetres.
//! SVG rather than absolutely positioned HTML because SVG places text on its
//! *baseline* at a coordinate, which is exactly what the layout computed —
//! and because every character can be given its own `x`, so the browser
//! draws each glyph where [`Faces::shape`] put it instead of re-measuring the
//! line with its own shaper. The HTML and the PDF therefore show the same
//! line breaks and the same positions. The text stays text: selectable,
//! searchable, and printable from the browser at the right page size.

use std::fmt::Write as _;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;

use crate::chart::{svg_path, Drawn};
use crate::error::{Error, Result};
use crate::measure::Faces;
use crate::model::{Mm, MM_PER_PT};
use crate::out::{modules_path, Index, Out, PageOut, Prim, Target};
use crate::pdf::store_of;
use crate::picture::Picture;

/// Where the `@font-face` rules get their bytes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontSource<'a> {
    /// `data:` URLs: the file stands alone. Faces are embedded whole.
    Embed,
    /// `{prefix}{font id}`: for a host (the studio) that serves the fonts
    /// itself and redraws the page on every keystroke.
    Url(&'a str),
}

/// A complete, standalone HTML document.
pub fn to_html(out: &Out) -> Result<String> {
    let mut s = String::new();
    let lang = out.meta("lang").unwrap_or("en");
    let title = out.meta("title").unwrap_or("Report");
    let _ = write!(
        s,
        "<!DOCTYPE html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <meta name=\"generator\" content=\"PrimeLayout {}\">\n<title>{}</title>\n<style>\n",
        attr(lang),
        env!("CARGO_PKG_VERSION"),
        text(title)
    );
    s.push_str(&font_faces(out, FontSource::Embed));
    s.push_str(&base_css(out));
    s.push_str("</style>\n</head>\n<body>\n<main>\n");
    let store = store_of(out);
    let faces = store.faces()?;
    let index = Index::new(out);
    let mut album = Album::new(out);
    for (i, page) in out.pages.iter().enumerate() {
        let number = (i + 1, out.pages.len());
        svg(&mut s, page, number, &index, &faces, &mut album)?;
    }
    s.push_str("</main>\n</body>\n</html>\n");
    Ok(s)
}

/// `@font-face` rules for every face the report carries.
pub fn font_faces(out: &Out, source: FontSource) -> String {
    let mut s = String::new();
    for f in &out.fonts {
        let url = match source {
            FontSource::Embed => format!(
                "data:{};base64,{}",
                mime(&f.bytes),
                STANDARD.encode(&f.bytes)
            ),
            FontSource::Url(prefix) => format!("{prefix}{}", f.id),
        };
        let _ = writeln!(
            s,
            "@font-face {{ font-family: \"{}\"; src: url(\"{}\"); }}",
            family(&f.id),
            url
        );
    }
    s
}

/// Page chrome for a standalone document: grey desk, white sheets, and a
/// print stylesheet that gives each sheet its own paper page.
fn base_css(out: &Out) -> String {
    let (w, h) = out
        .pages
        .first()
        .map(|p| (p.w, p.h))
        .unwrap_or((210.0, 297.0));
    format!(
        "html {{ background: #e8e8e8; }}\n\
         body {{ margin: 0; padding: 24px 0; }}\n\
         main {{ display: flex; flex-direction: column; align-items: center; gap: 24px; }}\n\
         svg.page {{ background: #fff; box-shadow: 0 1px 4px rgba(0,0,0,.25); max-width: calc(100vw - 32px); height: auto; }}\n\
         svg.page text {{ white-space: pre; font-kerning: none; font-variant-ligatures: none; }}\n\
         @media print {{\n  @page {{ size: {}mm {}mm; margin: 0; }}\n  html {{ background: none; }}\n  body {{ padding: 0; }}\n  main {{ gap: 0; }}\n  svg.page {{ box-shadow: none; break-after: page; max-width: none; }}\n}}\n",
        num(w),
        num(h)
    )
}

/// One report page as an `<svg>` element, coordinates in millimetres.
///
/// Fonts are referred to by the family names [`font_faces`] declares, so
/// the page renders wherever those rules are in scope.
pub fn page_svg(out: &Out, index: usize) -> Result<String> {
    let page = out
        .pages
        .get(index)
        .ok_or_else(|| Error::new(format!("there is no page {}", index + 1)))?;
    let store = store_of(out);
    let number = (index + 1, out.pages.len());
    let mut s = String::new();
    let (index, faces) = (Index::new(out), store.faces()?);
    svg(&mut s, page, number, &index, &faces, &mut Album::new(out))?;
    Ok(s)
}

fn svg(
    s: &mut String,
    page: &PageOut,
    (number, total): (usize, usize),
    index: &Index,
    faces: &Faces,
    album: &mut Album,
) -> Result<()> {
    let _ = writeln!(
        s,
        "<svg class=\"page\" xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" \
         width=\"{w}mm\" height=\"{h}mm\" role=\"document\" aria-label=\"{label}\">",
        w = num(page.w),
        h = num(page.h),
        label = attr(&format!("Page {number} of {total}"))
    );
    s.push_str("<rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>\n");
    draw(s, index, page, faces, album)?;
    s.push_str("</svg>\n");
    Ok(())
}

fn draw(
    s: &mut String,
    index: &Index,
    page: &PageOut,
    faces: &Faces,
    album: &mut Album,
) -> Result<()> {
    for item in &page.items {
        match item {
            Prim::Rule {
                x,
                y,
                w,
                stroke_pt,
                color,
            } => {
                let sw = stroke_pt * MM_PER_PT;
                let mid = y + sw / 2.0;
                let _ = writeln!(
                    s,
                    "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-width=\"{}\"/>",
                    num(*x),
                    num(mid),
                    num(x + w),
                    num(mid),
                    color.to_hex(),
                    num(sw)
                );
            }
            Prim::Line {
                x1,
                y1,
                x2,
                y2,
                stroke_pt,
                color,
            } => {
                let _ = writeln!(
                    s,
                    "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-width=\"{}\"/>",
                    num(*x1),
                    num(*y1),
                    num(*x2),
                    num(*y2),
                    color.to_hex(),
                    num(stroke_pt * MM_PER_PT)
                );
            }
            Prim::Rect {
                x,
                y,
                w,
                h,
                stroke,
                fill,
            } => {
                let fill = fill.map_or("none".to_string(), |c| c.to_hex());
                let stroke = stroke.map_or(String::new(), |(pt, c)| {
                    format!(
                        " stroke=\"{}\" stroke-width=\"{}\"",
                        c.to_hex(),
                        num(pt * MM_PER_PT)
                    )
                });
                let _ = writeln!(
                    s,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{fill}\"{stroke}/>",
                    num(*x),
                    num(*y),
                    num(*w),
                    num(*h)
                );
            }
            Prim::Image {
                target,
                picture,
                x,
                y,
                w,
                h,
            } => {
                album.define(s, *picture);
                let _ = writeln!(
                    s,
                    "<use href=\"#pl-img-{picture}\" transform=\"translate({} {}) scale({} {})\"{}/>",
                    num(*x),
                    num(*y),
                    num(*w),
                    num(*h),
                    figure(index, target.as_deref())?
                );
            }
            Prim::Bars {
                target,
                x,
                y,
                module: (across, down),
                symbol,
                color,
            } => {
                // Whole modules under a scale of six decimals: rounding every
                // bar by itself would make some wider than others.
                let _ = writeln!(
                    s,
                    "<path transform=\"translate({} {}) scale({across:.6} {down:.6})\" \
                     shape-rendering=\"crispEdges\" fill=\"{}\" d=\"{}\"{}/>",
                    num(*x),
                    num(*y),
                    color.to_hex(),
                    modules_path(&symbol.dark),
                    figure(index, target.as_deref())?
                );
            }
            Prim::Chart {
                target,
                x,
                y,
                drawn,
                ..
            } => chart(
                s,
                drawn,
                (*x, *y),
                &figure(index, target.as_deref())?,
                faces,
            )?,
            Prim::Frame {
                target,
                x,
                y,
                lines,
                ..
            } => {
                let content = index.get(target)?;
                let chars = content.chars();
                let role = role_of(content);
                let _ = writeln!(s, "<g data-id=\"{}\"{role}>", attr(target));
                for line in lines {
                    let mut pen: Mm = 0.0;
                    for run in &line.runs {
                        let start = run.x.unwrap_or(pen);
                        let slice: String = chars
                            [run.start.min(chars.len())..run.end.min(chars.len())]
                            .iter()
                            .collect();
                        let shaped = faces.shape(&run.font, run.size_pt, &slice)?;
                        let mut xs = String::new();
                        let mut cursor = x + start;
                        for (k, g) in shaped.iter().enumerate() {
                            if k > 0 {
                                xs.push(' ');
                            }
                            xs.push_str(&num(cursor));
                            cursor += g.advance;
                        }
                        pen = cursor - x;
                        if slice.is_empty() {
                            continue;
                        }
                        let fill = if run.color == crate::model::Color::BLACK {
                            String::new()
                        } else {
                            format!(" fill=\"{}\"", run.color.to_hex())
                        };
                        let _ = writeln!(
                            s,
                            "<text x=\"{xs}\" y=\"{}\" font-family=\"{}\" font-size=\"{}\"{fill}>{}</text>",
                            num(y + line.y),
                            family(&run.font),
                            num(run.size_pt * MM_PER_PT),
                            text(&slice)
                        );
                    }
                }
                s.push_str("</g>\n");
            }
        }
    }
    Ok(())
}

/// A chart: its marks, each saying its value to a pointer held over it, and
/// its labels.
fn chart(s: &mut String, c: &Drawn, at: (Mm, Mm), role: &str, faces: &Faces) -> Result<()> {
    let (x, y) = (num(at.0), num(at.1));
    let _ = writeln!(s, "<g transform=\"translate({x} {y})\"{role}>");
    for m in &c.shapes {
        let fill = m.fill.map_or("none".to_string(), |(c, _)| c.to_hex());
        let _ = write!(s, "<path fill=\"{fill}\"");
        if let Some((_, opacity)) = m.fill.filter(|(_, o)| *o < 1.0) {
            let _ = write!(s, " fill-opacity=\"{}\"", num(opacity));
        }
        if let Some((c, w)) = m.stroke {
            let _ = write!(
                s,
                " stroke=\"{}\" stroke-width=\"{}\" stroke-linejoin=\"round\"",
                c.to_hex(),
                num(w)
            );
        }
        let _ = write!(s, " d=\"{}\"", svg_path(&m.path));
        let _ = match m.tip.as_str() {
            "" => writeln!(s, "/>"),
            tip => writeln!(s, "><title>{}</title></path>", text(tip)),
        };
    }
    for l in &c.labels {
        let mut xs = String::new();
        let mut cursor = l.x;
        for g in faces.shape(&l.font, l.size_pt, &l.text)? {
            if !xs.is_empty() {
                xs.push(' ');
            }
            xs.push_str(&num(cursor));
            cursor += g.advance;
        }
        let turn = match l.up {
            true => format!(" transform=\"rotate(-90 {} {})\"", num(l.x), num(l.y)),
            false => String::new(),
        };
        let _ = writeln!(
            s,
            "<text x=\"{xs}\" y=\"{}\" font-family=\"{}\" font-size=\"{}\" fill=\"{}\"{turn}>{}</text>",
            num(l.y),
            family(&l.font),
            num(l.size_pt * MM_PER_PT),
            l.color.to_hex(),
            text(&l.text)
        );
    }
    s.push_str("</g>\n");
    Ok(())
}

/// The pictures of a document, written where each is first used: the pages
/// after that refer to it, so a logo is in the file once.
struct Album<'a> {
    pictures: &'a [Picture],
    written: Vec<bool>,
}

impl<'a> Album<'a> {
    fn new(out: &'a Out) -> Album<'a> {
        Album {
            pictures: &out.pictures,
            written: vec![false; out.pictures.len()],
        }
    }

    fn define(&mut self, s: &mut String, i: usize) {
        let Some(p) = self.pictures.get(i) else {
            return;
        };
        if !std::mem::replace(&mut self.written[i], true) {
            let _ = writeln!(
                s,
                "<defs><image id=\"pl-img-{i}\" width=\"1\" height=\"1\" \
                 style=\"image-orientation:none\" preserveAspectRatio=\"none\" href=\"data:{};base64,{}\"/></defs>",
                p.kind.mime(),
                STANDARD.encode(&p.bytes)
            );
        }
    }
}

/// How a picture presents itself: with its text, or not at all.
fn figure(index: &Index, target: Option<&str>) -> Result<String> {
    Ok(match target.map(|t| index.get(t)).transpose()? {
        Some(Target::Block {
            text,
            artifact: false,
            ..
        }) => format!(" role=\"img\" aria-label=\"{}\"", attr(text)),
        _ => " aria-hidden=\"true\"".to_string(),
    })
}

/// A hint for assistive technology about what a frame is.
fn role_of(content: Target) -> String {
    match content {
        Target::Block { artifact: true, .. } => " aria-hidden=\"true\"".to_string(),
        Target::Block { tag, .. } => match tag.strip_prefix('h') {
            Some(level) => format!(" role=\"heading\" aria-level=\"{}\"", attr(level)),
            None => String::new(),
        },
        Target::Row(_) => " role=\"row\"".to_string(),
    }
}

/// The CSS family a font id is declared under. Prefixed so a report's
/// `body` font can never collide with a family the page already knows.
pub fn family(id: &str) -> String {
    format!("pl-{id}")
}

fn mime(bytes: &[u8]) -> &'static str {
    match bytes.get(..4) {
        Some(b"OTTO") => "font/otf",
        Some(b"ttcf") => "font/collection",
        _ => "font/ttf",
    }
}

/// Coordinates with three decimals, trailing zeros trimmed: a micrometre is
/// below anything a screen or printer resolves, and short numbers keep a
/// report with thousands of characters from tripling in size.
fn num(v: f64) -> String {
    let v = if v.abs() < 5e-4 { 0.0 } else { v };
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn attr(s: &str) -> String {
    text(s).replace('"', "&quot;")
}
