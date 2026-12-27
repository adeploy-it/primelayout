//! Charts (SPEC §6.9).

use primelayout_core::chart::{Cmd, Drawn, Mark};
use primelayout_core::model::Color;
use primelayout_core::out::{El, Out, Prim};
use primelayout_core::{check, compile, load_fonts, parse, to_html, to_pdf, to_source};
use serde_json::{json, Value};

const HEAD: &str = "\
#primelayout 0.2

@meta
  title: Prova
  lang: it

@font body
  family: Inter, Segoe UI, Helvetica, Arial, DejaVu Sans, Liberation Sans, FreeSans

@style td
  font: body
  size: 10pt

@page
  size: 200mm 200mm
  margin: 10mm

";

fn template(chart: &str) -> String {
    format!("{HEAD}@band report-header h:100mm\n{chart}")
}

fn error(chart: &str) -> String {
    match parse(&template(chart)) {
        Ok(_) => panic!("should not parse:\n{chart}"),
        Err(e) => {
            assert!(e.line > 0, "no line on: {}", e.message);
            e.message
        }
    }
}

/// `None` on a machine with none of the fonts, as in `end_to_end.rs`.
fn report(chart: &str, data: &Value) -> Option<Out> {
    let t = parse(&template(chart)).unwrap_or_else(|e| panic!("line {}: {}", e.line, e.message));
    let fonts = match load_fonts(&t, std::path::Path::new(".")) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("skipping: {}", e.message);
            return None;
        }
    };
    Some(compile(&t, data, &fonts).unwrap_or_else(|e| panic!("line {}: {}", e.line, e.message)))
}

macro_rules! report {
    ($chart:expr, $data:expr) => {
        match report($chart, &$data) {
            Some(out) => out,
            None => return,
        }
    };
}

fn drawn(out: &Out) -> &Drawn {
    match out.pages[0].items.as_slice() {
        [Prim::Chart { drawn, .. }] => drawn,
        other => panic!("not one chart: {other:?}"),
    }
}

/// The marks that stand for a value.
fn values(d: &Drawn) -> Vec<&Mark> {
    d.shapes.iter().filter(|m| !m.tip.is_empty()).collect()
}

fn tips(d: &Drawn) -> Vec<&str> {
    values(d).iter().map(|m| m.tip.as_str()).collect()
}

fn says(d: &Drawn, text: &str) -> bool {
    d.labels.iter().any(|l| l.text == text)
}

fn points(m: &Mark) -> Vec<(f64, f64)> {
    let ends = m.path.iter().filter_map(|c| match *c {
        Cmd::Move(x, y) | Cmd::Line(x, y) | Cmd::Cubic(.., x, y) => Some((x, y)),
        Cmd::Close => None,
    });
    ends.collect()
}

/// Left, top, right, bottom.
fn bounds(m: &Mark) -> [f64; 4] {
    let start = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    points(m).iter().fold(start, |b, (x, y)| {
        [b[0].min(*x), b[1].min(*y), b[2].max(*x), b[3].max(*y)]
    })
}

fn messages(out: &Out) -> Vec<String> {
    let issues = check(out).unwrap();
    issues.into_iter().map(|i| i.message).collect()
}

fn sales() -> Value {
    json!({ "rows": [
        { "city": "Roma", "year": 2025, "amount": 30, "cost": 5 },
        { "city": "Bari", "year": 2025, "amount": 10, "cost": 4 },
        { "city": "Roma", "year": 2026, "amount": 10, "cost": 3 },
        { "city": "Como", "year": 2026, "amount": 20, "cost": 2 },
    ]})
}

fn chart(head: &str) -> String {
    format!(
        "  chart at:0mm,0mm size:120mm,80mm source:doc.rows by:row.city {head} | Vendite\n    \
         value of:{{{{ sum(row.amount) | money }}}} | Venduto\n"
    )
}

// ------------------------------------------------------------------ the data

#[test]
fn records_go_together_and_columns_are_as_tall_as_their_totals() {
    let out = report!(&chart("labels"), sales());
    let d = drawn(&out);
    assert_eq!(tips(d), ["Roma: 40,00", "Bari: 10,00", "Como: 20,00"]);
    let b: Vec<[f64; 4]> = values(d).iter().map(|m| bounds(m)).collect();
    let tall: Vec<f64> = b.iter().map(|b| b[3] - b[1]).collect();
    assert!((tall[0] / tall[1] - 4.0).abs() < 0.001, "{tall:?}");
    assert!((tall[0] / tall[2] - 2.0).abs() < 0.001, "{tall:?}");
    assert_eq!(b[0][3], b[1][3], "all from one baseline");
    for text in ["Vendite", "Roma", "Bari", "Como", "40,00", "10,00", "20,00"] {
        assert!(says(d, text), "{text}");
    }
    assert!(!says(d, "Venduto"), "one series needs no legend");
    assert_eq!(messages(&out), Vec::<String>::new());
}

#[test]
fn a_bar_lies_down() {
    let out = report!(&chart("type:bar"), sales());
    let b: Vec<[f64; 4]> = values(drawn(&out)).iter().map(|m| bounds(m)).collect();
    let long: Vec<f64> = b.iter().map(|b| b[2] - b[0]).collect();
    assert!((long[0] / long[1] - 4.0).abs() < 0.001, "{long:?}");
    assert!(b[0][3] < b[1][1], "the first is on top");
}

#[test]
fn the_first_by_value_and_the_others_together() {
    let out = report!(&chart("desc first:1 others:{{ 'Altre' }}"), sales());
    assert_eq!(tips(drawn(&out)), ["Roma: 40,00", "Altre: 30,00"]);
    let out = report!(&chart("asc first:2"), sales());
    assert_eq!(tips(drawn(&out)), ["Bari: 10,00", "Como: 20,00"]);
    // An average of the others is of their records, not of averages.
    let avg = chart("desc first:1 others:{{ 'Altre' }}").replace("sum(", "avg(");
    let out = report!(&avg, sales());
    assert_eq!(tips(drawn(&out)), ["Roma: 20,00", "Altre: 15,00"]);
}

#[test]
fn a_series_for_each_thing_and_a_hole_where_there_is_none() {
    let out = report!(&chart("series:row.year"), sales());
    let d = drawn(&out);
    assert_eq!(
        tips(d),
        [
            "Roma, 2025: 30,00",
            "Roma, 2026: 10,00",
            "Bari, 2025: 10,00",
            "Como, 2026: 20,00"
        ]
    );
    assert!(says(d, "2025") && says(d, "2026"), "a legend");
    let colors: Vec<Color> = values(d).iter().map(|m| m.fill.unwrap().0).collect();
    assert_eq!(colors[0], colors[2]);
    assert_ne!(colors[0], colors[1]);
}

#[test]
fn several_values_are_a_series_each() {
    let two = chart("colors:#112233,#445566") + "    value of:{{ sum(row.cost) }} | Costo\n";
    let out = report!(&two, sales());
    let d = drawn(&out);
    assert_eq!(tips(d)[..2], ["Roma, Venduto: 40,00", "Roma, Costo: 8"]);
    assert_eq!(values(d)[1].fill.unwrap().0.to_hex(), "#445566");
    assert!(says(d, "Venduto") && says(d, "Costo"));
}

#[test]
fn stacks_add_up_and_shares_fill_the_axis() {
    let out = report!(&chart("series:row.year stacked"), sales());
    let b: Vec<[f64; 4]> = values(drawn(&out)).iter().map(|m| bounds(m)).collect();
    assert_eq!(b[0][0], b[1][0], "one over the other");
    assert!(b[1][3] < b[0][1], "with a gap between");
    let out = report!(&chart("series:row.year percent labels"), sales());
    let d = drawn(&out);
    let b: Vec<[f64; 4]> = values(d).iter().map(|m| bounds(m)).collect();
    assert_eq!(b[1][1], b[2][1], "every stack reaches a hundred");
    assert!(says(d, "75%") && says(d, "25%") && says(d, "100%"));
}

#[test]
fn what_is_below_zero_hangs_from_it() {
    let data = json!({ "rows": [{ "city": "A", "amount": 5 }, { "city": "B", "amount": -5 }] });
    let out = report!(&chart(""), data);
    let b: Vec<[f64; 4]> = values(drawn(&out)).iter().map(|m| bounds(m)).collect();
    assert_eq!(b[0][3], b[1][1]);
    assert!(b[1][3] > b[1][1]);
}

#[test]
fn a_line_breaks_where_there_is_no_value() {
    let rows: Vec<Value> = [Some(1), Some(2), None, Some(3), Some(4)]
        .iter()
        .enumerate()
        .map(|(i, v)| json!({ "city": i, "amount": v }))
        .collect();
    // A sum of nothing is zero; the field itself is not there.
    let line = chart("type:line").replace("sum(row.amount)", "row.amount");
    let out = report!(&line, json!({ "rows": rows }));
    let d = drawn(&out);
    let strokes = d
        .shapes
        .iter()
        .filter(|m| m.fill.is_none() && points(m).len() == 2);
    let slanted = strokes.filter(|m| bounds(m)[0] != bounds(m)[2] && bounds(m)[1] != bounds(m)[3]);
    assert_eq!(slanted.count(), 2);
    assert_eq!(values(d).len(), 4, "a dot for each value");
}

#[test]
fn a_line_that_stays_high_starts_its_axis_there() {
    let data =
        json!({ "rows": [{ "city": "A", "amount": 1000 }, { "city": "B", "amount": 1010 }] });
    let out = report!(&chart("type:line"), data);
    assert!(!says(drawn(&out), "0"));
    let out = report!(&chart("type:column"), data);
    assert!(
        says(drawn(&out), "0"),
        "a column always starts from nothing"
    );
}

#[test]
fn slices_are_shares_of_the_whole() {
    let out = report!(&chart("type:pie labels"), sales());
    let d = drawn(&out);
    assert_eq!(values(d).len(), 3);
    for text in ["57,1%", "14,3%", "28,6%", "Roma  40,00"] {
        assert!(says(d, text), "{text}");
    }
    // The first starts at the top and goes clockwise past the half.
    let first = points(values(d)[0]);
    assert!(first[1].0 > first[0].0 && first[1].1 > first[0].1);
    let out = report!(&chart("type:donut"), sales());
    assert_eq!(values(drawn(&out)).len(), 3);
}

#[test]
fn a_slice_keeps_its_colour_wherever_it_is() {
    let colors = |out: &Out| -> Vec<(String, String)> {
        let each = values(drawn(out)).into_iter().map(|m| {
            let name = m.tip.split(':').next().unwrap().to_string();
            (name, m.fill.unwrap().0.to_hex())
        });
        each.collect()
    };
    let as_they_come = colors(&report!(&chart("type:pie"), sales()));
    let mut in_order = colors(&report!(&chart("type:pie asc"), sales()));
    assert_ne!(in_order, as_they_come);
    in_order.sort();
    let mut sorted = as_they_come.clone();
    sorted.sort();
    assert_eq!(in_order, sorted);
    let others = colors(&report!(
        &chart("type:pie desc first:1 others:{{ 'X' }}"),
        sales()
    ));
    assert_eq!(others[0], as_they_come[0]);
    assert_eq!(others[1].1, "#9a9a9a", "the others have none of their own");
}

// -------------------------------------------------------------- where it goes

#[test]
fn it_is_a_figure_that_says_its_values() {
    let out = report!(&chart(""), sales());
    let El::Block { tag, text, .. } = &out.content[0] else {
        panic!("not a block");
    };
    assert_eq!(tag, "figure");
    assert_eq!(text, "Vendite. Roma: 40,00; Bari: 10,00; Como: 20,00");
    let html = to_html(&out).unwrap();
    assert!(html.contains("<title>Roma: 40,00</title>"));
    assert!(html.contains("role=\"img\" aria-label=\"Vendite. Roma: 40,00;"));
    let pdf = to_pdf(&out).unwrap();
    assert_eq!(pdf, to_pdf(&out).unwrap());
}

#[test]
fn everything_stays_in_the_box() {
    let long: Vec<Value> = (0..14)
        .map(|i| {
            json!({ "city": format!("Una località dal nome lungo {i}"), "year": i % 3,
                         "amount": 1234567 * (i - 3), "cost": 1 })
        })
        .collect();
    let data = json!({ "rows": long });
    for kind in ["column", "bar", "line", "area", "pie", "donut"] {
        for more in [
            "",
            "labels",
            "legend:top",
            "legend:right labels",
            "series:row.year labels",
        ] {
            if more.contains("series") && ["pie", "donut"].contains(&kind) {
                continue;
            }
            let out = report!(&chart(&format!("type:{kind} {more}")), data);
            let d = drawn(&out);
            for m in &d.shapes {
                let b = bounds(m);
                let fits = b[0] > -0.01 && b[1] > -0.01 && b[2] < 120.01 && b[3] < 80.01;
                assert!(fits, "{kind} {more}: {b:?}");
            }
            for l in &d.labels {
                let fits = l.x > -0.01 && l.x < 120.0 && l.y > 0.0 && l.y < 80.01;
                assert!(fits, "{kind} {more}: {l:?}");
            }
        }
    }
}

#[test]
fn a_group_band_charts_its_group() {
    let bands = "@data sales\n  source: doc.rows\n  group: city by:row.city\n\n\
                 @band group-footer city h:50mm\n  \
                 chart at:0mm,0mm size:100mm,50mm by:row.year\n    value of:{{ sum(row.amount) }}\n\n\
                 @band detail source:data.sales\n  text | {{ row.amount }}\n";
    let t = parse(&format!("{HEAD}{bands}")).unwrap();
    let Ok(fonts) = load_fonts(&t, std::path::Path::new(".")) else {
        return;
    };
    let out = compile(&t, &sales(), &fonts).unwrap();
    let charts = out
        .pages
        .iter()
        .flat_map(|p| &p.items)
        .filter_map(|i| match i {
            Prim::Chart { drawn, .. } => Some(tips(drawn).join("; ")),
            _ => None,
        });
    let charts: Vec<String> = charts.collect();
    assert_eq!(charts, ["2025: 10", "2026: 20", "2025: 30; 2026: 10"]);
}

// ----------------------------------------------------------- what goes wrong

#[test]
fn no_records_no_chart() {
    let out = report!(&chart(""), json!({}));
    assert!(out.pages.iter().all(|p| p.items.is_empty()));
    assert_eq!(messages(&out), Vec::<String>::new());
}

#[test]
fn too_much_for_a_chart_is_reported_and_left_out() {
    let rows: Vec<Value> = (0..2001)
        .map(|i| json!({ "city": i, "amount": 1 }))
        .collect();
    let out = report!(&chart(""), json!({ "rows": rows }));
    assert!(out.pages.iter().all(|p| p.items.is_empty()));
    assert!(messages(&out)[0].contains("2001 values are too many"));

    let small = chart("").replace("120mm,80mm", "12mm,12mm");
    let out = report!(&small, sales());
    assert!(messages(&out)[0].contains("too small"));

    let rows: Vec<Value> = (0..9).map(|i| json!({ "city": i, "amount": 1 })).collect();
    let out = report!(&chart("type:pie"), json!({ "rows": rows }));
    assert_eq!(values(drawn(&out)).len(), 9);
    assert!(messages(&out)[0].contains("9 colours"));
}

#[test]
fn values_no_axis_can_show_do_not_stop_the_report() {
    for v in [
        json!(1e300),
        json!(-1e300),
        json!("x"),
        json!(null),
        json!(0),
        json!(1e-300),
    ] {
        for kind in ["column", "bar", "line", "area stacked", "pie"] {
            let data =
                json!({ "rows": [{ "city": "A", "amount": v }, { "city": "B", "amount": 1 }] });
            let out = report!(&chart(&format!("type:{kind} labels")), data);
            to_pdf(&out).unwrap();
        }
    }
}

#[test]
fn mistakes_have_a_line() {
    let no_value = "  chart at:0mm,0mm size:50mm,50mm by:row.city\n";
    assert!(error(no_value).contains("needs a value"));
    let no_by = chart("").replace("by:row.city", "");
    assert!(error(&no_by).contains("needs a `by:`"));
    let cases = [
        ("type:radar", "unknown chart `radar`"),
        ("legend:left", "unknown `legend:` `left`"),
        ("asc desc", "one of `asc` and `desc`"),
        ("type:pie series:row.year", "no `series:`"),
        ("type:line stacked", "only columns, bars and areas"),
        ("others:{{ 'x' }}", "left out by a `first:`"),
        ("grow", "unknown flag `grow`"),
        ("style:nope", "unknown style `nope`"),
        ("source:data.nope", "data nope"),
    ];
    for (head, wanted) in cases {
        let head = match head.contains("source") {
            true => chart("").replace("source:doc.rows", head),
            false => chart(head),
        };
        let e = error(&head);
        assert!(e.contains(wanted), "{head}: {e}");
    }
    let running = chart("").replace("sum(", "running(");
    assert!(error(&running).contains("no running totals"));
    let two = chart("series:row.year") + "    value of:{{ count() }}\n";
    assert!(error(&two).contains("takes one value"));
    assert!(error(&(chart("") + "    cell w:3mm\n")).contains("expected `value`"));
}

#[test]
fn it_survives_the_round_trip() {
    let all = "  // Sopra\n  chart at:1mm,2mm size:50mm,40mm type:bar source:{{ doc.rows }} \
               by:{{ row.city }} desc first:{{ 5 }} others:{{ 'Altre' }} percent labels \
               legend:right colors:#112233,#445566 style:td fill:#ffffff when:{{ true }} | Vendite {{ 1 }}\n    \
               // Dentro\n    value of:{{ sum(row.amount) | money(0) }} | Venduto\n    \
               value of:{{ count() }}\n";
    let source = to_source(&parse(&template(all)).unwrap());
    assert!(source.contains(all), "{source}");
    assert_eq!(source, to_source(&parse(&source).unwrap()));
}
