//! The designer's requests, as the page makes them.

use primelayout_core::{load_fonts, parse, to_source};
use primelayout_design::{model, Engine, Reply};
use serde_json::{json, Value};

const INVOICE: &str = include_str!("../../../examples/invoice.plyt");
const FREE: &str = include_str!("../../../examples/invoice-free.plyt");
const DATA: &str = include_str!("../../../examples/invoice.json");
const SALES: &str = include_str!("../../../examples/sales.plyt");
const SALES_DATA: &str = include_str!("../../../examples/sales.json");
const EVERYTHING: &str = "\
// in cima
#primelayout 0.2

// sui metadati
@meta
  title: T {{ doc.a | default('x') }}

// il font
@font body
  family: Inter, Arial
  style: bold
  file: a.ttf

// lo stile
@style td
  font: body
  size: 9.5pt
  color: #112233
  leading: 1.4
  align: right
  role: h2

// la pagina
@page
  size: 100mm 80mm
  margin: 1mm 2mm 3mm 4mm

// un parametro
@param min
  type: number
  label: Almeno
  default: 2.5

@param quando
  type: date
  default: 2026-01-31

@param tutto
  type: yesno
  default: true

// i dati
@data righe
  source: {{ doc.r }}
  where: {{ row.n >= param.min }}
  group: uno by:{{ row.a }} order:{{ sum(row.n) }} desc first:{{ param.min }} together repeat new-page
  group: due by:{{ row.b }} unsorted first:3
  sort: {{ row.c }} desc
  sort: {{ row.d }}

// la banda
@band report-header over:{{ doc.r }} h:30mm fill:#eeeeee when:{{ doc.a > 1 }}
  // un testo
  text at:0mm,1.5mm size:40mm,8mm style:td font:body font-size:12pt color:#0000ff align:right valign:middle fill:#ffff00 grow when:{{ doc.b }} | N. {{ doc.n + 1 }}
  line at:0mm,0mm to:0mm,30mm stroke:2pt color:#ff0000 grow when:{{ doc.b }}
  rect at:0mm,0mm size:10mm,10mm stroke:2pt color:#ff0000 fill:#00ff00 grow when:{{ doc.b }}

@band detail source:{{ doc.r }} when:{{ row.x }}
  text style:td align:center when:{{ doc.a }} | a
  // una riga
  row header style:td when:{{ doc.a }}
    // una cella
    cell w:10mm style:td align:right | x {{ row.a }}
  rule stroke:1pt color:#010203 when:{{ doc.a }}
  space 4mm when:{{ doc.a }}

@band group-header uno h:9mm when:{{ row.a }}

@band group-footer uno
  text | {{ sum(row.n, data.righe) }}

// in fondo
";

fn engine() -> Engine {
    Engine::new(|t| load_fonts(t, std::path::Path::new(".")))
}

fn ask(e: &mut Engine, op: &str, body: Value) -> Value {
    match e.call(op, &body) {
        Reply::Json(v) => v,
        Reply::File { .. } => panic!("{op} answered with a file"),
    }
}

/// `None` on a machine without the fonts.
fn rendered(body: Value) -> Option<Value> {
    let v = ask(&mut engine(), "render", body);
    (v["stage"] != "fonts").then_some(v)
}

#[test]
fn a_template_survives_the_trip_through_the_page() {
    for src in [INVOICE, FREE, SALES, EVERYTHING] {
        let t = parse(src).unwrap();
        let back = model::from_json(&model::to_json(&t)).unwrap();
        assert_eq!(to_source(&back), to_source(&t));
    }
}

#[test]
fn a_bad_value_names_its_object() {
    let mut m = model::to_json(&parse(FREE).unwrap());
    m["bands"][0]["items"][1]["when"] = json!("doc.a >");
    let v = ask(&mut engine(), "render", json!({ "model": m, "data": "{}" }));
    assert_eq!((&v["ok"], &v["stage"]), (&json!(false), &json!("model")));
    assert_eq!((&v["band"], &v["item"]), (&json!(0), &json!(1)), "{v}");
}

#[test]
fn a_bad_group_names_its_data_set() {
    let mut m = model::to_json(&parse(SALES).unwrap());
    m["data"][0]["groups"][1]["by"] = json!("row.");
    let v = ask(&mut engine(), "render", json!({ "model": m, "data": "{}" }));
    assert_eq!((&v["set"], &v["band"]), (&json!(0), &json!(null)), "{v}");
    // Refused by the parser rather than by the reading of the model.
    m["data"][0]["groups"][1]["by"] = json!("group.nope");
    let v = ask(&mut engine(), "render", json!({ "model": m, "data": "{}" }));
    assert_eq!(v["set"], json!(0), "{v}");
}

#[test]
fn parameters_reach_every_operation() {
    let mut e = engine();
    let body = |params: Value| json!({ "template": SALES, "data": SALES_DATA, "params": params });
    let all = ask(&mut e, "render", body(json!({})));
    if all["stage"] == json!("fonts") {
        return;
    }
    let marks = |v: &Value| -> Vec<String> {
        let marks = v["marks"].as_array().unwrap_or_else(|| panic!("{v}"));
        let outer = marks.iter().filter(|m| m["level"] == json!(0));
        outer
            .map(|m| m["label"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(marks(&all), ["Lombardia", "Lazio", "Veneto", "Puglia"]);
    assert_eq!(all["marks"][0]["page"], json!(1));
    let one = ask(&mut e, "render", body(json!({ "region": "Puglia" })));
    assert_eq!(marks(&one), ["Puglia"]);
    let bad = ask(&mut e, "render", body(json!({ "min": "x" })));
    assert_eq!(bad["stage"], json!("params"), "{bad}");

    let mut body = body(json!({ "region": "Puglia" }));
    body["expr"] = json!("sum(row.amount) = sum(row.amount, data.sales)");
    body["band"] = json!(1);
    assert_eq!(ask(&mut e, "try", body.clone())["value"], json!("true"));
    // Inside a data set: its first record, before anything is left out.
    body["band"] = json!(null);
    body["set"] = json!(0);
    body["expr"] = json!("row.customer & count()");
    let v = ask(&mut e, "try", body.clone());
    assert!(v["value"].as_str().unwrap().ends_with("72"), "{v}");
    let Reply::File { .. } = e.call("export", &body) else {
        panic!("export takes them too")
    };
}

/// What the page sends is input like any other.
#[test]
fn nonsense_is_an_error_not_a_panic() {
    let good = model::to_json(&parse(EVERYTHING).unwrap());
    let mut paths: Vec<String> = Vec::new();
    fn walk(v: &Value, at: String, out: &mut Vec<String>) {
        match v {
            Value::Object(o) => o
                .iter()
                .for_each(|(k, v)| walk(v, format!("{at}/{k}"), out)),
            Value::Array(a) => {
                let each = a.iter().enumerate();
                each.for_each(|(i, v)| walk(v, format!("{at}/{i}"), out))
            }
            _ => {}
        }
        out.push(at);
    }
    walk(&good, String::new(), &mut paths);
    for path in paths {
        for bad in [
            json!(null),
            json!(-1e300),
            json!("\n@x"),
            json!([[]]),
            json!({}),
        ] {
            let mut m = good.clone();
            *m.pointer_mut(&path).unwrap() = bad;
            for op in ["render", "source", "place", "try"] {
                ask(
                    &mut engine(),
                    op,
                    json!({ "model": m, "data": "{}", "band": 0, "expr": "1" }),
                );
            }
        }
    }
    for op in [
        "render", "source", "model", "place", "try", "export", "nope",
    ] {
        for body in [json!(null), json!({ "model": 3, "band": "x" })] {
            assert_eq!(ask(&mut engine(), op, body)["ok"], json!(false), "{op}");
        }
    }
}

/// Text typed in a box is one line of the file, whatever was pasted in it.
#[test]
fn pasted_line_breaks_cannot_write_template_lines() {
    let mut m = model::to_json(&parse(FREE).unwrap());
    m["bands"][0]["items"][0]["content"] = json!("uno\n@band detail\n  text | due");
    let v = ask(&mut engine(), "source", json!({ "model": m }));
    let text = v["template"].as_str().unwrap_or_else(|| panic!("{v}"));
    assert_eq!(text.matches("@band detail").count(), 2, "{text}");
    assert_eq!(parse(text).unwrap().bands.len(), 5);
}

#[test]
fn render_draws_pages_samples_and_the_text() {
    let m = model::to_json(&parse(FREE).unwrap());
    let Some(v) = rendered(json!({ "model": m, "data": DATA, "page": 1 })) else {
        return;
    };
    assert_eq!(v["ok"], json!(true), "{v}");
    assert_eq!(v["pages"], json!(1));
    assert!(v["svgs"][0].as_str().unwrap().starts_with("<svg"));
    assert_eq!(v["template"], json!(to_source(&parse(FREE).unwrap())));
    assert_eq!(v["samples"][0][0][0], json!("ACME S.r.l."));
    assert_eq!(v["fonts"].as_array().unwrap().len(), 2);
}

#[test]
fn export_is_the_real_file() {
    let mut e = engine();
    let body = |f: &str| json!({ "template": FREE, "data": DATA, "format": f });
    let Reply::File { mime, bytes } = e.call("export", &body("pdf")) else {
        return;
    };
    assert_eq!(mime, "application/pdf");
    assert!(bytes.starts_with(b"%PDF"));
    let Reply::File { bytes, .. } = e.call("export", &body("html")) else {
        panic!()
    };
    assert!(bytes.starts_with(b"<!DOCTYPE html>"));
}

#[test]
fn the_engine_hands_out_the_fonts_it_drew_with() {
    let mut e = engine();
    if ask(&mut e, "render", json!({ "template": FREE, "data": DATA }))["ok"] == json!(true) {
        assert!(e.font("body").unwrap().len() > 1000);
    }
    assert!(e.font("nope").is_none());
}

#[test]
fn a_band_can_be_placed_and_an_expression_tried() {
    let m = model::to_json(&parse(INVOICE).unwrap());
    let v = ask(&mut engine(), "place", json!({ "model": m, "band": 1 }));
    if v["ok"] == json!(true) {
        assert!(v["model"]["bands"][1]["h"].as_f64().unwrap() > 5.0);
        assert_eq!(v["model"]["bands"][1]["items"][0]["kind"], json!("box"));
    }
    let at = |band: Value, expr: &str| {
        let body = json!({ "model": m, "data": DATA, "band": band, "expr": expr });
        ask(&mut engine(), "try", body)
    };
    let detail = json!(2);
    assert_eq!(at(detail.clone(), "row.qty * 2")["value"], json!("8"));
    assert_eq!(at(detail, "row.qty *")["ok"], json!(false));
    assert_eq!(at(json!(null), "doc.number")["value"], json!("001/2026"));
}

#[test]
fn crosstabs_go_to_the_page_and_back() {
    let example = include_str!("../../../examples/crosstab.plyt");
    let all = example.replacen(
        "source:{{ data.sales }}",
        "source:{{ data.sales }} cell:14mm stretch grid:all color:#112233 fill:#ffffff",
        1,
    );
    assert_ne!(all, example);
    for source in [example, &all] {
        let t = parse(source).unwrap();
        let back = model::from_json(&model::to_json(&t)).unwrap();
        assert_eq!(to_source(&back), to_source(&t));
    }
    let mut m = model::to_json(&parse(example).unwrap());
    let items = m["bands"][0]["items"].as_array().unwrap();
    let at = items.iter().position(|o| o["kind"] == json!("crosstab"));
    let at = at.unwrap();
    m["bands"][0]["items"][at]["rows"][0]["by"] = json!("");
    let problem = model::from_json(&m).unwrap_err();
    assert_eq!((problem.band, problem.item), (Some(0), Some(at)));
    // What only the parser refuses is still about that object.
    m["bands"][0]["items"][at]["rows"] = json!([]);
    let problem = model::from_json(&m).unwrap_err();
    assert_eq!((problem.band, problem.item), (Some(0), Some(at)));
}

#[test]
fn charts_go_to_the_page_and_back() {
    let dashboard = include_str!("../../../examples/dashboard.plyt");
    let all = dashboard.replace(
        "desc first:{{ 6 }} others:{{ 'Altri clienti' }} labels",
        "desc first:{{ 6 }} others:{{ 'Altri clienti' }} percent labels legend:top \
         colors:#112233,#445566 fill:#eeeeee",
    );
    for source in [dashboard, &all] {
        let t = parse(source).unwrap();
        let back = model::from_json(&model::to_json(&t)).unwrap();
        assert_eq!(to_source(&back), to_source(&t));
    }
    let mut m = model::to_json(&parse(dashboard).unwrap());
    let chart = m["bands"][0]["items"].as_array().unwrap().iter();
    let at = chart.clone().position(|o| o["kind"] == json!("chart"));
    let at = at.unwrap();
    m["bands"][0]["items"][at]["by"] = json!("");
    let problem = model::from_json(&m).unwrap_err();
    assert_eq!((problem.band, problem.item), (Some(0), Some(at)));
    // What only the parser refuses is still about that object.
    m["bands"][0]["items"][at]["by"] = json!("row.item");
    m["bands"][0]["items"][at]["type"] = json!("pie");
    let problem = model::from_json(&m).unwrap_err();
    assert_eq!((problem.band, problem.item), (Some(0), Some(at)));
}

const NESTED: &str = "\
#primelayout 0.2

@font body
  family: Inter, Arial, DejaVu Sans, Liberation Sans

@style td
  font: body

// Le righe.
@report righe
  @param chi
    label: Cliente

  @data sue
    source: {{ doc.ordini }}
    where: {{ row.cliente == param.chi }}
    group: g by:{{ row.n }}

  @band detail source:{{ data.sue }} h:10mm
    // Il numero.
    text at:0mm,0mm size:50mm,5mm | n. {{ row.n }} di {{ param.chi }}

@report altro
  @band report-header h:10mm
    text at:0mm,0mm size:50mm,5mm | {{ doc.cliente }}

@band detail source:{{ doc.clienti }} h:30mm
  text at:0mm,0mm size:50mm,5mm | {{ row.nome }}
  subreport at:0mm,5mm size:80mm,10mm report:righe
    param chi of:{{ row.id }}
  subreport at:0mm,15mm size:90mm,10mm report:altro data:{{ doc.ordini[1] }}
";
const NESTED_DATA: &str = r#"{ "clienti": [{ "id": "a", "nome": "Anna" }],
    "ordini": [{ "cliente": "a", "n": 1 }, { "cliente": "b", "n": 2 }, { "cliente": "a", "n": 3 }] }"#;

#[test]
fn subreports_go_to_the_page_and_back() {
    let t = parse(NESTED).unwrap();
    let mut m = model::to_json(&t);
    assert_eq!(to_source(&model::from_json(&m).unwrap()), to_source(&t));
    assert_eq!(m["reports"][0]["name"], "righe");
    assert_eq!(m["reports"][0]["comments"], json!(["// Le righe."]));
    assert_eq!(m["reports"][0]["bands"][0]["items"][0]["kind"], "box");
    let o = &m["bands"][0]["items"][1];
    assert_eq!(o["kind"], "subreport");
    assert_eq!(o["report"], "righe");
    assert_eq!(o["data"], json!(null));
    assert_eq!(o["params"][0]["name"], "chi");
    assert_eq!(o["params"][0]["of"], "row.id");

    // Work kept by a version that had none.
    m["reports"] = json!(null);
    m["bands"] = json!([]);
    assert!(model::from_json(&m).unwrap().reports.is_empty());
}

#[test]
fn a_problem_inside_a_subreport_says_which() {
    let m = model::to_json(&parse(NESTED).unwrap());
    let mut e = engine();
    let mut shape = m.clone();
    shape["reports"][1]["bands"][0]["items"][0]["w"] = json!("x");
    let r = ask(&mut e, "source", json!({ "model": shape }));
    assert_eq!(
        (&r["report"], &r["band"], &r["item"]),
        (&json!("altro"), &json!(0), &json!(0))
    );

    // Found only when the text is read.
    let mut style = m.clone();
    style["reports"][0]["bands"][0]["items"][0]["style"] = json!("nope");
    let r = ask(&mut e, "source", json!({ "model": style }));
    assert_eq!(
        (&r["report"], &r["band"], &r["item"]),
        (&json!("righe"), &json!(0), &json!(0))
    );

    let mut set = m.clone();
    set["reports"][0]["data"][0]["where"] = json!("param.nope");
    let r = ask(&mut e, "source", json!({ "model": set }));
    assert_eq!((&r["report"], &r["set"]), (&json!("righe"), &json!(0)));

    let mut outside = m;
    outside["bands"][0]["items"][1]["report"] = json!("nope");
    let r = ask(&mut e, "source", json!({ "model": outside }));
    assert_eq!(
        (&r["report"], &r["band"], &r["item"]),
        (&json!(null), &json!(0), &json!(1))
    );
}

#[test]
fn a_subreport_is_shown_with_what_its_first_printing_sees() {
    let body = |report: Value| json!({ "template": NESTED, "data": NESTED_DATA, "report": report });
    let Some(r) = rendered(body(json!(null))) else {
        return;
    };
    let drawn: Value = serde_json::from_str(r["samples"][0][1][0].as_str().unwrap()).unwrap();
    assert!(
        drawn["svg"].as_str().unwrap().contains("n. 1 di a"),
        "{drawn}"
    );
    assert_eq!(drawn["tall"], 20.0);
    assert_eq!(r["inside"], json!(null));

    let r = rendered(body(json!("righe"))).unwrap();
    assert_eq!(r["samples"], json!([[["n. 1 di a"]]]));
    assert_eq!(
        r["inside"],
        json!({ "data": null, "params": { "chi": "a" } })
    );
    assert_eq!(r["pages"], 1, "the pages are always the whole report's");

    let r = rendered(body(json!("altro"))).unwrap();
    assert_eq!(r["samples"], json!([[["b"]]]));
    assert_eq!(r["inside"]["data"], json!({ "cliente": "b", "n": 2 }));
}

#[test]
fn a_subreport_is_worked_on_as_a_report_is() {
    let mut e = engine();
    let body = |more: Value| {
        let mut b = json!({ "template": NESTED, "data": NESTED_DATA, "report": "righe" });
        b.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        b
    };
    let r = ask(
        &mut e,
        "try",
        body(json!({ "band": 0, "expr": "row.n + count(data.sue)" })),
    );
    assert_eq!(r["value"], "3", "{r}");
    let r = ask(
        &mut e,
        "try",
        body(json!({ "set": 0, "expr": "row.cliente & param.chi" })),
    );
    assert_eq!(r["value"], "aa", "{r}");

    let flowing = NESTED.replace(
        "source:{{ data.sue }} h:10mm\n    // Il numero.\n    text at:0mm,0mm size:50mm,5mm |",
        "source:{{ data.sue }}\n    text |",
    );
    let r = ask(
        &mut e,
        "place",
        json!({ "template": flowing, "report": "righe", "band": 0 }),
    );
    if r["stage"] == "fonts" {
        return;
    }
    let o = &r["model"]["reports"][0]["bands"][0]["items"][0];
    assert_eq!((&o["kind"], &o["w"]), (&json!("box"), &json!(80.0)), "{r}");
}
