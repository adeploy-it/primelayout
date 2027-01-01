//! Which face a template is set in.

use primelayout_render::{make, Made, Refused};
use serde_json::{json, Value};

const REGULAR: &[u8] = include_bytes!("../../../ui/site/fonts/Inter-Regular.otf");
const BOLD: &[u8] = include_bytes!("../../../ui/site/fonts/Inter-Bold.otf");

fn template(family: &str, style: &str) -> String {
    let first = include_str!("../../../examples/first.plyt");
    let (before, rest) = first.split_once("@font body\n").unwrap();
    let (_, after) = rest.split_once("\n\n").unwrap();
    format!("{before}@font body\n  family: {family}\n  style: {style}\n\n{after}")
}

fn html(template: &str, fonts: &[&[u8]]) -> Result<String, Value> {
    let request = json!({ "template": template, "format": "html" }).to_string();
    match make(request.as_bytes(), fonts) {
        Ok(Made::Html(page)) => Ok(String::from_utf8(page).unwrap()),
        Ok(Made::Pdf(_)) => panic!("asked for HTML"),
        Err(Refused::Request(e) | Refused::Report(e)) => Err(e["error"].clone()),
    }
}

#[test]
fn a_family_nobody_gave_is_inter() {
    let asked = html(&template("Nowhere", "regular"), &[]).unwrap();
    assert!(asked == html(&template("Inter", "regular"), &[REGULAR]).unwrap());
}

/// The same face under another name, as long as the first.
fn renamed(font: &[u8]) -> Vec<u8> {
    let wide = |name: &str| -> Vec<u8> { name.bytes().flat_map(|b| [0, b]).collect() };
    let (from, to) = (wide("Inter"), wide("Other"));
    let mut font = font.to_vec();
    for at in 0..font.len() - from.len() {
        if font[at..].starts_with(&from) {
            font[at..at + to.len()].copy_from_slice(&to);
        }
    }
    font
}

#[test]
fn a_family_that_was_given_is_used() {
    let bold = template("Missing, Other", "bold");
    let other = html(&bold, &[REGULAR, &renamed(BOLD)]).unwrap();
    assert!(other != html(&bold, &[]).unwrap());
}

#[test]
fn half_a_family_is_an_error() {
    let error = html(&template("Other", "bold"), &[&renamed(REGULAR)]).unwrap_err();
    assert_eq!(error["stage"], "fonts");
    assert_eq!(
        error["message"],
        "font `body`: `Other` was given, but not in style `bold`"
    );
}

#[test]
fn what_is_not_a_font_is_an_error() {
    let error = html(&template("Inter", "regular"), &[REGULAR, b"text"]).unwrap_err();
    assert_eq!(error["message"], "font 2 of those given is not a font file");
}
