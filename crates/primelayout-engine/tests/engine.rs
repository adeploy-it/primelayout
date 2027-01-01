//! The bytes every language sends and gets back.
#![allow(unsafe_code)]

use std::io::Write;
use std::process::{Command, Stdio};

use primelayout_engine::{answer, primelayout_call, primelayout_free};
use serde_json::{json, Value};

const TEMPLATE: &str = include_str!("../../../examples/first.plyt");

fn message(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        out.extend_from_slice(&(part.len() as u32).to_le_bytes());
        out.extend_from_slice(part);
    }
    out
}

fn request(format: &str) -> Vec<u8> {
    let lines = json!([{ "desc": "Perché no", "qty": 2, "amount": 80 }]);
    let data = json!({ "number": "7/2026", "lines": lines });
    let request = json!({ "template": TEMPLATE, "data": data, "format": format });
    message(&[request.to_string().as_bytes()])
}

fn refusal(message: &[u8]) -> Value {
    let answer = answer(message);
    assert_eq!(answer[0], b'E');
    serde_json::from_slice::<Value>(&answer[1..]).unwrap()["error"].take()
}

#[test]
fn a_report_comes_back_as_what_it_is() {
    assert!(answer(&request("pdf")).starts_with(b"P%PDF"));
    let html = answer(&request("html"));
    assert!(html.starts_with(b"H<!"), "{:?}", &html[..20]);
}

#[test]
fn a_broken_message_is_an_error() {
    for broken in [&b""[..], b"ab", b"\x09\0\0\0{}"] {
        assert_eq!(refusal(broken)["stage"], "request");
    }
    let wrong = message(&[br#"{"template":"nonsense"}"#]);
    assert_eq!(refusal(&wrong)["stage"], "template");
}

#[test]
fn the_library_and_the_program_answer_alike() {
    let message = request("pdf");
    let expected = answer(&message);

    let mut len = 0;
    // SAFETY: a whole message, room for the length, one answer given back once.
    unsafe {
        let bytes = primelayout_call(message.as_ptr(), message.len(), &raw mut len);
        assert!(std::slice::from_raw_parts(bytes, len) == expected);
        primelayout_free(bytes, len);
    }

    let mut program = Command::new(env!("CARGO_BIN_EXE_primelayout-render"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    program.stdin.take().unwrap().write_all(&message).unwrap();
    assert!(program.wait_with_output().unwrap().stdout == expected);
}
