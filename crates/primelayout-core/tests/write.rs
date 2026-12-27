//! Writing a template back out — the half of the round trip a designer needs.
//!
//! The property that matters is a fixed point: whatever `to_source` writes
//! must parse to the model it was given, so that editing a template through
//! a model and saving it is not slowly destructive. Comparing models directly
//! is no good — every node carries the line it came from, and those move —
//! so the test compares the *canonical text*, which is the same statement:
//! if the second pass writes the same bytes, the model survived the first.

use primelayout_core::{parse, to_source};

/// Nothing exotic: the shape the examples are written in.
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

/// Parse, write, parse, write: the second text must equal the first.
fn fixed_point(src: &str) -> String {
    let once = to_source(&parse(src).expect("first parse"));
    let twice = to_source(&parse(&once).expect("reparse of written source"));
    assert_eq!(once, twice, "writing is not a fixed point");
    once
}

#[test]
fn canonical_form_is_exact() {
    assert_eq!(
        fixed_point(TEMPLATE),
        "\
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
"
    );
}

#[test]
fn the_bundled_example_survives() {
    fixed_point(include_str!("../../../examples/invoice.plyt"));
    fixed_point(include_str!("../../../examples/invoice-free.plyt"));
}

/// Two spellings of one template converge. This is the whole reason the
/// writer is canonical rather than faithful: a designer and a text editor
/// working on the same file must not fight over its formatting.
#[test]
fn spellings_converge() {
    let terse = "\
#primelayout 0.1

@font body

@style td
  font: body

@page
  size: A4
  margin: 20mm

@band detail
  rule
  space 4mm
";
    // The same thing said the long way: every default written out, the
    // margin given four times, the rule's hairline spelled in millimetres.
    let verbose = "\
#primelayout 0.1

@font body
  family: body
  style: regular

@style td
  font: body
  size: 10pt
  color: #000000
  leading: 1.25
  align: left
  role: p

@page
  size: A4
  margin: 20mm 20mm 20mm 20mm

@band detail
  rule stroke:0.4pt color:#bbbbbb
  space 4mm
";
    assert_eq!(fixed_point(terse), fixed_point(verbose));
}

/// `length` stores `pt` as millimetres, so a `2pt` space has no short
/// spelling on the way back. It still has to mean the same number.
#[test]
fn points_converted_to_millimetres_survive() {
    let src = "\
#primelayout 0.1

@font body

@style td
  font: body

@page
  size: A4
  margin: 20mm

@band detail
  space 2pt
  rule stroke:1.5pt color:#336699
";
    let out = fixed_point(src);
    assert!(out.contains("  rule stroke:1.5pt color:#336699\n"), "{out}");
    // Whatever it writes, it is not the millimetre value rounded to nothing.
    let space = out
        .lines()
        .find(|l| l.starts_with("  space"))
        .expect("a space line");
    assert_ne!(space, "  space 0mm");
    assert_ne!(space, "  space 1mm");
}

/// Explicit page sizes keep their two lengths; keyword sizes keep the word.
#[test]
fn page_size_keeps_how_it_was_said() {
    let with = |size: &str| {
        format!(
            "\
#primelayout 0.1

@font body

@style td
  font: body

@page
  size: {size}
  margin: 10mm 20mm 10mm 20mm

@band detail
  space 1mm
"
        )
    };
    assert!(fixed_point(&with("A5")).contains("  size: A5\n"));
    assert!(fixed_point(&with("100mm 150mm")).contains("  size: 100mm 150mm\n"));
    assert!(fixed_point(&with("A5")).contains("  margin: 10mm 20mm 10mm 20mm\n"));
}

/// Expressions are the part with the most syntax to lose: roots, indexes,
/// aggregates, filters with and without arguments, and quotes inside quotes.
#[test]
fn expressions_come_back_whole() {
    let src = "\
#primelayout 0.1

@font body

@style td
  font: body

@page
  size: A4
  margin: 20mm

@band detail source:{{ doc.lines[0].items }}
  text style:td | {{ doc.a.b[2] }} {{ page.number }}/{{ page.total }}
  text style:td | {{ sum(row.amount) | money }} — {{ count() }}
  text style:td | {{ row.note | default('it\\'s empty') | upper }}
  text style:td | {{ row.qty | num(0) }} and {{ 1.5 }}

@band report-footer over:{{ doc.lines }}
  text style:td | {{ avg(row.amount) }}
";
    let out = fixed_point(src);
    for want in [
        "{{ doc.a.b[2] }} {{ page.number }}/{{ page.total }}",
        "{{ sum(row.amount) | money }} — {{ count() }}",
        "{{ row.note | default('it\\'s empty') | upper }}",
        "{{ row.qty | num(0) }} and {{ 1.5 }}",
        "@band detail source:{{ doc.lines[0].items }}",
        "@band report-footer over:{{ doc.lines }}",
    ] {
        assert!(out.contains(want), "missing `{want}` in:\n{out}");
    }
}

/// `over:` defaults to `source:`. A band that says both because they differ
/// keeps both; a band where they agree says it once.
#[test]
fn over_is_written_only_when_it_differs() {
    let src = "\
#primelayout 0.1

@font body

@style td
  font: body

@page
  size: A4
  margin: 20mm

@band detail source:{{ doc.lines }} over:{{ doc.lines }}
  space 1mm
";
    let out = fixed_point(src);
    assert!(
        out.contains("@band detail source:{{ doc.lines }}\n"),
        "{out}"
    );
    assert!(!out.contains("over:"), "{out}");
}

/// A font whose family is its own id says it once, and a pinned file is not
/// a default anyone can guess — it has to be written.
#[test]
fn font_declarations_stay_minimal() {
    let src = "\
#primelayout 0.1

@font Inter
  family: Inter

@font mono
  family: Courier New
  style: bold
  file: fonts/Courier.ttf

@style td
  font: Inter

@page
  size: A4
  margin: 20mm

@band detail
  space 1mm
";
    let out = fixed_point(src);
    assert!(out.contains("@font Inter\n\n@font mono\n"), "{out}");
    assert!(
        out.contains("  style: bold\n  file: fonts/Courier.ttf\n"),
        "{out}"
    );
}

/// Styles are held in a map, so they come out sorted whatever order they
/// were written in. Two orderings of the same set are the same template.
#[test]
fn styles_sort() {
    let order = |first: &str, second: &str| {
        format!(
            "\
#primelayout 0.1

@font body

@style {first}
  font: body

@style {second}
  font: body

@page
  size: A4
  margin: 20mm

@band detail
  text style:alpha | x
"
        )
    };
    let out = fixed_point(&order("zeta", "alpha"));
    assert_eq!(out, fixed_point(&order("alpha", "zeta")));
    assert!(
        out.find("@style alpha").unwrap() < out.find("@style zeta").unwrap(),
        "{out}"
    );
}

/// Every place a comment can stand, and where it comes back.
///
/// The block above `@font` grows by one: the comment that sat between two of
/// its keys has no node of its own and joins the section's own block. Every
/// other comment comes back exactly where it was.
#[test]
fn comments_survive() {
    let src = "\
// above the magic line
#primelayout 0.1

// about the whole report
@meta
  title: X

// which faces
@font body
  family: Inter
  // a note between two keys
  style: bold

// how text looks
@style td
  font: body

// the sheet
@page
  size: A4
  margin: 20mm

// the repeating part
@band detail source:{{ doc.lines }}
  // a divider
  rule
  row
    // the only column
    cell w:40mm | {{ row.desc }}

// nothing follows this
";
    assert_eq!(
        fixed_point(src),
        "\
// above the magic line
#primelayout 0.1

// about the whole report
@meta
  title: X

// which faces
// a note between two keys
@font body
  family: Inter
  style: bold

// how text looks
@style td
  font: body

// the sheet
@page
  size: A4
  margin: 20mm

// the repeating part
@band detail source:{{ doc.lines }}
  // a divider
  rule
  row
    // the only column
    cell w:40mm | {{ row.desc }}

// nothing follows this
"
    );
}

/// The point of hanging comments off nodes rather than off line numbers: an
/// editor that moves a band moves what was written about it. Nothing else in
/// the round trip would notice the difference, so it is worth a test of its
/// own.
#[test]
fn comments_move_with_the_node_they_belong_to() {
    let mut t = parse(
        "\
#primelayout 0.1

@font body

@style td
  font: body

@page
  size: A4
  margin: 20mm

// about the heading
@band report-header
  space 1mm

// about the rows
@band detail
  space 2mm
",
    )
    .expect("parse");

    t.bands.swap(0, 1);
    let out = to_source(&t);
    let detail = out.find("@band detail").expect("detail band");
    let header = out.find("@band report-header").expect("header band");
    assert!(detail < header, "the swap did not take:\n{out}");
    assert!(
        out.find("// about the rows").unwrap() < detail,
        "the comment did not follow its band:\n{out}"
    );
    assert!(
        out.find("// about the heading").unwrap() < header,
        "the comment did not follow its band:\n{out}"
    );
}

/// A comment above nothing at all still has to land somewhere. An `@meta`
/// with no keys is normally not written; one with something written above it
/// is, because dropping the section would drop the comment too.
#[test]
fn a_comment_keeps_an_empty_section_alive() {
    let src = "\
#primelayout 0.1

// this section is empty on purpose
@meta

@font body

@style td
  font: body

@page
  size: A4
  margin: 20mm

@band detail
  space 1mm
";
    let out = fixed_point(src);
    assert!(
        out.contains("// this section is empty on purpose\n@meta\n"),
        "{out}"
    );
}

/// An item with nothing to draw writes no `|`, because the parser only looks
/// for one when there is something on the right of it.
#[test]
fn empty_content_writes_no_bar() {
    let src = "\
#primelayout 0.1

@font body

@style td
  font: body

@page
  size: A4
  margin: 20mm

@band detail
  text style:td
  row
    cell w:40mm
";
    let out = fixed_point(src);
    assert!(out.contains("  text style:td\n"), "{out}");
    assert!(out.contains("    cell w:40mm\n"), "{out}");
}
