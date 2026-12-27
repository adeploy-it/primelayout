//! The layout engine: template plus data in, a finished report out.
//!
//! The invariant the whole pipeline exists for lives in this file: nothing
//! here can draw text it has not already written into the content layer.
//! Every path that emits a frame goes through [`Pass::emit`], which appends
//! the element first and then references character ranges of it. "What the
//! page shows and what the document says cannot drift apart" is therefore
//! not a rule this code follows — it is the only thing it can express. It is
//! what lets the PDF carry a faithful structure tree.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use serde_json::{Map, Value};

use crate::barcode::{self, Symbol};
use crate::chart;
use crate::crosstab::{self, Cursor, Piece, Table};
use crate::error::{Error, Result};
use crate::expr::{self, Expr, PageVars, Scope, Totals};
use crate::format::Locale;
use crate::measure::{Faces, FontStore, Metrics, Span};
use crate::model::*;
use crate::out::*;
use crate::params;
use crate::picture::Album;
use crate::sets::{self, Node, Sets};

/// Layout passes allowed while `page.total` settles (SPEC §7.6).
const MAX_PASSES: usize = 3;
/// Hard caps, so a template over hostile data fails instead of swallowing
/// the machine (SPEC §9).
const MAX_PAGES: usize = 65_536;
const MAX_INSTANCES: usize = 1_000_000;
/// Subreports kept ready: more than a band has side by side is no use.
const READY: usize = 8;
/// Millimetre slop when asking "does this still fit": floating-point
/// arithmetic must not push an item onto a new page for a rounding error.
const EPS: Mm = 1e-6;

/// Narrower than this, a scanner no longer tells the modules of a printed
/// code apart: bars, and the squares of a QR code.
const THIN_BAR: Mm = 0.17;
const THIN_SQUARE: Mm = 0.25;

/// What stands in for the key of a group that has none.
const NO_KEY: &str = "—";

/// Lay out a report that asks for nothing, or takes every default.
pub fn compile(t: &Template, data: &Value, fonts: &FontStore) -> Result<Out> {
    compile_with(t, data, &Value::Null, fonts)
}

/// Lay out a report. `given` holds the values of its parameters by name.
pub fn compile_with(t: &Template, data: &Value, given: &Value, fonts: &FontStore) -> Result<Out> {
    let faces = fonts.faces()?;
    let input = Input::new(t, data, given)?;
    let base = input.scope(data);

    // Every band's row set is resolved once, before anything is placed: a
    // total must be the same number whether it lands on page 1 or 9.
    let rows = rows_of(t, &base)?;
    let flow = flow_of(t);

    // `page.total` is a value layout produces and text consumes, so the
    // report is laid out until the page count stops changing (SPEC §7.6).
    let album = Album::default();
    let inner = inner_of(t);
    let mut total = 1;
    let mut last: Option<Out> = None;
    // What each page got to: its footer is drawn when the page opens, and
    // knows it from the pass before.
    let carries = carries(t);
    let mut closing: Vec<Vec<&Value>> = Vec::new();
    for _ in 0..MAX_PASSES {
        let totals = Totals::default();
        let base = Scope {
            page: PageVars { number: 1, total },
            totals: Some(&totals),
            ..base
        };
        let mut pass = Pass::new(t, &faces, base, &rows, &input.sets, &album, &inner);
        pass.expected = &closing;
        let (out, closed) = pass.run(&flow)?;
        let pages = out.pages.len().max(1);
        let settled = pages == total && (!carries || same_rows(&closing, &closed));
        total = pages;
        closing = closed;
        last = Some(out);
        if settled {
            break;
        }
    }

    let mut out = last.unwrap_or_default();
    let page = PageVars { number: 1, total };
    out.meta = meta_of(t, &Scope { page, ..base })?;
    out.fonts = fonts_of(t, fonts)?;
    out.pictures = album.into_kept();
    Ok(out)
}

/// Whether the page footer says how far the report has got.
fn carries(t: &Template) -> bool {
    let mut found = false;
    let footers = t.bands.iter().filter(|b| b.kind == BandKind::PageFooter);
    for b in footers {
        b.each_expr(&mut |_, e| found |= e.is_running());
    }
    found
}

fn same_rows(a: &[Vec<&Value>], b: &[Vec<&Value>]) -> bool {
    let same = |a: &Vec<&Value>, b: &Vec<&Value>| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| std::ptr::eq(*a, *b))
    };
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
}

/// What a report is made from, besides the document itself, once worked out.
pub(crate) struct Input {
    pub params: Value,
    pub locale: Locale,
    pub sets: Sets,
}

impl Input {
    pub fn new(t: &Template, data: &Value, given: &Value) -> Result<Input> {
        let mut input = Input {
            params: params::resolve(t, given)?,
            locale: Locale::default(),
            sets: Sets::default(),
        };
        input.locale = locale_of(t, &input.scope(data))?;
        input.sets = sets::resolve(t, &input.scope(data))?;
        Ok(input)
    }

    /// The same for a subreport, whose numbers read as those around it.
    pub fn inside(t: &Template, data: &Value, given: &Value, locale: Locale) -> Result<Input> {
        let mut input = Input {
            params: params::resolve(t, given)?,
            locale,
            sets: Sets::default(),
        };
        input.sets = sets::resolve(t, &input.scope(data))?;
        Ok(input)
    }

    /// What an expression sees outside any band, on a one-page report.
    pub fn scope<'a>(&'a self, data: &'a Value) -> Scope<'a> {
        Scope {
            page: PageVars {
                number: 1,
                total: 1,
            },
            locale: self.locale,
            params: &self.params,
            data: &self.sets.rows,
            ..Scope::new(data)
        }
    }
}

/// Those of every band.
fn rows_of<'a>(t: &Template, base: &Scope<'a>) -> Result<Vec<BandRows<'a>>> {
    let mut rows = Vec::with_capacity(t.bands.len());
    for b in &t.bands {
        let of = |e: &Option<Expr>| e.as_ref().map(|e| expr::rows_at(e, base, b.line));
        rows.push(BandRows {
            source: of(&b.source).transpose()?,
            over: of(&b.over).transpose()?.unwrap_or_default(),
        });
    }
    Ok(rows)
}

/// The rows a band iterates, when it does, and those it totals.
struct BandRows<'a> {
    source: Option<Cow<'a, [Value]>>,
    over: Cow<'a, [Value]>,
}

/// What the body of a report prints, one after the other.
enum Step<'a> {
    /// A band by itself.
    Band(usize),
    /// A data set with every band that prints it.
    Set(SetBands<'a>),
}

/// The bands of a data set (SPEC §6.6), as indices into the template's.
struct SetBands<'a> {
    set: &'a DataSet,
    details: Vec<usize>,
    /// By level of the group they are for.
    headers: Vec<Vec<usize>>,
    footers: Vec<Vec<usize>>,
}

fn flow_of(t: &Template) -> Vec<Step<'_>> {
    let mut flow = Vec::new();
    let of = |kind: BandKind| {
        t.bands
            .iter()
            .enumerate()
            .filter(move |(_, b)| b.kind == kind)
    };
    flow.extend(of(BandKind::ReportHeader).map(|(i, _)| Step::Band(i)));
    for (i, b) in t.bands.iter().enumerate() {
        if b.kind != BandKind::Detail && !b.kind.is_group() {
            continue;
        }
        let Some(set) = t.set_of(b) else {
            flow.push(Step::Band(i));
            continue;
        };
        let known = flow.iter_mut().find_map(|s| match s {
            Step::Set(bands) if bands.set.name == set.name => Some(bands),
            _ => None,
        });
        let mut new = None;
        let bands = known.unwrap_or_else(|| {
            new.insert(SetBands {
                set,
                details: Vec::new(),
                headers: vec![Vec::new(); set.groups.len()],
                footers: vec![Vec::new(); set.groups.len()],
            })
        });
        let level = b.group.as_ref().and_then(|g| t.group(g)).map(|(_, l)| l);
        match (b.kind, level) {
            (BandKind::GroupHeader, Some(l)) => bands.headers[l].push(i),
            (BandKind::GroupFooter, Some(l)) => bands.footers[l].push(i),
            _ => bands.details.push(i),
        }
        flow.extend(new.map(Step::Set));
    }
    flow.extend(of(BandKind::ReportFooter).map(|(i, _)| Step::Band(i)));
    flow
}

/// `locale:` decides how numbers read; it is a property of the document, not
/// of the machine, so it comes from the template and nowhere else.
fn locale_of(t: &Template, scope: &Scope) -> Result<Locale> {
    for key in ["locale", "lang"] {
        if let Some((_, segs)) = t.meta.iter().find(|(k, _)| k == key) {
            let tag = resolve(segs, scope, 0)?;
            if !tag.is_empty() {
                return Ok(Locale::from_tag(&tag));
            }
        }
    }
    Ok(Locale::default())
}

fn meta_of(t: &Template, scope: &Scope) -> Result<Vec<(String, String)>> {
    let mut resolved: Vec<(String, String)> = Vec::new();
    for (k, segs) in &t.meta {
        resolved.push((k.clone(), resolve(segs, scope, 0)?));
    }
    if !resolved.iter().any(|(k, _)| k == "producer") {
        resolved.push((
            "producer".to_string(),
            format!("primelayout {}", env!("CARGO_PKG_VERSION")),
        ));
    }
    // The PDF's title and language, and the HTML's `<title>` and `lang`: a
    // document with neither is one nobody can cite or read aloud properly.
    if !resolved.iter().any(|(k, _)| k == "title") {
        resolved.insert(0, ("title".to_string(), "Untitled report".to_string()));
    }
    if !resolved.iter().any(|(k, _)| k == "lang") {
        resolved.push(("lang".to_string(), "en".to_string()));
    }
    resolved.sort_by_key(|(k, _)| match k.as_str() {
        "title" => 0,
        "lang" => 1,
        _ => 2,
    });
    Ok(resolved)
}

fn fonts_of(t: &Template, fonts: &FontStore) -> Result<Vec<FontOut>> {
    t.fonts
        .iter()
        .map(|f| {
            let bytes = fonts
                .get(&f.id)
                .ok_or_else(|| Error::at(f.line, format!("font `{}` was never loaded", f.id)))?;
            Ok(FontOut {
                id: f.id.clone(),
                // What the face turned out to be, not what was asked for.
                family: fonts
                    .family(&f.id)
                    .map(str::to_string)
                    .or_else(|| f.families.first().cloned())
                    .unwrap_or_else(|| f.id.clone()),
                style: f.style.clone(),
                bytes: bytes.to_vec(),
            })
        })
        .collect()
}

/// Resolve a text line's segments against a scope.
pub(crate) fn resolve(segs: &[Segment], scope: &Scope, line: usize) -> Result<String> {
    let mut s = String::new();
    for seg in segs {
        match seg {
            Segment::Lit(l) => s.push_str(l),
            Segment::Expr(e) => s.push_str(&expr::eval_to_string(e, scope, line)?),
        }
    }
    // Control characters would break the line-oriented content layer,
    // and leading or trailing space would shift every run offset by one.
    Ok(s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string())
}

// ------------------------------------------------------------------- a pass

/// The document as far as it has got: what a report and the subreports in it
/// add to, each in its turn.
#[derive(Default)]
struct Doc {
    content: Vec<El>,
    pages: Vec<PageOut>,
    /// By page, as `pages` is.
    sheets: Vec<Sheet>,
    /// The page being filled, from 1. Usually the last.
    page: usize,
    /// Cursor: the top of the next item, in page coordinates.
    y: Mm,
    /// Whether anything of the body has been placed on the current page. An
    /// item taller than the body must overflow rather than loop forever.
    body_used: bool,
    instances: usize,
    cuts: Vec<Cut>,
    faults: Vec<Fault>,
    next_block: usize,
    next_table: usize,
    /// The table rows are currently accumulating into. Emitting anything
    /// else closes it, so a run of adjacent rows is one table and a run
    /// interrupted by a paragraph is two.
    open_table: Option<usize>,
    marks: Vec<Mark>,
    /// Set on a document that is only being measured.
    measured: Option<Measured>,
}

/// The body of one page.
#[derive(Clone, Copy, Default)]
struct Sheet {
    top: Mm,
    bottom: Mm,
    /// Its top, under the headers that were repeated there.
    start: Mm,
    /// How many of the page's items are furniture.
    items: usize,
}

/// How a document is measured: until it is taller than what it is for.
struct Measured {
    limit: Mm,
    /// Stop after the first record: what must not be parted from what is
    /// above it.
    lead: bool,
    over: bool,
}

impl Doc {
    fn sheet(&self) -> Sheet {
        self.sheets[self.page - 1]
    }

    /// One page without an end, `w` wide.
    fn to_measure(w: Mm, limit: Mm, lead: bool) -> Doc {
        Doc {
            pages: vec![PageOut {
                w,
                h: limit,
                size_keyword: None,
                items: Vec::new(),
            }],
            sheets: vec![Sheet {
                bottom: Mm::INFINITY,
                ..Sheet::default()
            }],
            page: 1,
            measured: Some(Measured {
                limit,
                lead,
                over: false,
            }),
            ..Doc::default()
        }
    }

    /// Whether there is nothing more to find out by going on.
    fn is_enough(&self) -> bool {
        let y = self.y;
        self.measured
            .as_ref()
            .is_some_and(|m| m.over || y > m.limit)
    }
}

/// What a subreport asks of the report it is in.
trait Around {
    /// Go on to the next page, with what comes at the top of it.
    fn next_page_for(&mut self, doc: &mut Doc, need: Mm) -> Result<()>;
}

impl Around for Pass<'_, '_> {
    fn next_page_for(&mut self, doc: &mut Doc, need: Mm) -> Result<()> {
        std::mem::swap(&mut self.doc, doc);
        let done = self.next_page(need);
        std::mem::swap(&mut self.doc, doc);
        done
    }
}

/// The subreports of a template, as templates of their own.
type Inner = HashMap<String, Template>;

fn inner_of(t: &Template) -> Inner {
    let all = t.reports.iter();
    all.map(|r| (r.name.clone(), t.inside(r, t.page.content_width())))
        .collect()
}

/// What one printing of a subreport is made from.
struct Prepared {
    given: Value,
    /// Its own document, when it is not the report's.
    data: Option<Value>,
    input: Input,
    /// Here because it knows rows by their address, and these are the rows.
    totals: Totals,
}

impl Prepared {
    /// `scope` is where it prints.
    fn new(t: &Template, s: &SubreportBox, scope: &Scope, line: usize) -> Result<Prepared> {
        let (given, data) = asked(s, scope, line)?;
        let input = Input::inside(t, data.as_ref().unwrap_or(scope.doc), &given, scope.locale)?;
        Ok(Prepared {
            given,
            data,
            input,
            totals: Totals::default(),
        })
    }

    /// Print it in `doc`, from the cursor on.
    fn print<'b>(
        &'b self,
        (t, faces, album): (&'b Template, &'b Faces<'b>, &'b Album),
        (left, width): (Mm, Mm),
        (outer, page): (&'b Value, PageVars),
        doc: Doc,
        around: Option<&'b mut (dyn Around + 'b)>,
    ) -> Result<Doc> {
        let base = Scope {
            page,
            totals: Some(&self.totals),
            ..self.input.scope(self.data.as_ref().unwrap_or(outer))
        };
        let rows = rows_of(t, &base)?;
        let flow = flow_of(t);
        // One inside another is not something the parser lets through.
        let none = Inner::new();
        let mut pass = Pass::new(t, faces, base, &rows, &self.input.sets, album, &none);
        (pass.left, pass.width) = (left, width);
        pass.doc = doc;
        if let Some(around) = around {
            pass.around = Some(around);
        }
        pass.steps(&flow)?;
        Ok(pass.doc)
    }
}

/// The parameters and the document a subreport is given where it prints.
pub(crate) fn asked(
    s: &SubreportBox,
    scope: &Scope,
    line: usize,
) -> Result<(Value, Option<Value>)> {
    let mut given = Map::new();
    for p in &s.params {
        given.insert(p.name.clone(), expr::eval(&p.of, scope, p.line)?);
    }
    let data = s.data.as_ref().map(|e| expr::eval(e, scope, line));
    Ok((Value::Object(given), data.transpose()?))
}

/// A subreport by itself, as much of it as its box holds, and how tall all of
/// it is — or that it is taller than `limit`.
pub(crate) fn sketch(
    t: &Template,
    s: &SubreportBox,
    scope: &Scope,
    fonts: &FontStore,
    limit: Mm,
) -> Result<Option<(Out, Mm)>> {
    let Some(r) = t.report(&s.report) else {
        return Ok(None);
    };
    let (inside, faces, album) = (t.inside(r, s.w), fonts.faces()?, Album::default());
    let prepared = Prepared::new(&inside, s, scope, 0)?;
    let doc = Doc::to_measure(s.w, limit, false);
    let on = (&inside, &faces, &album);
    let mut doc = prepared.print(on, (0.0, s.w), (scope.doc, scope.page), doc, None)?;
    let tall = match doc.is_enough() {
        true => Mm::INFINITY,
        false => doc.y,
    };
    doc.pages[0].h = s.h;
    let out = Out {
        fonts: fonts_of(t, fonts)?,
        content: doc.content,
        pages: doc.pages,
        pictures: album.into_kept(),
        ..Out::default()
    };
    Ok(Some((out, tall)))
}

/// `'d` is what outlives the pass: the records.
struct Pass<'a, 'd: 'a> {
    t: &'a Template,
    faces: &'a Faces<'a>,
    /// What every expression sees, whatever band it is in.
    base: Scope<'a>,
    rows: &'d [BandRows<'d>],
    sets: &'d Sets,
    album: &'a Album,
    inner: &'a Inner,
    /// The subreports made ready last, as each is measured before it prints.
    ready: RefCell<Vec<(String, Rc<Prepared>)>>,
    default_style: Style,

    /// Where it starts and how wide it is.
    left: Mm,
    width: Mm,
    doc: Doc,
    /// Inside a subreport, the report around it: the pages are its own.
    around: Option<&'a mut (dyn Around + 'a)>,
    /// The groups being printed, outermost first, with their records.
    groups: Vec<(&'a str, &'a [Value])>,
    /// Those of them whose headers come back on every page.
    repeating: Vec<Repeat<'a>>,
    /// The last record printed of each list, and whose entry is being
    /// written: one for every band or data set that has started.
    reached: Vec<&'d Value>,
    slot: usize,
    /// `reached` as each page closed: in this pass, and in the one before.
    closed: Vec<Vec<&'d Value>>,
    expected: &'a [Vec<&'d Value>],
}

#[derive(Clone, Copy)]
struct Repeat<'a> {
    headers: &'a [usize],
    rows: &'a [Value],
}

impl<'a, 'd: 'a> Pass<'a, 'd> {
    fn new(
        t: &'a Template,
        faces: &'a Faces<'a>,
        base: Scope<'a>,
        rows: &'d [BandRows<'d>],
        sets: &'d Sets,
        album: &'a Album,
        inner: &'a Inner,
    ) -> Pass<'a, 'd> {
        Pass {
            t,
            faces,
            base,
            rows,
            sets,
            album,
            inner,
            ready: RefCell::default(),
            default_style: t.style_or_default(None),
            left: t.page.margin.left,
            width: t.page.content_width(),
            doc: Doc::default(),
            around: None,
            groups: Vec::new(),
            repeating: Vec::new(),
            reached: Vec::new(),
            slot: 0,
            closed: Vec::new(),
            expected: &[],
        }
    }

    /// The report, and what each of its pages got to.
    fn run(mut self, flow: &'a [Step<'a>]) -> Result<(Out, Vec<Vec<&'d Value>>)> {
        self.start_page()?;
        self.steps(flow)?;
        self.closed.push(self.reached);
        let out = Out {
            meta: Vec::new(),
            fonts: Vec::new(),
            content: self.doc.content,
            pages: self.doc.pages,
            cuts: self.doc.cuts,
            faults: self.doc.faults,
            pictures: Vec::new(),
            marks: self.doc.marks,
        };
        Ok((out, self.closed))
    }

    fn steps(&mut self, flow: &'a [Step<'a>]) -> Result<()> {
        for step in flow {
            self.slot = self.reached.len();
            match step {
                Step::Band(i) => match self.rows[*i].source.as_deref() {
                    Some(rows) => {
                        for row in rows {
                            self.detail(*i, row)?;
                            self.reach(row);
                        }
                    }
                    None => self.instance(&self.t.bands[*i], &self.rows[*i].over, None)?,
                },
                Step::Set(bands) => self.set(bands)?,
            }
        }
        Ok(())
    }

    /// This record is on the page, whole.
    fn reach(&mut self, row: &'d Value) {
        self.reached.truncate(self.slot);
        self.reached.push(row);
    }

    fn scope<'s>(&'s self, rows: &'s [Value], row: Option<&'s Value>) -> Scope<'s> {
        Scope {
            row,
            rows,
            groups: &self.groups,
            reached: &self.reached,
            page: PageVars {
                number: match self.doc.measured {
                    Some(_) => self.base.page.number,
                    None => self.doc.page.max(1),
                },
                ..self.base.page
            },
            ..self.base
        }
    }

    /// Whether a `when:` lets its band or item print. None is a yes.
    fn shown(
        &self,
        when: Option<&Expr>,
        rows: &[Value],
        row: Option<&Value>,
        line: usize,
    ) -> Result<bool> {
        match when {
            Some(e) => expr::eval_condition(e, &self.scope(rows, row), line),
            None => Ok(true),
        }
    }

    // ---------------------------------------------------- data sets and groups

    /// A data set: its groups, or its records when it has none.
    fn set(&mut self, bands: &'a SetBands<'a>) -> Result<()> {
        let rows = self.sets.rows_of(&bands.set.name);
        if bands.set.groups.is_empty() {
            return self.records(bands, rows);
        }
        for (i, node) in self.sets.groups_of(&bands.set.name).iter().enumerate() {
            self.group(bands, rows, node, 0, i == 0)?;
        }
        Ok(())
    }

    fn records(&mut self, bands: &'a SetBands<'a>, rows: &'d [Value]) -> Result<()> {
        for row in rows {
            for &i in &bands.details {
                self.detail(i, row)?;
            }
            self.reach(row);
        }
        Ok(())
    }

    fn detail(&mut self, band: usize, row: &Value) -> Result<()> {
        self.count(band)?;
        self.instance(&self.t.bands[band], &self.rows[band].over, Some(row))
    }

    fn count(&mut self, band: usize) -> Result<()> {
        self.doc.instances += 1;
        if self.doc.instances > MAX_INSTANCES {
            let line = self.t.bands[band].line;
            return Err(Error::at(line, "too many band instances"));
        }
        Ok(())
    }

    /// One group, with everything inside it. Goes as deep as there are
    /// groups (`MAX_GROUPS`).
    fn group(
        &mut self,
        bands: &'a SetBands<'a>,
        all: &'d [Value],
        node: &'a Node,
        level: usize,
        first: bool,
    ) -> Result<()> {
        let group = &bands.set.groups[level];
        let rows = &all[node.start..node.end];
        if (group.new_page && !first && self.doc.body_used)
            || self.group_moves(bands, all, node, level, first)?
        {
            self.next_page(0.0)?;
        }
        let mark = Mark {
            level,
            label: match node.label.trim() {
                "" => NO_KEY.to_string(),
                label => label.to_string(),
            },
            page: self.doc.page,
            y: self.doc.y,
        };
        if self.around.is_none() {
            self.doc.marks.push(mark);
        }

        self.groups.push((&group.name, rows));
        let headers = &bands.headers[level];
        for &i in headers {
            self.count(i)?;
            self.instance(&self.t.bands[i], rows, rows.first())?;
        }
        if group.repeat {
            self.repeating.push(Repeat { headers, rows });
        }
        if node.inner.is_empty() {
            self.records(bands, rows)?;
        }
        for (i, inner) in node.inner.iter().enumerate() {
            self.group(bands, all, inner, level + 1, i == 0)?;
        }
        for &i in &bands.footers[level] {
            self.count(i)?;
            self.instance(&self.t.bands[i], rows, rows.last())?;
        }
        if group.repeat {
            self.repeating.pop();
        }
        self.groups.pop();
        Ok(())
    }

    /// Whether a group about to start has to do so on the next page: because
    /// its headers would be left alone at the foot of this one, or because
    /// it stays together and only fits there.
    fn group_moves(
        &mut self,
        bands: &'a SetBands<'a>,
        all: &'d [Value],
        node: &'a Node,
        level: usize,
        first: bool,
    ) -> Result<bool> {
        if !self.doc.body_used {
            return Ok(false);
        }
        let left = self.doc.sheet().bottom - self.doc.y + EPS;
        let mut next = self.doc.sheet().bottom - self.doc.sheet().top + EPS;
        for k in 0..self.repeating.len() {
            next -= self.headers_height(self.repeating[k])?;
        }
        let mut lead = Measure::new(next);
        self.measure(bands, all, node, level, true, &mut lead)?;
        if lead.h > left && lead.h <= next {
            return Ok(true);
        }
        // The first group inside another was reckoned with when the headers above
        // it were placed. Moving it now would leave them alone.
        if !bands.set.groups[level].together || (first && level > 0) {
            return Ok(false);
        }
        let mut whole = Measure::new(next);
        self.measure(bands, all, node, level, false, &mut whole)?;
        Ok(whole.h > left && whole.h <= next)
    }

    /// Add up how tall a group comes out, giving up once it is over the
    /// limit. With `lead`, only what must not be parted from its headers:
    /// those, the headers of the groups it begins with, and a first record —
    /// or the first group inside that stays together, if a page can hold it.
    fn measure(
        &mut self,
        bands: &'a SetBands<'a>,
        all: &'d [Value],
        node: &'a Node,
        level: usize,
        lead: bool,
        m: &mut Measure,
    ) -> Result<()> {
        let rows = &all[node.start..node.end];
        self.groups.push((&bands.set.groups[level].name, rows));
        for &i in &bands.headers[level] {
            m.h += self.height_of(&self.t.bands[i], rows, rows.first())?;
        }
        let some = |n: usize| if lead { n.min(1) } else { n };
        for inner in &node.inner[..some(node.inner.len())] {
            if m.over() {
                break;
            }
            if lead && bands.set.groups[level + 1].together {
                // It would move whole, and leave these headers alone.
                let mut whole = Measure::new(m.limit - m.h);
                self.measure(bands, all, inner, level + 1, false, &mut whole)?;
                if !whole.over() {
                    m.h += whole.h;
                    continue;
                }
            }
            self.measure(bands, all, inner, level + 1, lead, m)?;
        }
        if node.inner.is_empty() {
            for row in &rows[..some(rows.len())] {
                if m.over() {
                    break;
                }
                for &i in &bands.details {
                    let band = &self.t.bands[i];
                    let h = self.height_of(band, &self.rows[i].over, Some(row))?;
                    // A subreport longer than a page starts where it is.
                    m.h += match band.h {
                        Some(least) if lead && h.is_infinite() => least,
                        _ => h,
                    };
                }
            }
        }
        if !lead && !m.over() {
            for &i in &bands.footers[level] {
                m.h += self.height_of(&self.t.bands[i], rows, rows.last())?;
            }
        }
        self.groups.pop();
        Ok(())
    }

    fn headers_height(&self, r: Repeat) -> Result<Mm> {
        let mut h = 0.0;
        for &i in r.headers {
            h += self.height_of(&self.t.bands[i], r.rows, r.rows.first())?;
        }
        Ok(h)
    }

    // ------------------------------------------------------------- pagination

    /// Whether something `h` tall has to go on the next page.
    fn must_break(&self, h: Mm) -> bool {
        self.doc.body_used && self.doc.y + h > self.doc.sheet().bottom + EPS
    }

    /// One instance of a band in the body.
    fn instance(&mut self, band: &Band, rows: &[Value], row: Option<&Value>) -> Result<()> {
        if self.doc.is_enough() {
            return Ok(());
        }
        self.print(band, rows, row, false)?;
        if let Some(m) = self.doc.measured.as_mut().filter(|m| m.lead) {
            // Nothing after the first record is wanted.
            m.over |= band.kind == BandKind::Detail;
        }
        Ok(())
    }

    /// One instance of a band: its items, in order, paginating as needed.
    /// Furniture never does: it is what a page opens with.
    fn print(
        &mut self,
        band: &Band,
        rows: &[Value],
        row: Option<&Value>,
        furniture: bool,
    ) -> Result<()> {
        if !self.shown(band.when.as_ref(), rows, row, band.line)? {
            return Ok(());
        }
        if let Some(h) = band.h {
            // A placed band is one piece: it moves to the next page whole.
            let mut plan = self.plan_free(band, h, rows, row, true)?;
            if !plan.nested.is_empty() {
                return self.print_nested(band, h, rows, row, plan);
            }
            if !furniture && plan.table().is_some() && plan.h > self.next_room()? {
                return self.print_long(band, h, rows, row);
            }
            if !furniture && self.must_break(plan.h) {
                self.next_page(plan.h)?;
                plan = self.plan_free(band, h, rows, row, true)?;
            }
            self.emit_free(&plan, &Portion::whole(&plan), furniture)?;
            self.doc.y += plan.h;
            if !furniture {
                self.doc.body_used = true;
            }
            return Ok(());
        }
        for item in &band.items {
            let mut plan = self.plan(item, rows, row)?;
            if !furniture && self.must_break(plan.height()) {
                self.next_page(plan.height())?;
                // Resolved again, because `page.number` is another one now.
                plan = self.plan(item, rows, row)?;
            }
            let h = plan.height();
            self.emit(&plan, furniture)?;
            self.doc.y += h;
            if !furniture && !matches!(plan, Plan::Nothing) {
                self.doc.body_used = true;
            }
        }
        Ok(())
    }

    /// How much room there will be at the top of the next page.
    fn next_room(&self) -> Result<Mm> {
        let mut room = self.doc.sheet().bottom - self.doc.sheet().top + EPS;
        for r in &self.repeating {
            room -= self.headers_height(*r)?;
        }
        Ok(room)
    }

    /// A placed band no page can hold, because of the crosstab in it: that
    /// goes on over as many pages as it takes, with what is above and beside
    /// it on the first of them and what is below after its last row.
    fn print_long(
        &mut self,
        band: &Band,
        h: Mm,
        rows: &[Value],
        row: Option<&Value>,
    ) -> Result<()> {
        let mut plan = self.plan_free(band, h, rows, row, true)?;
        let lead = |plan: &PlannedBand| match plan.table() {
            Some((top, _, t)) => top + t.least(Cursor::default()),
            None => plan.h,
        };
        if self.must_break(lead(&plan)) {
            self.next_page(lead(&plan))?;
            plan = self.plan_free(band, h, rows, row, true)?;
        }
        let Some((top, bottom, table)) = plan.table() else {
            return Err(Error::at(band.line, "internal: no crosstab to go on with"));
        };
        let mut at = Cursor::default();
        let mut down = top;
        loop {
            let first = at == Cursor::default();
            let room = self.doc.sheet().bottom - self.doc.y - down;
            let (piece, next) = table.piece(at, room);
            let done = table.is_done(next);
            let mut h = down + piece.h;
            if first {
                // Beside a short table there may be something taller.
                h = h.max(plan.bottom(|o| !o.below).min(down + room));
            }
            let portion = Portion {
                which: if first { Which::Lead } else { Which::Table },
                table: Some((down, piece)),
                up: 0.0,
                h,
            };
            self.emit_free(&plan, &portion, false)?;
            self.doc.y += h;
            self.doc.body_used = true;
            if done {
                break;
            }
            self.next_page(table.least(next))?;
            (at, down) = (next, 0.0);
        }

        // Room left empty is not worth a page.
        let needs = plan.bottom(|o| o.below) - bottom;
        let left = self.doc.sheet().bottom - self.doc.y;
        let rest = match needs > left + EPS {
            true => plan.h - bottom,
            false => (plan.h - bottom).min(left).max(0.0),
        };
        let moved;
        let mut after = &plan;
        if self.must_break(needs) {
            self.next_page(needs)?;
        }
        if self.doc.page > 1 {
            // Resolved again, because `page.number` is another one now.
            moved = self.plan_free(band, h, rows, row, true)?;
            after = &moved;
        }
        let portion = Portion {
            which: Which::Rest,
            table: None,
            up: after.table().map_or(bottom, |(_, bottom, _)| bottom),
            h: rest,
        };
        self.emit_free(after, &portion, false)?;
        self.doc.y += rest;
        Ok(())
    }

    /// A placed band with subreports in it. They are printed one page after
    /// the other, as the report is, in rows: those side by side start
    /// together, and what is below them goes on where the longest ended.
    fn print_nested(
        &mut self,
        band: &Band,
        h: Mm,
        rows: &[Value],
        row: Option<&Value>,
        mut plan: PlannedBand,
    ) -> Result<()> {
        let whole = plan.h <= self.next_room()?;
        if whole && self.must_break(plan.h) {
            self.next_page(plan.h)?;
            plan = self.plan_free(band, h, rows, row, true)?;
        } else if !whole {
            // Where things are when what is above them is as designed: how far
            // down they end up depends on the page.
            plan = self.plan_free(band, h, rows, row, false)?;
        }
        let mut from: Option<(usize, usize, Mm)> = None;
        // How much of the band is printed.
        let mut done = 0.0;
        for k in 0..=plan.ends.len() {
            let last = k == plan.ends.len();
            // A frame around a subreport is no taller than it for that.
            let needs = |plan: &PlannedBand| {
                let end = plan.ends.get(k).copied().unwrap_or(Mm::INFINITY);
                plan.bottom(|o| o.layer == k).min(end) - done
            };
            let mut need = needs(&plan);
            for n in plan.nested.iter().filter(|n| n.layer == k) {
                need = need.max(n.y - done + self.nested_height(n, band, rows, row, true)?);
            }
            if !whole && self.must_break(need) {
                self.next_page(need)?;
                plan = self.plan_free(band, h, rows, row, false)?;
                need = needs(&plan);
            }
            let (page, y) = (self.doc.page, self.doc.y);
            from.get_or_insert((page, self.doc.pages[page - 1].items.len(), y));
            let left = self.doc.sheet().bottom - y;
            let portion = Portion {
                which: Which::Layer(k),
                table: None,
                up: done,
                h: if whole { Mm::INFINITY } else { done + left },
            };
            self.emit_free(&plan, &portion, false)?;
            if last {
                // Room left empty is not worth a page.
                let rest = plan.h - done;
                self.doc.y += if whole {
                    rest
                } else {
                    rest.min(left.max(need))
                };
                break;
            }

            let used = self.doc.body_used;
            let row_end = plan.ends[k];
            let mut end = (
                page,
                y + if whole {
                    row_end - done
                } else {
                    need.min(left)
                },
            );
            for n in plan.nested.iter().filter(|n| n.layer == k) {
                (self.doc.page, self.doc.y) = (page, y + n.y - done);
                self.doc.body_used = used || n.y - done > EPS;
                self.print_one(n, band, rows, row)?;
                let least = match self.doc.page == page && !whole {
                    true => (y + n.y + n.least - done).min(y + left),
                    false => 0.0,
                };
                let reached = (self.doc.page, self.doc.y.max(least));
                if (!whole || reached.0 > page) && reached > end {
                    end = reached;
                }
            }
            (self.doc.page, self.doc.y) = end;
            self.doc.body_used = true;
            done = row_end;
        }
        self.doc.body_used = true;
        if let (Some(color), Some(from)) = (band.fill, from) {
            self.fill_behind(from, color);
        }
        Ok(())
    }

    /// The background of a band, on every page it is on: from an item of one,
    /// at this height, to the cursor.
    fn fill_behind(&mut self, (first, item, y): (usize, usize, Mm), color: Color) {
        for page in first..=self.doc.page {
            let sheet = self.doc.sheets[page - 1];
            let (at, top) = match page == first {
                true => (item, y),
                false => (sheet.items, sheet.start),
            };
            let bottom = match page == self.doc.page {
                true => self.doc.y,
                false => sheet.bottom,
            };
            let fill = Prim::Rect {
                x: self.left,
                y: top,
                w: self.width,
                h: bottom - top,
                stroke: None,
                fill: Some(color),
            };
            self.doc.pages[page - 1].items.insert(at, fill);
        }
    }

    /// What a subreport prints here, worked out once however many times it is
    /// measured first.
    fn prepare(&self, s: &SubreportBox, scope: &Scope, line: usize) -> Result<Rc<Prepared>> {
        let (given, data) = asked(s, scope, line)?;
        let known = self.ready.borrow().iter().find_map(|(name, p)| {
            let same = *name == s.report && p.given == given && p.data == data;
            same.then(|| p.clone())
        });
        if let Some(p) = known {
            return Ok(p);
        }
        let t = self.inside(s, line)?;
        let p = Rc::new(Prepared::new(t, s, scope, line)?);
        let mut ready = self.ready.borrow_mut();
        if ready.len() >= READY {
            ready.remove(0);
        }
        ready.push((s.report.clone(), p.clone()));
        Ok(p)
    }

    fn inside(&self, s: &SubreportBox, line: usize) -> Result<&'a Template> {
        let known = self.inner.get(&s.report);
        known.ok_or_else(|| Error::at(line, format!("there is no `@report {}`", s.report)))
    }

    /// How tall a subreport comes out, or infinity when it is longer than a
    /// page or starts another. With `lead`, only as far as its first record.
    fn nested_height(
        &self,
        n: &Nested,
        band: &Band,
        rows: &[Value],
        row: Option<&Value>,
        lead: bool,
    ) -> Result<Mm> {
        let Some((s, line)) = n.of(band) else {
            return Ok(0.0);
        };
        let scope = self.scope(rows, row);
        let prepared = self.prepare(s, &scope, line)?;
        let doc = Doc::to_measure(s.w, self.t.page.h, lead);
        let on = (self.inside(s, line)?, self.faces, self.album);
        let doc = prepared.print(on, (0.0, s.w), (self.base.doc, scope.page), doc, None)?;
        Ok(match doc.is_enough() && !lead {
            true => Mm::INFINITY,
            false => doc.y,
        })
    }

    /// Print a subreport from the cursor on.
    fn print_one(
        &mut self,
        n: &Nested,
        band: &Band,
        rows: &[Value],
        row: Option<&Value>,
    ) -> Result<()> {
        let Some((s, line)) = n.of(band) else {
            return Ok(());
        };
        let prepared = self.prepare(s, &self.scope(rows, row), line)?;
        let on = (self.inside(s, line)?, self.faces, self.album);
        let at = (self.left + n.x, s.w);
        let outer = (self.base.doc, self.base.page);
        let mut doc = std::mem::take(&mut self.doc);
        doc.instances += 1;
        doc.open_table = None;
        self.doc = prepared.print(on, at, outer, doc, Some(self))?;
        self.doc.open_table = None;
        Ok(())
    }

    /// How tall a band that is all on one page comes out.
    fn height_of(&self, band: &Band, rows: &[Value], row: Option<&Value>) -> Result<Mm> {
        if !self.shown(band.when.as_ref(), rows, row, band.line)? {
            return Ok(0.0);
        }
        if let Some(h) = band.h {
            return Ok(self.plan_free(band, h, rows, row, true)?.h);
        }
        let mut total = 0.0;
        for item in &band.items {
            total += self.plan(item, rows, row)?.height();
        }
        Ok(total)
    }

    /// Go on to the next page with something `need` tall, under the headers
    /// of the groups that repeat them. Those that would leave no room for it
    /// are left out: the report has to move on.
    fn next_page(&mut self, need: Mm) -> Result<()> {
        if let Some(measured) = &mut self.doc.measured {
            // However tall it is, no page holds it.
            measured.over = true;
            return Ok(());
        }
        if let Some(around) = &mut self.around {
            around.next_page_for(&mut self.doc, need)?;
        } else if self.doc.page < self.doc.pages.len() {
            // What is beside this has been there already.
            self.doc.page += 1;
            self.doc.y = self.doc.sheet().start;
            self.doc.body_used = false;
            return Ok(());
        } else {
            self.start_page()?;
        }
        for k in 0..self.repeating.len() {
            let r = self.repeating[k];
            if self.doc.y + self.headers_height(r)? + need > self.doc.sheet().bottom + EPS {
                break;
            }
            for &i in r.headers {
                self.print(&self.t.bands[i], r.rows, r.rows.first(), true)?;
            }
        }
        if self.around.is_none() {
            let (page, start) = (self.doc.page - 1, self.doc.y);
            self.doc.sheets[page].start = start;
        }
        Ok(())
    }

    /// Open a page: draw its furniture, then hand the body what is left.
    fn start_page(&mut self) -> Result<()> {
        let t = self.t;
        if self.doc.pages.len() >= MAX_PAGES {
            return Err(Error::new(format!("report exceeds {MAX_PAGES} pages")));
        }
        self.doc.pages.push(PageOut {
            w: t.page.w,
            h: t.page.h,
            size_keyword: t.page.size_keyword,
            items: Vec::new(),
        });
        self.doc.page = self.doc.pages.len();
        self.doc.sheets.push(Sheet::default());
        self.doc.body_used = false;
        if self.doc.page > 1 {
            self.closed.push(self.reached.clone());
        }
        // Furniture belongs to the page, not to the group a break falls in.
        let groups = std::mem::take(&mut self.groups);
        let rows = self.rows;
        let find = |kind| t.bands.iter().position(|b| b.kind == kind);
        // A page's furniture is laid out when the page opens, not when it
        // closes: `page.number` is known by then, and so the body's extent
        // is settled before a single body item is placed.
        self.doc.y = t.page.margin.top;
        if let Some(i) = find(BandKind::PageHeader) {
            self.print(&t.bands[i], &rows[i].over, None, true)?;
        }
        let top = self.doc.y;

        let mut footer_h = 0.0;
        if let Some(i) = find(BandKind::PageFooter) {
            let expected = self.expected.get(self.doc.page - 1);
            let now = std::mem::take(&mut self.reached);
            self.reached = expected.unwrap_or(&now).clone();
            footer_h = self.height_of(&t.bands[i], &rows[i].over, None)?;
            self.doc.y = t.page.h - t.page.margin.bottom - footer_h;
            self.print(&t.bands[i], &rows[i].over, None, true)?;
            self.reached = now;
        }

        self.groups = groups;
        self.doc.y = top;
        let page = self.doc.page - 1;
        self.doc.sheets[page] = Sheet {
            top,
            bottom: t.page.h - t.page.margin.bottom - footer_h,
            start: top,
            items: self.doc.pages[page].items.len(),
        };
        Ok(())
    }

    // ------------------------------------------------------------ planning

    fn style_of(&self, name: Option<&String>, line: usize) -> Result<Style> {
        match name {
            Some(n) => self
                .t
                .style(n)
                .cloned()
                .ok_or_else(|| Error::at(line, format!("unknown style `{n}`"))),
            None => Ok(self.default_style.clone()),
        }
    }

    fn plan(&self, item: &Item, rows: &[Value], row: Option<&Value>) -> Result<Plan> {
        let width = self.width;
        if !self.shown(item.when(), rows, row, item.line())? {
            return Ok(Plan::Nothing);
        }
        match item {
            Item::Text {
                style,
                align,
                content,
                line,
                ..
            } => {
                let style = self.style_of(style.as_ref(), *line)?;
                let scope = self.scope(rows, row);
                let text = resolve(content, &scope, *line)?;
                if text.is_empty() {
                    // An expression that resolved to nothing draws nothing
                    // and says nothing; it does not leave an empty paragraph
                    // in the content layer for a screen reader to announce.
                    return Ok(Plan::Nothing);
                }
                Ok(Plan::Text(self.plan_text(
                    &style,
                    align.unwrap_or(style.align),
                    text,
                    width,
                )?))
            }
            Item::Row {
                style,
                header,
                cells,
                line,
                ..
            } => {
                let row_style = self.style_of(style.as_ref(), *line)?;
                let scope = self.scope(rows, row);
                let mut planned = Vec::with_capacity(cells.len());
                let mut x = 0.0;
                for c in cells {
                    let style = match &c.style {
                        Some(_) => self.style_of(c.style.as_ref(), c.line)?,
                        None => row_style.clone(),
                    };
                    let text = resolve(&c.content, &scope, c.line)?;
                    let mut cell =
                        self.plan_text(&style, c.align.unwrap_or(style.align), text, c.w)?;
                    cell.width = c.w;
                    planned.push(PlannedCell { x, text: cell });
                    x += c.w;
                }
                Ok(Plan::Row {
                    header: *header,
                    cells: planned,
                })
            }
            Item::Rule {
                stroke_pt, color, ..
            } => Ok(Plan::Rule {
                stroke_pt: *stroke_pt,
                color: *color,
                w: width,
            }),
            Item::Space { h, .. } => Ok(Plan::Space { h: *h }),
            // The parser only puts these in bands `plan_free` handles.
            Item::Object(o) => Err(Error::at(o.line, "`at:` needs a band with `h:`")),
        }
    }

    /// Measure a free-placement band: which objects show, how much each text
    /// box grew, and where that pushed what is below it (SPEC §6.4).
    fn plan_free(
        &self,
        band: &Band,
        h: Mm,
        rows: &[Value],
        row: Option<&Value>,
        measured: bool,
    ) -> Result<PlannedBand> {
        let mut objects = Vec::with_capacity(band.items.len());
        let mut nested = Vec::new();
        for (k, item) in band.items.iter().enumerate() {
            let Item::Object(o) = item else {
                let message = "this item cannot be in a band with `h:`";
                return Err(Error::at(item.line(), message));
            };
            if !self.shown(o.when.as_ref(), rows, row, o.line)? {
                continue;
            }
            if let Shape::Subreport(s) = &o.shape {
                let mut n = Nested {
                    item: k,
                    layer: 0,
                    x: o.x,
                    y: o.y,
                    least: s.h,
                    h: s.h,
                };
                if measured {
                    n.h = s.h.max(self.nested_height(&n, band, rows, row, false)?);
                }
                nested.push((objects.len(), n));
            }
            objects.push(o);
        }

        let ends = layers(&mut nested);

        let mut texts: Vec<Option<PlannedText>> = Vec::with_capacity(objects.len());
        let mut cuts = Vec::new();
        let mut faults = Vec::new();
        let mut drawings: Vec<Option<Drawing>> = Vec::with_capacity(objects.len());
        for o in &objects {
            let scope = self.scope(rows, row);
            let drawn = match &o.shape {
                Shape::Image(i) => self.plan_image(i, &scope, o.line)?,
                Shape::Barcode(b) => self.plan_barcode(b, &scope, o.line)?,
                Shape::Chart(c) => self.plan_chart(c, &scope, o.line)?,
                Shape::Crosstab(c) => self.plan_crosstab(c, &scope, o.line)?,
                _ => Ok(None),
            };
            let (drawing, fault) = match drawn {
                Ok(Some((d, fault))) => (Some(d), fault),
                Ok(None) => (None, None),
                Err(message) => (None, Some(message)),
            };
            drawings.push(drawing);
            faults.extend(fault.map(|message| (o.line, message)));
            texts.push(match &o.shape {
                Shape::Text(b) => {
                    let text = resolve(&b.content, &scope, o.line)?;
                    let mut t = match text.is_empty() {
                        true => None,
                        false => Some(self.plan_box(b, text, o.line)?),
                    };
                    if let Some(t) = t.as_mut().filter(|_| !o.grow) {
                        if t.cut_to(b.h) {
                            cuts.push(o.line);
                        }
                    }
                    t
                }
                _ => None,
            });
        }

        // Top to bottom, so everything above an object has settled by the
        // time it is placed.
        let mut order: Vec<usize> = (0..objects.len()).collect();
        order.sort_by(|&a, &b| {
            let (a, b) = (objects[a], objects[b]);
            let (ya, yb) = (a.extent().0, b.extent().0);
            ya.total_cmp(&yb).then(a.x.total_cmp(&b.x))
        });
        let mut grown = Growth::default();
        for &i in &order {
            if let (Shape::Text(b), Some(t), true) = (&objects[i].shape, &texts[i], objects[i].grow)
            {
                let extra = t.height() - b.h;
                if extra > EPS {
                    let (top, bottom) = objects[i].extent();
                    grown.add(bottom, grown.at(top) + extra);
                }
            }
            if let (Shape::Crosstab(c), Some(Drawing::Table(t))) = (&objects[i].shape, &drawings[i])
            {
                let extra = t.height() - c.h;
                if extra > EPS {
                    let (top, bottom) = objects[i].extent();
                    grown.add(bottom, grown.at(top) + extra);
                }
            }
            if let Some((_, n)) = nested.iter_mut().find(|(at, _)| *at == i) {
                let (top, bottom) = objects[i].extent();
                n.y += grown.at(top);
                if n.h - n.least > EPS {
                    grown.add(bottom, grown.at(top) + n.h - n.least);
                }
            }
        }

        let table_end = objects.iter().find_map(|o| match o.shape {
            Shape::Crosstab(_) => Some(o.extent().1),
            _ => None,
        });
        let place = |((o, text), drawing): ((&Object, Option<PlannedText>), Option<Drawing>)| {
            let (top, bottom) = o.extent();
            let below = table_end.is_some_and(|end| top >= end - EPS);
            let dy = grown.at(top);
            // How much further its lower edge went than its upper one.
            let longer = match o.grow {
                // As far as the page goes, with a subreport it is around.
                true if !measured && ends.iter().any(|e| top < *e && *e <= bottom + EPS) => {
                    Mm::INFINITY
                }
                true => grown.at(bottom) - dy,
                false => 0.0,
            };
            let layer = ends.iter().filter(|e| **e <= top + EPS).count();
            let shape = match &o.shape {
                Shape::Text(b) => {
                    let h = match (&text, o.grow) {
                        (Some(t), true) => t.height().max(b.h),
                        _ => b.h,
                    };
                    let spare = h - text.as_ref().map_or(0.0, PlannedText::height);
                    let down = match b.valign {
                        VAlign::Top => 0.0,
                        VAlign::Middle => spare / 2.0,
                        VAlign::Bottom => spare,
                    };
                    PlannedObject::Text {
                        x: o.x,
                        y: o.y + dy,
                        w: b.w,
                        h,
                        fill: b.fill,
                        text: text.map(|t| (down.max(0.0), t)),
                    }
                }
                Shape::Line {
                    x2,
                    y2,
                    stroke_pt,
                    color,
                } => {
                    let end = |y: Mm| y + dy + if y > top { longer } else { 0.0 };
                    PlannedObject::Line {
                        from: (o.x, end(o.y)),
                        to: (*x2, end(*y2)),
                        stroke_pt: *stroke_pt,
                        color: *color,
                    }
                }
                Shape::Rect {
                    w,
                    h,
                    stroke_pt,
                    color,
                    fill,
                } => PlannedObject::Rect {
                    x: o.x,
                    y: o.y + dy,
                    w: *w,
                    h: h + longer,
                    stroke: (*stroke_pt > 0.0).then_some((*stroke_pt, *color)),
                    fill: *fill,
                },
                Shape::Image(ImageBox { w, h, .. }) | Shape::Barcode(BarcodeBox { w, h, .. }) => {
                    PlannedObject::Drawing {
                        x: o.x,
                        y: o.y + dy,
                        w: *w,
                        h: *h,
                        fill: match &o.shape {
                            Shape::Barcode(b) => b.fill,
                            _ => None,
                        },
                        drawing,
                    }
                }
                Shape::Chart(c) => PlannedObject::Drawing {
                    x: o.x,
                    y: o.y + dy,
                    w: c.w,
                    h: c.h,
                    fill: c.fill,
                    drawing,
                },
                Shape::Crosstab(c) => PlannedObject::Drawing {
                    x: o.x,
                    y: o.y + dy,
                    w: c.w,
                    h: match &drawing {
                        Some(Drawing::Table(t)) => t.height().max(c.h),
                        _ => c.h,
                    },
                    fill: c.fill,
                    drawing,
                },
                Shape::Subreport(_) => PlannedObject::Nested,
            };
            Placed {
                shape,
                below,
                layer,
            }
        };
        let objects = objects.iter().copied().zip(texts).zip(drawings);
        Ok(PlannedBand {
            h: h + grown.at(h),
            fill: band.fill,
            objects: objects.map(place).collect(),
            reading_order: order,
            cuts,
            faults,
            nested: nested.into_iter().map(|(_, n)| n).collect(),
            ends: ends.iter().map(|e| e + grown.at(*e)).collect(),
        })
    }

    /// Find a picture and fit it in its box. The inner error is about this
    /// record's picture, which is left out.
    fn plan_image(&self, i: &ImageBox, scope: &Scope, line: usize) -> Result<Drawn> {
        let declared = i.src.as_ref().and_then(|s| self.t.image(s));
        let text = match declared {
            Some(d) => Cow::Borrowed(&*d.data),
            None => Cow::Owned(resolve(&i.content, scope, line)?),
        };
        if text.is_empty() {
            return Ok(Ok(None));
        }
        let alt = match &i.alt {
            Some(e) => expr::eval_to_string(e, scope, line)?.trim().to_string(),
            None => String::new(),
        };
        Ok(self.album.get(&text).map(|(picture, pw, ph)| {
            let (w, h) = match i.stretch {
                true => (i.w, i.h),
                false => {
                    let scale = (i.w / pw).min(i.h / ph);
                    (pw * scale, ph * scale)
                }
            };
            let x = match i.align {
                Align::Left => 0.0,
                Align::Center => (i.w - w) / 2.0,
                Align::Right => i.w - w,
            };
            let y = match i.valign {
                VAlign::Top => 0.0,
                VAlign::Middle => (i.h - h) / 2.0,
                VAlign::Bottom => i.h - h,
            };
            let at = [x, y, w, h];
            Some((Drawing::Picture { picture, at, alt }, None))
        }))
    }

    /// Encode a barcode and fit it in its box, over its value when it shows
    /// it. As with a picture, a value it cannot hold leaves it out.
    fn plan_barcode(&self, b: &BarcodeBox, scope: &Scope, line: usize) -> Result<Drawn> {
        let value = resolve(&b.content, scope, line)?;
        if value.is_empty() {
            return Ok(Ok(None));
        }
        let symbol = match barcode::encode(b.symbology, &value) {
            Ok(s) => s,
            Err(message) => return Ok(Err(message)),
        };
        let mut caption = None;
        let mut room = b.h;
        if b.caption {
            let style = self.style_of(b.style.as_ref(), line)?;
            let mut t = self.plan_text(&style, Align::Center, symbol.text.clone(), b.w)?;
            t.cut_to(0.0);
            room -= t.height();
            caption = Some(t);
        }
        if room <= 0.0 {
            return Ok(Err("the box is too low for the bars and the value".into()));
        }
        let (mut across, mut down) = (b.w / symbol.w as f64, room / symbol.h as f64);
        let square = b.symbology == Symbology::Qr;
        if square {
            across = across.min(down);
            down = across;
        }
        let thin = across + EPS < if square { THIN_SQUARE } else { THIN_BAR };
        let fault = thin.then(|| {
            let least = if square { THIN_SQUARE } else { THIN_BAR } * symbol.w as f64;
            format!(
                "`{}` is too dense to be scanned: it needs {:.0} mm",
                value.chars().take(40).collect::<String>(),
                least.ceil()
            )
        });
        let at = (
            (b.w - across * symbol.w as f64) / 2.0,
            (room - down * symbol.h as f64) / 2.0,
        );
        let drawing = Drawing::Bars {
            symbol,
            at,
            module: (across, down),
            color: b.color,
            caption: caption.map(|t| Box::new((room, t))),
        };
        Ok(Ok(Some((drawing, fault))))
    }

    fn plan_chart(&self, c: &ChartBox, scope: &Scope, line: usize) -> Result<Drawn> {
        let style = match &c.style {
            None => chart::small(&self.default_style),
            named => self.style_of(named.as_ref(), line)?,
        };
        let planned = chart::plan(c, &style, scope, self.faces, line)?;
        Ok(planned.map(|p| p.map(|(drawn, fault)| (Drawing::Chart(drawn), fault))))
    }

    fn plan_crosstab(&self, c: &CrosstabBox, scope: &Scope, line: usize) -> Result<Drawn> {
        let cell = match &c.style {
            None => chart::small(&self.default_style),
            named => self.style_of(named.as_ref(), line)?,
        };
        let or_cell = |named: &Option<String>| match named {
            None => Ok(cell.clone()),
            named => self.style_of(named.as_ref(), line),
        };
        let styles = crosstab::Styles {
            head: or_cell(&c.head)?,
            total: or_cell(&c.totals)?,
            cell: cell.clone(),
        };
        let planned = crosstab::plan(c, &styles, scope, self.faces, line)?;
        Ok(planned.map(|t| t.map(|t| (Drawing::Table(Box::new(t)), None))))
    }

    fn plan_box(&self, b: &TextBox, text: String, line: usize) -> Result<PlannedText> {
        let mut style = self.style_of(b.style.as_ref(), line)?;
        if let Some(font) = &b.font {
            style.font.clone_from(font);
        }
        style.size_pt = b.size_pt.unwrap_or(style.size_pt);
        style.color = b.color.unwrap_or(style.color);
        let align = b.align.unwrap_or(style.align);
        self.plan_text(&style, align, text, b.w)
    }

    fn plan_text(
        &self,
        style: &Style,
        align: Align,
        text: String,
        width: Mm,
    ) -> Result<PlannedText> {
        let spans = self.faces.wrap(&style.font, style.size_pt, &text, width)?;
        let metrics = self.faces.metrics(&style.font, style.size_pt)?;
        Ok(PlannedText {
            style: style.clone(),
            align,
            leading: style.size_pt * style.leading * MM_PER_PT,
            metrics,
            spans,
            text,
            width,
        })
    }

    // ------------------------------------------------------------ emission

    fn emit(&mut self, plan: &Plan, artifact: bool) -> Result<()> {
        let x0 = self.left;
        match plan {
            Plan::Nothing => Ok(()),
            Plan::Space { .. } => Ok(()),
            Plan::Rule {
                stroke_pt,
                color,
                w,
            } => {
                let y = self.doc.y;
                self.page_mut().items.push(Prim::Rule {
                    x: x0,
                    y,
                    w: *w,
                    stroke_pt: *stroke_pt,
                    color: *color,
                });
                Ok(())
            }
            Plan::Text(t) => {
                let id = self.push_block(t, artifact);
                let lines = self.lines_of(t, &id, 0, 0.0)?;
                let y = self.doc.y;
                self.page_mut().items.push(Prim::Frame {
                    target: id,
                    x: x0,
                    y,
                    w: t.width,
                    lines,
                });
                Ok(())
            }
            Plan::Row { header, cells } => {
                let texts: Vec<String> = cells.iter().map(|c| c.text.text.clone()).collect();
                // Furniture is not part of the table it interrupts. Joined
                // by spaces, as a row is, so the runs below fit either.
                let row_id = match artifact {
                    true => self.push_text("p".to_string(), texts.join(" "), true),
                    false => self.push_row(*header, texts)?,
                };

                // One frame for the row; each cell is a run into the row's
                // joined plain text (SPEC §7.2), offset by where its
                // column starts on the page.
                let mut by_line: Vec<LineOut> = Vec::new();
                let offsets = cell_offsets(cells);
                for (i, cell) in cells.iter().enumerate() {
                    let lines = self.lines_of(&cell.text, &row_id, offsets[i], cell.x)?;
                    for (k, line) in lines.into_iter().enumerate() {
                        match by_line.get_mut(k) {
                            Some(existing) => existing.runs.extend(line.runs),
                            None => by_line.push(line),
                        }
                    }
                }
                let y = self.doc.y;
                let w = self.width;
                self.page_mut().items.push(Prim::Frame {
                    target: row_id,
                    x: x0,
                    y,
                    w,
                    lines: by_line,
                });
                Ok(())
            }
        }
    }

    fn push_block(&mut self, t: &PlannedText, artifact: bool) -> String {
        self.push_text(t.style.role.tag(), t.text.clone(), artifact)
    }

    /// Append a text element to the content. It closes an open table, unless
    /// it is furniture: a table goes on under the header of the next page.
    fn push_text(&mut self, tag: String, text: String, artifact: bool) -> String {
        self.doc.next_block += 1;
        let id = format!("p{}", self.doc.next_block);
        self.doc.content.push(El::Block {
            id: id.clone(),
            tag,
            text,
            artifact,
        });
        if !artifact {
            self.doc.open_table = None;
        }
        id
    }

    /// A free-placement band, with its top at the cursor. Content goes in
    /// first and in reading order; the drawing follows in template order,
    /// which is what decides who covers whom.
    fn emit_free(&mut self, band: &PlannedBand, part: &Portion, artifact: bool) -> Result<()> {
        let (x0, y0) = (self.left, self.doc.y - part.up);
        let page = self.doc.page;
        // Said once, with the part of the band every band has.
        if matches!(part.which, Which::All | Which::Lead | Which::Layer(0)) {
            self.doc
                .cuts
                .extend(band.cuts.iter().map(|&line| Cut { page, line }));
            let faults = band.faults.iter().cloned();
            self.doc.faults.extend(faults.map(|(line, message)| Fault {
                page,
                line,
                message,
            }));
        }

        let mut ids: Vec<Option<String>> = vec![None; band.objects.len()];
        let mut row_ids: Vec<String> = Vec::new();
        // Rows a page break falls between are one table, whatever stands
        // beside the first of them.
        let mut going_on = None;
        for &i in &band.reading_order {
            let object = &band.objects[i];
            if !part.has(object) {
                continue;
            }
            if let (Some(_), Some((_, piece))) = (object.table(), &part.table) {
                row_ids = self.push_piece(piece, artifact)?;
                going_on = self.doc.open_table;
                continue;
            }
            let figure = |text: &str| ("figure".to_string(), text.to_string());
            let (tag, text) = match &object.shape {
                PlannedObject::Text {
                    text: Some((_, t)), ..
                } => (t.style.role.tag(), t.text.clone()),
                PlannedObject::Drawing {
                    drawing: Some(d), ..
                } => match d {
                    Drawing::Picture { alt, .. } if alt.is_empty() => continue,
                    Drawing::Picture { alt, .. } => figure(alt),
                    Drawing::Bars {
                        caption: Some(c), ..
                    } => (Role::Paragraph.tag(), c.1.text.clone()),
                    Drawing::Bars { symbol, .. } => figure(&symbol.text),
                    Drawing::Chart(c) => figure(&c.alt),
                    Drawing::Table(_) => continue,
                },
                _ => continue,
            };
            ids[i] = Some(self.push_text(tag, text, artifact));
        }
        if part.which != Which::All {
            self.doc.open_table = going_on;
        }

        let mut prims = Vec::with_capacity(band.objects.len() + 1);
        // Around subreports, how far it goes is known when they are done.
        if band.fill.is_some() && !matches!(part.which, Which::Layer(_)) {
            prims.push(Prim::Rect {
                x: x0,
                y: self.doc.y,
                w: self.width,
                h: part.h,
                stroke: None,
                fill: band.fill,
            });
        }
        // What reaches past the foot of a page a crosstab leaves goes to it.
        let cut = |y: Mm| match part.which {
            Which::Lead | Which::Layer(_) => y.min(part.h),
            _ => y,
        };
        let present = |(o, _): &(&Placed, Option<String>)| part.has(o);
        for (o, id) in band.objects.iter().zip(ids).filter(present) {
            match &o.shape {
                PlannedObject::Text {
                    x,
                    y,
                    w,
                    h,
                    fill,
                    text,
                } => {
                    if fill.is_some() {
                        prims.push(Prim::Rect {
                            x: x0 + x,
                            y: y0 + y,
                            w: *w,
                            h: *h,
                            stroke: None,
                            fill: *fill,
                        });
                    }
                    if let (Some((down, t)), Some(id)) = (text, id) {
                        prims.push(Prim::Frame {
                            lines: self.lines_of(t, &id, 0, 0.0)?,
                            target: id,
                            x: x0 + x,
                            y: y0 + y + down,
                            w: *w,
                        });
                    }
                }
                PlannedObject::Line {
                    from,
                    to,
                    stroke_pt,
                    color,
                } => prims.push(Prim::Line {
                    x1: x0 + from.0,
                    y1: y0 + cut(from.1),
                    x2: x0 + to.0,
                    y2: y0 + cut(to.1),
                    stroke_pt: *stroke_pt,
                    color: *color,
                }),
                PlannedObject::Nested => {}
                PlannedObject::Rect {
                    x,
                    y,
                    w,
                    h,
                    stroke,
                    fill,
                } => prims.push(Prim::Rect {
                    x: x0 + x,
                    y: y0 + y,
                    w: *w,
                    h: cut(y + h) - y,
                    stroke: *stroke,
                    fill: *fill,
                }),
                PlannedObject::Drawing {
                    x,
                    y,
                    w,
                    h,
                    fill,
                    drawing,
                } => {
                    let (x, y) = (x0 + x, y0 + y);
                    if let (Some(Drawing::Table(t)), Some((down, piece))) = (drawing, &part.table) {
                        let h = if part.which == Which::All {
                            *h
                        } else {
                            piece.h
                        };
                        let at = (x, y0 + down);
                        prims.extend(place_piece(piece, t.color(), at, (*w, h, *fill), &row_ids));
                        continue;
                    }
                    if fill.is_some() {
                        prims.push(Prim::Rect {
                            x,
                            y,
                            w: *w,
                            h: *h,
                            stroke: None,
                            fill: *fill,
                        });
                    }
                    match drawing {
                        Some(Drawing::Picture { picture, at, .. }) => prims.push(Prim::Image {
                            target: id,
                            picture: *picture,
                            x: x + at[0],
                            y: y + at[1],
                            w: at[2],
                            h: at[3],
                        }),
                        Some(Drawing::Bars {
                            symbol,
                            at,
                            module,
                            color,
                            caption,
                        }) => {
                            // With its value in print, the bars repeat it.
                            let (target, value) = match caption {
                                Some(c) => (None, id.map(|id| (id, c))),
                                None => (id, None),
                            };
                            prims.push(Prim::Bars {
                                target,
                                x: x + at.0,
                                y: y + at.1,
                                module: *module,
                                symbol: symbol.clone(),
                                color: *color,
                            });
                            if let Some((id, c)) = value {
                                let (down, t) = &**c;
                                prims.push(Prim::Frame {
                                    lines: self.lines_of(t, &id, 0, 0.0)?,
                                    target: id,
                                    x,
                                    y: y + down,
                                    w: *w,
                                });
                            }
                        }
                        Some(Drawing::Chart(drawn)) => prims.push(Prim::Chart {
                            target: id,
                            x,
                            y,
                            w: *w,
                            h: *h,
                            drawn: drawn.clone(),
                        }),
                        Some(Drawing::Table(_)) | None => {}
                    }
                }
            }
        }
        self.page_mut().items.extend(prims);
        Ok(())
    }

    /// Write the rows of a crosstab into the content, and say what they are
    /// called there. A header said before is furniture, as a page's is.
    fn push_piece(&mut self, piece: &Piece, artifact: bool) -> Result<Vec<String>> {
        let mut ids = Vec::with_capacity(piece.rows.len());
        for r in &piece.rows {
            if r.opens && !artifact {
                self.doc.open_table = None;
            }
            ids.push(match artifact || r.repeated {
                true => self.push_text("p".to_string(), r.cells.join(" "), true),
                false => self.push_row(r.header, r.cells.clone())?,
            });
        }
        Ok(ids)
    }

    /// Lines of one planned text, as lines of positioned runs.
    ///
    /// `char_offset` shifts every range (a cell's text sits inside its row's
    /// joined text); `x_offset` shifts every run's horizontal position (the
    /// column's left edge inside the frame).
    fn lines_of(
        &self,
        t: &PlannedText,
        target: &str,
        char_offset: usize,
        x_offset: Mm,
    ) -> Result<Vec<LineOut>> {
        let chars: Vec<char> = t.text.chars().collect();
        let mut out = Vec::with_capacity(t.spans.len());
        for (k, span) in t.spans.iter().enumerate() {
            if span.is_empty() {
                continue;
            }
            let text: String = chars[span.start..span.end].iter().collect();
            let w = self.faces.width(&t.style.font, t.style.size_pt, &text)?;
            let x = x_offset
                + match t.align {
                    Align::Left => 0.0,
                    Align::Center => (t.width - w) / 2.0,
                    Align::Right => t.width - w,
                };
            out.push(LineOut {
                y: t.metrics.ascent + t.leading * k as f64,
                runs: vec![RunOut {
                    target: target.to_string(),
                    start: char_offset + span.start,
                    end: char_offset + span.end,
                    font: t.style.font.clone(),
                    size_pt: t.style.size_pt,
                    color: t.style.color,
                    x: Some(x),
                }],
            });
        }
        Ok(out)
    }

    /// Append a row to the open table, opening one if needed.
    fn push_row(&mut self, header: bool, cells: Vec<String>) -> Result<String> {
        let idx = match self.doc.open_table {
            Some(i) => i,
            None => {
                self.doc.next_table += 1;
                let id = format!("t{}", self.doc.next_table);
                self.doc.content.push(El::Table {
                    id,
                    rows: Vec::new(),
                });
                let i = self.doc.content.len() - 1;
                self.doc.open_table = Some(i);
                i
            }
        };
        let El::Table { id: table_id, rows } = &mut self.doc.content[idx] else {
            return Err(Error::new("internal: open table is not a table"));
        };
        let row_id = format!("{table_id}-r{}", rows.len() + 1);
        rows.push(RowEl {
            id: row_id.clone(),
            header,
            cells,
        });
        Ok(row_id)
    }

    fn page_mut(&mut self) -> &mut PageOut {
        let page = self.doc.page - 1;
        &mut self.doc.pages[page]
    }
}

// -------------------------------------------------------------------- plans

/// A height being added up, and where to stop: past the limit, how much more
/// there is changes nothing.
struct Measure {
    h: Mm,
    limit: Mm,
}

impl Measure {
    fn new(limit: Mm) -> Measure {
        Measure { h: 0.0, limit }
    }

    fn over(&self) -> bool {
        self.h > self.limit
    }
}

/// An item, measured and resolved, but not yet placed. Planning is separate
/// from emitting because the engine has to know an item's height *before* it
/// decides which page the item is on.
enum Plan {
    Nothing,
    Text(PlannedText),
    Row {
        header: bool,
        cells: Vec<PlannedCell>,
    },
    Rule {
        stroke_pt: f64,
        color: Color,
        w: Mm,
    },
    Space {
        h: Mm,
    },
}

struct PlannedText {
    style: Style,
    align: Align,
    /// Line advance in millimetres.
    leading: Mm,
    metrics: Metrics,
    spans: Vec<Span>,
    text: String,
    /// The box this text was wrapped to.
    width: Mm,
}

impl PlannedText {
    fn height(&self) -> Mm {
        let lines = self.spans.len().max(1) as f64;
        self.metrics.height() + self.leading * (lines - 1.0)
    }

    /// Keep the lines that fit in `h`, and always the first; true when that
    /// lost some. The text is cut with them, so the content layer never
    /// holds words the page does not show.
    fn cut_to(&mut self, h: Mm) -> bool {
        let more = ((h - self.metrics.height() + EPS) / self.leading).floor();
        let fit = 1 + more.max(0.0) as usize;
        if self.spans.len() <= fit {
            return false;
        }
        self.spans.truncate(fit);
        let end = self.spans.last().map_or(0, |s| s.end);
        self.text = self.text.chars().take(end).collect();
        true
    }
}

/// A free-placement band, measured. Coordinates are inside the band.
struct PlannedBand {
    h: Mm,
    fill: Option<Color>,
    /// In template order.
    objects: Vec<Placed>,
    /// Indices into `objects`, top to bottom then left to right.
    reading_order: Vec<usize>,
    /// Template lines of the text boxes that lost some text.
    cuts: Vec<usize>,
    /// Template lines of the pictures, barcodes and charts with something wrong.
    faults: Vec<(usize, String)>,
    /// Its subreports, in reading order, and where each row of them ends.
    nested: Vec<Nested>,
    ends: Vec<Mm>,
}

/// A subreport of a placed band.
struct Nested {
    /// Which of the band's items it is.
    item: usize,
    /// Which row of subreports it is in.
    layer: usize,
    x: Mm,
    y: Mm,
    /// How tall its box is, and how tall it comes out.
    least: Mm,
    h: Mm,
}

impl Nested {
    fn of<'b>(&self, band: &'b Band) -> Option<(&'b SubreportBox, usize)> {
        match band.items.get(self.item) {
            Some(Item::Object(Object {
                shape: Shape::Subreport(s),
                line,
                ..
            })) => Some((s, *line)),
            _ => None,
        }
    }
}

/// Put subreports in rows, those side by side in the same one, and say where
/// each row ends as designed.
fn layers(nested: &mut [(usize, Nested)]) -> Vec<Mm> {
    nested.sort_by(|(_, a), (_, b)| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    let mut ends: Vec<Mm> = Vec::new();
    for (_, n) in nested {
        let bottom = n.y + n.least;
        match ends.last_mut().filter(|end| n.y < **end - EPS) {
            Some(end) => *end = end.max(bottom),
            None => ends.push(bottom),
        }
        n.layer = ends.len() - 1;
    }
    ends
}

struct Placed {
    shape: PlannedObject,
    /// Whether it stands under the crosstab of its band, and so after it.
    below: bool,
    /// How many rows of subreports it stands under.
    layer: usize,
}

impl Placed {
    /// Where its crosstab starts and ends, if it is one with something in it.
    fn table(&self) -> Option<(Mm, Mm, &Table)> {
        match &self.shape {
            PlannedObject::Drawing {
                y,
                h,
                drawing: Some(Drawing::Table(t)),
                ..
            } => Some((*y, y + h, t)),
            _ => None,
        }
    }
}

impl PlannedBand {
    fn table(&self) -> Option<(Mm, Mm, &Table)> {
        self.objects.iter().find_map(Placed::table)
    }

    /// How far down some of the objects go, but for the crosstab.
    fn bottom(&self, which: impl Fn(&Placed) -> bool) -> Mm {
        let own = self.objects.iter().filter(|o| which(o));
        let own = own.filter(|o| o.table().is_none());
        own.map(|o| match &o.shape {
            PlannedObject::Text { y, h, .. }
            | PlannedObject::Rect { y, h, .. }
            | PlannedObject::Drawing { y, h, .. } => y + h,
            PlannedObject::Line { from, to, .. } => from.1.max(to.1),
            PlannedObject::Nested => 0.0,
        })
        .fold(0.0, f64::max)
    }
}

/// What of a placed band goes on a page.
struct Portion {
    which: Which,
    /// What of its crosstab, and how far down.
    table: Option<(Mm, Piece)>,
    /// How much of the band is on the pages before.
    up: Mm,
    h: Mm,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    All,
    /// All but what is below the crosstab.
    Lead,
    Table,
    /// What is below it.
    Rest,
    /// What stands under this many rows of subreports.
    Layer(usize),
}

impl Portion {
    fn whole(band: &PlannedBand) -> Portion {
        let table = band.table();
        Portion {
            which: Which::All,
            table: table.map(|(y, _, t)| (y, t.piece(Cursor::default(), Mm::INFINITY).0)),
            up: 0.0,
            h: band.h,
        }
    }

    fn has(&self, o: &Placed) -> bool {
        match self.which {
            Which::All => true,
            Which::Lead => !o.below,
            Which::Table => o.table().is_some(),
            Which::Rest => o.below,
            Which::Layer(k) => o.layer == k,
        }
    }
}

/// What of a crosstab is on a page, ready to draw at `at` in a box this wide
/// and tall, and of this colour: that, then the lines, then the text.
fn place_piece(
    piece: &Piece,
    color: Color,
    (x, y): (Mm, Mm),
    (w, h, fill): (Mm, Mm, Option<Color>),
    ids: &[String],
) -> Vec<Prim> {
    let own = fill.map(|c| ([0.0, 0.0, w, h], c));
    let fills = own.into_iter().chain(piece.fills.iter().copied());
    let mut out: Vec<Prim> = fills
        .map(|([left, top, w, h], c)| Prim::Rect {
            x: x + left,
            y: y + top,
            w,
            h,
            stroke: None,
            fill: Some(c),
        })
        .collect();
    out.extend(
        piece
            .lines
            .iter()
            .map(|([x1, y1, x2, y2], thick)| Prim::Line {
                x1: x + x1,
                y1: y + y1,
                x2: x + x2,
                y2: y + y2,
                stroke_pt: thick / MM_PER_PT,
                color,
            }),
    );
    for (r, id) in piece.rows.iter().zip(ids) {
        // Where each cell starts in the row's plain text.
        let mut starts = Vec::with_capacity(r.cells.len());
        let mut at = 0;
        for c in &r.cells {
            starts.push(at);
            at += c.chars().count() + 1;
        }
        let line = |t: &crosstab::Text| LineOut {
            y: t.y,
            runs: vec![RunOut {
                target: id.clone(),
                start: starts[t.cell] + t.start,
                end: starts[t.cell] + t.end,
                font: t.font.clone(),
                size_pt: t.size_pt,
                color: t.color,
                x: Some(t.x),
            }],
        };
        out.push(Prim::Frame {
            target: id.clone(),
            x,
            y: y + r.y,
            w: r.w,
            lines: r.texts.iter().map(line).collect(),
        });
    }
    out
}

/// A picture, barcode or chart ready to draw, and what is wrong with it even so; or
/// nothing to draw; or why it cannot be.
type Drawn = std::result::Result<Option<(Drawing, Option<String>)>, String>;

/// Coordinates are inside the object's box.
enum Drawing {
    Picture {
        picture: usize,
        /// Left, top, width, height.
        at: [Mm; 4],
        alt: String,
    },
    Bars {
        symbol: Symbol,
        at: (Mm, Mm),
        module: (Mm, Mm),
        color: Color,
        /// How far down the value is, and the value.
        caption: Option<Box<(Mm, PlannedText)>>,
    },
    Chart(chart::Drawn),
    Table(Box<Table>),
}

enum PlannedObject {
    Drawing {
        x: Mm,
        y: Mm,
        w: Mm,
        h: Mm,
        fill: Option<Color>,
        drawing: Option<Drawing>,
    },
    Text {
        x: Mm,
        y: Mm,
        w: Mm,
        h: Mm,
        fill: Option<Color>,
        /// How far down its box the text starts, and the text.
        text: Option<(Mm, PlannedText)>,
    },
    /// A subreport, which prints by itself.
    Nested,
    Line {
        from: (Mm, Mm),
        to: (Mm, Mm),
        stroke_pt: f64,
        color: Color,
    },
    Rect {
        x: Mm,
        y: Mm,
        w: Mm,
        h: Mm,
        stroke: Option<(f64, Color)>,
        fill: Option<Color>,
    },
}

/// How far down growing text boxes pushed each height of a band: designed
/// bottom edges of the boxes that grew, with how far each one moved.
#[derive(Default)]
struct Growth(Vec<(Mm, Mm)>);

impl Growth {
    fn add(&mut self, bottom: Mm, moved: Mm) {
        self.0.push((bottom, moved));
    }

    /// The push at a designed height `y`: the furthest any box above went.
    /// Boxes side by side push by the taller, not by their sum.
    fn at(&self, y: Mm) -> Mm {
        let above = self.0.iter().filter(|(bottom, _)| *bottom <= y + EPS);
        above.map(|(_, moved)| *moved).fold(0.0, f64::max)
    }
}

struct PlannedCell {
    /// Left edge inside the row's frame.
    x: Mm,
    text: PlannedText,
}

impl Plan {
    fn height(&self) -> Mm {
        match self {
            Plan::Nothing => 0.0,
            Plan::Text(t) => t.height(),
            // A row is as tall as its tallest cell; cells wrap independently
            // at their own widths.
            Plan::Row { cells, .. } => cells.iter().map(|c| c.text.height()).fold(0.0, f64::max),
            // A rule takes its own thickness, so the next item does not sit
            // on top of it.
            Plan::Rule { stroke_pt, .. } => stroke_pt * MM_PER_PT,
            Plan::Space { h } => *h,
        }
    }
}

/// Character offset of each cell inside the row's joined plain text.
fn cell_offsets(cells: &[PlannedCell]) -> Vec<usize> {
    let mut out = Vec::with_capacity(cells.len());
    let mut at = 0usize;
    for c in cells {
        out.push(at);
        at += c.text.text.chars().count() + 1; // the joining space
    }
    out
}
