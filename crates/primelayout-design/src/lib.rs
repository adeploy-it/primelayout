//! What the designer asks the engine.
//!
//! The designer is a web page with two homes: the studio and the desktop
//! app, where the engine answers over loopback HTTP, and a static site,
//! where it runs in the page as WebAssembly. Both hand the same JSON to
//! [`Engine::call`], so a report cannot come out differently in one of them.
//!
//! | op       | takes                              | answers                     |
//! |----------|------------------------------------|-----------------------------|
//! | `model`  | `template`                         | `model`                     |
//! | `source` | a report                           | `template`                  |
//! | `render` | a report, `data`, `page`           | pages, samples, problems    |
//! | `export` | a report, `data`, `format`         | the PDF or HTML file        |
//! | `place`  | a report, `band`                   | `model`, that band placed   |
//! | `try`    | a report, `data`, `band`, `expr`   | `value`                     |
//!
//! "A report" is either `model` or `template`. Wherever `data` goes, `params`
//! may go too: the values of the report's parameters, by name. `try` takes
//! `set` instead of `band` for an expression of a data set. With `report`, the
//! name of a subreport, `band` and `set` count its own, and the samples are
//! its. Every JSON answer
//! has `ok`; when it is false, `stage` and `error` say what went wrong, and
//! `band` and `item`, `set`, or `line`, say where.

pub mod model;

use std::collections::BTreeMap;

use primelayout_core::design::{At, Inside};
use primelayout_core::html::page_svg;
use primelayout_core::model::Template;
use primelayout_core::{design, params, Error, FontStore, Out};
use serde_json::{json, Value};

/// Pages drawn per preview. A report of thousands of pages is still
/// compiled whole (that is what decides `page.total`), but the page is sent
/// a window of it, not a gigabyte of SVG.
pub const PREVIEW_PAGES: usize = 10;

/// Groups listed per preview, for the same reason.
pub const PREVIEW_MARKS: usize = 2000;

pub enum Reply {
    Json(Value),
    File { mime: &'static str, bytes: Vec<u8> },
}

type Loader = Box<dyn Fn(&Template) -> primelayout_core::Result<FontStore> + Send>;

pub struct Engine {
    /// Where faces come from: the machine, or what the site ships.
    load: Loader,
    /// The faces of the last render, by id, for the page to draw with.
    fonts: BTreeMap<String, Vec<u8>>,
}

impl Engine {
    pub fn new(
        load: impl Fn(&Template) -> primelayout_core::Result<FontStore> + Send + 'static,
    ) -> Engine {
        Engine {
            load: Box::new(load),
            fonts: BTreeMap::new(),
        }
    }

    pub fn font(&self, id: &str) -> Option<&[u8]> {
        self.fonts.get(id).map(Vec::as_slice)
    }

    pub fn call(&mut self, op: &str, body: &Value) -> Reply {
        let done = match op {
            "model" => template_of(body).map(|t| json!({ "model": model::to_json(&t) })),
            "source" => {
                template_of(body).map(|t| json!({ "template": primelayout_core::to_source(&t) }))
            }
            "render" => self.render(body),
            "place" => self.place(body),
            "try" => try_expression(body),
            "export" => match self.export(body) {
                Ok(file) => return file,
                Err(v) => Err(v),
            },
            other => Err(failed("request", format!("unknown operation `{other}`"))),
        };
        Reply::Json(match done {
            Ok(mut v) => {
                v["ok"] = json!(true);
                v
            }
            Err(v) => v,
        })
    }

    fn build(&self, body: &Value) -> Result<(Template, Value, Out, FontStore), Value> {
        let t = template_of(body)?;
        let data = data_of(body)?;
        let given = params_of(&t, body)?;
        let fonts = (self.load)(&t).map_err(|e| at("fonts", e))?;
        let out = primelayout_core::compile_with(&t, &data, given, &fonts)
            .map_err(|e| at("layout", e))?;
        Ok((t, data, out, fonts))
    }

    fn render(&mut self, body: &Value) -> Result<Value, Value> {
        let (t, data, report, fonts) = self.build(body)?;
        let issues = primelayout_core::check(&report).map_err(|e| at("check", e))?;
        let issues: Vec<Value> = issues
            .into_iter()
            .map(|i| json!({ "page": i.page, "message": i.message }))
            .collect();

        let pages = report.pages.len();
        let page = body["page"].as_u64().unwrap_or(1) as usize;
        let first = page.clamp(1, pages.max(1));
        let last = first.saturating_add(PREVIEW_PAGES - 1).min(pages);
        let mut svgs = Vec::new();
        for i in first..=last {
            svgs.push(page_svg(&report, i - 1).map_err(|e| at("draw", e))?);
        }

        let marks = report.marks.iter().take(PREVIEW_MARKS);
        let marks: Vec<Value> = marks
            .map(|m| json!({ "level": m.level, "label": m.label, "page": m.page, "y": m.y }))
            .collect();

        let inside = inside_of(&t, &data, body)?;
        let samples = match &inside {
            Some(i) => {
                let data = i.data.as_ref().unwrap_or(&data);
                design::samples(&i.template, data, &i.given, &fonts)
            }
            None => design::samples(&t, &data, &body["params"], &fonts),
        };
        let samples = samples.map_err(|e| at("samples", e))?;
        let mut fonts = Vec::new();
        self.fonts.clear();
        for f in report.fonts {
            // `key` changes when the bytes do, which is when the page has to
            // fetch the face again.
            let key = f
                .bytes
                .iter()
                .step_by(97)
                .fold(f.bytes.len() as u64, |h, b| {
                    h.wrapping_mul(31).wrapping_add(u64::from(*b))
                });
            fonts.push(json!({ "id": f.id, "family": f.family, "style": f.style,
                               "key": format!("{key:x}") }));
            self.fonts.insert(f.id, f.bytes);
        }
        Ok(json!({
            "template": primelayout_core::to_source(&t),
            "pages": pages,
            "first": first,
            "svgs": svgs,
            "fonts": fonts,
            "issues": issues,
            "marks": marks,
            "samples": samples,
            "inside": inside.map(|i| json!({ "data": i.data, "params": i.given })),
        }))
    }

    fn export(&self, body: &Value) -> Result<Reply, Value> {
        let (_, _, report, _) = self.build(body)?;
        let html = body["format"] == json!("html");
        let (mime, bytes) = if html {
            let text = primelayout_core::to_html(&report);
            ("text/html; charset=utf-8", text.map(String::into_bytes))
        } else {
            ("application/pdf", primelayout_core::to_pdf(&report))
        };
        let bytes = bytes.map_err(|e| at("draw", e))?;
        Ok(Reply::File { mime, bytes })
    }

    fn place(&self, body: &Value) -> Result<Value, Value> {
        let mut t = template_of(body)?;
        let band = band_of(body).ok_or_else(|| failed("request", "which band?"))?;
        let fonts = (self.load)(&t).map_err(|e| at("fonts", e))?;
        let place = |t: &mut Template| design::place(t, band, &fonts).map_err(|e| at("layout", e));
        match inside_of(&t, &Value::Null, body)? {
            Some(mut i) => {
                place(&mut i.template)?;
                let own = t.reports.iter_mut().find(|r| body["report"] == r.name);
                own.into_iter()
                    .for_each(|r| r.bands.clone_from(&i.template.bands));
            }
            None => place(&mut t)?,
        }
        Ok(json!({ "model": model::to_json(&t) }))
    }
}

fn try_expression(body: &Value) -> Result<Value, Value> {
    let t = template_of(body)?;
    let data = data_of(body)?;
    let given = params_of(&t, body)?;
    let source = body["expr"].as_str().unwrap_or_default();
    let place = match (index(body, "set"), band_of(body)) {
        (Some(i), _) => At::Set(i),
        (None, Some(i)) => At::Band(i),
        (None, None) => At::Report,
    };
    let value = match inside_of(&t, &data, body)? {
        Some(i) => {
            let data = i.data.as_ref().unwrap_or(&data);
            design::probe(&i.template, data, &i.given, place, source)
        }
        None => design::probe(&t, &data, given, place, source),
    };
    let value = value.map_err(|e| at("expr", e))?;
    Ok(json!({ "value": value }))
}

/// The subreport being worked on, if it is not the report itself.
fn inside_of(t: &Template, data: &Value, body: &Value) -> Result<Option<Inside>, Value> {
    let Some(name) = body["report"].as_str() else {
        return Ok(None);
    };
    let inside = design::inside(t, data, &body["params"], name);
    inside.map(Some).map_err(|e| at("samples", e))
}

fn band_of(body: &Value) -> Option<usize> {
    index(body, "band")
}

fn index(body: &Value, key: &str) -> Option<usize> {
    body[key].as_u64().and_then(|b| usize::try_from(b).ok())
}

/// The parameters given, after checking that they fit: a wrong one is for
/// whoever fills them in, not for whoever designs the report.
fn params_of<'a>(t: &Template, body: &'a Value) -> Result<&'a Value, Value> {
    let given = &body["params"];
    params::resolve(t, given).map_err(|e| at("params", e))?;
    Ok(given)
}

fn template_of(body: &Value) -> Result<Template, Value> {
    if let Some(text) = body["template"].as_str() {
        return primelayout_core::parse(text).map_err(|e| at("template", e));
    }
    model::from_json(&body["model"]).map_err(|p| {
        let mut v = failed("model", p.message);
        v["band"] = json!(p.band);
        v["item"] = json!(p.item);
        v["set"] = json!(p.set);
        v["report"] = json!(p.report);
        v
    })
}

/// The data arrives as text, because text is what a person edits and what
/// an error can point into.
fn data_of(body: &Value) -> Result<Value, Value> {
    let text = body["data"].as_str().unwrap_or("{}");
    serde_json::from_str(text).map_err(|e| {
        let mut v = failed("data", e.to_string());
        v["line"] = json!(e.line());
        v
    })
}

fn at(stage: &str, e: Error) -> Value {
    let mut v = failed(stage, e.message);
    v["line"] = json!(e.line);
    v
}

fn failed(stage: &str, message: impl Into<String>) -> Value {
    json!({ "ok": false, "stage": stage, "error": message.into() })
}
