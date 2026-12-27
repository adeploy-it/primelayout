//! Parameters, data sets and groups (SPEC §4.4, §4.5, §6.6).

use primelayout_core::out::{El, Out, Prim};
use primelayout_core::{check, compile_with, load_fonts, parse, to_pdf, to_source};
use serde_json::{json, Value};

/// A page whose body is 80mm tall.
const HEAD: &str = "\
#primelayout 0.2

@meta
  locale: it-IT

@font body
  family: Inter, Segoe UI, Helvetica, Arial, DejaVu Sans, Liberation Sans, FreeSans

@style td
  font: body

@page
  size: 100mm 100mm
  margin: 10mm

";

fn error(rest: &str) -> String {
    match parse(&format!("{HEAD}{rest}")) {
        Ok(_) => panic!("should not parse:\n{rest}"),
        Err(e) => {
            assert!(e.line > 0, "no line on: {}", e.message);
            e.message
        }
    }
}

/// `None` on a machine with none of the fonts, as in `end_to_end.rs`.
fn try_report(rest: &str, data: &Value, params: &Value) -> Option<Result<Out, String>> {
    let t = parse(&format!("{HEAD}{rest}"))
        .unwrap_or_else(|e| panic!("line {}: {}", e.line, e.message));
    let fonts = match load_fonts(&t, std::path::Path::new(".")) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("skipping: {}", e.message);
            return None;
        }
    };
    Some(compile_with(&t, data, params, &fonts).map_err(|e| e.message))
}

macro_rules! report {
    ($rest:expr, $data:expr) => {
        report!($rest, $data, json!({}))
    };
    ($rest:expr, $data:expr, $params:expr) => {
        match try_report($rest, &$data, &$params) {
            Some(out) => out.unwrap(),
            None => return,
        }
    };
}

/// What each page says, top to bottom.
fn pages(out: &Out) -> Vec<Vec<String>> {
    let page = |p: &primelayout_core::out::PageOut| {
        let frames = p.items.iter().filter_map(|i| match i {
            Prim::Frame { target, .. } => out.text_of(target),
            _ => None,
        });
        frames.collect()
    };
    out.pages.iter().map(page).collect()
}

/// The one page of a short report, in one line.
fn line(out: &Out) -> String {
    assert_eq!(out.pages.len(), 1);
    pages(out)[0].join(" ")
}

fn sales() -> Value {
    json!({ "sales": [
        { "n": 1, "region": "Veneto", "who": "Neri", "amount": 50 },
        { "n": 2, "region": "lazio", "who": "Verdi", "amount": 30 },
        { "n": 3, "region": "Veneto", "who": "Bianchi", "amount": 20 },
        { "n": 4, "region": "Lombardia", "who": "Rossi", "amount": 100 },
        { "n": 5, "region": "Veneto", "who": "Neri", "amount": 5 },
    ]})
}

// --------------------------------------------------------------- parameters

const PARAMS: &str = "\
@param min
  type: number
  label: Importo minimo
  default: 2.5

@param city

@param from
  type: date
  default: 2026-01-31

@param all
  type: yesno
  default: false

@band detail
  text | {{ param.min }} {{ param.city }} {{ param.from | date }} {{ if(param.all, 'tutto', 'parte') }}
";

#[test]
fn a_parameter_has_a_default_and_takes_a_value() {
    let out = report!(PARAMS, json!({}));
    assert_eq!(line(&out), "2,5  31/01/2026 parte");
    // A form hands over text; a program may hand over the real thing.
    let given = json!({ "min": "10", "city": "Bari", "from": "2026-02-01", "all": true });
    let out = report!(PARAMS, json!({}), given);
    assert_eq!(line(&out), "10 Bari 01/02/2026 tutto");
    // An empty field is no value, so the default applies.
    let out = report!(PARAMS, json!({}), json!({ "min": "", "city": null }));
    assert_eq!(line(&out), "2,5  31/01/2026 parte");
}

#[test]
fn a_value_that_does_not_fit_its_parameter_is_an_error() {
    for (params, want) in [
        (json!({ "min": "tanto" }), "`min` wants a number"),
        (json!({ "min": "NaN" }), "`min` wants a number"),
        (json!({ "from": "31/01/2026" }), "`from` wants a date"),
        (json!({ "from": "2026-13-01" }), "`from` wants a date"),
        (json!({ "all": "forse" }), "`all` wants `true` or `false`"),
        (json!({ "city": [1] }), "`city` wants a text"),
        (json!({ "nope": 1 }), "no `@param nope`"),
        (json!([1]), "parameters"),
    ] {
        let Some(out) = try_report(PARAMS, &json!({}), &params) else {
            return;
        };
        let err = out.expect_err("should be refused");
        assert!(err.contains(want), "{params}: {err}");
    }
}

#[test]
fn declarations_are_checked() {
    const BAND: &str = "@band detail\n  text | x\n";
    for (rest, want) in [
        ("@param\n", "needs a name"),
        ("@param a b\n", "needs a name"),
        ("@param a\n@param a\n", "duplicate `@param a`"),
        ("@param a\n  type: colour\n", "unknown type `colour`"),
        ("@param a\n  type: number\n  default: x\n", "wants a number"),
        ("@param a\n  size: 1\n", "unknown `@param` key `size`"),
        ("@data d\n", "needs a `source:`"),
        ("@data d\n  source: doc.a\n@data d\n  source: doc.a\n", "duplicate `@data d`"),
        ("@data d\n  source: data.e\n@data e\n  source: doc.a\n", "no `@data e` above"),
        ("@data d\n  source: doc.a\n  source: doc.b\n", "`source:` is there twice"),
        ("@data d\n  source: doc.a\n  group: g\n", "needs a `by:`"),
        ("@data d\n  source: doc.a\n  group: g by:row.a big\n", "unknown flag `big`"),
        ("@data d\n  source: doc.a\n  group: g by:row.a asc desc\n", "one of `asc`"),
        ("@data d\n  source: doc.a\n  sort: row.a unsorted\n", "unknown flag `unsorted`"),
        (
            "@data d\n  source: doc.a\n  group: g by:row.a\n@data e\n  source: doc.a\n  group: g by:row.a\n",
            "two groups are called `g`",
        ),
        ("@band detail\n  text | {{ param.x }}\n", "no `@param x`"),
        ("@band detail source:data.x\n  text | a\n", "no `@data x`"),
        ("@band detail\n  text | {{ sum(row.a, group.x) }}\n", "no group `x`"),
        ("@band detail\n  text | {{ param }}\n", "`param` needs a name"),
        ("@band group-header\n  text | a\n", "which group"),
        ("@band group-header x\n  text | a\n", "no group `x`"),
        (
            "@data d\n  source: doc.a\n  group: g by:row.a\n@band group-footer g over:doc.a\n  text | a\n",
            "totals its own group",
        ),
    ] {
        let err = error(&format!("{rest}{BAND}"));
        assert!(err.contains(want), "{rest}\n  said: {err}");
    }
    let many: String = (0..9).map(|i| format!("  sort: row.a{i}\n")).collect();
    assert!(error(&format!("@data d\n  source: doc.a\n{many}{BAND}")).contains("at most 8"));
    let many: String = (0..65).map(|i| format!("@param p{i}\n")).collect();
    assert!(error(&format!("{many}{BAND}")).contains("at most 64"));
}

#[test]
fn an_older_file_cannot_use_them() {
    for rest in [
        "@param a\n@band detail\n  text | a\n",
        "@data d\n  source: doc.a\n@band detail\n  text | a\n",
        "@band detail\n  text | {{ sum(row.a, doc.b) }}\n",
    ] {
        let src = format!("{HEAD}{rest}").replace("#primelayout 0.2", "#primelayout 0.1");
        let err = parse(&src).expect_err(rest);
        assert!(err.message.contains("need the first line"), "{err:?}");
        assert!(err.line > 1, "{err:?}");
    }
}

// ---------------------------------------------------------------- data sets

const LIST: &str = "@band detail source:data.d\n  text | {{ row.n }}\n";

fn listed(keys: &str, data: &Value) -> Option<String> {
    let out = try_report(
        &format!("@data d\n  source: doc.sales\n{keys}{LIST}"),
        data,
        &json!({}),
    )?;
    Some(line(&out.unwrap()))
}

macro_rules! listed {
    ($keys:expr, $data:expr) => {
        match listed($keys, &$data) {
            Some(s) => s,
            None => return,
        }
    };
}

#[test]
fn records_are_filtered_and_sorted() {
    assert_eq!(listed!("", sales()), "1 2 3 4 5");
    assert_eq!(
        listed!("  where: {{ row.amount >= 30 }}\n", sales()),
        "1 2 4"
    );
    assert_eq!(listed!("  sort: row.amount\n", sales()), "5 3 2 1 4");
    assert_eq!(
        listed!("  sort: {{ row.amount }} desc\n", sales()),
        "4 1 2 3 5"
    );
    // Text as in an index, whatever its case; ties by the next key.
    assert_eq!(
        listed!(
            "  sort: {{ row.region }} asc\n  sort: {{ row.n }} desc\n",
            sales()
        ),
        "2 4 5 3 1"
    );
}

#[test]
fn a_total_counts_the_records_that_print() {
    let out = report!(
        "@param min\n  type: number\n  default: 30\n\
         @data d\n  source: doc.sales\n  where: {{ row.amount >= param.min }}\n\
         @data top\n  source: data.d\n  where: {{ row.amount >= 100 }}\n\
         @band detail source:{{ data.d }}\n  text | {{ row.n }}\n\
         @band report-footer over:{{ data.d }}\n\
         \x20 text | {{ sum(row.amount) }} {{ count() }} {{ count(data.top) }} {{ sum(row.amount, doc.sales) }} {{ data.d[0].who }}\n",
        sales()
    );
    assert_eq!(line(&out), "1 2 4 180 3 1 205 Neri");
}

#[test]
fn every_value_has_a_place_in_the_order() {
    let mixed = [
        json!("pera"),
        json!(10),
        json!("9"),
        json!(null),
        json!("Àncona"),
        json!("ancora"),
        json!(true),
        json!("007"),
        json!(7),
        json!("7"),
        json!(""),
        json!("Zara"),
        json!([1]),
    ];
    let rows: Vec<Value> = mixed.iter().map(|v| json!({ "n": v, "k": v })).collect();
    let shown = |keys: &str, rows: &[Value]| {
        let src = format!(
            "@data d\n  source: doc.sales\n{keys}@band detail source:data.d\n  text | <{{{{ row.n }}}}>\n"
        );
        try_report(&src, &json!({ "sales": rows }), &json!({})).map(|o| line(&o.unwrap()))
    };
    let Some(up) = shown("  sort: row.k\n", &rows) else {
        return;
    };
    assert_eq!(
        up,
        "<> <> <7> <007> <7> <9> <10> <Àncona> <ancora> <pera> <Zara> <true> <[1]>"
    );
    // Whatever order they arrive in, except for exact ties.
    let mut back = rows.clone();
    back.reverse();
    assert_eq!(shown("  sort: row.k\n", &back).unwrap(), up);
    // A big jumble must not upset the sort itself.
    let many: Vec<Value> = (0..5000)
        .map(|i| rows[(i * 7919) % rows.len()].clone())
        .collect();
    let t = format!("{HEAD}@data d\n  source: doc.a\n  sort: row.k\n@band detail\n  text | {{{{ count(data.d) }}}}\n");
    let t = parse(&t).unwrap();
    let fonts = load_fonts(&t, std::path::Path::new(".")).unwrap();
    let out = compile_with(&t, &json!({ "a": many }), &json!({}), &fonts).unwrap();
    assert_eq!(line(&out), "5000");
}

#[test]
fn a_hole_where_the_data_should_be_is_an_empty_set() {
    assert_eq!(listed!("  sort: row.n\n", json!({})), "");
    let bad = try_report(
        &format!("@data d\n  source: doc.sales\n{LIST}"),
        &json!({ "sales": 3 }),
        &json!({}),
    );
    let Some(bad) = bad else { return };
    assert!(bad.err().unwrap().contains("array"));
}

// ------------------------------------------------------------------- groups

const GROUPED: &str = "\
@data d
  source: doc.sales
  group: region by:{{ row.region }}
  group: who by:{{ row.who }} desc
  sort: {{ row.amount }}

@band group-footer region
  text | /{{ row.region }}={{ sum(row.amount) }}

@band group-header region
  text | {{ row.region }}({{ count() }})

@band group-header who
  text | {{ row.who }}:{{ sum(row.amount) }}/{{ sum(row.amount, group.region) }}

@band detail source:{{ data.d }}
  text | {{ row.n }}

@band detail source:{{ data.d }}
  text when:{{ row.amount = max(row.amount, group.region) }} | *

@band report-footer over:{{ data.d }}
  text | {{ sum(row.amount) }}
";

#[test]
fn groups_nest_and_total() {
    let out = report!(GROUPED, sales());
    assert_eq!(
        pages(&out).concat().join(" "),
        "lazio(1) Verdi:30/30 2 * /lazio=30 \
         Lombardia(1) Rossi:100/100 4 * /Lombardia=100 \
         Veneto(3) Neri:55/75 5 1 * Bianchi:20/75 3 /Veneto=75 205"
    );
    assert_eq!(check(&out).unwrap(), vec![]);
}

#[test]
fn unsorted_groups_are_runs_of_neighbours() {
    let src = "\
@data d
  source: doc.sales
  group: g by:{{ row.region }} unsorted
@band group-header g
  text | {{ row.region }}
@band detail source:data.d
  text | {{ row.n }}
";
    let out = report!(src, sales());
    assert_eq!(line(&out), "Veneto 1 lazio 2 Veneto 3 Lombardia 4 Veneto 5");
}

#[test]
fn a_summary_needs_no_detail_and_missing_keys_are_a_group() {
    let src = "\
@data d
  source: doc.a
  group: g by:row.k
@band group-footer g
  text | {{ row.k | default('?') }}={{ count() }}
";
    let data = json!({ "a": [{ "k": "b" }, {}, { "k": "a" }, { "k": "" }, { "k": "b" }] });
    let out = report!(src, data);
    assert_eq!(line(&out), "?=2 a=1 b=2");
    assert_eq!(line(&report!(src, json!({ "a": [] }))), "");
}

#[test]
fn a_group_cannot_look_inside_itself() {
    let src = "\
@data d
  source: doc.sales
  group: region by:row.region
  group: who by:row.who
@band group-header region
  text | {{ count(group.who) }}
";
    let Some(out) = try_report(src, &sales(), &json!({})) else {
        return;
    };
    let err = out.err().unwrap();
    assert!(err.contains("`who`"), "{err}");
}

/// `sizes` groups of so many records: headers and records 10mm tall, footers
/// 5mm, on pages of 80mm.
fn paged(flags: &str, sizes: &[usize]) -> Option<Out> {
    let src = format!(
        "\
@data d
  source: doc.a
  group: g by:row.g {flags}
@band group-header g h:10mm
  text at:0mm,0mm size:50mm,8mm | G{{{{ row.g }}}}
@band detail source:data.d h:10mm
  text at:0mm,0mm size:50mm,8mm | {{{{ row.g }}}}.{{{{ row.i }}}}
@band group-footer g h:5mm
  text at:0mm,0mm size:50mm,5mm | T{{{{ row.g }}}}
"
    );
    let rows: Vec<Value> = sizes
        .iter()
        .enumerate()
        .flat_map(|(g, n)| (1..=*n).map(move |i| json!({ "g": g + 1, "i": i })))
        .collect();
    try_report(&src, &json!({ "a": rows }), &json!({})).map(Result::unwrap)
}

macro_rules! paged {
    ($flags:expr, $sizes:expr) => {
        match paged($flags, &$sizes) {
            Some(out) => pages(&out).iter().map(|p| p.join(" ")).collect::<Vec<_>>(),
            None => return,
        }
    };
}

#[test]
fn a_header_is_not_left_alone_at_the_foot_of_a_page() {
    // 10 + 50 + 5 leaves 15mm: room for a header, not for its first record.
    assert_eq!(
        paged!("", [5, 1]),
        ["G1 1.1 1.2 1.3 1.4 1.5 T1", "G2 2.1 T2"]
    );
    // 25mm left is room for both.
    assert_eq!(
        paged!("", [4, 2]),
        ["G1 1.1 1.2 1.3 1.4 T1 G2 2.1", "2.2 T2"]
    );
}

#[test]
fn a_group_can_stay_together() {
    assert_eq!(
        paged!("together", [4, 2]),
        ["G1 1.1 1.2 1.3 1.4 T1", "G2 2.1 2.2 T2"]
    );
    // One that no page can hold starts where it is.
    assert_eq!(
        paged!("together", [2, 8]),
        ["G1 1.1 1.2 T1 G2 2.1 2.2 2.3", "2.4 2.5 2.6 2.7 2.8 T2"]
    );
}

/// The outer header goes with a first inner group that moves to stay whole.
#[test]
fn a_header_follows_an_inner_group_that_stays_together() {
    let rest = "\
@data d
  source: doc.a
  group: g by:row.g
  group: k by:row.k together
@band group-header g h:10mm
  text at:0mm,0mm size:50mm,8mm | G{{ row.g }}
@band detail source:data.d h:10mm
  text at:0mm,0mm size:50mm,8mm | {{ row.k }}
";
    let rows = |sizes: [usize; 2]| {
        let each = sizes.into_iter().enumerate();
        let all = each.flat_map(|(i, n)| vec![json!({ "g": i, "k": i }); n]);
        json!({ "a": all.collect::<Vec<Value>>() })
    };
    let out = report!(rest, rows([4, 3]));
    assert_eq!(pages(&out)[1], ["G1", "1", "1", "1"]);
    // One that no page can hold is no reason to move.
    let out = report!(rest, rows([4, 8]));
    assert_eq!(pages(&out)[0], ["G0", "0", "0", "0", "0", "G1", "1", "1"]);
}

#[test]
fn a_header_can_repeat_and_a_group_can_open_a_page() {
    assert_eq!(
        paged!("repeat", [8, 1]),
        ["G1 1.1 1.2 1.3 1.4 1.5 1.6 1.7", "G1 1.8 T1 G2 2.1 T2"]
    );
    assert_eq!(paged!("new-page", [1, 2]), ["G1 1.1 T1", "G2 2.1 2.2 T2"]);
}

/// The document says a repeated header once, and a table that crosses a page
/// is one table.
#[test]
fn a_repeated_header_is_an_artifact() {
    let src = "\
@data d
  source: doc.a
  group: g by:row.g repeat
@band page-footer
  text | piede
@band group-header g
  row header
    cell w:40mm | Voce
    cell w:20mm | {{ row.g }}
@band detail source:data.d
  row
    cell w:40mm | {{ row.i }}
    cell w:20mm | x
";
    let rows: Vec<Value> = (0..60).map(|i| json!({ "g": 1, "i": i })).collect();
    let out = report!(src, json!({ "a": rows }));
    assert!(out.pages.len() > 1);
    for (i, p) in pages(&out).iter().enumerate() {
        assert!(p.contains(&"Voce 1".to_string()), "page {}: {p:?}", i + 1);
    }
    let tables: Vec<usize> = out
        .content
        .iter()
        .filter_map(|e| match e {
            El::Table { rows, .. } => Some(rows.len()),
            _ => None,
        })
        .collect();
    assert_eq!(tables, [61]);
    for e in &out.content {
        if let El::Block { text, artifact, .. } = e {
            assert!(artifact, "{text}");
        }
    }
    assert_eq!(check(&out).unwrap(), vec![]);
    to_pdf(&out).unwrap();
}

/// A header so tall that repeating it would leave no room for the records is
/// not repeated: the report must still move on.
#[test]
fn a_header_too_tall_to_repeat_is_not() {
    let src = "\
@data d
  source: doc.a
  group: g by:row.g repeat
@band group-header g h:75mm
  text at:0mm,0mm size:50mm,8mm | G
@band detail source:data.d h:30mm
  text at:0mm,0mm size:50mm,8mm | {{ row.i }}
";
    let rows: Vec<Value> = (1..=4).map(|i| json!({ "g": 1, "i": i })).collect();
    let out = report!(src, json!({ "a": rows }));
    let p: Vec<String> = pages(&out).iter().map(|p| p.join(" ")).collect();
    assert_eq!(p, ["G", "1 2", "3 4"]);
}

#[test]
fn groups_are_bookmarks() {
    let out = report!(GROUPED, sales());
    let marks: Vec<(usize, &str, usize)> = out
        .marks
        .iter()
        .map(|m| (m.level, m.label.as_str(), m.page))
        .collect();
    assert_eq!(
        marks,
        [
            (0, "lazio", 1),
            (1, "Verdi", 1),
            (0, "Lombardia", 1),
            (1, "Rossi", 1),
            (0, "Veneto", 1),
            (1, "Neri", 1),
            (1, "Bianchi", 1)
        ]
    );
    let pdf = to_pdf(&out).unwrap();
    assert!(pdf.windows(9).any(|w| w == b"/Outlines"), "no bookmarks");
    // A bookmark points at where the group starts.
    let Some(out) = paged("", &[5, 1]) else {
        return;
    };
    assert_eq!((out.marks[1].page, out.marks[1].y), (2, 10.0));
}

/// Percentages ask for a whole-set total on every record; on a long report
/// that must not take the square of its length.
#[test]
fn totals_in_every_record_are_not_quadratic() {
    let src = "\
@data d
  source: doc.a
  group: g by:row.g
@band detail source:data.d
  text | {{ row.i / sum(row.i, data.d) + sum(row.i, group.g) + sum(row.i) + sum(row.i, doc.a) | num }}
";
    let rows: Vec<Value> = (0..20_000).map(|i| json!({ "g": i % 2, "i": i })).collect();
    let start = std::time::Instant::now();
    let _ = report!(src, json!({ "a": rows }));
    let took = start.elapsed();
    assert!(took.as_secs() < 30, "{took:?}");
}

// --------------------------------------------------------------- round trip

#[test]
fn declarations_come_back_whole() {
    let rest = "\
// Quanto conta
@param min
  type: number
  label: Importo minimo
  default: 2.5

@param city

// Le vendite
@data sales
  source: {{ doc.sales }}
  where: {{ row.amount >= param.min }}
  group: region by:{{ row.region }} together repeat
  group: who by:{{ row.who }} desc new-page
  group: day by:{{ row.day }} unsorted
  sort: {{ row.date }} desc
  sort: {{ row.n }}

@band group-header region h:10mm

@band detail source:{{ data.sales }}
  text | {{ sum(row.a, group.region) }} {{ count(data.sales) }}

@band group-footer region when:{{ count() > 1 }}
  text | x
";
    let src = format!("{HEAD}{rest}");
    assert_eq!(to_source(&parse(&src).unwrap()), src);
    // Spellings that mean the same converge.
    let loose = src
        .replace("source: {{ doc.sales }}", "source: doc.sales")
        .replace("by:{{ row.region }} together", "asc by:row.region together")
        .replace("sort: {{ row.n }}", "sort: row.n asc")
        .replace("@param city\n", "@param city\n  type: text\n");
    assert_eq!(to_source(&parse(&loose).unwrap()), src);
}

// ------------------------------------------------------------ running totals

const REGIONS: &str = "\
@data sales
  source: {{ doc.sales }}
  group: region by:{{ row.region }}
  sort: {{ row.n }}
";

#[test]
fn a_running_total_goes_up_to_the_record() {
    let rest = format!(
        "{REGIONS}
@band detail source:{{{{ data.sales }}}}
  text | {{{{ running(1) }}}}:{{{{ running(row.amount) }}}}/{{{{ running(row.amount, group.region) }}}}
@band group-footer region
  text | ={{{{ running(row.amount) }}}}={{{{ running(row.amount, data.sales) }}}}
@band report-footer
  text | tot {{{{ running(row.amount, data.sales) }}}}
"
    );
    let out = report!(&rest, sales());
    assert_eq!(
        line(&out),
        "1:30/30 =30=30 2:130/100 =100=130 3:180/50 4:200/70 5:205/75 =75=205 tot 205"
    );
}

#[test]
fn a_running_total_works_over_a_plain_list() {
    let rest = "\
@band detail source:{{ doc.sales }}
  text | {{ row.n }}:{{ running(row.amount) }}
";
    let out = report!(rest, sales());
    assert_eq!(line(&out), "1:50 2:80 3:100 4:200 5:205");
    // Holes add nothing, as in a sum.
    let holes =
        json!({ "sales": [{ "n": 1 }, { "n": 2, "amount": "7" }, { "n": 3, "amount": null }] });
    assert_eq!(line(&report!(rest, holes)), "1:0 2:7 3:7");
}

#[test]
fn a_filter_can_keep_the_first_records() {
    assert_eq!(
        listed("  where: {{ running(1) <= 2 }}\n", &sales()).as_deref(),
        listed("  where: {{ row.n <= 2 }}\n", &sales()).as_deref()
    );
}

/// What Italian ledgers call "riporto" and "a riportare".
#[test]
fn a_page_carries_its_total_to_the_next() {
    let rest = "\
@band page-header h:10mm over:{{ doc.rows }}
  text at:0mm,0mm size:80mm,5mm | da {{ running(row.v) }}
@band detail source:{{ doc.rows }} h:20mm
  text at:0mm,0mm size:80mm,5mm | {{ row.v }}
@band page-footer h:10mm over:{{ doc.rows }}
  text at:0mm,0mm size:80mm,5mm | a {{ running(row.v) }}
";
    let rows: Vec<Value> = (1..=7).map(|v| json!({ "v": v })).collect();
    let out = report!(rest, json!({ "rows": rows }));
    // The footer is drawn when its page opens.
    let want = [
        vec!["da 0", "a 6", "1", "2", "3"],
        vec!["da 6", "a 21", "4", "5", "6"],
        vec!["da 21", "a 28", "7"],
    ];
    assert_eq!(pages(&out), want);
}

#[test]
fn running_needs_records_the_report_prints() {
    let rest = "@band detail source:{{ doc.sales }}\n  text | {{ running(row.amount, if(true, doc.sales, null)) }}\n";
    let Some(out) = try_report(rest, &sales(), &json!({})) else {
        return;
    };
    assert!(out.unwrap_err().contains("running"));
    assert!(error("@band detail\n  text | {{ running() }}\n").contains("running"));
}

#[test]
fn running_totals_are_not_quadratic() {
    let rows: Vec<Value> = (0..20_000).map(|n| json!({ "v": n % 7 })).collect();
    let rest = "\
@data rows
  source: {{ doc.rows }}
@band detail source:{{ data.rows }} h:1mm when:{{ running(row.v) < 0 }}
";
    let start = std::time::Instant::now();
    report!(rest, json!({ "rows": rows }));
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

// ------------------------------------------------- groups by what they total

fn ranked(keys: &str, params: &Value) -> Option<String> {
    let rest = format!(
        "@param top\n  type: number\n@data sales\n  source: {{{{ doc.sales }}}}\n  group: region by:{{{{ row.region }}}} {keys}\n  sort: {{{{ row.n }}}}\n\
         @band group-header region\n  text | {{{{ row.region }}}} {{{{ sum(row.amount) }}}}\n\
         @band report-footer over:{{{{ data.sales }}}}\n  text | {{{{ sum(row.amount) }}}}\n"
    );
    try_report(&rest, &sales(), params).map(|r| r.map_or_else(|e| e, |o| line(&o)))
}

#[test]
fn groups_can_go_by_their_total() {
    let none = json!({});
    for (keys, want) in [
        ("", "lazio 30 Lombardia 100 Veneto 75 205"),
        (
            "order:{{ sum(row.amount) }}",
            "lazio 30 Veneto 75 Lombardia 100 205",
        ),
        (
            "order:{{ sum(row.amount) }} desc",
            "Lombardia 100 Veneto 75 lazio 30 205",
        ),
        // As many in both: they stay in the order of their key.
        (
            "order:{{ if(count() > 2, 1, 0) }} desc",
            "Veneto 75 lazio 30 Lombardia 100 205",
        ),
        (
            "order:{{ sum(row.amount) }} desc first:2",
            "Lombardia 100 Veneto 75 175",
        ),
        ("first:1", "lazio 30 30"),
        (
            "first:{{ param.top }}",
            "lazio 30 Lombardia 100 Veneto 75 205",
        ),
        ("first:0", "`first:` wants a number from 1 up"),
    ] {
        let Some(got) = ranked(keys, &none) else {
            return;
        };
        assert_eq!(got, want, "{keys}");
    }
    let top = json!({ "top": 2 });
    assert_eq!(
        ranked("first:{{ param.top }}", &top).unwrap(),
        "lazio 30 Lombardia 100 130"
    );
}

#[test]
fn the_order_of_a_group_counts_what_is_left_inside_it() {
    let rest = "\
@data sales
  source: {{ doc.sales }}
  group: region by:{{ row.region }} order:{{ sum(row.amount) }} desc
  group: who by:{{ row.who }} order:{{ sum(row.amount) }} desc first:1
@band group-header region
  text | {{ row.region }} {{ sum(row.amount) }}
@band group-header who
  text | {{ row.who }} {{ sum(row.amount) }}
@band detail source:{{ data.sales }}
  text | {{ row.n }}
";
    let out = report!(rest, sales());
    assert_eq!(
        line(&out),
        "Lombardia 100 Rossi 100 4 Veneto 55 Neri 55 1 5 lazio 30 Verdi 30 2"
    );
}

#[test]
fn the_order_of_groups_is_checked_and_comes_back() {
    let group = |s: &str| {
        format!("@data sales\n  source: {{{{ doc.sales }}}}\n  group: a by:{{{{ row.a }}}} {s}\n")
    };
    assert!(error(&group("order:{{ sum(row.b) }} unsorted")).contains("unsorted"));
    assert!(error(&group("order:{{ sum(param.b) }}")).contains("no `@param b`"));
    assert!(error(&group("order:{{ sum(row.v, data.x) }}")).contains("@data x"));
    let line = "group: a by:{{ row.a }} order:{{ sum(row.b) }} desc first:10 together";
    let t = parse(&format!(
        "{HEAD}{}",
        group(&line["group: a by:{{ row.a }} ".len()..])
    ))
    .unwrap();
    let s = to_source(&t);
    assert!(s.contains(line), "{s}");
    assert_eq!(to_source(&parse(&s).unwrap()), s);
}
