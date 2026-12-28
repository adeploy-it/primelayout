//! From the text of a request to a report. This runs in the worker.

use primelayout_core::model::Template;
use primelayout_core::{Error, FontStore};
use serde_json::{json, Value};

const KEYS: [&str; 5] = ["template", "data", "params", "format", "strict"];

/// The one family there is, whatever a template asks for, as on the web
/// site: a server's own fonts, and its files, are not for strangers.
const FAMILY: &str = "Inter";

macro_rules! face {
    ($name:literal) => {
        include_bytes!(concat!("../../../ui/site/fonts/Inter-", $name, ".otf"))
    };
}

pub enum Made {
    Pdf(Vec<u8>),
    Html(Vec<u8>),
}

pub enum Refused {
    /// The request itself is wrong.
    Request(Value),
    /// The request is fine; the template, the data or the two together not.
    Report(Value),
}

/// What every error looks like. `line` is the template's, 0 for none.
pub fn error(stage: &str, message: impl Into<String>, line: usize) -> Value {
    let mut e = json!({ "stage": stage, "message": message.into() });
    if line > 0 {
        e["line"] = json!(line);
    }
    json!({ "error": e })
}

pub fn make(request: &[u8]) -> Result<Made, Refused> {
    let bad = |message: String| Refused::Request(error("request", message, 0));
    let request: Value =
        serde_json::from_slice(request).map_err(|e| bad(format!("this is not JSON: {e}")))?;
    let keys = request
        .as_object()
        .ok_or_else(|| bad("the request must be a JSON object".into()))?;
    if let Some(key) = keys.keys().find(|k| !KEYS.contains(&k.as_str())) {
        return Err(bad(format!("there is no `{key}` in a request")));
    }
    let source = request["template"]
        .as_str()
        .ok_or_else(|| bad("`template` must be there, the template as a text".into()))?;
    let html = match &request["format"] {
        Value::Null => false,
        v if v == "pdf" => false,
        v if v == "html" => true,
        _ => return Err(bad("`format` is \"pdf\" or \"html\"".into())),
    };
    let strict = match &request["strict"] {
        Value::Null => false,
        Value::Bool(b) => *b,
        _ => return Err(bad("`strict` is true or false".into())),
    };
    let none = json!({});
    let data = keys.get("data").unwrap_or(&none);
    let params = &request["params"];

    let t = primelayout_core::parse(source).map_err(at("template"))?;
    primelayout_core::params::resolve(&t, params).map_err(at("params"))?;
    let report =
        primelayout_core::compile_with(&t, data, params, &faces(&t)).map_err(at("layout"))?;
    if strict {
        let issues = primelayout_core::check(&report).map_err(at("check"))?;
        if !issues.is_empty() {
            let mut e = error("check", "the finished report has problems", 0);
            let issues = issues
                .iter()
                .map(|i| json!({ "page": i.page, "message": i.message }));
            e["error"]["issues"] = issues.collect();
            return Err(Refused::Report(e));
        }
    }
    if html {
        let page = primelayout_core::to_html(&report).map_err(at("draw"))?;
        Ok(Made::Html(page.into_bytes()))
    } else {
        let pdf = primelayout_core::to_pdf(&report).map_err(at("draw"))?;
        Ok(Made::Pdf(pdf))
    }
}

fn at(stage: &'static str) -> impl Fn(Error) -> Refused {
    move |e| Refused::Report(error(stage, e.message, e.line))
}

fn faces(t: &Template) -> FontStore {
    let mut store = FontStore::new();
    for f in &t.fonts {
        let bytes: &[u8] = match f.style.as_str() {
            "bold" => face!("Bold"),
            "italic" => face!("Italic"),
            "bold-italic" => face!("BoldItalic"),
            _ => face!("Regular"),
        };
        store.insert(&f.id, bytes.to_vec(), FAMILY);
    }
    store
}
