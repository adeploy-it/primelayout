//! What a designer asks the engine, besides laying a report out.

use std::path::Path;

use primelayout_core::model::{Item, Shape};
use primelayout_core::out::{Out, Prim};
use primelayout_core::{compile, design, load_fonts, parse, to_source};
use serde_json::{json, Value};

const INVOICE: &str = include_str!("../../../examples/invoice.plyt");
const DATA: &str = include_str!("../../../examples/invoice.json");

fn data() -> Value {
    serde_json::from_str(DATA).unwrap()
}

/// Where every run of text and every line ended up, whatever drew them.
fn marks(out: &Out) -> Vec<(usize, String, i64, i64)> {
    let um = |mm: f64| (mm * 1000.0).round() as i64;
    let mut all = Vec::new();
    for (p, page) in out.pages.iter().enumerate() {
        for item in &page.items {
            match item {
                Prim::Frame {
                    target,
                    x,
                    y,
                    lines,
                    ..
                } => {
                    let text: Vec<char> = out.text_of(target).unwrap().chars().collect();
                    for line in lines {
                        for r in &line.runs {
                            let s: String = text[r.start..r.end].iter().collect();
                            all.push((p, s, um(x + r.x.unwrap()), um(y + line.y)));
                        }
                    }
                }
                Prim::Image { .. } | Prim::Bars { .. } | Prim::Chart { .. } => {}
                Prim::Rule {
                    x, y, stroke_pt, ..
                } => {
                    let mid = y + stroke_pt * 25.4 / 72.0 / 2.0;
                    all.push((p, "—".into(), um(*x), um(mid)));
                }
                Prim::Line { x1, y1, .. } => all.push((p, "—".into(), um(*x1), um(*y1))),
                Prim::Rect { .. } => {}
            }
        }
    }
    all.sort();
    all
}

/// Turning a flowing band into a placed one must not move anything: that is
/// what makes it safe to offer on a report already in use.
#[test]
fn placing_a_flowing_band_moves_nothing() {
    let mut t = parse(INVOICE).unwrap();
    let Ok(fonts) = load_fonts(&t, Path::new(".")) else {
        return;
    };
    let before = marks(&compile(&t, &data(), &fonts).unwrap());
    for i in 0..t.bands.len() {
        design::place(&mut t, i, &fonts).unwrap();
        assert!(t.bands[i].h.is_some());
    }
    let t = parse(&to_source(&t)).expect("still a template");
    let after = marks(&compile(&t, &data(), &fonts).unwrap());
    assert_eq!(before, after);
}

#[test]
fn placing_keeps_conditions_styles_and_comments() {
    let mut t = parse(
        "#primelayout 0.2
@font body
  family: Inter, Arial, DejaVu Sans, Liberation Sans, Segoe UI, Helvetica
@style td
  font: body
@style b
  font: body
@band detail source:{{ doc.a }}
  // nota
  row style:td when:{{ row.x }}
    cell w:20mm | a
    cell w:30mm style:b align:right | b
",
    )
    .unwrap();
    let Ok(fonts) = load_fonts(&t, Path::new(".")) else {
        return;
    };
    design::place(&mut t, 0, &fonts).unwrap();
    let [Item::Object(a), Item::Object(b)] = t.bands[0].items.as_slice() else {
        panic!("{:?}", t.bands[0].items);
    };
    assert_eq!(a.comments, ["// nota"]);
    assert!(a.when.is_some() && b.when.is_some());
    let (Shape::Text(ta), Shape::Text(tb)) = (&a.shape, &b.shape) else {
        panic!()
    };
    assert_eq!((ta.style.as_deref(), a.x, ta.w), (Some("td"), 0.0, 20.0));
    assert_eq!((tb.style.as_deref(), b.x, tb.w), (Some("b"), 20.0, 30.0));
    assert!(design::place(&mut t, 0, &fonts).is_err(), "already placed");
    assert!(design::place(&mut t, 9, &fonts).is_err());
}

/// None of them on a machine without: only charts need any.
fn fonts(t: &primelayout_core::model::Template) -> primelayout_core::FontStore {
    load_fonts(t, Path::new(".")).unwrap_or_default()
}

/// The design surface shows the first record instead of the expressions.
#[test]
fn samples_are_the_first_record() {
    let t = parse(INVOICE).unwrap();
    let s = design::samples(&t, &data(), &Value::Null, &fonts(&t)).unwrap();
    assert_eq!(s.len(), t.bands.len());
    let flat: Vec<&str> = s.iter().flatten().flatten().map(String::as_str).collect();
    assert!(flat.contains(&"Fattura n. 001/2026"), "{flat:?}");
    assert!(
        flat.contains(&"Consulenza backend — analisi requisiti"),
        "{flat:?}"
    );
    assert!(!flat.contains(&"Sviluppo API di fatturazione"));
}

/// A running total has got to the first record in a detail, and to the end
/// in a band that has no record.
#[test]
fn samples_of_running_totals() {
    let t = parse(
        "#primelayout 0.2\n@font f\n@style s\n  font: f\n\
         @data d\n  source: {{ doc.r }}\n  group: g by:{{ row.k }}\n\
         @band page-footer over:{{ data.d }}\n  text | {{ running(row.v) }}\n\
         @band detail source:{{ data.d }}\n  text | {{ running(row.v) }}\n\
         @band group-footer g\n  text | {{ running(row.v) }}\n",
    )
    .unwrap();
    let rows = json!({ "r": [{ "k": 1, "v": 5 }, { "k": 1, "v": 6 }, { "k": 2, "v": 7 }] });
    let s = design::samples(&t, &rows, &Value::Null, &fonts(&t)).unwrap();
    assert_eq!(s, [[["18"]], [["5"]], [["11"]]]);
}

/// One bad expression, or data that is not there yet, blanks one sample.
#[test]
fn samples_survive_what_a_render_would_refuse() {
    let t = parse(
        "#primelayout 0.2\n@font f\n@style s\n  font: f\n@band detail source:{{ doc.no }} h:9mm\n  \
         text at:0mm,0mm size:9mm,9mm | {{ 'a' * 2 }}\n  text at:0mm,0mm size:9mm,9mm | ok\n",
    )
    .unwrap();
    let s = design::samples(&t, &json!({}), &Value::Null, &fonts(&t)).unwrap();
    assert_eq!(s, [[[""], ["ok"]]]);
}

#[test]
fn an_expression_can_be_tried_on_the_data() {
    let t = parse(INVOICE).unwrap();
    let detail = t.bands.iter().position(|b| b.source.is_some());
    let probe = |src: &str, band: Option<usize>| {
        let at = band.map_or(design::At::Report, design::At::Band);
        design::probe(&t, &data(), &Value::Null, at, src).map_err(|e| e.message)
    };
    assert_eq!(
        probe("row.qty * row.price | money", detail).unwrap(),
        "220,00"
    );
    assert_eq!(probe("doc.number", None).unwrap(), "001/2026");
    assert!(probe("row.qty *", detail).is_err());
    assert!(probe("row.qty", None).is_err());
}

/// A chart comes ready to trace; one that cannot be made says why.
#[test]
fn samples_of_charts() {
    let source = "#primelayout 0.2\n@font f\n  family: Inter, Arial, DejaVu Sans, Liberation Sans\n\
                  @style s\n  font: f\n@band report-header h:50mm\n  \
                  chart at:0mm,0mm size:60mm,40mm source:doc.r by:row.k\n    value of:{{ sum(row.v) }}\n  \
                  chart at:0mm,0mm size:9mm,9mm source:doc.r by:row.k\n    value of:{{ sum(row.v) }}\n  \
                  chart at:0mm,0mm size:60mm,40mm source:doc.none by:row.k\n    value of:{{ sum(row.v) }}\n";
    let t = parse(source).unwrap();
    let fonts = fonts(&t);
    if fonts.is_empty() {
        return;
    }
    let data = json!({ "r": [{ "k": "A", "v": 1 }, { "k": "B", "v": 2 }] });
    let s = design::samples(&t, &data, &Value::Null, &fonts).unwrap();
    let drawn: Value = serde_json::from_str(&s[0][0][0]).unwrap();
    let bars = drawn["shapes"].as_array().unwrap();
    assert_eq!(bars.iter().filter(|b| b["fill"] != "none").count(), 2);
    let labels = drawn["labels"].as_array().unwrap();
    assert!(labels.iter().any(|l| l["text"] == "B" && l["font"] == "f"));
    assert_eq!(
        (s[0][1][0].as_str(), s[0][1][1].contains("too small")),
        ("", true)
    );
    assert_eq!(s[0][2], [""]);
}
