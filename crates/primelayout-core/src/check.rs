//! Checks on a compiled report: problems the template and data parse past
//! but that a reader of the finished page would notice.
//!
//! None of these stop a render. They are what the studio lists under
//! *Diagnostics* and what `primelayout render --strict` refuses on.

use crate::error::Result;
use crate::model::Mm;
use crate::out::{Index, Out, Prim};
use crate::pdf::store_of;

/// Tolerance for "outside the page": a rounding error is not a problem.
const EPS: Mm = 0.01;

#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    /// 1-based page the problem is on, when it is on one.
    pub page: Option<usize>,
    pub message: String,
}

/// Everything worth telling the author about a compiled report.
pub fn check(out: &Out) -> Result<Vec<Issue>> {
    let store = store_of(out);
    let faces = store.faces()?;
    let index = Index::new(out);
    let mut issues = Vec::new();

    if out.pages.is_empty() {
        issues.push(Issue {
            page: None,
            message: "the report has no pages".to_string(),
        });
    }

    // Missing glyphs, once per font, over all the text set in it.
    let mut per_font: std::collections::BTreeMap<&str, String> = Default::default();
    for page in &out.pages {
        for item in &page.items {
            if let Prim::Frame { target, lines, .. } = item {
                let chars = index.get(target)?.chars();
                for run in lines.iter().flat_map(|l| &l.runs) {
                    let s: String = chars[run.start.min(chars.len())..run.end.min(chars.len())]
                        .iter()
                        .collect();
                    per_font.entry(run.font.as_str()).or_default().push_str(&s);
                }
            }
            if let Prim::Chart { drawn, .. } = item {
                for l in &drawn.labels {
                    per_font.entry(&l.font).or_default().push_str(&l.text);
                }
            }
        }
    }
    for (font, text) in per_font {
        let missing = faces.missing(font, &text)?;
        if !missing.is_empty() {
            let list: String = missing.iter().take(12).collect();
            issues.push(Issue {
                page: None,
                message: format!(
                    "font `{font}` has no glyph for {} character(s): {list} — they print as boxes",
                    missing.len()
                ),
            });
        }
    }

    // Geometry that leaves the page.
    for (i, page) in out.pages.iter().enumerate() {
        for item in &page.items {
            let (x, y, w, h, what) = match item {
                Prim::Frame {
                    x, y, w, target, ..
                } => (*x, *y, *w, 0.0, format!("text `#{target}`")),
                Prim::Rule { x, y, w, .. } => (*x, *y, *w, 0.0, "a rule".to_string()),
                Prim::Line { x1, y1, x2, y2, .. } => (
                    x1.min(*x2),
                    y1.min(*y2),
                    (x1 - x2).abs(),
                    (y1 - y2).abs(),
                    "a line".to_string(),
                ),
                Prim::Rect { x, y, w, h, .. } => (*x, *y, *w, *h, "a rectangle".to_string()),
                Prim::Image { x, y, w, h, .. } => (*x, *y, *w, *h, "a picture".to_string()),
                Prim::Bars {
                    x,
                    y,
                    module,
                    symbol,
                    ..
                } => {
                    let w = module.0 * symbol.w as f64;
                    let h = module.1 * symbol.h as f64;
                    (*x, *y, w, h, "a barcode".to_string())
                }
                Prim::Chart { x, y, w, h, .. } => (*x, *y, *w, *h, "a chart".to_string()),
            };
            if x < -EPS || x + w > page.w + EPS || y < -EPS || y + h > page.h + EPS {
                issues.push(Issue {
                    page: Some(i + 1),
                    message: format!("{what} extends past the edge of the page"),
                });
            }
        }
    }

    // Pictures, barcodes and charts, once per object as well.
    let mut per_object: std::collections::BTreeMap<usize, (&crate::out::Fault, usize)> =
        Default::default();
    for fault in &out.faults {
        per_object.entry(fault.line).or_insert((fault, 0)).1 += 1;
    }
    for (line, (first, times)) in per_object {
        let more = match times {
            1 => String::new(),
            n => format!(" (and {} more like it)", n - 1),
        };
        issues.push(Issue {
            page: Some(first.page),
            message: format!("line {line}: {}{more}", first.message),
        });
    }

    // Text a fixed box could not show: once per box, however many rows
    // repeat it.
    let mut per_box: std::collections::BTreeMap<usize, (usize, usize)> = Default::default();
    for cut in &out.cuts {
        per_box.entry(cut.line).or_insert((cut.page, 0)).1 += 1;
    }
    for (line, (page, times)) in per_box {
        let times = match times {
            1 => String::new(),
            n => format!(" {n} times, first here"),
        };
        issues.push(Issue {
            page: Some(page),
            message: format!(
                "the text box on line {line} is cut{times}: its text needs more height \
                 (make it taller, or add `grow`)"
            ),
        });
    }

    Ok(issues)
}
