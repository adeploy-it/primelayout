//! Crosstabs (SPEC §6.10).

use primelayout_core::out::{El, Out, Prim, RowEl};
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
  size: 8pt

@page
  size: 200mm 200mm
  margin: 10mm

";

const CITIES: &str = "  crosstab at:0mm,0mm size:180mm,20mm source:{{ doc.rows }}
    row by:{{ row.city }} total:{{ 'Totale' }} | Città
    column by:{{ row.year }} total:{{ 'Tutti' }}
    value of:{{ sum(row.amount) }}
";

fn template(items: &str) -> String {
    format!("{HEAD}@band report-header h:100mm\n{items}")
}

fn error(items: &str) -> String {
    error_in(&template(items))
}

fn error_in(source: &str) -> String {
    match parse(source) {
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
    ($items:expr, $data:expr) => {
        match whole(&template($items), &$data) {
            Some(out) => out,
            None => return,
        }
    };
}

fn tables(out: &Out) -> Vec<&Vec<RowEl>> {
    let rows = out.content.iter().filter_map(|el| match el {
        El::Table { rows, .. } => Some(rows),
        _ => None,
    });
    rows.collect()
}

/// Every row of the only table, cells apart by `|`.
fn cells(out: &Out) -> Vec<String> {
    let all = tables(out);
    assert_eq!(all.len(), 1, "not one table");
    all[0].iter().map(|r| r.cells.join("|")).collect()
}

fn messages(out: &Out) -> Vec<String> {
    let issues = check(out).unwrap();
    issues.into_iter().map(|i| i.message).collect()
}

fn sales() -> Value {
    json!({ "rows": [
        { "city": "Roma", "year": 2026, "item": "B", "amount": 10, "date": "2026-02-03" },
        { "city": "Bari", "year": 2025, "item": "A", "amount": 10, "date": "2025-12-01" },
        { "city": "Roma", "year": 2025, "item": "A", "amount": 30, "date": "2025-12-09" },
        { "city": "Roma", "year": 2025, "item": "B", "amount": 50, "date": "2025-11-30" },
    ] })
}

/// `n` cities with one sale each.
fn many(n: usize) -> Value {
    let row = |i| json!({ "city": format!("Città {i:04}"), "year": 2026, "amount": 1 });
    json!({ "rows": (0..n).map(row).collect::<Vec<_>>() })
}

#[test]
fn rows_and_columns_come_from_the_data() {
    let out = report!(CITIES, sales());
    assert_eq!(
        cells(&out),
        [
            "Città|2025|2026|Tutti",
            "Bari|10||10",
            "Roma|80|10|90",
            "Totale|90|10|100"
        ]
    );
    let head: Vec<bool> = tables(&out)[0].iter().map(|r| r.header).collect();
    assert_eq!(head, [true, false, false, false]);
}

#[test]
fn a_total_is_worked_out_over_the_records() {
    // The mean of Roma is 30, not the mean of its two cells (25).
    let out = report!(&CITIES.replace("sum(", "avg("), sales());
    assert_eq!(cells(&out)[2], "Roma|40|10|30");
    assert_eq!(cells(&out)[3], "Totale|30|10|25");
}

#[test]
fn levels_nest_with_a_total_each() {
    let out = report!(
        "  crosstab at:0mm,0mm size:180mm,20mm source:{{ doc.rows }}
    row by:{{ row.city }} total:{{ 'Totale' }} | Città
    row by:{{ row.item }} total:{{ 'Tutto ' & row.city }} | Articolo
    column by:{{ row.year }}
    column by:{{ row.date | date('mm/yyyy') }} total:{{ row.year }}
    value of:{{ sum(row.amount) }}
",
        sales()
    );
    assert_eq!(
        cells(&out),
        [
            "||2025|||2026|",
            "Città|Articolo|11/2025|12/2025|2025|02/2026|2026",
            "Bari|A||10|10||",
            "|Tutto Bari||10|10||",
            "Roma|A||30|30||",
            "|B|50||50|10|10",
            "|Tutto Roma|50|30|80|10|10",
            "Totale||50|40|90|10|10",
        ]
    );
}

#[test]
fn several_values_stand_side_by_side() {
    let out = report!(
        "  crosstab at:0mm,0mm size:180mm,20mm source:{{ doc.rows }}
    row by:{{ row.city }} | Città
    column by:{{ row.year }}
    value of:{{ sum(row.amount) | money }} | Importo
    value of:{{ count() }} | Vendite
",
        sales()
    );
    assert_eq!(
        cells(&out),
        [
            "|2025||2026|",
            "Città|Importo|Vendite|Importo|Vendite",
            "Bari|10,00|1||",
            "Roma|80,00|2|10,00|1"
        ]
    );
}

#[test]
fn without_columns_it_is_a_summary() {
    let out = report!(
        "  crosstab at:0mm,0mm size:180mm,20mm source:{{ doc.rows }}
    row by:{{ row.city }} total:{{ 'Totale' }} | Città
    value of:{{ sum(row.amount) }} | Importo
    value of:{{ sum(row.amount) }} share:column | Quota
",
        sales()
    );
    assert_eq!(
        cells(&out),
        [
            "Città|Importo|Quota",
            "Bari|10|10,0%",
            "Roma|90|90,0%",
            "Totale|100|100,0%"
        ]
    );
}

#[test]
fn shares_are_of_a_row_a_column_or_all() {
    let with = |share: &str| {
        let value = "sum(row.amount) }}";
        CITIES.replace(value, &format!("sum(row.amount) | num }}}} share:{share}"))
    };
    let out = report!(&with("row"), sales());
    assert_eq!(cells(&out)[2], "Roma|89%|11%|100%");
    let out = report!(&with("column"), sales());
    assert_eq!(cells(&out)[2], "Roma|89%|100%|90%");
    let out = report!(&with("all"), sales());
    assert_eq!(cells(&out)[2], "Roma|80%|10%|90%");
}

#[test]
fn order_first_and_others() {
    let by = |rest: &str| CITIES.replace("row.city }}", &format!("row.city }}}} {rest}"));
    let first = |out: &Out| -> Vec<String> {
        let names = tables(out)[0].iter().map(|r| r.cells[0].clone());
        names.collect()
    };
    let out = report!(&by("desc"), sales());
    assert_eq!(first(&out), ["Città", "Roma", "Bari", "Totale"]);
    let out = report!(&by("unsorted"), sales());
    assert_eq!(first(&out), ["Città", "Roma", "Bari", "Totale"]);
    let out = report!(&by("order:{{ sum(row.amount) }}"), sales());
    assert_eq!(first(&out), ["Città", "Bari", "Roma", "Totale"]);

    // What is left out is out of the totals too, and `others:` keeps it.
    let top = "order:{{ sum(row.amount) }} desc first:1";
    let out = report!(&by(top), sales());
    assert_eq!(cells(&out)[1..], ["Roma|80|10|90", "Totale|80|10|90"]);
    let out = report!(&by(&format!("{top} others:{{{{ 'Altre' }}}}")), sales());
    let rest = ["Roma|80|10|90", "Altre|10||10", "Totale|90|10|100"];
    assert_eq!(cells(&out)[1..], rest);
}

#[test]
fn months_go_by_date_and_not_by_spelling() {
    let rows = |filter: &str, data: &Value| {
        let source = CITIES.replace("row.city", &format!("row.date | date('{filter}')"));
        let out = whole(&template(&source), data)?;
        let names = tables(&out)[0].iter().map(|r| r.cells[0].clone());
        Some(names.collect::<Vec<_>>()[1..].to_vec())
    };
    let Some(months) = rows("mm/yyyy", &sales()) else {
        return;
    };
    assert_eq!(months, ["11/2025", "12/2025", "02/2026", "Totale"]);
    // The same months of two years: there is no such order, so by name.
    let two = json!({ "rows": [
        { "year": 2025, "amount": 1, "date": "2025-03-01" },
        { "year": 2026, "amount": 1, "date": "2026-01-01" },
        { "year": 2025, "amount": 1, "date": "2025-01-01" },
    ] });
    assert_eq!(rows("mm", &two).unwrap(), ["01", "03", "Totale"]);
}

#[test]
fn it_grows_and_pushes_what_is_below() {
    let source = format!("{CITIES}  text at:0mm,20mm size:50mm,5mm style:td | dopo\n");
    let after = |n: usize| {
        let out = whole(&template(&source), &many(n))?;
        let last = out.pages[0].items.iter().rev().find_map(|p| match p {
            Prim::Frame { y, .. } => Some(*y),
            _ => None,
        });
        last
    };
    let Some(few) = after(1) else { return };
    // One city fits the 20 mm it was given.
    assert!((few - 30.0).abs() < 1e-6, "{few}");
    assert!(after(15).unwrap() > 60.0);
}

#[test]
fn a_long_one_goes_on_over_the_pages_under_its_header() {
    let source = format!(
        "  text at:0mm,0mm size:50mm,5mm style:td | prima\n{}  text at:0mm,30mm size:50mm,5mm style:td | dopo\n",
        CITIES.replace("at:0mm,0mm", "at:0mm,8mm")
    );
    let out = report!(&source, many(120));
    assert!(out.pages.len() >= 3, "{} pages", out.pages.len());
    // One table: the header is said once, though every page shows it.
    let rows = cells(&out);
    assert_eq!(rows.len(), 122);
    assert_eq!(rows[121], "Totale|120|120");
    let says = |page: usize, what: &str| {
        let mut found = 0;
        for item in &out.pages[page].items {
            if let Prim::Frame { target, .. } = item {
                found += usize::from(out.text_of(target).unwrap().contains(what));
            }
        }
        found
    };
    let last = out.pages.len() - 1;
    for page in 0..=last {
        assert_eq!(says(page, "2026 Tutti"), 1, "page {page}");
    }
    assert_eq!((says(0, "prima"), says(last, "prima")), (1, 0));
    assert_eq!((says(0, "dopo"), says(last, "dopo")), (0, 1));
    assert_eq!(messages(&out), Vec::<String>::new());
    for page in &out.pages {
        for item in &page.items {
            if let Prim::Frame { y, lines, .. } = item {
                let low = lines.iter().map(|l| y + l.y).fold(0.0, f64::max);
                assert!(low < 190.0, "text down to {low}");
            }
        }
    }
    assert!(to_pdf(&out).unwrap().starts_with(b"%PDF"));
}

#[test]
fn a_page_says_again_which_group_goes_on() {
    let mut data = many(60);
    for r in data["rows"].as_array_mut().unwrap() {
        r["area"] = json!("Sud");
    }
    let source = CITIES.replace(
        "    row by",
        "    row by:{{ row.area }} total:{{ 'Fine' }} | Area\n    row by",
    );
    let out = report!(&source, data);
    let rows = cells(&out);
    assert_eq!(
        rows.iter().filter(|r| r.starts_with("Sud|")).count(),
        out.pages.len()
    );
    // A total does not start a page alone.
    assert!(out.pages.len() > 1);
}

#[test]
fn one_that_fits_a_page_moves_there_whole() {
    let source = format!(
        "{HEAD}@band report-header h:120mm\n  text at:0mm,0mm size:50mm,5mm style:td | su\n\n@band report-footer h:20mm\n{CITIES}"
    );
    let Some(out) = whole(&source, &many(20)) else {
        return;
    };
    assert_eq!((out.pages.len(), cells(&out).len()), (2, 22));
    assert_eq!(out.pages[0].items.len(), 1);
}

#[test]
fn columns_that_do_not_fit_go_on_below() {
    let row = |i: i32| json!({ "city": "Roma", "year": 1000 + i, "amount": 1234567 });
    let data = json!({ "rows": (0..30).map(row).collect::<Vec<_>>() });
    let out = report!(CITIES, data);
    let all = tables(&out);
    assert!(all.len() > 1);
    let mut years = Vec::new();
    for t in &all {
        assert_eq!(t[0].cells[0], "Città");
        assert_eq!(t[1].cells[0], "Roma");
        years.extend(t[0].cells[1..].to_vec());
    }
    assert_eq!((years.len(), years[30].as_str()), (31, "Tutti"));
    for item in &out.pages[0].items {
        if let Prim::Frame { x, w, .. } = item {
            assert!(x + w <= 190.0 + 1e-6);
        }
    }
}

#[test]
fn it_can_fill_its_box_and_hold_a_least_width() {
    let width = |more: &str| {
        let source = CITIES.replace("source:", &format!("{more} source:"));
        let out = whole(&template(&source), &sales())?;
        out.pages[0].items.iter().find_map(|p| match p {
            Prim::Frame { w, .. } => Some(*w),
            _ => None,
        })
    };
    let Some(natural) = width("") else { return };
    assert!(natural < 80.0, "{natural}");
    assert!((width("stretch").unwrap() - 180.0).abs() < 1e-6);
    assert!(width("cell:30mm").unwrap() > 90.0);
}

#[test]
fn colours_and_lines_are_as_asked() {
    let count = |more: &str| {
        let source = CITIES.replace("source:", &format!("{more} source:"));
        let out = whole(&template(&source), &sales())?;
        let items = &out.pages[0].items;
        let lines = items.iter().filter(|p| matches!(p, Prim::Line { .. }));
        let fills = items.iter().filter(|p| matches!(p, Prim::Rect { .. }));
        Some((lines.count(), fills.count()))
    };
    let Some((rows, none)) = count("") else {
        return;
    };
    assert!(rows >= 3 && none == 0);
    assert_eq!(count("grid:none").unwrap().0, 0);
    assert!(count("grid:all").unwrap().0 > rows);
    assert_eq!(count("head-fill:#eeeeee total-fill:#dddddd").unwrap().1, 2);
}

#[test]
fn in_a_group_it_is_of_the_group() {
    let source = format!(
        "{HEAD}@data s\n  source: {{{{ doc.rows }}}}\n  group: c by:{{{{ row.city }}}}\n\n@band group-footer c h:20mm\n{}",
        CITIES.replace(" source:{{ doc.rows }}", "").replace("row.city", "row.item")
    );
    let Some(out) = whole(&source, &sales()) else {
        return;
    };
    let all = tables(&out);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].last().unwrap().cells.join("|"), "Totale|10|10");
    assert_eq!(all[1].last().unwrap().cells.join("|"), "Totale|80|10|90");
}

#[test]
fn nothing_to_show_and_too_much() {
    let out = report!(CITIES, json!({ "rows": [] }));
    assert!(tables(&out).is_empty() && messages(&out).is_empty());

    let row = |i: usize| json!({ "city": i, "year": i, "amount": 1 });
    let out = report!(
        CITIES,
        json!({ "rows": (0..400).map(row).collect::<Vec<_>>() })
    );
    assert!(tables(&out).is_empty());
    assert!(
        messages(&out)[0].contains("too many"),
        "{:?}",
        messages(&out)
    );
}

#[test]
fn mistakes_are_explained() {
    let head = "  crosstab at:0mm,0mm size:180mm,20mm\n";
    let row = "    row by:{{ row.a }}\n";
    let value = "    value of:{{ count() }}\n";
    assert!(error(&format!("{head}{value}")).contains("needs a `row`"));
    assert!(error(&format!("{head}{row}")).contains("needs a `value`"));
    assert!(error(&format!("{head}{}{value}", row.repeat(5))).contains("at most 4"));
    let column = row.replace("row by", "column by");
    assert!(error(&format!("{head}{row}{}{value}", column.repeat(4))).contains("at most 3"));
    assert!(error(&format!("{head}    row | A\n{value}")).contains("needs a `by:`"));
    assert!(error(&format!(
        "{head}{row}    column by:{{{{ row.b }}}} | B\n{value}"
    ))
    .contains("no name"));
    assert!(error(&format!("{head}    cell w:3mm\n{row}{value}")).contains("found `cell`"));
    let others = row.replace("}}", "}} others:{{ 'x' }}");
    assert!(error(&format!("{head}{others}{value}")).contains("`others:`"));
    let share = value.replace("}}", "}} share:half");
    assert!(error(&format!("{head}{row}{share}")).contains("unknown `share:`"));
    let running = value.replace("count()", "running(sum(row.a))");
    assert!(error(&format!("{head}{row}{running}")).contains("running"));
    assert!(error(&format!("{head}{row}{value}{head}{row}{value}")).contains("one `crosstab`"));
    let grid = head.replace('\n', " grid:some\n");
    assert!(error(&format!("{grid}{row}{value}")).contains("unknown `grid:`"));
    let style = head.replace('\n', " head:nope\n");
    assert!(error(&format!("{style}{row}{value}")).contains("unknown style `nope`"));
    let page = format!("{HEAD}@band page-header h:30mm\n{head}{row}{value}");
    assert!(error_in(&page).contains("page-header"));
}

#[test]
fn it_survives_a_round_trip() {
    let source = template(
        "  // Vendite
  crosstab at:0mm,0mm size:180mm,20mm source:{{ doc.rows }} cell:14mm stretch style:td head:td totals:td grid:all color:#112233 fill:#ffffff head-fill:#eeeeee total-fill:#dddddd when:{{ true }}
    // Per città
    row by:{{ row.city }} order:{{ sum(row.amount) }} desc first:{{ 3 }} others:{{ 'Altre' }} total:{{ 'Totale' }} | Città
    row by:{{ row.item }} unsorted | Articolo
    column by:{{ row.year }}
    value of:{{ sum(row.amount) | money }} share:row | Importo
",
    );
    let t = parse(&source).unwrap_or_else(|e| panic!("line {}: {}", e.line, e.message));
    let written = to_source(&t);
    let band = |s: &str| s[s.find("@band").unwrap()..].to_string();
    assert_eq!(band(&written), band(&source));
}

#[test]
fn html_and_pdf_say_the_same_and_twice_alike() {
    let out = report!(CITIES, sales());
    let html = to_html(&out).unwrap();
    assert!(html.contains("role=\"row\""));
    let again = report!(CITIES, sales());
    assert_eq!(html, to_html(&again).unwrap());
    assert_eq!(to_pdf(&out).unwrap(), to_pdf(&again).unwrap());
}
