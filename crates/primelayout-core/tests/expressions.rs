//! Arithmetic, comparisons and conditions (SPEC §5.5 to §5.8).

use primelayout_core::expr::{self, PageVars, Scope};
use primelayout_core::format::Locale;
use serde_json::{json, Value};

fn try_eval(src: &str) -> Result<String, String> {
    let row = json!({
        "qty": 3, "price": 12.5, "text_price": "12.50", "zero": 0,
        "name": "Rossi", "empty": "", "code": "007", "paid": true,
        "date": "2026-03-01", "unit-price": 4, "Codice cliente": "C1",
        "nan": "NaN", "vat": 1.005
    });
    let rows = [json!({ "a": 10, "b": 2 }), json!({ "a": 5, "b": 4 })];
    let doc = Value::Null;
    let scope = Scope {
        row: Some(&row),
        rows: &rows,
        page: PageVars {
            number: 1,
            total: 2,
        },
        locale: Locale::It,
        ..Scope::new(&doc)
    };
    let e = expr::parse(src, 7).map_err(|e| e.message)?;
    expr::eval_to_string(&e, &scope, 7).map_err(|e| {
        assert_eq!(e.line, 7, "an error names its line");
        e.message
    })
}

fn eval(src: &str) -> String {
    try_eval(src).unwrap_or_else(|e| panic!("{src}: {e}"))
}

#[track_caller]
fn all(cases: &[(&str, &str)]) {
    for (src, want) in cases {
        assert_eq!(eval(src), *want, "{src}");
    }
}

#[test]
fn arithmetic_follows_the_usual_precedence() {
    all(&[
        ("1 + 2 * 3", "7"),
        ("(1 + 2) * 3", "9"),
        ("10 - 4 - 3", "3"),
        ("12 / 4 / 3", "1"),
        ("3-5", "-2"),
        ("-row.qty * 2", "-6"),
        ("- -5", "5"),
        ("row.qty * row.price | money", "37,50"),
        ("(row.qty * row.price | num(1)) & ' EUR'", "37,5 EUR"),
        ("sum(row.a * row.b)", "40"),
        ("sum(row.a) / count()", "7,5"),
    ]);
}

#[test]
fn numbers_that_arrive_as_text_still_compute() {
    all(&[
        ("row.text_price * 2", "25"),
        ("row.text_price = 12.5", "true"),
        ("row.text_price > 9", "true"),
    ]);
}

/// A hole stays a hole: a missing amount is not a zero.
#[test]
fn a_missing_value_makes_the_result_missing() {
    all(&[
        ("row.missing + 1", ""),
        ("row.empty * 2", ""),
        ("(row.missing | default(0)) + 1", "1"),
        ("row.qty / row.zero", ""),
    ]);
}

#[test]
fn arithmetic_on_words_is_an_error() {
    let e = try_eval("row.name * 2").unwrap_err();
    assert!(e.contains("Rossi"), "{e}");
    assert!(try_eval("row.nan + 1").is_err(), "`NaN` is a word");
}

#[test]
fn comparisons() {
    all(&[
        ("row.qty = 3", "true"),
        ("row.qty == 3", "true"),
        ("row.qty != 3", "false"),
        ("row.qty <> 3", "false"),
        ("row.qty >= 3", "true"),
        ("row.qty < 3", "false"),
        ("0.1 + 0.2 = 0.3", "true"),
        ("0.1 + 0.2 > 0.3", "false"),
        // The slack that forgives binary fractions must not reach a cent on
        // a large amount, nor the last digit of a barcode.
        ("10000000.01 = 10000000", "false"),
        ("8001234567890 = 8001234567891", "false"),
        ("row.name = 'Rossi'", "true"),
        ("row.name = 3", "false"),
        ("row.date < '2026-12-31'", "true"),
        // Codes are text: a leading zero is part of them.
        ("row.code = '7'", "false"),
        // A missing value and an empty one are the same gap.
        ("row.missing = ''", "true"),
        ("row.missing = null", "true"),
        ("row.missing = 0", "false"),
        ("row.missing < 1", "false"),
    ]);
    assert!(try_eval("1 < 2 < 3").is_err());
}

#[test]
fn conditions() {
    all(&[
        ("true and false", "false"),
        ("true or false and false", "true"),
        ("not row.qty = 4", "true"),
        ("not row.missing", "true"),
        ("row.name and row.qty", "true"),
        ("row.zero or row.empty", "false"),
        ("if(row.paid, 'Pagata', 'Da pagare')", "Pagata"),
        ("if(row.qty > 5, 'molti', 'pochi') | upper", "POCHI"),
    ]);
    assert!(try_eval("if(true, 1)").is_err());
}

/// The branch not taken is not evaluated, so a guard can guard.
#[test]
fn only_what_is_needed_is_evaluated() {
    all(&[
        ("if(true, 1, row.name * 2)", "1"),
        ("false and row.name * 2 > 1", "false"),
        ("true or row.name * 2 > 1", "true"),
    ]);
}

#[test]
fn functions() {
    all(&[
        ("round(2.345, 2)", "2,35"),
        ("round(row.vat, 2)", "1,01"),
        ("round(-2.5)", "-3"),
        ("round(1234, -2)", "1200"),
        ("round(row.missing, 2)", ""),
        ("abs(0 - 4)", "4"),
    ]);
    let e = try_eval("nope(1)").unwrap_err();
    assert!(e.contains("round") && e.contains("sum"), "{e}");
}

#[test]
fn ampersand_joins_text() {
    all(&[
        ("row.name & ' ' & row.qty", "Rossi 3"),
        ("'x' & row.missing", "x"),
        ("'n. ' & 1 + 1", "n. 2"),
    ]);
}

#[test]
fn a_key_that_is_not_a_plain_name_goes_in_brackets() {
    all(&[("row['Codice cliente']", "C1"), ("row.unit-price * 2", "8")]);
    // Read as one key named `qty-row`, this would silently print nothing.
    let e = try_eval("row.price-row.qty").unwrap_err();
    assert!(e.contains("space"), "{e}");
}

/// What is written back parses to the same expression.
#[test]
fn expressions_survive_being_written_back() {
    for (src, want) in [
        ("1+2*3", "1 + 2 * 3"),
        ("(1+2)*3", "(1 + 2) * 3"),
        ("1-(2-3)", "1 - (2 - 3)"),
        ("(1-2)-3", "1 - 2 - 3"),
        ("a", ""),
        (
            "row.a==1 and not(row.b<>2 or true)",
            "row.a = 1 and not (row.b != 2 or true)",
        ),
        ("(row.a|num)&'x'", "(row.a | num) & 'x'"),
        (
            "if(row.a>1,null,-row.b)|money(2)",
            "if(row.a > 1, null, -row.b) | money(2)",
        ),
        ("-(row.a+1)", "-(row.a + 1)"),
        ("(not row.a)=true", "(not row.a) = true"),
        ("row['Codice cliente'].x", "row['Codice cliente'].x"),
        ("row['ok']", "row.ok"),
        ("row['a-row'].x", "row['a-row'].x"),
    ] {
        let Ok(e) = expr::parse(src, 1) else {
            assert_eq!(want, "", "{src} should parse");
            continue;
        };
        assert_eq!(e.to_string(), want);
        assert_eq!(expr::parse(want, 1).unwrap(), e, "{src}");
    }
}

/// Templates are untrusted: a hostile expression is refused, not a stack
/// overflow.
#[test]
fn hostile_nesting_is_refused() {
    for src in [
        "(".repeat(4000),
        "-".repeat(4000) + "1",
        "not ".repeat(1000) + "true",
        "abs(".repeat(1000) + "1" + &")".repeat(1000),
        "1".to_string() + &"+1".repeat(2000),
    ] {
        assert!(expr::parse(&src, 1).is_err(), "{}…", &src[..12]);
    }
    let fine = "1".to_string() + &" + 1".repeat(200);
    assert_eq!(eval(&fine), "201");
}

#[test]
fn amounts_print_the_half_away_from_zero() {
    all(&[
        ("2.675 | money", "2,68"),
        ("1.005 | money", "1,01"),
        ("-2.675 | money", "-2,68"),
        ("0.5 | num", "1"),
        ("2.5 | money(0)", "3"),
        ("1.45 | num(1)", "1,5"),
        ("2.674 | money", "2,67"),
        ("0.1 + 0.2 | money", "0,30"),
        // What rounds to nothing has no sign.
        ("-0.001 | money", "0,00"),
    ]);
}

#[test]
fn large_amounts_keep_their_cents() {
    all(&[
        ("123456789012.34 | money", "123.456.789.012,34"),
        ("123456789012.34 * 1 | money", "123.456.789.012,34"),
        ("round(123456789012.34, 2) | money", "123.456.789.012,34"),
        ("4567890123.454 | money", "4.567.890.123,45"),
        ("round(4567890123.454, 2) | money", "4.567.890.123,45"),
    ]);
}
