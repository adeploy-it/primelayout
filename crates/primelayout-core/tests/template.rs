//! Parsing and expressions — everything that needs neither a font nor a page.

use primelayout_core::expr::{self, PageVars, Scope};
use primelayout_core::format::Locale;
use primelayout_core::model::{BandKind, Item, Role};
use primelayout_core::parse;
use serde_json::json;

const TEMPLATE: &str = "\
#primelayout 0.1

@meta
  title: Invoice {{ doc.number }}
  lang: it

@font body
  family: Inter, Arial

@style h1
  font: body
  size: 18pt
  role: h1

@style td
  font: body
  size: 10pt

@page
  size: A4
  margin: 20mm

@band report-header
  text style:h1 | Invoice {{ doc.number }}
  space 4mm

@band detail source:{{ doc.lines }}
  row header
    cell w:100mm style:td | {{ row.desc }}
    cell w:40mm style:td align:right | {{ row.amount | money }}
";

fn scope<'a>(doc: &'a serde_json::Value, rows: &'a [serde_json::Value]) -> Scope<'a> {
    Scope {
        rows,
        page: PageVars {
            number: 2,
            total: 7,
        },
        locale: Locale::It,
        ..Scope::new(doc)
    }
}

#[test]
fn parses_a_template() {
    let t = parse(TEMPLATE).unwrap();
    assert_eq!(t.fonts.len(), 1);
    // A family list is a preference order, not one name with commas in it.
    assert_eq!(t.fonts[0].families, ["Inter", "Arial"]);
    assert!(t.fonts[0].file.is_none());
    assert_eq!(t.styles.len(), 2);
    assert_eq!(t.style("h1").unwrap().role, Role::Heading(1));
    assert_eq!(t.page.content_width(), 170.0);

    let detail = t.bands.iter().find(|b| b.kind == BandKind::Detail).unwrap();
    // `source:` implies `over:`: iterating an array is also totalling it.
    assert!(detail.source.is_some() && detail.over.is_some());
    let Item::Row { header, cells, .. } = &detail.items[0] else {
        panic!("expected a row");
    };
    assert!(header);
    assert_eq!(cells.len(), 2);
    assert_eq!(cells[0].w, 100.0);
}

#[test]
fn rejects_what_it_cannot_mean() {
    let cases = [
        ("no magic line", "@meta\n  title: x\n"),
        ("tab indentation", "#primelayout 0.1\n@meta\n\ttitle: x\n"),
        ("unknown section", "#primelayout 0.1\n@nope\n  a: b\n"),
        (
            "unknown style",
            "#primelayout 0.1\n@font f\n  file: f.ttf\n@style s\n  font: f\n\
             @band detail\n  text style:missing | hi\n",
        ),
        (
            "style over a font nobody declared",
            "#primelayout 0.1\n@font f\n  file: f.ttf\n@style s\n  font: ghost\n\
             @band detail\n  text | hi\n",
        ),
        (
            "a font style nothing can match",
            "#primelayout 0.1\n@font f\n  family: Arial\n  style: semibold\n\
             @style s\n  font: f\n@band detail\n  text | hi\n",
        ),
        (
            "two page footers",
            "#primelayout 0.1\n@font f\n  file: f.ttf\n@style s\n  font: f\n\
             @band page-footer\n  text | a\n@band page-footer\n  text | b\n",
        ),
    ];
    for (what, src) in cases {
        assert!(parse(src).is_err(), "{what} should not parse");
    }
}

#[test]
fn evaluates_paths_aggregates_and_filters() {
    let doc = json!({
        "number": "001/2026",
        "lines": [
            { "desc": "a", "amount": 1234.5 },
            { "desc": "b", "amount": 65.5 },
            { "desc": "c" },
        ],
    });
    let rows: Vec<serde_json::Value> = doc["lines"].as_array().unwrap().clone();
    let s = scope(&doc, &rows);
    let eval = |src: &str| expr::eval_to_string(&expr::parse(src, 1).unwrap(), &s, 1).unwrap();

    assert_eq!(eval("doc.number"), "001/2026");
    assert_eq!(eval("doc.lines[1].desc"), "b");
    assert_eq!(eval("page.number"), "2");
    assert_eq!(eval("page.total"), "7");
    // A row without an amount contributes nothing: an absent amount is not
    // a zero, and `count()` still counts the row.
    assert_eq!(eval("sum(row.amount) | money"), "1.300,00");
    assert_eq!(eval("count()"), "3");
    assert_eq!(eval("avg(row.amount) | num(2)"), "650,00");
    assert_eq!(eval("doc.lines[2].amount | default('—')"), "—");
    assert_eq!(eval("doc.missing.deeply"), "");
    assert_eq!(eval("'2026-08-28' | date('dd/mm/yyyy')"), "28/08/2026");
    assert_eq!(eval("doc.number | upper"), "001/2026");
}

/// A template that names no file is resolved against the machine, so the
/// family index has to be readable — including on a box with no fonts at
/// all, where the right answer is an empty list rather than a panic.
#[test]
fn the_font_index_is_readable() {
    let db = primelayout_core::fontdb::system();
    let families = db.families();
    assert!(families.len() <= db.len(), "a family cannot have no faces");
    for name in families.iter().take(20) {
        assert!(!name.trim().is_empty(), "a nameless family is a parse bug");
    }
}

#[test]
fn a_row_outside_a_detail_band_is_an_error() {
    let doc = json!({});
    let s = Scope {
        row: None,
        ..scope(&doc, &[])
    };
    let e = expr::parse("row.amount", 3).unwrap();
    let err = expr::eval(&e, &s, 3).unwrap_err();
    assert_eq!(err.line, 3);
}
