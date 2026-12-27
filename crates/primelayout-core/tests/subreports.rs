//! Subreports (SPEC §6.11).

use primelayout_core::out::{El, Out, Prim};
use primelayout_core::{check, compile, load_fonts, parse, to_html, to_pdf, to_source};
use serde_json::{json, Value};

const HEAD: &str = "\
#primelayout 0.2

@font body
  family: Inter, Segoe UI, Helvetica, Arial, DejaVu Sans, Liberation Sans, FreeSans

@style td
  font: body
  size: 8pt

@page
  size: 200mm 120mm
  margin: 10mm
";

/// Lines of ten millimetres, those of one customer.
const ORDERS: &str = "
@report orders
  @param who

  @data mine
    source: {{ doc.orders }}
    where: {{ row.customer == param.who }}

  @band detail source:{{ data.mine }} h:10mm
    text at:0mm,0mm size:50mm,5mm | {{ row.number }}
";

const CUSTOMERS: &str = "
@band detail source:{{ doc.customers }} h:20mm
  text at:0mm,0mm size:50mm,5mm | {{ row.name }}
  subreport at:20mm,5mm size:100mm,10mm report:orders
    param who of:{{ row.id }}
  text at:0mm,15mm size:50mm,5mm | end {{ row.name }}
";

fn source(parts: &[&str]) -> String {
    format!("{HEAD}{}", parts.concat())
}

fn error(parts: &[&str]) -> String {
    let source = source(parts);
    match parse(&source) {
        Ok(_) => panic!("should not parse:\n{source}"),
        Err(e) => {
            assert!(e.line > 0, "no line on: {}", e.message);
            e.message
        }
    }
}

/// `None` on a machine with none of the fonts, as in `end_to_end.rs`.
fn whole(source: &str, data: &Value) -> Option<Out> {
    let t = parse(source).unwrap_or_else(|e| panic!("line {}: {}", e.line, e.message));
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
    ($parts:expr, $data:expr) => {
        match whole(&source(&$parts), &$data) {
            Some(out) => out,
            None => return,
        }
    };
}

/// Two customers, with this many orders each: `a1`, `a2`… and `b1`…
fn shop(a: usize, b: usize) -> Value {
    let of = |id: &'static str, n: usize| {
        (1..=n).map(move |i| json!({ "customer": id, "number": format!("{id}{i}") }))
    };
    json!({
        "customers": [{ "id": "a", "name": "Anna" }, { "id": "b", "name": "Bruno" }],
        "orders": of("a", a).chain(of("b", b)).collect::<Vec<_>>(),
    })
}

/// What is on each page, as `text@x,y`, in the order it is drawn.
fn pages(out: &Out) -> Vec<Vec<String>> {
    let page = |p: &primelayout_core::out::PageOut| {
        let texts = p.items.iter().filter_map(|i| match i {
            Prim::Frame { target, x, y, .. } => {
                let text = out.text_of(target).unwrap();
                Some(format!("{text}@{},{}", x.round(), y.round()))
            }
            _ => None,
        });
        texts.collect()
    };
    out.pages.iter().map(page).collect()
}

/// The content in reading order.
fn read(out: &Out) -> Vec<String> {
    let texts = out.content.iter().filter_map(|el| match el {
        El::Block { text, artifact, .. } if !artifact => Some(text.clone()),
        _ => None,
    });
    texts.collect()
}

fn numbers(id: &str, n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("{id}{i}")).collect()
}

#[test]
fn a_subreport_prints_the_records_its_parameter_picks() {
    let out = report!([ORDERS, CUSTOMERS], shop(2, 1));
    assert_eq!(
        pages(&out),
        [[
            "Anna@10,10",
            "a1@30,15",
            "a2@30,25",
            "end Anna@10,35",
            "Bruno@10,40",
            "b1@30,45",
            "end Bruno@10,55"
        ]]
    );
    assert_eq!(
        read(&out),
        ["Anna", "a1", "a2", "end Anna", "Bruno", "b1", "end Bruno"]
    );
}

#[test]
fn one_with_nothing_in_it_takes_the_room_it_was_given() {
    let out = report!([ORDERS, CUSTOMERS], shop(0, 1));
    assert_eq!(pages(&out)[0][1], "end Anna@10,25");
}

#[test]
fn a_record_that_does_not_fit_moves_whole() {
    let out = report!([ORDERS, CUSTOMERS], shop(6, 3));
    assert_eq!(pages(&out)[1][0], "Bruno@10,10");
}

#[test]
fn one_longer_than_a_page_goes_on_over_the_next() {
    let out = report!([ORDERS, CUSTOMERS], shop(22, 1));
    let all = pages(&out);
    assert_eq!(all[0][0], "Anna@10,10");
    assert_eq!(all[0].last().unwrap(), "a9@30,95");
    assert_eq!(all[1][0], "a10@30,10");
    assert_eq!(all[2][0], "a20@30,10");
    assert_eq!(all[2][3], "end Anna@10,40");
    let orders: Vec<_> = read(&out)
        .into_iter()
        .filter(|t| t.starts_with('a'))
        .collect();
    assert_eq!(orders, numbers("a", 22));
}

#[test]
fn it_can_be_given_a_document_of_its_own() {
    let lines = "
@report lines
  @band detail source:{{ doc.lines }} h:10mm
    text at:0mm,0mm size:50mm,5mm | {{ row.what }} of {{ doc.number }}
";
    let bands = "
@band detail source:{{ doc.orders }} h:10mm
  subreport at:0mm,0mm size:100mm,10mm report:lines data:{{ row }}
";
    let data = json!({ "orders": [
        { "number": 1, "lines": [{ "what": "x" }, { "what": "y" }] },
        { "number": 2, "lines": [{ "what": "z" }] },
    ] });
    let out = report!([lines, bands], data);
    assert_eq!(read(&out), ["x of 1", "y of 1", "z of 2"]);
}

#[test]
fn side_by_side_both_go_on_over_the_same_pages() {
    let bands = "
@band report-header h:20mm
  text at:0mm,0mm size:50mm,5mm | top
  subreport at:0mm,5mm size:50mm,10mm report:orders
    param who of:{{ 'a' }}
  subreport at:60mm,5mm size:50mm,10mm report:orders
    param who of:{{ 'b' }}
  text at:0mm,15mm size:50mm,5mm | bottom

@band report-footer h:10mm
  text at:0mm,0mm size:50mm,5mm | after
";
    let out = report!([ORDERS, bands], shop(12, 21));
    let all = pages(&out);
    assert_eq!(all.len(), 3);
    assert!(all[1].contains(&"a10@10,10".to_string()), "{all:?}");
    assert!(all[1].contains(&"b10@70,10".to_string()), "{all:?}");
    assert_eq!(
        all[2],
        ["b20@70,10", "b21@70,20", "bottom@10,30", "after@10,35"]
    );
}

#[test]
fn one_under_the_other_the_second_starts_where_the_first_ends() {
    let bands = "
@band report-header h:30mm
  subreport at:0mm,0mm size:50mm,10mm report:orders
    param who of:{{ 'a' }}
  text at:0mm,10mm size:50mm,5mm | between
  subreport at:0mm,15mm size:50mm,10mm report:orders
    param who of:{{ 'b' }}
  text at:0mm,25mm size:50mm,5mm | bottom
";
    let short = report!([ORDERS, bands], shop(2, 2));
    assert_eq!(
        pages(&short)[0],
        [
            "a1@10,10",
            "a2@10,20",
            "between@10,30",
            "b1@10,35",
            "b2@10,45",
            "bottom@10,55"
        ]
    );
    let long = report!([ORDERS, bands], shop(12, 2));
    assert_eq!(
        pages(&long)[1],
        [
            "a11@10,10",
            "a12@10,20",
            "between@10,30",
            "b1@10,35",
            "b2@10,45",
            "bottom@10,55"
        ]
    );
}

#[test]
fn its_own_groups_repeat_their_headers() {
    let grouped = "
@report orders
  @param who

  @data mine
    source: {{ doc.orders }}
    where: {{ row.customer == param.who }}
    group: g by:{{ row.customer }} repeat

  @band group-header g h:10mm
    text at:0mm,0mm size:90mm,5mm | {{ group.g.key }}: {{ count(group.g) }}

  @band detail source:{{ data.mine }} h:10mm
    text at:0mm,0mm size:50mm,5mm | {{ row.number }}
";
    let grouped = grouped.replace(
        "{{ group.g.key }}: {{ count(group.g) }}",
        "{{ count() }} orders",
    );
    let out = report!([&grouped, CUSTOMERS], shop(12, 0));
    let all = pages(&out);
    assert_eq!(all[0][1], "12 orders@30,15");
    assert_eq!(all[1][0], "12 orders@30,10");
    assert_eq!(all[1][1], "a9@30,20");
    let said = read(&out).iter().filter(|t| *t == "12 orders").count();
    assert_eq!(said, 1, "a repeated header is furniture");
    assert!(
        out.marks.is_empty(),
        "only the report's groups are bookmarks"
    );
}

#[test]
fn the_headers_of_the_groups_around_it_repeat_over_it() {
    let bands = "
@data people
  source: {{ doc.customers }}
  group: g by:{{ row.id }} repeat

@band page-header h:10mm
  text at:0mm,0mm size:50mm,5mm | page {{ page.number }}

@band group-header g h:10mm
  text at:0mm,0mm size:50mm,5mm | {{ row.name }}

@band detail source:{{ data.people }} h:10mm
  subreport at:0mm,0mm size:100mm,10mm report:orders
    param who of:{{ row.id }}
";
    let out = report!([ORDERS, bands], shop(12, 1));
    let all = pages(&out);
    assert_eq!(all[1][..3], ["page 2@10,10", "Anna@10,20", "a9@10,30"]);
}

#[test]
fn a_group_kept_together_counts_what_its_subreports_take() {
    let bands = "
@data people
  source: {{ doc.customers }}
  group: g by:{{ row.id }} together

@band group-header g h:10mm
  text at:0mm,0mm size:50mm,5mm | {{ row.name }}

@band detail source:{{ data.people }} h:10mm
  subreport at:0mm,0mm size:100mm,10mm report:orders
    param who of:{{ row.id }}
";
    let out = report!([ORDERS, bands], shop(6, 5));
    assert_eq!(pages(&out)[1][0], "Bruno@10,10");
}

#[test]
fn a_title_does_not_stay_behind_alone() {
    let titled = ORDERS.replace(
        "  @band detail",
        "  @band report-header h:10mm\n    text at:0mm,0mm size:50mm,5mm | Orders\n\n  @band detail",
    );
    let bands = "
@band report-header h:85mm
  text at:0mm,0mm size:50mm,5mm | cover

@band detail source:{{ doc.customers }} h:10mm
  subreport at:0mm,0mm size:100mm,10mm report:orders
    param who of:{{ row.id }}
";
    let out = report!([&titled, bands], shop(12, 0));
    assert_eq!(pages(&out)[0], ["cover@10,10"]);
    assert_eq!(pages(&out)[1][0], "Orders@10,10");
}

#[test]
fn a_frame_around_it_and_a_background_reach_as_far_as_it_does() {
    let bands = "
@band report-header h:20mm fill:#eeeeee
  rect at:0mm,0mm size:120mm,20mm grow
  subreport at:0mm,5mm size:100mm,10mm report:orders
    param who of:{{ 'a' }}
";
    let rects = |out: &Out, page: usize| {
        let all = out.pages[page].items.iter().filter_map(|i| match i {
            Prim::Rect { y, h, stroke, .. } => Some((stroke.is_some(), y.round(), h.round())),
            _ => None,
        });
        all.collect::<Vec<_>>()
    };
    let short = report!([ORDERS, bands], shop(3, 0));
    assert_eq!(rects(&short, 0), [(false, 10.0, 40.0), (true, 10.0, 40.0)]);
    let long = report!([ORDERS, bands], shop(12, 0));
    assert_eq!(rects(&long, 0), [(false, 10.0, 100.0), (true, 10.0, 100.0)]);
    assert_eq!(rects(&long, 1)[0], (false, 10.0, 35.0));
}

#[test]
fn when_leaves_it_out() {
    let bands = CUSTOMERS.replace("report:orders", "report:orders when:{{ row.id == 'b' }}");
    let out = report!([ORDERS, &bands], shop(3, 1));
    assert_eq!(read(&out)[..3], ["Anna", "end Anna", "Bruno"]);
}

#[test]
fn a_parameter_left_out_takes_its_default() {
    let orders = ORDERS.replace("@param who\n", "@param who\n    default: b\n");
    let bands = CUSTOMERS.replace("    param who of:{{ row.id }}\n", "");
    let out = report!([&orders, &bands], shop(2, 1));
    assert_eq!(read(&out)[1], "b1");
}

#[test]
fn a_page_break_inside_starts_a_page() {
    let paged = "
@report orders
  @param who

  @data mine
    source: {{ doc.orders }}
    where: {{ row.customer == param.who }}
    group: g by:{{ row.number }} new-page

  @band detail source:{{ data.mine }} h:10mm
    text at:0mm,0mm size:50mm,5mm | {{ row.number }}
";
    let out = report!([paged, CUSTOMERS], shop(3, 1));
    let all = pages(&out);
    assert_eq!(all[0], ["Anna@10,10", "a1@30,15"]);
    assert_eq!(all[1], ["a2@30,10"]);
    assert_eq!(all[2][..2], ["a3@30,10", "end Anna@10,20"]);
}

#[test]
fn a_crosstab_inside_goes_on_over_the_pages() {
    let table = "
@report orders
  @param who

  @data mine
    source: {{ doc.orders }}
    where: {{ row.customer == param.who }}

  @band report-header over:{{ data.mine }} h:10mm
    crosstab at:0mm,0mm size:90mm,10mm
      row by:{{ row.number }} | Number
      value of:{{ count() }} | Orders
";
    let out = report!([table, CUSTOMERS], shop(60, 1));
    assert!(out.pages.len() > 2);
    let El::Table { rows, .. } = &out.content[1] else {
        panic!("no table: {:?}", out.content[1]);
    };
    assert_eq!(rows.len(), 61);
}

#[test]
fn flowing_sections_wrap_to_its_width() {
    let text = "
@report orders
  @band report-header
    text | one two three four five six seven eight nine ten
";
    let bands = "
@band report-header h:10mm
  subreport at:0mm,0mm size:20mm,5mm report:orders
";
    let out = report!([text, bands], json!({}));
    let Prim::Frame { w, lines, .. } = &out.pages[0].items[0] else {
        panic!("no text");
    };
    assert_eq!(*w, 20.0);
    assert!(lines.len() > 2, "{} lines", lines.len());
}

#[test]
fn page_numbers_are_the_reports() {
    let orders = ORDERS.replace(
        "{{ row.number }}",
        "{{ row.number }} {{ page.number }}/{{ page.total }}",
    );
    let out = report!([&orders, CUSTOMERS], shop(12, 0));
    let last = read(&out)
        .into_iter()
        .find(|t| t.starts_with("a12"))
        .unwrap();
    assert_eq!(last, "a12 2/2");
}

#[test]
fn it_reaches_the_pdf_and_the_html() {
    let out = report!([ORDERS, CUSTOMERS], shop(12, 3));
    assert!(check(&out).unwrap().is_empty());
    assert!(to_pdf(&out).unwrap().starts_with(b"%PDF"));
    assert!(to_html(&out).unwrap().contains("a12"));
}

#[test]
fn a_wrong_value_for_a_parameter_says_which() {
    let orders = ORDERS.replace("@param who\n", "@param who\n    type: number\n");
    let t = parse(&source(&[&orders, CUSTOMERS])).unwrap();
    let Ok(fonts) = load_fonts(&t, std::path::Path::new(".")) else {
        return;
    };
    let e = compile(&t, &shop(1, 1), &fonts).unwrap_err();
    assert!(e.message.contains("`who`"), "{}", e.message);
    assert!(e.line > 0);
}

#[test]
fn what_is_written_reads_back_the_same() {
    let noted = ORDERS.replace("  @data mine", "  // Only theirs.\n  @data mine");
    let bands = CUSTOMERS.replace(
        "report:orders",
        "report:orders data:{{ doc }} when:{{ true }}",
    );
    let first = source(&["\n// The lines.", &noted, &bands]);
    let once = to_source(&parse(&first).unwrap());
    let twice = to_source(&parse(&once).unwrap());
    assert_eq!(once, twice);
    for kept in [
        "// The lines.\n@report orders",
        "\n  // Only theirs.\n  @data mine\n    source: {{ doc.orders }}",
        "\n    text at:0mm,0mm size:50mm,5mm | {{ row.number }}",
        "  subreport at:20mm,5mm size:100mm,10mm report:orders data:{{ doc }} when:{{ true }}\n    param who of:{{ row.id }}",
    ] {
        assert!(once.contains(kept), "`{kept}` is not in:\n{once}");
    }
    assert!(once.lines().all(|l| l.trim_end() == l), "trailing spaces");
}

#[test]
fn what_does_not_fit_together_is_refused() {
    let object = "\n@band report-header h:10mm\n  subreport at:0mm,0mm size:50mm,10mm";
    let cases: [(&[&str], &str); 14] = [
        (&[ORDERS, object], "`report:`"),
        (&[ORDERS, object, " report:lines"], "there is no `@report lines`"),
        (&[ORDERS, object, " report:orders | x"], "no text"),
        (&[ORDERS, object, " report:orders\n    param x of:{{ 1 }}"], "`@param x`"),
        (&[ORDERS, object, " report:orders\n    param who"], "`of:`"),
        (&[ORDERS, object, " report:orders\n    param who of:{{ 1 }}\n    param who of:{{ 2 }}"], "twice"),
        (&[ORDERS, object, " report:orders\n    value of:{{ 1 }}"], "`param city"),
        (&[ORDERS, ORDERS], "duplicate `@report orders`"),
        (&["\n@report\n"], "needs a name"),
        (&["\n@report x\n  @page\n    size: A4\n"], "`@page`"),
        (&["\n@report x\n  @band page-footer h:5mm\n"], "page-footer"),
        (&[ORDERS, "\n@report x\n  @band report-header h:9mm\n    subreport at:0mm,0mm size:9mm,9mm report:orders\n"], "another"),
        (&[ORDERS, "\n@band page-header h:9mm\n  subreport at:0mm,0mm size:9mm,9mm report:orders\n"], "page-header"),
        (&["\n@report x\n  @band report-header h:9mm\n    text at:0mm,0mm size:9mm,9mm | {{ param.nope }}\n"], "nope"),
    ];
    for (parts, says) in cases {
        let message = error(parts);
        assert!(message.contains(says), "`{message}` does not say `{says}`");
    }
}

#[test]
fn it_does_not_share_a_band_with_a_crosstab() {
    let bands = "
@band report-header h:40mm
  crosstab at:0mm,0mm size:90mm,10mm source:{{ doc.orders }}
    row by:{{ row.number }} | Number
    value of:{{ count() }} | Orders
  subreport at:0mm,20mm size:50mm,10mm report:orders
";
    assert!(error(&[ORDERS, bands]).contains("crosstab"));
}

#[test]
fn the_first_version_has_none() {
    let old = source(&[ORDERS]).replace("#primelayout 0.2", "#primelayout 0.1");
    let e = parse(&old).unwrap_err();
    assert!(e.message.contains("subreports"), "{}", e.message);
}

#[test]
fn a_running_total_and_the_records_of_one_do_not_leak_into_the_next() {
    let orders = ORDERS.replace(
        "{{ row.number }}",
        "{{ row.number }}/{{ count(data.mine) }}",
    );
    let out = report!([&orders, CUSTOMERS], shop(2, 3));
    let all = read(&out);
    assert!(all.contains(&"a2/2".to_string()), "{all:?}");
    assert!(all.contains(&"b1/3".to_string()), "{all:?}");
}

/// Whatever the lengths: every record once, in order, inside the body, and
/// nothing over anything else in its column.
#[test]
fn nothing_is_lost_or_overlaps_however_the_pages_fall() {
    let layouts = [
        CUSTOMERS.to_string(),
        CUSTOMERS.replace(
            "end {{ row.name }}\n",
            "end\n  rect at:0mm,0mm size:150mm,20mm grow\n",
        ),
        "
@band page-footer h:7mm
  text at:0mm,0mm size:50mm,5mm | page

@band detail source:{{ doc.customers }} h:33mm fill:#eeeeee
  text at:0mm,0mm size:15mm,25mm | side
  subreport at:20mm,3mm size:40mm,10mm report:orders
    param who of:{{ 'a' }}
  subreport at:70mm,8mm size:40mm,10mm report:orders
    param who of:{{ 'b' }}
  text at:20mm,18mm size:50mm,5mm | under
  subreport at:20mm,23mm size:40mm,5mm report:orders
    param who of:{{ row.id }}
"
        .to_string(),
    ];
    for (n, bands) in layouts.iter().enumerate() {
        for (a, b) in (0..26).flat_map(|a| [0, 1, 7, 8, 9, 19].map(|b| (a, b))) {
            let out = report!([ORDERS, bands], shop(a, b));
            let what = format!("layout {n}, {a} and {b} orders");
            let times = if n == 2 { 3 } else { 1 };
            for (id, many) in [("a", a), ("b", b)] {
                let mut said = read(&out);
                said.retain(|t| t.starts_with(id));
                assert_eq!(said.len(), many * times, "{what}: {said:?}");
            }
            assert!(
                out.pages.len() <= (a + b) * times / 4 + 3,
                "{what}: too many pages"
            );
            for p in &out.pages {
                let mut taken: Vec<(f64, f64, f64)> = Vec::new();
                for i in &p.items {
                    match i {
                        Prim::Frame { x, y, .. } => {
                            assert!(
                                *y >= 10.0 - 1e-6 && y + 3.0 <= 110.0 + 1e-6,
                                "{what}: at {y}"
                            );
                            for (ox, oy, tall) in &taken {
                                let apart = (y - oy).abs() + 1e-6 >= *tall;
                                assert!(ox != x || apart, "{what}: {x},{y} over {ox},{oy}");
                            }
                            taken.push((*x, *y, 5.0));
                        }
                        Prim::Rect { y, h, .. } => {
                            assert!(*h >= -1e-6 && y + h <= 110.0 + 1e-6, "{what}: rect {y} {h}");
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}
