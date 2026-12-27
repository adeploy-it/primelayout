//! Template and data in, a finished PDF and HTML report out.
//!
//! The assertions that matter are about the report, not its looks: the
//! content says what the template asked for, every run points inside the
//! text it draws, pagination settles, the checks find nothing, and both
//! writers produce the same bytes for the same inputs.

use primelayout_core::out::{El, Out, Prim};
use primelayout_core::{check, compile, parse, to_html, to_pdf, FontStore};
use serde_json::json;

/// Any of these will do: this exercises the pipeline, not a typeface. The
/// list is wide enough to hit a stock Windows, macOS or Linux install.
const FAMILIES: &str =
    "Inter, Segoe UI, Helvetica, Arial, DejaVu Sans, Liberation Sans, Nimbus Sans, FreeSans";

/// Whether this machine has any of them. A box with no fonts installed at
/// all skips these tests rather than failing them.
fn have_a_face() -> bool {
    let families: Vec<String> = FAMILIES.split(',').map(|s| s.trim().to_string()).collect();
    primelayout_core::fontdb::system()
        .find(&families, "regular")
        .is_some()
}

fn template() -> String {
    format!(
        "\
#primelayout 0.1

@meta
  title: Invoice {{{{ doc.number }}}}
  lang: it
  locale: it-IT

@font body
  family: {FAMILIES}
  style: regular

@style h1
  font: body
  size: 18pt
  role: h1

@style td
  font: body
  size: 10pt

@style small
  font: body
  size: 8pt

@page
  size: A4
  margin: 20mm

@band page-footer
  text style:small align:right | Pagina {{{{ page.number }}}} di {{{{ page.total }}}}

@band report-header
  text style:h1 | Fattura n. {{{{ doc.number }}}}
  space 4mm
  row header
    cell w:130mm style:td | Descrizione
    cell w:40mm style:td align:right | Importo

@band detail source:{{{{ doc.lines }}}}
  row
    cell w:130mm style:td | {{{{ row.desc }}}}
    cell w:40mm style:td align:right | {{{{ row.amount | money }}}}

@band report-footer over:{{{{ doc.lines }}}}
  space 3mm
  text style:td align:right | Totale: {{{{ sum(row.amount) | money }}}}
"
    )
}

fn data(rows: usize) -> serde_json::Value {
    let lines: Vec<serde_json::Value> = (0..rows)
        .map(|i| {
            json!({ "desc": format!("Voce numero {i} con una descrizione"), "amount": 10.0 + i as f64 })
        })
        .collect();
    json!({ "number": "001/2026", "lines": lines })
}

fn report(rows: usize) -> Option<Out> {
    report_with(rows, data(rows))
}

fn report_with(_rows: usize, data: serde_json::Value) -> Option<Out> {
    if !have_a_face() {
        return None;
    }
    let src = template();
    let t = parse(&src).unwrap();
    // No path anywhere: the face comes from the family list, resolved
    // against this machine and embedded in the output.
    let fonts = primelayout_core::load_fonts(&t, std::path::Path::new(".")).unwrap();
    assert!(!FontStore::is_empty(&fonts));
    Some(compile(&t, &data, &fonts).unwrap())
}

macro_rules! or_skip {
    ($e:expr) => {
        match $e {
            Some(v) => v,
            None => {
                eprintln!("no usable font family on this machine; skipping");
                return;
            }
        }
    };
}

/// Every text a footer drew, page by page.
fn page_texts(out: &Out) -> Vec<String> {
    out.pages
        .iter()
        .map(|p| {
            p.items
                .iter()
                .filter_map(|i| match i {
                    Prim::Frame { target, .. } => out.text_of(target),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect()
}

#[test]
fn the_report_says_what_the_template_asked_for() {
    let out = or_skip!(report(12));

    assert_eq!(out.meta("title"), Some("Invoice 001/2026"));
    assert_eq!(out.meta("lang"), Some("it"));

    // The report records the family it actually embedded, which is one of
    // the ones asked for and not the whole list.
    let embedded = &out.fonts[0].family;
    assert!(
        FAMILIES.split(',').any(|f| f.trim() == embedded),
        "embedded family `{embedded}` is not one of the requested ones"
    );

    // Adjacent rows form one table, header included.
    let tables: Vec<_> = out
        .content
        .iter()
        .filter_map(|b| match b {
            El::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .collect();
    assert_eq!(tables.len(), 1, "adjacent rows form one table");
    assert_eq!(tables[0].len(), 13, "one header row plus twelve details");
    assert!(tables[0][0].header);

    assert_eq!(check(&out).unwrap(), vec![], "a clean report has no issues");
}

#[test]
fn every_run_points_inside_the_text_it_draws() {
    let out = or_skip!(report(40));
    for page in &out.pages {
        for item in &page.items {
            let Prim::Frame { target, lines, .. } = item else {
                continue;
            };
            let len = out
                .text_of(target)
                .expect("frame targets content")
                .chars()
                .count();
            for run in lines.iter().flat_map(|l| &l.runs) {
                assert!(
                    run.start <= run.end && run.end <= len,
                    "run {run:?} outside #{target}"
                );
            }
        }
    }
}

#[test]
fn pagination_and_page_total_settle() {
    let out = or_skip!(report(120));
    let total = out.pages.len();
    assert!(total > 1, "120 rows do not fit on one A4 page");

    // `page.total` is a fixpoint: the footer of every page must name the
    // page count the layout actually produced.
    for (i, text) in page_texts(&out).iter().enumerate() {
        let footer = format!("Pagina {} di {total}", i + 1);
        assert!(text.contains(&footer), "page {} lacks `{footer}`", i + 1);
    }
}

#[test]
fn the_pdf_is_tagged_subset_and_deterministic() {
    let (a, b) = (or_skip!(report(30)), or_skip!(report(30)));
    let (pa, pb) = (to_pdf(&a).unwrap(), to_pdf(&b).unwrap());
    assert_eq!(pa, pb, "the same inputs must produce the same PDF bytes");

    assert!(pa.starts_with(b"%PDF-"));
    let tail = String::from_utf8_lossy(&pa[pa.len().saturating_sub(16)..]).to_string();
    assert!(tail.contains("%%EOF"), "truncated PDF: {tail:?}");
    assert!(
        contains(&pa, b"/StructTreeRoot"),
        "the PDF carries a structure tree"
    );
    assert!(contains(&pa, b"/MarkInfo"), "the PDF says it is tagged");

    // A subset, not the whole face: the PDF is smaller than the font file.
    let face = a.fonts[0].bytes.len();
    assert!(
        pa.len() < face,
        "PDF {} bytes vs face {face} bytes",
        pa.len()
    );
}

#[test]
fn the_html_draws_every_page_and_is_deterministic() {
    let (a, b) = (or_skip!(report(120)), or_skip!(report(120)));
    let (ha, hb) = (to_html(&a).unwrap(), to_html(&b).unwrap());
    assert_eq!(ha, hb, "the same inputs must produce the same HTML");

    assert!(ha.starts_with("<!DOCTYPE html>"));
    assert!(ha.contains("<html lang=\"it\">"));
    assert_eq!(ha.matches("<svg class=\"page\"").count(), a.pages.len());
    assert!(ha.contains("@font-face"));
    assert!(ha.contains("Fattura n. 001/2026"));
}

#[test]
fn text_is_escaped_in_html() {
    let mut d = data(1);
    d["lines"][0]["desc"] = json!("<script>alert(1)</script> & co");
    let out = or_skip!(report_with(1, d));
    let html = to_html(&out).unwrap();
    assert!(!html.contains("<script>"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt; &amp; co"));
}

#[test]
fn a_character_the_font_lacks_is_reported() {
    let mut d = data(1);
    // Phoenician: none of the sans faces the template asks for draws it.
    d["lines"][0]["desc"] = json!("Voce \u{10900}");
    let out = or_skip!(report_with(1, d));
    let issues = check(&out).unwrap();
    assert!(
        issues.iter().any(|i| i.message.contains("no glyph")),
        "missing glyph not reported: {issues:?}"
    );
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}
