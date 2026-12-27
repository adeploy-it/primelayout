//! # primelayout-core
//!
//! A report engine: a template (`.plyt`) plus a normalized JSON document in,
//! a finished PDF or HTML document out, with the layout computed once —
//! lines broken, pages decided, glyphs placed — and drawn the same way in
//! both.
//!
//! The language the templates are written in is specified in `SPEC.md`; how
//! the engine works is in `docs/ENGINE.md`.
//!
//! ```no_run
//! use serde_json::json;
//!
//! let template = std::fs::read_to_string("examples/invoice.plyt").unwrap();
//! let t = primelayout_core::parse(&template).unwrap();
//! // Faces are resolved by family against the fonts installed here.
//! let fonts = primelayout_core::load_fonts(&t, std::path::Path::new("examples")).unwrap();
//! let data = json!({ "number": "001/2026", "lines": [] });
//! let pdf = primelayout_core::render_pdf(&template, &data, &fonts).unwrap();
//! assert!(pdf.starts_with(b"%PDF"));
//! ```

pub mod barcode;
pub mod chart;
pub mod check;
pub mod compile;
pub mod crosstab;
pub mod design;
pub mod error;
pub mod expr;
pub mod fontdb;
pub mod format;
pub mod html;
pub mod measure;
pub mod model;
pub mod out;
pub mod params;
pub mod parse;
pub mod pdf;
pub mod picture;
mod qr;
pub mod sets;
pub mod write;

use std::path::{Path, PathBuf};

use serde_json::Value;

pub use check::{check, Issue};
pub use compile::{compile, compile_with};
pub use error::{Error, Result};
pub use html::to_html;
pub use measure::FontStore;
pub use model::Template;
pub use out::Out;
pub use parse::parse;
pub use pdf::to_pdf;
pub use write::to_source;

/// Parse a template, compile it against `data`, and draw it as PDF.
pub fn render_pdf(template: &str, data: &Value, fonts: &FontStore) -> Result<Vec<u8>> {
    let t = parse(template)?;
    to_pdf(&compile(&t, data, fonts)?)
}

/// Parse a template, compile it against `data`, and draw it as one HTML
/// page holding every report page.
pub fn render_html(template: &str, data: &Value, fonts: &FontStore) -> Result<String> {
    let t = parse(template)?;
    to_html(&compile(&t, data, fonts)?)
}

/// Read every face a template declares.
///
/// Reading the filesystem is deliberately *not* part of parsing: checking a
/// template must not require the fonts it names, and a compile is the only
/// step that needs the bytes.
pub fn load_fonts(t: &Template, base: &Path) -> Result<FontStore> {
    let mut store = FontStore::new();
    for f in &t.fonts {
        let (path, family) = resolve_face(f, base)?;
        let bytes = std::fs::read(&path)
            .map_err(|e| Error::at(f.line, format!("font `{}`: {}: {e}", f.id, path.display())))?;
        store.insert(&f.id, bytes, family);
    }
    Ok(store)
}

/// Which file a `@font` means, and what family that file turned out to be.
///
/// A template normally names families and lets this pick the face installed
/// here; `file:` pins one instead. Either way the bytes are embedded in the
/// output, so what the *document* renders with never depends on the machine
/// that read it — only on the machine that compiled it, which is the same
/// trade every report generator makes and the reason the resolved family is
/// written into the document rather than the requested one.
fn resolve_face(f: &model::FontDecl, base: &Path) -> Result<(PathBuf, String)> {
    if let Some(spec) = &f.file {
        let path = font_path(spec, base).map_err(|e| Error::at(f.line, e.message))?;
        let family = f.families.first().cloned().unwrap_or_else(|| f.id.clone());
        return Ok((path, family));
    }

    let db = fontdb::system();
    match db.find(&f.families, &f.style) {
        Some(face) => Ok((face.path.clone(), face.family.clone())),
        None => Err(Error::at(f.line, no_such_family(f, db))),
    }
}

fn no_such_family(f: &model::FontDecl, db: &fontdb::SystemFonts) -> String {
    let asked = f.families.join(", ");
    // Offer what this machine does have that looks related, rather than a
    // list of six hundred families or nothing at all.
    let installed = db.families();
    let near: Vec<&String> = installed
        .iter()
        .filter(|name| {
            f.families.iter().any(|want| {
                let (a, b) = (name.to_ascii_lowercase(), want.to_ascii_lowercase());
                a.contains(&b) || b.contains(&a)
            })
        })
        .take(5)
        .collect();

    let hint = if near.is_empty() {
        format!("this machine has {} families installed", installed.len())
    } else {
        format!(
            "did you mean {}?",
            near.iter()
                .map(|n| format!("`{n}`"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    format!(
        "font `{}`: no installed face matches family `{asked}` in style `{}` — {hint} \
         (or pin one with `file:`)",
        f.id, f.style
    )
}

/// Resolve a `file:` value: expand `$NAME` and `${NAME}` from the
/// environment, then resolve what is left relative to the template.
///
/// The environment supplies a *path*, never a value that reaches the page —
/// determinism (SPEC §8) is about what the document says, and this decides
/// only where a font lives on this machine.
pub fn font_path(spec: &str, base: &Path) -> Result<PathBuf> {
    let expanded = expand_env(spec)?;
    if expanded.trim().is_empty() {
        return Err(Error::new(format!("`file: {spec}` resolved to nothing")));
    }
    let p = Path::new(&expanded);
    Ok(if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p)
    })
}

/// An unset variable is an error, not an empty string.
///
/// Expanding it to nothing turns `file: $PRIMELAYOUT_FONT` into the
/// template's own directory and reports "cannot find the path specified" —
/// an accurate message about the wrong problem. What the author needs to be
/// told is which variable nobody set.
fn expand_env(s: &str) -> Result<String> {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '$' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let braced = chars.get(i + 1) == Some(&'{');
        let start = i + if braced { 2 } else { 1 };
        let mut end = start;
        while end < chars.len()
            && (chars[end].is_alphanumeric() || chars[end] == '_')
            && !(braced && chars[end] == '}')
        {
            end += 1;
        }
        let name: String = chars[start..end].iter().collect();
        if braced && chars.get(end) == Some(&'}') {
            end += 1;
        }
        if name.is_empty() {
            out.push('$');
            i += 1;
            continue;
        }
        let value = std::env::var(&name).map_err(|_| {
            Error::new(format!(
                "`file: {s}` needs the environment variable `{name}`, which is not set — \
                 point it at a .ttf/.otf file, pass `--font <path>`, or write a path in \
                 the template"
            ))
        })?;
        out.push_str(&value);
        i = end;
    }
    Ok(out)
}
