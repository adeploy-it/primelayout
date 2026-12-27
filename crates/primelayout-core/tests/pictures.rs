//! Images and barcodes (SPEC §4.6, §6.7, §6.8).

use primelayout_core::barcode::encode;
use primelayout_core::model::Symbology;
use primelayout_core::out::{El, Out, PageOut, Prim};
use primelayout_core::{check, compile, load_fonts, parse, to_html, to_pdf, to_source};
use serde_json::{json, Value};

/// Four pixels by two.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAIAAADwyuo0AAAAEklEQVR4nGM8ISfHAANMDEgAABlYAQijcLdOAAAAAElFTkSuQmCC";
const JPEG: &str = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDABsSFBcUERsXFhceHBsgKEIrKCUlKFE6PTBCYFVlZF9VXVtqeJmBanGQc1tdhbWGkJ6jq62rZ4C8ybqmx5moq6T/2wBDARweHigjKE4rK06kbl1upKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKT/wAARCAACAAQDASIAAhEBAxEB/8QAFQABAQAAAAAAAAAAAAAAAAAAAAT/xAAUEAEAAAAAAAAAAAAAAAAAAAAA/8QAFQEBAQAAAAAAAAAAAAAAAAAABAX/xAAUEQEAAAAAAAAAAAAAAAAAAAAA/9oADAMBAAIRAxEAPwCEAdYf/9k=";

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

fn only(page: &PageOut) -> &Prim {
    assert_eq!(page.items.len(), 1, "{:?}", page.items);
    &page.items[0]
}

fn messages(out: &Out) -> Vec<String> {
    let issues = check(out).unwrap();
    issues.into_iter().map(|i| i.message).collect()
}

// ------------------------------------------------------------------- images

#[test]
fn a_picture_keeps_its_proportions_and_its_place() {
    let bands = format!(
        "@image logo\n  data: {PNG}\n\n@band report-header h:30mm\n  \
         image at:10mm,5mm size:20mm,20mm src:logo align:right valign:middle\n"
    );
    let out = report!(&bands, json!({}));
    let Prim::Image {
        x,
        y,
        w,
        h,
        target,
        picture,
    } = only(&out.pages[0])
    else {
        panic!("not a picture");
    };
    // Twice as wide as tall, in the middle of the box; the margin is 10.
    assert_eq!((*x, *y, *w, *h), (20.0, 20.0, 20.0, 10.0));
    assert_eq!((out.pictures[*picture].w, out.pictures[*picture].h), (4, 2));
    assert!(target.is_none(), "without `alt:` it is decoration");
    assert!(out.content.is_empty());
}

#[test]
fn a_picture_can_fill_its_box() {
    let bands = format!(
        "@image logo\n  data: {JPEG}\n\n@band report-header h:30mm\n  \
         image at:0mm,0mm size:20mm,20mm src:logo fit:stretch\n"
    );
    let out = report!(&bands, json!({}));
    let Prim::Image { w, h, .. } = only(&out.pages[0]) else {
        panic!("not a picture");
    };
    assert_eq!((*w, *h), (20.0, 20.0));
}

#[test]
fn pictures_from_the_data_are_kept_once() {
    let url = format!("data:image/png;base64,{PNG}");
    let data = json!({ "rows": [
        { "photo": PNG }, { "photo": url }, { "photo": JPEG }, { "photo": PNG }, { "photo": null },
    ]});
    let bands = "@band detail source:doc.rows h:10mm\n  \
                 image at:0mm,0mm size:20mm,10mm alt:{{ 'Foto' }} | {{ row.photo }}\n";
    let out = report!(bands, data);
    assert_eq!(out.pages[0].items.len(), 4, "a missing one is a gap");
    assert_eq!(out.pictures.len(), 2);
    assert_eq!(messages(&out), Vec::<String>::new());
    let figures = out
        .content
        .iter()
        .filter(|e| matches!(e, El::Block { tag, text, .. } if tag == "figure" && text == "Foto"));
    assert_eq!(figures.count(), 4);

    let html = to_html(&out).unwrap();
    assert_eq!(html.matches("data:image/png").count(), 1);
    assert_eq!(html.matches("<use href=\"#pl-img-0\"").count(), 3);
    assert!(html.contains("role=\"img\" aria-label=\"Foto\""));
    let pdf = to_pdf(&out).unwrap();
    let shown = |s: &str| pdf.windows(s.len()).filter(|w| *w == s.as_bytes()).count();
    assert_eq!(shown("/Subtype/Image"), 2);
    assert!(shown("/Figure") >= 4);
}

#[test]
fn a_bad_picture_does_not_stop_the_report() {
    let cut = &PNG[..PNG.len() - 24];
    let data =
        json!({ "rows": [{ "p": PNG }, { "p": cut }, { "p": "ciao!" }, { "p": "R0lGODlh" }] });
    let bands = "@band detail source:doc.rows h:10mm\n  \
                 image at:0mm,0mm size:20mm,10mm | {{ row.p }}\n";
    let out = report!(bands, data);
    assert_eq!(out.pages[0].items.len(), 1);
    let said: Vec<&str> = out.faults.iter().map(|f| f.message.as_str()).collect();
    assert_eq!(
        said,
        [
            "the picture is damaged or incomplete",
            "this is not a picture in base64",
            "only PNG and JPEG pictures can be printed",
        ]
    );
    // One line for the three of them.
    let issues = messages(&out);
    assert_eq!(issues.len(), 1);
    assert!(issues[0].contains("damaged") && issues[0].contains("2 more"));
}

#[test]
fn what_is_wrong_with_an_image_is_said_when_parsing() {
    let object = "@band detail h:10mm\n  image at:0mm,0mm size:5mm,5mm";
    assert!(error(&format!("{object} src:logo\n")).contains("no `@image logo`"));
    assert!(error(&format!("{object} grow\n")).contains("unknown flag `grow`"));
    assert!(error(&format!("{object} fit:wide\n")).contains("contain, stretch"));
    let both = format!("@image a\n  data: {PNG}\n{object} src:a | {{{{ doc.x }}}}\n");
    assert!(error(&both).contains("not both"));
    assert!(error("@image a\n  data: AAAA\n").contains("image `a`"));
    let twice = format!("@image a\n  data: {PNG}\n@image a\n  data: {PNG}\n");
    assert!(error(&twice).contains("duplicate"));
}

#[test]
fn images_and_barcodes_survive_being_written() {
    let source = template(&format!(
        "// Il marchio\n@image logo\n  data: {}\n  data: {}\n\n@band detail h:40mm\n  \
         // in alto\n  \
         image at:0mm,0mm size:20mm,10mm src:logo fit:stretch align:center valign:bottom \
         alt:{{{{ 'Marchio ' & doc.name }}}} when:{{{{ doc.name }}}}\n  \
         image at:0mm,0mm size:20mm,10mm | {{{{ doc.photo }}}}\n  \
         barcode at:0mm,20mm size:40mm,15mm type:ean13 caption style:td color:#112233 \
         fill:#ffffff | {{{{ doc.ean }}}}\n  \
         barcode at:50mm,20mm size:20mm,20mm | {{{{ doc.sku }}}}\n",
        &PNG[..40],
        &PNG[40..]
    ));
    let once = to_source(&parse(&source).unwrap());
    assert_eq!(to_source(&parse(&once).unwrap()), once);
    for kept in [
        "// Il marchio\n@image logo\n  data: iVBOR",
        "src:logo fit:stretch align:center valign:bottom alt:{{ 'Marchio ' & doc.name }} when:",
        "type:ean13 caption style:td color:#112233 fill:#ffffff | {{ doc.ean }}",
        "  barcode at:50mm,20mm size:20mm,20mm | {{ doc.sku }}\n",
    ] {
        assert!(once.contains(kept), "lost {kept:?} in\n{once}");
    }
    let old = source.replacen("0.2", "0.1", 1);
    assert!(parse(&old).unwrap_err().message.contains("images need"));
}

// ----------------------------------------------------------------- barcodes

/// The modules of a row as text, quiet zone left out.
fn row(kind: Symbology, value: &str, y: usize) -> String {
    let s = encode(kind, value).unwrap();
    let mut line = vec!['0'; s.w];
    for [x, top, w, h] in s.dark {
        if (top..top + h).contains(&y) {
            line[x..x + w].fill('1');
        }
    }
    line.iter().collect::<String>().trim_matches('0').into()
}

#[test]
fn bars_spell_the_value() {
    // The example of the EAN standard, and of every book since.
    let ean = "10100010110100111011001100100110111101001110101010110011011011001000010101110010011101000100101";
    assert_eq!(row(Symbology::Ean13, "5901234123457", 0), ean);
    assert_eq!(
        row(Symbology::Ean13, "590123412345", 0),
        ean,
        "adds the check digit"
    );
    assert_eq!(
        row(Symbology::Ean8, "9638507", 0),
        "1010001011010111101111010110111010101001110111001010001001011100101"
    );
    // Start B, `A`, check (34 in B, `B`), stop.
    assert_eq!(
        row(Symbology::Code128, "A", 0),
        "11010010000101000110001000101100011000111010 11".replace(' ', "")
    );
    assert_eq!(
        row(Symbology::Code39, "a", 0),
        row(Symbology::Code39, "A", 0)
    );
}

#[test]
fn digits_are_packed_in_pairs() {
    let w = |v: &str| encode(Symbology::Code128, v).unwrap().w;
    // Start, five pairs, check and stop, with ten blank modules each side.
    assert_eq!(w("0123456789"), 11 * 7 + 13 + 20);
    assert_eq!(w("AB12"), 11 * 6 + 13 + 20);
    assert_eq!(w("AB1234"), 11 * 7 + 13 + 20);
}

#[test]
fn a_qr_code_is_as_small_as_it_can_be() {
    let size = |v: &str| encode(Symbology::Qr, v).unwrap().w - 8;
    assert_eq!(size("1"), 21);
    assert_eq!(size(&"1".repeat(34)), 21);
    assert_eq!(size(&"1".repeat(35)), 25);
    assert_eq!(size(&"A".repeat(20)), 21);
    assert_eq!(size(&"a".repeat(14)), 21);
    assert_eq!(size(&"a".repeat(2331)), 177);
    assert!(encode(Symbology::Qr, &"a".repeat(2332)).is_err());
    // A finder pattern in the corner.
    assert!(row(Symbology::Qr, "1", 4).starts_with("1111111"));
    assert!(row(Symbology::Qr, "1", 5).starts_with("1000001"));
}

#[test]
fn values_a_barcode_cannot_hold_say_why() {
    let why = |k, v: &str| encode(k, v).unwrap_err();
    assert!(why(Symbology::Code128, "perché").contains("`é`"));
    assert!(why(Symbology::Code128, &"x".repeat(81)).contains("QR"));
    assert!(why(Symbology::Code39, "A*B").contains("`*`"));
    assert!(why(Symbology::Ean13, "123").contains("13 digits"));
    assert!(why(Symbology::Ean13, "59012341234AB").contains("13 digits"));
    assert!(why(Symbology::Ean13, "5901234123450").contains("should be 7"));
}

#[test]
fn a_barcode_is_a_figure_or_has_its_value_under_it() {
    let bands = "@band detail h:50mm\n  \
                 barcode at:0mm,0mm size:40mm,15mm type:ean13 caption | {{ doc.ean }}\n  \
                 barcode at:0mm,20mm size:30mm,20mm type:qr fill:#ffffff | {{ doc.url }}\n";
    let data = json!({ "ean": "590123412345", "url": "https://example.com" });
    let out = report!(bands, data);
    let said: Vec<(&str, &str)> = out
        .content
        .iter()
        .map(|e| match e {
            El::Block { tag, text, .. } => (tag.as_str(), text.as_str()),
            El::Table { .. } => panic!("no tables here"),
        })
        .collect();
    assert_eq!(
        said,
        [("p", "5901234123457"), ("figure", "https://example.com")]
    );

    let [Prim::Bars { target: None, .. }, Prim::Frame { .. }, Prim::Rect { .. }, Prim::Bars {
        target: Some(_),
        x,
        y,
        module,
        symbol,
        ..
    }] = &out.pages[0].items[..]
    else {
        panic!("{:?}", out.pages[0].items);
    };
    // A QR code stays square, in the middle of its box.
    assert_eq!(module.0, module.1);
    assert!((module.0 * symbol.w as f64 - 20.0).abs() < 1e-9);
    assert!((*x - 15.0).abs() < 1e-9 && (*y - 30.0).abs() < 1e-9);
    to_pdf(&out).unwrap();
    assert!(to_html(&out)
        .unwrap()
        .contains("shape-rendering=\"crispEdges\""));
}

#[test]
fn bars_too_thin_to_scan_are_reported() {
    let bands = "@band detail source:doc.rows h:10mm\n  \
                 barcode at:0mm,0mm size:20mm,10mm | {{ row }}\n";
    let out = report!(
        bands,
        json!({ "rows": ["A1", "ABCDEFGHIJKLMNOP", "è", ""] })
    );
    assert_eq!(out.pages[0].items.len(), 2, "thin bars are still printed");
    let said: Vec<&str> = out.faults.iter().map(|f| f.message.as_str()).collect();
    assert_eq!(
        said,
        [
            "`ABCDEFGHIJKLMNOP` is too dense to be scanned: it needs 40 mm",
            "Code 128 cannot hold `è`",
        ]
    );
}
