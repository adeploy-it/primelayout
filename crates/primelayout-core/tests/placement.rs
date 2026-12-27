//! Free-placement bands and conditional visibility (SPEC §6.4, §6.5).

use primelayout_core::model::Color;
use primelayout_core::out::{El, Out, PageOut, Prim};
use primelayout_core::{check, compile, load_fonts, parse, to_html, to_pdf, to_source};
use serde_json::{json, Value};

const HEAD: &str = "\
#primelayout 0.2

@font body
  family: Inter, Segoe UI, Helvetica, Arial, DejaVu Sans, Liberation Sans, FreeSans

@style td
  font: body
  size: 10pt
  leading: 1.2

@page
  size: 100mm 100mm
  margin: 10mm

";

fn template(bands: &str) -> String {
    format!("{HEAD}{bands}")
}

fn error(bands: &str) -> String {
    match parse(&template(bands)) {
        Ok(_) => panic!("should not parse:\n{bands}"),
        Err(e) => {
            assert!(e.line > 0, "no line on: {}", e.message);
            e.message
        }
    }
}

/// `None` on a machine with none of the fonts, as in `end_to_end.rs`.
fn report(bands: &str, data: &Value) -> Option<Out> {
    let t = parse(&template(bands)).unwrap_or_else(|e| panic!("line {}: {}", e.line, e.message));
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
    ($bands:expr, $data:expr) => {
        match report($bands, &$data) {
            Some(out) => out,
            None => return,
        }
    };
}

/// The texts on a page with where their frame is.
fn texts(out: &Out, page: &PageOut) -> Vec<(String, f64, f64)> {
    page.items
        .iter()
        .filter_map(|i| match i {
            Prim::Frame { target, x, y, .. } => Some((out.text_of(target).unwrap(), *x, *y)),
            _ => None,
        })
        .collect()
}

fn words(out: &Out, page: usize) -> Vec<String> {
    let page = &out.pages[page];
    texts(out, page).into_iter().map(|(t, ..)| t).collect()
}

#[track_caller]
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

fn rects(page: &PageOut) -> Vec<(f64, f64, f64, f64)> {
    page.items
        .iter()
        .filter_map(|i| match i {
            Prim::Rect { x, y, w, h, .. } => Some((*x, *y, *w, *h)),
            _ => None,
        })
        .collect()
}

#[test]
fn objects_land_where_they_are_put() {
    let out = report!(
        "@band report-header h:30mm
  rect at:0mm,0mm size:80mm,30mm stroke:1pt color:#112233 fill:#eeeeee
  text at:5mm,3mm size:40mm,8mm style:td | Ciao
  line at:5mm,20mm to:75mm,25mm stroke:2pt color:#ff0000
@band detail
  text | dopo
",
        json!({})
    );
    let page = &out.pages[0];
    let Prim::Rect { stroke, fill, .. } = &page.items[0] else {
        panic!("objects draw in the order written: {:?}", page.items[0]);
    };
    let dark = Color {
        r: 0x11,
        g: 0x22,
        b: 0x33,
    };
    assert_eq!(*stroke, Some((1.0, dark)));
    assert_eq!(fill.unwrap().to_hex(), "#eeeeee");
    assert_eq!(rects(page), [(10.0, 10.0, 80.0, 30.0)]);
    let Prim::Line { x1, y1, x2, y2, .. } = &page.items[2] else {
        panic!("{:?}", page.items[2]);
    };
    assert_eq!((*x1, *y1, *x2, *y2), (15.0, 30.0, 85.0, 35.0));

    let t = texts(&out, page);
    assert_eq!((t[0].0.as_str(), t[0].1), ("Ciao", 15.0));
    near(t[0].2, 13.0);
    // The band takes its declared height, whatever is in it.
    near(t[1].2, 40.0);
    assert_eq!(check(&out).unwrap(), vec![]);
}

#[test]
fn a_band_can_have_a_background() {
    let out = report!("@band report-header h:12mm fill:#abcdef\n", json!({}));
    assert_eq!(rects(&out.pages[0]), [(10.0, 10.0, 80.0, 12.0)]);
}

#[test]
fn text_boxes_override_their_style() {
    let out = report!(
        "@band report-header h:20mm
  text at:0mm,0mm size:40mm,20mm style:td font-size:20pt color:#0000ff align:right valign:bottom fill:#ffff00 | Ab
",
        json!({})
    );
    let page = &out.pages[0];
    assert_eq!(rects(page), [(10.0, 10.0, 40.0, 20.0)], "its background");
    let Prim::Frame { y, lines, .. } = &page.items[1] else {
        panic!()
    };
    let run = &lines[0].runs[0];
    assert_eq!((run.size_pt, run.color.to_hex()), (20.0, "#0000ff".into()));
    assert!(run.x.unwrap() > 25.0, "right aligned: {:?}", run.x);
    // Bottom: the line sits in the lower half of the box.
    assert!(*y > 20.0 && y + lines[0].y < 30.0, "{y}");
}

const LONG: &str = "uno due tre quattro cinque sei sette otto nove dieci undici dodici";

/// A box that does not grow shows the lines that fit. The document then says
/// only what the page shows, and the check says something is missing.
#[test]
fn text_that_does_not_fit_is_cut_and_reported() {
    let out = report!(
        "@band report-header h:10mm
  text at:0mm,0mm size:20mm,10mm style:td | {{ doc.t }}
",
        json!({ "t": LONG })
    );
    let text = &words(&out, 0)[0];
    assert!(
        text.starts_with("uno due") && text.len() < LONG.len(),
        "{text}"
    );
    let issues = check(&out).unwrap();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].page, Some(1));
    assert!(issues[0].message.contains("cut"), "{issues:?}");
}

#[test]
fn a_growing_box_pushes_down_what_is_below_it() {
    let out = report!(
        "@band report-header h:20mm
  rect at:0mm,0mm size:80mm,18mm grow
  text at:0mm,1mm size:20mm,5mm style:td grow | {{ doc.t }}
  text at:30mm,1mm size:20mm,5mm style:td | accanto
  text at:0mm,10mm size:20mm,5mm style:td | sotto
@band detail
  text | dopo
",
        json!({ "t": LONG })
    );
    let page = &out.pages[0];
    let t = texts(&out, page);
    assert_eq!(t[0].0, LONG, "nothing is cut");
    near(t[1].2, 11.0);
    let pushed = t[2].2 - 20.0;
    assert!(pushed > 5.0, "{pushed}");
    near(t[3].2, 30.0 + pushed);
    // A frame marked `grow` keeps containing what it contained.
    near(rects(page)[0].3, 18.0 + pushed);
    assert_eq!(check(&out).unwrap(), vec![]);

    // Short text leaves the box, and everything else, as designed.
    let out = report!(
        "@band report-header h:20mm
  text at:0mm,1mm size:20mm,5mm style:td grow | a
  text at:0mm,10mm size:20mm,5mm style:td | sotto
",
        json!({})
    );
    near(texts(&out, &out.pages[0])[1].2, 20.0);
}

#[test]
fn a_free_band_never_splits_across_pages() {
    let rows: Vec<Value> = (0..5).map(|i| json!({ "n": i })).collect();
    let out = report!(
        "@band detail source:{{ doc.rows }} h:30mm
  text at:0mm,0mm size:20mm,5mm style:td | {{ row.n }}
  text at:0mm,24mm size:40mm,5mm style:td | p. {{ page.number }}
",
        json!({ "rows": rows })
    );
    // 80 mm of body hold two bands of 30.
    assert_eq!(out.pages.len(), 3);
    assert_eq!(words(&out, 0), ["0", "p. 1", "1", "p. 1"]);
    // The band that moved knows the page it moved to.
    assert_eq!(words(&out, 1), ["2", "p. 2", "3", "p. 2"]);
}

/// The same for a flow item: its text is resolved for the page it is on.
#[test]
fn an_item_that_moves_to_the_next_page_knows_it() {
    let out = report!(
        "@band report-header\n  space 78mm\n  text | pagina {{ page.number }}\n",
        json!({})
    );
    assert_eq!(words(&out, 1), ["pagina 2"]);
}

#[test]
fn page_furniture_can_be_placed_freely() {
    let out = report!(
        "@band page-header h:10mm
  text at:0mm,0mm size:40mm,5mm style:td | testa
@band page-footer h:15mm
  text at:0mm,5mm size:40mm,5mm style:td | {{ page.number }}/{{ page.total }}
@band detail
  text | corpo
",
        json!({})
    );
    let t = texts(&out, &out.pages[0]);
    let y = |s: &str| t.iter().find(|(t, ..)| t == s).unwrap().2;
    near(y("testa"), 10.0);
    near(y("corpo"), 20.0);
    near(y("1/1"), 80.0);
    assert!(out
        .content
        .iter()
        .any(|e| matches!(e, El::Block { text, artifact: true, .. } if text == "testa")));
}

/// Drawing order is the order written; reading order is top to bottom, left
/// to right, whatever order the objects were added in.
#[test]
fn content_is_in_reading_order() {
    let out = report!(
        "@band report-header h:20mm
  text at:0mm,10mm size:20mm,5mm style:td | terzo
  text at:40mm,0mm size:20mm,5mm style:td | secondo
  text at:0mm,0mm size:20mm,5mm style:td | primo
",
        json!({})
    );
    let read: Vec<&str> = out
        .content
        .iter()
        .map(|e| match e {
            El::Block { text, .. } => text.as_str(),
            _ => panic!(),
        })
        .collect();
    assert_eq!(read, ["primo", "secondo", "terzo"]);
    assert_eq!(words(&out, 0), ["terzo", "secondo", "primo"]);
}

#[test]
fn when_hides_bands_items_and_objects() {
    let bands = "@band report-header h:30mm when:{{ doc.show }}
  text at:0mm,0mm size:40mm,5mm style:td | testata
  text at:0mm,6mm size:40mm,5mm style:td when:{{ doc.total > 100 | default(false) }} | oltre cento
  line at:0mm,9mm to:9mm,9mm when:{{ doc.total > 100 }}
@band detail source:{{ doc.rows }}
  text when:{{ row.n != 2 }} | riga {{ row.n }}
  rule when:{{ row.n = 1 }}
";
    let rows = json!([{ "n": 1 }, { "n": 2 }, { "n": 3 }]);
    let out = report!(bands, json!({ "show": false, "rows": rows }));
    assert_eq!(words(&out, 0), ["riga 1", "riga 3"]);
    // A hidden band takes no room.
    near(texts(&out, &out.pages[0])[0].2, 10.0);
    let rules = |out: &Out| {
        let is_rule = |i: &&Prim| matches!(i, Prim::Rule { .. });
        out.pages[0].items.iter().filter(is_rule).count()
    };
    assert_eq!(rules(&out), 1);

    let out = report!(bands, json!({ "show": true, "total": 50, "rows": [] }));
    assert_eq!(words(&out, 0), ["testata"]);
    let out = report!(bands, json!({ "show": true, "total": 150, "rows": [] }));
    assert_eq!(words(&out, 0), ["testata", "oltre cento"]);
}

/// A footer shown only on the last page gives its room back on the others.
#[test]
fn when_sees_the_page() {
    let rows: Vec<Value> = (0..12).map(|i| json!({ "n": i })).collect();
    let out = report!(
        "@band page-footer h:20mm when:{{ page.number = page.total }}
  text at:0mm,0mm size:40mm,5mm style:td | fine
@band detail source:{{ doc.rows }} h:10mm
  text at:0mm,0mm size:40mm,5mm style:td | {{ row.n }}
",
        json!({ "rows": rows })
    );
    assert_eq!(out.pages.len(), 2);
    assert_eq!(words(&out, 0).len(), 8);
    assert_eq!(words(&out, 1)[0], "fine");
}

#[test]
fn both_writers_draw_the_shapes() {
    let bands = "@band report-header h:30mm
  rect at:0mm,0mm size:80mm,30mm stroke:0pt fill:#eeeeee
  rect at:1mm,1mm size:10mm,10mm
  line at:5mm,0mm to:5mm,30mm
  text at:5mm,3mm size:40mm,8mm style:td | <Ciao>
";
    let out = report!(bands, json!({}));
    let html = to_html(&out).unwrap();
    assert!(
        html.contains("<rect x=\"10\" y=\"10\" width=\"80\" height=\"30\" fill=\"#eeeeee\"/>"),
        "a zero stroke is no border"
    );
    assert!(
        html.contains("<rect x=\"11\" y=\"11\" width=\"10\" height=\"10\" fill=\"none\" stroke=")
    );
    assert!(html.contains("<line x1=\"15\" y1=\"10\" x2=\"15\" y2=\"40\""));
    assert!(html.contains("&lt;Ciao&gt;"));
    let (a, b) = (to_pdf(&out).unwrap(), to_pdf(&out).unwrap());
    assert!(a.starts_with(b"%PDF-") && a == b);
}

#[test]
fn shapes_off_the_page_are_reported() {
    let out = report!(
        "@band report-header h:20mm
  rect at:70mm,0mm size:30mm,5mm
  line at:0mm,0mm to:120mm,0mm
",
        json!({})
    );
    assert_eq!(check(&out).unwrap().len(), 2);
}

#[test]
fn what_makes_no_sense_is_refused_with_its_line() {
    let cases = [
        // Flow items and free objects do not mix.
        ("@band detail h:10mm\n  row\n    cell w:10mm | a\n", "h:"),
        ("@band detail h:10mm\n  space 2mm\n", "h:"),
        ("@band detail h:10mm\n  text | senza posto\n", "at:"),
        ("@band detail\n  text at:0mm,0mm size:9mm,9mm | a\n", "h:"),
        ("@band detail\n  rect at:0mm,0mm size:9mm,9mm\n", "h:"),
        ("@band detail fill:#ffffff\n  text | a\n", "h:"),
        // An object stays inside its band.
        (
            "@band detail h:10mm\n  rect at:0mm,5mm size:9mm,9mm\n",
            "band",
        ),
        (
            "@band detail h:10mm\n  line at:0mm,5mm to:9mm,11mm\n",
            "band",
        ),
        (
            "@band detail h:10mm\n  rect at:0mm,-1mm size:9mm,9mm\n",
            "band",
        ),
        (
            "@band detail h:10mm\n  rect at:0mm,0mm size:0mm,9mm\n",
            "size",
        ),
        ("@band detail h:0mm\n", "h:"),
        ("@band detail h:10mm\n  rect at:0mm size:9mm,9mm\n", "at:"),
        ("@band detail h:10mm\n  line at:0mm,1mm\n", "to:"),
        (
            "@band detail h:10mm\n  rect at:0mm,0mm size:9mm,9mm stroke:-1pt\n",
            "stroke",
        ),
        (
            "@band detail h:10mm\n  text at:0mm,0mm size:9mm,9mm font-size:0pt | a\n",
            "font-size",
        ),
        // Names resolve, and a misspelt word is not ignored.
        (
            "@band detail h:10mm\n  text at:0mm,0mm size:9mm,9mm style:no | a\n",
            "no",
        ),
        (
            "@band detail h:10mm\n  text at:0mm,0mm size:9mm,9mm font:no | a\n",
            "no",
        ),
        (
            "@band detail h:10mm\n  text at:0mm,0mm size:9mm,9mm grwo | a\n",
            "grwo",
        ),
        (
            "@band detail h:10mm\n  picture at:0mm,0mm size:9mm,9mm\n",
            "picture",
        ),
        ("@band detail\n  text when:{{ row.a > }} | a\n", "row.a >"),
    ];
    for (bands, word) in cases {
        let e = error(bands);
        assert!(e.contains(word), "{bands}→ {e}");
    }
    let many = "  line at:0mm,0mm to:1mm,1mm\n".repeat(1025);
    assert!(error(&format!("@band detail h:10mm\n{many}")).contains("1024"));
}

/// The old version line promises an old reader can print the file.
#[test]
fn new_features_need_the_new_version_line() {
    for bands in [
        "@band detail h:10mm\n",
        "@band detail when:{{ doc.a }}\n  text | a\n",
        "@band detail\n  text when:{{ doc.a }} | a\n",
        "@band detail\n  text | {{ 1 + 1 }}\n",
        "@band detail\n  row\n    cell w:9mm | {{ if(doc.a, 1, 2) }}\n",
        "@meta\n  title: {{ doc.a & 'x' }}\n@band detail\n  text | a\n",
        "@band detail source:{{ doc['a b'] }}\n  text | a\n",
    ] {
        let new = template(bands);
        parse(&new).unwrap_or_else(|e| panic!("{bands}{}", e.message));
        let old = new.replace("primelayout 0.2", "primelayout 0.1");
        let e = parse(&old).expect_err(bands);
        assert!(e.message.contains("#primelayout 0.2"), "{}", e.message);
        assert!(e.line > 1, "{bands}{}", e.message);

        // An editor that adds one of these to an old template upgrades it.
        let mut t = parse(&new).unwrap();
        t.version = primelayout_core::model::Version::V0_1;
        assert!(to_source(&t).starts_with("#primelayout 0.2\n"));
    }
}

#[test]
fn free_bands_survive_being_written_back() {
    let bands = "\
@band report-header h:30mm fill:#eeeeee when:{{ doc.a > 1 }}
  // il titolo
  text at:0mm,1.5mm size:40mm,8mm style:td font:body font-size:12pt color:#0000ff align:right valign:middle fill:#ffff00 grow when:{{ doc.b }} | N. {{ doc.n + 1 }}
  text at:0mm,10mm size:40mm,8mm
  line at:0mm,0mm to:10mm,30mm
  line at:0mm,0mm to:0mm,30mm stroke:2pt color:#ff0000 grow when:{{ doc.b }}
  rect at:0mm,0mm size:10mm,10mm
  rect at:0mm,0mm size:10mm,10mm stroke:2pt color:#ff0000 fill:#00ff00 grow when:{{ doc.b }}

@band detail
  text style:td when:{{ doc.a }} | a
  row header when:{{ doc.a }}
    cell w:10mm | x
  rule when:{{ doc.a }}
  space 4mm when:{{ doc.a }}
";
    let src = template(bands);
    let once = to_source(&parse(&src).unwrap());
    assert!(once.starts_with("#primelayout 0.2\n"));
    let written = &once[once.find("@band").unwrap()..];
    assert_eq!(written, bands);
}

/// Nothing printed is nothing on the page: what follows must not be sent to
/// a second page, leaving the first one blank.
#[test]
fn a_hidden_item_does_not_open_a_page() {
    let out = report!(
        "@band report-header
  text when:{{ false }} | mai
@band detail h:85mm
  text at:0mm,0mm size:40mm,5mm style:td | grande
",
        json!({})
    );
    assert_eq!(out.pages.len(), 1);
}
