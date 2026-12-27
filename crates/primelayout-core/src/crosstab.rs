//! Crosstabs: records in, a table with rows and columns of their own out
//! (SPEC §6.10).
//!
//! Three steps. [`read`] turns records into lines of printed cells, [`lay`]
//! gives those cells widths and heights, and [`Table::piece`] hands out as
//! much of the result as a page has room for. Everything is in millimetres
//! from the object's top left corner, and the page writers only place it.

use std::collections::HashMap;
use std::ops::Range;

use serde_json::Value;

use crate::chart::{over, split, Measure};
use crate::compile::resolve;
use crate::error::Result;
use crate::expr::{self, Scope};
use crate::format;
use crate::measure::{Faces, Metrics};
use crate::model::*;
use crate::sets::{directed, how_many, Key};

/// Cells one crosstab works out at most.
const MAX_VALUES: usize = 100_000;

const PAD_X: Mm = 1.2;
const PAD_Y: Mm = 0.8;
const HAIR: Mm = 0.15;
/// Under the headers.
const THICK: Mm = 0.35;
/// Between the columns that fit and those that go on below.
const APART: Mm = 4.0;
/// A heading wider than this wraps rather than widen its column.
const WIDE_HEAD: Mm = 25.0;
/// Text measured and then wrapped to that same width must not wrap.
const SLACK: Mm = 0.01;
const EPS: Mm = 1e-6;

/// The styles of a crosstab, looked up.
pub struct Styles {
    pub cell: Style,
    pub head: Style,
    pub total: Style,
}

/// A crosstab, measured: which of it goes on what page is still open.
#[derive(Debug)]
pub struct Table {
    /// Its columns, in as many parts as it takes to fit them across.
    parts: Vec<Part>,
    grid: Grid,
    color: Color,
}

#[derive(Debug)]
struct Part {
    /// Where each column starts, and where the last one ends.
    edges: Vec<Mm>,
    /// How many of them are for what the rows are called.
    names: usize,
    heads: Vec<Row>,
    head_fill: Option<Color>,
    head_h: Mm,
    /// Edges the lines of the header draw: down from, to and across at;
    /// across from, to and down at.
    head_down: Vec<(Mm, Mm, Mm)>,
    head_across: Vec<(Mm, Mm, Mm)>,
    rows: Vec<Row>,
}

#[derive(Debug, Default)]
struct Row {
    /// As the content has it, one text for each column.
    cells: Vec<String>,
    texts: Vec<Text>,
    h: Mm,
    fill: Option<Color>,
    /// A total, which does not start a page alone.
    total: bool,
    /// The first column in which it says something the row above did not:
    /// the line over it starts there.
    from: usize,
    /// The columns its name runs over.
    span: Range<usize>,
    /// The same row where a page starts, with the names above it said again.
    again: Option<Box<Row>>,
}

/// One line of the text of a cell.
#[derive(Debug, Clone)]
pub struct Text {
    pub cell: usize,
    /// Of the cell's characters.
    pub start: usize,
    pub end: usize,
    /// Where it starts, and its baseline.
    pub x: Mm,
    pub y: Mm,
    pub font: String,
    pub size_pt: f64,
    pub color: Color,
}

/// Where a table has got to: part and row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cursor(usize, usize);

/// What goes on one page.
#[derive(Debug, Default)]
pub struct Piece {
    pub h: Mm,
    /// Left, top, width, height.
    pub fills: Vec<([Mm; 4], Color)>,
    /// From, to, thickness.
    pub lines: Vec<([Mm; 4], Mm)>,
    pub rows: Vec<PieceRow>,
}

#[derive(Debug)]
pub struct PieceRow {
    pub y: Mm,
    pub w: Mm,
    pub header: bool,
    /// A header said before, on another page.
    pub repeated: bool,
    /// The first row of a table of its own.
    pub opens: bool,
    pub cells: Vec<String>,
    /// `y` is from this row's top.
    pub texts: Vec<Text>,
}

/// The table; or nothing to print; or why it cannot be.
pub type Planned = std::result::Result<Option<Table>, String>;

/// Work a crosstab out. The outer error is the template's, the inner one
/// this data's.
pub fn plan(
    c: &CrosstabBox,
    styles: &Styles,
    scope: &Scope,
    faces: &Faces,
    line: usize,
) -> Result<Planned> {
    let grid = match read(c, scope, line)? {
        Ok(g) if g.rows.is_empty() => return Ok(Ok(None)),
        Ok(g) => g,
        Err(message) => return Ok(Err(message)),
    };
    Layout {
        c,
        data: &grid,
        cell: Face::new(&styles.cell, faces)?,
        head: Face::new(&styles.head, faces)?,
        total: Face::new(&styles.total, faces)?,
        faces,
    }
    .lay()
    .map(|t| Ok(Some(t)))
}

// ------------------------------------------------------------------ the data

struct Data {
    /// What the rows are called: one heading for each `row`.
    names: Vec<String>,
    values: Vec<String>,
    columns: Vec<Line>,
    rows: Vec<Line>,
    /// By row, then column, then value.
    shown: Vec<Vec<String>>,
}

/// A row or a column.
struct Line {
    /// What it is called at each level, outermost first. One shorter than
    /// there are levels is a total, or what `others:` put together.
    path: Vec<String>,
    total: bool,
    /// The lines that are not totals it covers: itself, or those it adds up.
    leaves: Range<usize>,
}

/// Records that go together, and how they divide further.
struct Node {
    name: String,
    /// Indices of records, in the order they came.
    records: Vec<usize>,
    inner: Vec<Node>,
}

struct Reader<'a> {
    scope: &'a Scope<'a>,
    rows: &'a [Value],
}

impl Reader<'_> {
    fn some(&self, records: &[usize]) -> Vec<Value> {
        records.iter().map(|&i| self.rows[i].clone()).collect()
    }

    /// Divide records by an axis and the ones inside it. Goes as deep as
    /// there are axes, which the parser limits.
    fn divide(&self, records: &[usize], axes: &[Axis]) -> Result<Vec<Node>> {
        let Some((axis, inner)) = axes.split_first() else {
            return Ok(Vec::new());
        };
        // What prints the same goes together, and in the order of what it
        // was before the filters that only say how: months by their date.
        let (raw, _) = split(&axis.by);
        let mut at: HashMap<String, usize> = HashMap::new();
        let mut parts: Vec<(Node, Key, Key)> = Vec::new();
        for &i in records {
            let scope = self.scope.with_row(&self.rows[i]);
            let name = expr::eval_to_string(&axis.by, &scope, axis.line)?;
            let name = name.trim().to_string();
            let key = Key::new(expr::eval(&raw, &scope, axis.line)?);
            match at.get(&name) {
                Some(&p) => {
                    let (node, low, high) = &mut parts[p];
                    node.records.push(i);
                    if key.cmp(low).is_lt() {
                        *low = key;
                    } else if key.cmp(high).is_gt() {
                        *high = key;
                    }
                }
                None => {
                    at.insert(name.clone(), parts.len());
                    let node = Node {
                        name,
                        records: vec![i],
                        inner: Vec::new(),
                    };
                    parts.push((node, key.clone(), key));
                }
            }
        }

        let desc = axis.order == Order::Desc;
        if axis.order != Order::Unsorted {
            let by_key = desc && axis.order_by.is_none();
            parts.sort_by(|a, b| a.1.cmp(&b.1));
            // Where one runs into the next — the Januaries of two years —
            // there is no such order, and they go by name.
            if parts.windows(2).any(|w| w[0].2.cmp(&w[1].1).is_ge()) {
                for (n, low, _) in &mut parts {
                    *low = Key::new(Value::String(n.name.clone()));
                }
                parts.sort_by(|a, b| a.1.cmp(&b.1));
            }
            if by_key {
                parts.reverse();
            }
        }
        let mut nodes: Vec<Node> = parts.into_iter().map(|(n, ..)| n).collect();
        if let Some(e) = &axis.order_by {
            let mut placed = Vec::with_capacity(nodes.len());
            for n in nodes {
                let own = self.some(&n.records);
                let key = Key::new(expr::eval(e, &over(&own, self.scope), axis.line)?);
                placed.push((key, n));
            }
            placed.sort_by(|(a, _), (b, _)| directed(a.cmp(b), desc));
            nodes = placed.into_iter().map(|(_, n)| n).collect();
        }

        let keep = how_many(axis.first.as_ref(), self.scope, axis.line)?;
        let rest = nodes.split_off(keep.min(nodes.len()));
        for n in &mut nodes {
            n.inner = self.divide(&n.records, inner)?;
            // What was left out inside is not of this one either.
            if !inner.is_empty() {
                n.records = together(&n.inner);
            }
        }
        if let Some(e) = axis.others.as_ref().filter(|_| !rest.is_empty()) {
            nodes.push(Node {
                name: expr::eval_to_string(e, self.scope, axis.line)?,
                records: together(&rest),
                inner: Vec::new(),
            });
        }
        Ok(nodes)
    }

    /// The lines an axis prints, totals after what they add up.
    fn lines(
        &self,
        nodes: &[Node],
        axes: &[Axis],
        path: &[String],
        out: &mut Vec<Line>,
        leaves: &mut Vec<Vec<usize>>,
    ) -> Result<()> {
        let Some((axis, deeper)) = axes.split_first() else {
            return Ok(());
        };
        let start = leaves.len();
        let named = |name: &str| {
            let own = std::iter::once(name.to_string());
            path.iter().cloned().chain(own).collect::<Vec<_>>()
        };
        for n in nodes {
            if n.inner.is_empty() {
                out.push(Line {
                    path: named(&n.name),
                    total: false,
                    leaves: leaves.len()..leaves.len() + 1,
                });
                leaves.push(n.records.clone());
            } else {
                self.lines(&n.inner, deeper, &named(&n.name), out, leaves)?;
            }
        }
        if let Some(e) = axis.total.as_ref().filter(|_| !nodes.is_empty()) {
            let own = self.some(&together(nodes));
            let name = expr::eval_to_string(e, &over(&own, self.scope), axis.line)?;
            out.push(Line {
                path: named(name.trim()),
                total: true,
                leaves: start..leaves.len(),
            });
        }
        Ok(())
    }
}

fn together(nodes: &[Node]) -> Vec<usize> {
    let mut all: Vec<usize> = nodes.iter().flat_map(|n| &n.records).copied().collect();
    all.sort_unstable();
    all
}

fn read(c: &CrosstabBox, scope: &Scope, line: usize) -> Result<std::result::Result<Data, String>> {
    let source = c.source.as_ref();
    let source = source.map(|e| expr::rows_at(e, scope, line)).transpose()?;
    let records: &[Value] = source.as_deref().unwrap_or(scope.rows);
    let reader = Reader {
        scope,
        rows: records,
    };
    let all: Vec<usize> = (0..records.len()).collect();
    let axis = |axes: &[Axis]| -> Result<(Vec<Line>, Vec<Vec<usize>>)> {
        let nodes = reader.divide(&all, axes)?;
        let (mut lines, mut leaves) = (Vec::new(), Vec::new());
        reader.lines(&nodes, axes, &[], &mut lines, &mut leaves)?;
        Ok((lines, leaves))
    };
    let (rows, row_leaves) = axis(&c.rows)?;
    let (columns, column_leaves) = match c.columns.is_empty() {
        // One column of everything, with nothing to call it.
        true => {
            let one = Line {
                path: Vec::new(),
                total: false,
                leaves: 0..1,
            };
            (vec![one], vec![all])
        }
        false => axis(&c.columns)?,
    };
    let count = rows.len().saturating_mul(columns.len() * c.values.len());
    if count > MAX_VALUES {
        return Ok(Err(format!(
            "{count} values are too many for one crosstab (at most {MAX_VALUES}): \
             group them, or add `first:`"
        )));
    }

    let mut column_of: Vec<Option<usize>> = vec![None; records.len()];
    for (k, leaf) in column_leaves.iter().enumerate() {
        leaf.iter().for_each(|&i| column_of[i] = Some(k));
    }
    let cross = |leaves: &[Vec<usize>]| -> Vec<Vec<usize>> {
        let mut by_column = vec![Vec::new(); column_leaves.len()];
        for &i in leaves.iter().flatten() {
            if let Some(k) = column_of[i] {
                by_column[k].push(i);
            }
        }
        by_column
    };
    let pick = |by_column: &[Vec<usize>], span: &Range<usize>| -> Vec<Value> {
        let mut some: Vec<usize> = by_column[span.clone()].concat();
        some.sort_unstable();
        reader.some(&some)
    };
    let measures: Vec<Measure> = c
        .values
        .iter()
        .map(|v| Measure::new(&v.of, v.line))
        .collect();
    let whole = 0..column_leaves.len();
    let everything = cross(&row_leaves);
    // What shares of a column, and of all, are of.
    let mut column_wholes = Vec::with_capacity(c.values.len());
    let mut wholes = Vec::with_capacity(c.values.len());
    for (v, m) in c.values.iter().zip(&measures) {
        let mut each = Vec::new();
        if v.share == Some(Share::Column) {
            for col in &columns {
                each.push(m.of(&pick(&everything, &col.leaves), scope)?);
            }
        }
        column_wholes.push(each);
        wholes.push(match v.share {
            Some(Share::All) => m.of(&pick(&everything, &whole), scope)?,
            _ => None,
        });
    }

    let mut shown = Vec::with_capacity(rows.len());
    for r in &rows {
        let by_column = cross(&row_leaves[r.leaves.clone()]);
        let own = pick(&by_column, &whole);
        let mut row_wholes = Vec::with_capacity(c.values.len());
        for (v, m) in c.values.iter().zip(&measures) {
            row_wholes.push(match v.share {
                Some(Share::Row) => m.of(&own, scope)?,
                _ => None,
            });
        }
        let mut cells = Vec::with_capacity(columns.len() * c.values.len());
        for (k, col) in columns.iter().enumerate() {
            let own = pick(&by_column, &col.leaves);
            for (i, (v, m)) in c.values.iter().zip(&measures).enumerate() {
                let n = m.of(&own, scope)?;
                let of = match v.share {
                    None => {
                        cells.push(m.show(n, scope)?);
                        continue;
                    }
                    Some(Share::Row) => row_wholes[i],
                    Some(Share::Column) => column_wholes[i][k],
                    Some(Share::All) => wholes[i],
                };
                let share = n.zip(of).filter(|(_, of)| *of != 0.0);
                cells.push(match share.map(|(n, of)| n / of * 100.0) {
                    None => String::new(),
                    Some(s) if m.filters.is_empty() => {
                        format!("{}%", format::number(s, 1, true, scope.locale))
                    }
                    s => format!("{}%", m.show(s, scope)?),
                });
            }
        }
        shown.push(cells.iter().map(|c| tidy(c)).collect());
    }

    let tidied = |lines: Vec<Line>| -> Vec<Line> {
        let tidy_all = |l: Line| Line {
            path: l.path.iter().map(|p| tidy(p)).collect(),
            ..l
        };
        lines.into_iter().map(tidy_all).collect()
    };
    let mut names = Vec::with_capacity(c.rows.len());
    for a in &c.rows {
        names.push(resolve(&a.name, scope, a.line)?);
    }
    let mut values = Vec::with_capacity(c.values.len());
    for v in &c.values {
        values.push(resolve(&v.name, scope, v.line)?);
    }
    Ok(Ok(Data {
        names,
        values,
        columns: tidied(columns),
        rows: tidied(rows),
        shown,
    }))
}

/// Control characters would break the line the content keeps a cell on.
fn tidy(s: &str) -> String {
    let flat = s.chars().map(|c| if c.is_control() { ' ' } else { c });
    flat.collect::<String>().trim().to_string()
}

// --------------------------------------------------------------- the drawing

/// A style with what it measures.
struct Face<'a> {
    style: &'a Style,
    metrics: Metrics,
    leading: Mm,
}

impl<'a> Face<'a> {
    fn new(style: &'a Style, faces: &Faces) -> Result<Face<'a>> {
        Ok(Face {
            style,
            metrics: faces.metrics(&style.font, style.size_pt)?,
            leading: style.size_pt * style.leading * MM_PER_PT,
        })
    }

    fn width(&self, text: &str, faces: &Faces) -> Result<Mm> {
        faces.width(&self.style.font, self.style.size_pt, text)
    }
}

struct Layout<'a> {
    c: &'a CrosstabBox,
    data: &'a Data,
    cell: Face<'a>,
    head: Face<'a>,
    total: Face<'a>,
    faces: &'a Faces<'a>,
}

/// A text wrapped in its cell, from the cell's top.
struct Block {
    texts: Vec<Text>,
    h: Mm,
}

impl Layout<'_> {
    fn lay(&self) -> Result<Table> {
        let names = self.name_widths()?;
        let values = self.value_widths(self.c.w - names.iter().sum::<Mm>())?;
        let room = self.c.w - names.iter().sum::<Mm>();

        // As many columns as fit, and the values of one stay together.
        let each = self.c.values.len();
        let mut spans: Vec<Range<usize>> = Vec::new();
        let mut used = 0.0;
        for k in 0..self.data.columns.len() {
            let own: Mm = values[k * each..(k + 1) * each].iter().sum();
            match spans.last_mut().filter(|_| used + own <= room + EPS) {
                Some(last) => {
                    last.end = k + 1;
                    used += own;
                }
                None => {
                    spans.push(k..k + 1);
                    used = own;
                }
            }
        }
        let spare = match (self.c.stretch, spans.len()) {
            (true, 1) => (room - used).max(0.0) / values.len() as f64,
            _ => 0.0,
        };

        let mut parts = Vec::with_capacity(spans.len());
        for span in spans {
            let mut edges = vec![0.0];
            let own = values[span.start * each..span.end * each].iter();
            for w in names.iter().copied().chain(own.map(|w| w + spare)) {
                edges.push(edges.last().unwrap_or(&0.0) + w);
            }
            parts.push(self.part(span, edges)?);
        }
        Ok(Table {
            parts,
            grid: self.c.grid,
            color: self.c.color,
        })
    }

    /// How wide the columns with what the rows are called are: as they need,
    /// but together no more than half the box.
    fn name_widths(&self) -> Result<Vec<Mm>> {
        let levels = self.c.rows.len();
        let mut wide = vec![0.0; levels];
        for (i, name) in self.data.names.iter().enumerate() {
            wide[i] = self.head.width(name, self.faces)?;
        }
        for r in &self.data.rows {
            let last = r.path.len() - 1;
            for (i, name) in r.path.iter().enumerate() {
                let own = i == last;
                let face = if r.total && own {
                    &self.total
                } else {
                    &self.cell
                };
                // One that runs over the columns beside it has their room.
                if !own || last + 1 == levels {
                    wide[i] = f64::max(wide[i], face.width(name, self.faces)?);
                }
            }
        }
        wide.iter_mut().for_each(|w| *w += 2.0 * PAD_X + SLACK);
        for r in self.data.rows.iter().filter(|r| r.path.len() < levels) {
            let at = r.path.len() - 1;
            let face = if r.total { &self.total } else { &self.cell };
            let needs = face.width(&r.path[at], self.faces)? + 2.0 * PAD_X + SLACK;
            let has: Mm = wide[at..].iter().sum();
            wide[levels - 1] += (needs - has).max(0.0);
        }
        // Too wide: the widest give way first.
        let room = self.c.w / 2.0;
        let mut sorted = wide.clone();
        sorted.sort_by(f64::total_cmp);
        let mut left = room;
        for (i, w) in sorted.iter().enumerate() {
            let fair = left / (levels - i) as f64;
            if *w > fair {
                wide.iter_mut().for_each(|w| *w = w.min(fair));
                break;
            }
            left -= w;
        }
        Ok(wide)
    }

    /// How wide every column of values is. Those of the same value are all
    /// alike, but for the totals, which hold longer numbers. Where that is
    /// too much to fit across, each is as narrow as what it holds.
    fn value_widths(&self, room: Mm) -> Result<Vec<Mm>> {
        let each = self.c.values.len();
        let count = self.data.columns.len() * each;
        let total = |k: usize| self.data.columns[k / each].total;
        let mut narrow = vec![0.0_f64; count];
        for (r, cells) in self.data.rows.iter().zip(&self.data.shown) {
            for (k, text) in cells.iter().enumerate() {
                let face = if r.total || total(k) {
                    &self.total
                } else {
                    &self.cell
                };
                narrow[k] = narrow[k].max(face.width(text, self.faces)?);
            }
        }
        let several = self.names_values();
        let mut wide = narrow.clone();
        for k in 0..count {
            let heads = [
                several.then(|| self.data.values[k % each].as_str()),
                // Over several values a name has all of their room.
                self.data.columns[k / each]
                    .path
                    .last()
                    .map(String::as_str)
                    .filter(|_| each == 1),
            ];
            for head in heads.into_iter().flatten() {
                for word in head.split(' ') {
                    narrow[k] = narrow[k].max(self.head.width(word, self.faces)?);
                }
                wide[k] = wide[k].max(self.head.width(head, self.faces)?.min(WIDE_HEAD));
            }
            wide[k] = wide[k].max(narrow[k]);
        }
        // By value, then whether it is a total.
        let mut kinds = vec![[0.0_f64; 2]; each];
        for (k, w) in wide.iter().enumerate() {
            let kind = &mut kinds[k % each][usize::from(total(k))];
            *kind = kind.max(*w);
        }
        // Whatever it holds, one column and its values fit across.
        let whole = |w: Mm| {
            let w = w + 2.0 * PAD_X + SLACK;
            w.max(self.c.cell.unwrap_or(0.0)).min(room / each as f64)
        };
        let even: Vec<Mm> = (0..count)
            .map(|k| whole(kinds[k % each][usize::from(total(k))]))
            .collect();
        if even.iter().sum::<Mm>() <= room + EPS {
            return Ok(even);
        }
        Ok(narrow.into_iter().map(whole).collect())
    }

    /// Whether the values are named over their columns. One by itself is
    /// what the whole table is about.
    fn names_values(&self) -> bool {
        self.c.values.len() > 1 || self.c.columns.is_empty()
    }

    /// A text wrapped in a cell that is `x` to `right`, from the cell's top.
    fn block(
        &self,
        text: &str,
        cell: usize,
        (x, right): (Mm, Mm),
        face: &Face,
        align: Align,
    ) -> Result<Block> {
        if text.is_empty() {
            return Ok(Block {
                texts: Vec::new(),
                h: 0.0,
            });
        }
        let (font, size_pt) = (&face.style.font, face.style.size_pt);
        let room = right - x - 2.0 * PAD_X;
        let spans = self.faces.wrap(font, size_pt, text, room.max(SLACK))?;
        let chars: Vec<char> = text.chars().collect();
        let mut texts = Vec::with_capacity(spans.len());
        for (k, s) in spans.iter().enumerate() {
            let own: String = chars[s.start..s.end].iter().collect();
            let spare = room - self.faces.width(font, size_pt, &own)?;
            let shift = match align {
                Align::Left => 0.0,
                Align::Center => spare / 2.0,
                Align::Right => spare,
            };
            texts.push(Text {
                cell,
                start: s.start,
                end: s.end,
                x: x + PAD_X + shift,
                y: PAD_Y + face.metrics.ascent + face.leading * k as f64,
                font: font.clone(),
                size_pt,
                color: face.style.color,
            });
        }
        let h = face.metrics.height() + face.leading * (spans.len() - 1) as f64 + 2.0 * PAD_Y;
        Ok(Block { texts, h })
    }

    fn part(&self, span: Range<usize>, edges: Vec<Mm>) -> Result<Part> {
        let mut part = Part {
            names: self.c.rows.len(),
            heads: Vec::new(),
            head_fill: self.c.head_fill,
            head_h: 0.0,
            head_down: Vec::new(),
            head_across: Vec::new(),
            rows: Vec::with_capacity(self.data.rows.len()),
            edges,
        };
        self.headers(&mut part, &span)?;
        for (i, r) in self.data.rows.iter().enumerate() {
            let above = i.checked_sub(1).map(|i| &self.data.rows[i]);
            let cells = &self.data.shown[i];
            part.rows
                .push(self.row(r, above, cells, &span, &part.edges)?);
        }
        Ok(part)
    }

    fn headers(&self, part: &mut Part, span: &Range<usize>) -> Result<()> {
        struct Head {
            lines: Range<usize>,
            columns: Range<usize>,
            text: String,
            align: Align,
        }
        let (names, each) = (self.c.rows.len(), self.c.values.len());
        let levels = self.c.columns.len();
        let count = levels + usize::from(self.names_values());
        let mut heads: Vec<Head> = Vec::new();
        for (i, name) in self.data.names.iter().enumerate() {
            heads.push(Head {
                lines: 0..count,
                columns: i..i + 1,
                text: name.clone(),
                align: Align::Left,
            });
        }
        let columns = &self.data.columns[span.clone()];
        for level in 0..levels {
            let mut k = 0;
            while k < columns.len() {
                let col = &columns[k];
                let last = level + 1 == col.path.len();
                let alike =
                    |c: &Line| c.path.len() > level + 1 && c.path[..=level] == col.path[..=level];
                // One that ends here is by itself; the others share a name
                // with those beside them.
                let run = match last {
                    true => 1,
                    false => columns[k..].iter().take_while(|c| alike(c)).count().max(1),
                };
                if level < col.path.len() {
                    let wide = run * each > 1;
                    heads.push(Head {
                        lines: level..if last { levels } else { level + 1 },
                        columns: names + k * each..names + (k + run) * each,
                        text: col.path[level].clone(),
                        align: if wide { Align::Center } else { Align::Right },
                    });
                }
                k += run;
            }
        }
        if self.names_values() {
            for k in 0..columns.len() * each {
                heads.push(Head {
                    lines: levels..count,
                    columns: names + k..names + k + 1,
                    text: self.data.values[k % each].clone(),
                    align: Align::Right,
                });
            }
        }

        let mut blocks = Vec::with_capacity(heads.len());
        for h in &heads {
            let sides = (part.edges[h.columns.start], part.edges[h.columns.end]);
            blocks.push(self.block(&h.text, h.columns.start, sides, &self.head, h.align)?);
        }
        let mut tall = vec![self.head.metrics.height() + 2.0 * PAD_Y; count];
        // Those over one line first, so the others know what they have.
        let mut order: Vec<usize> = (0..heads.len()).collect();
        order.sort_by_key(|&i| heads[i].lines.len());
        for i in order {
            let has: Mm = tall[heads[i].lines.clone()].iter().sum();
            tall[heads[i].lines.end - 1] += (blocks[i].h - has).max(0.0);
        }
        let mut tops = vec![0.0];
        for h in &tall {
            tops.push(tops.last().unwrap_or(&0.0) + h);
        }
        part.head_h = tops[count];
        part.heads = tall
            .iter()
            .map(|&h| Row {
                cells: vec![String::new(); part.edges.len() - 1],
                h,
                ..Row::default()
            })
            .collect();
        for (h, block) in heads.into_iter().zip(blocks) {
            // Every name stands on the bottom of its cell.
            let line = h.lines.end - 1;
            let down = tall[line] - block.h;
            let row = &mut part.heads[line];
            row.cells[h.columns.start] = h.text;
            row.texts
                .extend(block.texts.into_iter().map(|t| Text { y: t.y + down, ..t }));
            let (left, right) = (part.edges[h.columns.start], part.edges[h.columns.end]);
            let (top, bottom) = (tops[h.lines.start], tops[h.lines.end]);
            part.head_down.push((top, bottom, right));
            if h.lines.end < count {
                part.head_across.push((left, right, bottom));
            }
        }
        for row in &mut part.heads {
            row.texts.sort_by_key(|t| (t.cell, t.start));
        }
        Ok(())
    }

    fn row(
        &self,
        r: &Line,
        above: Option<&Line>,
        shown: &[String],
        span: &Range<usize>,
        edges: &[Mm],
    ) -> Result<Row> {
        let (names, each) = (self.c.rows.len(), self.c.values.len());
        let last = r.path.len() - 1;
        let known = |i: usize| above.is_some_and(|a| a.path.get(..=i) == r.path.get(..=i));
        let from = (0..last).find(|&i| !known(i)).unwrap_or(last);
        let base = self.cell.metrics.ascent.max(self.total.metrics.ascent);
        let make = |from: usize| -> Result<Row> {
            let mut row = Row {
                cells: vec![String::new(); edges.len() - 1],
                fill: self.c.total_fill.filter(|_| r.total),
                total: r.total,
                from,
                span: last..names,
                h: self.cell.metrics.height() + 2.0 * PAD_Y,
                ..Row::default()
            };
            let mut put = |cell: usize, end: usize, text: &str, face: &Face, align| {
                let block = self.block(text, cell, (edges[cell], edges[end]), face, align)?;
                // A total in larger type stands on the same line.
                let down = base - face.metrics.ascent;
                row.h = row.h.max(block.h + down);
                row.texts
                    .extend(block.texts.into_iter().map(|t| Text { y: t.y + down, ..t }));
                row.cells[cell] = text.to_string();
                Ok(())
            };
            for i in from..=last {
                let own = i == last;
                let face = if r.total && own {
                    &self.total
                } else {
                    &self.cell
                };
                let end = if own { names } else { i + 1 };
                put(i, end, &r.path[i], face, Align::Left)?;
            }
            for (k, column) in span.clone().enumerate() {
                let total = r.total || self.data.columns[column].total;
                let face = if total { &self.total } else { &self.cell };
                for v in 0..each {
                    let (cell, text) = (names + k * each + v, &shown[column * each + v]);
                    put(cell, cell + 1, text, face, Align::Right)?;
                }
            }
            Ok(row)
        };
        let mut row = make(from)?;
        if from > 0 {
            row.again = Some(Box::new(make(0)?));
        }
        Ok(row)
    }
}

// ------------------------------------------------------------- the pagination

impl Table {
    /// How tall all of it is, in one piece.
    pub fn height(&self) -> Mm {
        let apart = APART * (self.parts.len() - 1) as f64;
        let part = |p: &Part| p.head_h + p.rows.iter().map(|r| r.h).sum::<Mm>();
        self.parts.iter().map(part).sum::<Mm>() + apart
    }

    /// The least that can go on a page: the header and one row.
    pub fn least(&self, at: Cursor) -> Mm {
        let part = &self.parts[at.0];
        part.head_h + part.rows[at.1].starting().h
    }

    pub fn is_done(&self, at: Cursor) -> bool {
        at.0 >= self.parts.len()
    }

    /// As much as fits in `room`, starting with `at`, and where the next
    /// piece starts. Always something: the report has to move on.
    pub fn piece(&self, mut at: Cursor, room: Mm) -> (Piece, Cursor) {
        let mut out = Piece::default();
        while let Some(part) = self.parts.get(at.0) {
            let started = !out.rows.is_empty();
            let top = if started { out.h + APART } else { 0.0 };
            if started && top + self.least(at) > room + EPS {
                break;
            }
            let first = at.1;
            let mut end = first + 1;
            let mut h = top + self.least(at);
            while let Some(r) = part.rows.get(end).filter(|r| h + r.h <= room + EPS) {
                h += r.h;
                end += 1;
            }
            // A total goes with something of what it adds up.
            while end < part.rows.len() && part.rows[end].total && end > first + 1 {
                end -= 1;
                if !part.rows[end].total {
                    break;
                }
            }
            self.draw(part, first..end, top, &mut out);
            if end < part.rows.len() {
                return (out, Cursor(at.0, end));
            }
            at = Cursor(at.0 + 1, 0);
        }
        (out, at)
    }

    fn draw(&self, part: &Part, rows: Range<usize>, top: Mm, out: &mut Piece) {
        let w = part.edges[part.edges.len() - 1];
        let all = self.grid == Grid::All;
        let first = rows.start;
        if let Some(fill) = part.head_fill {
            out.fills.push(([0.0, top, w, part.head_h], fill));
        }
        let mut y = top;
        for (i, r) in part.heads.iter().enumerate() {
            out.rows.push(PieceRow {
                y,
                w,
                header: true,
                repeated: first > 0,
                opens: first == 0 && i == 0,
                cells: r.cells.clone(),
                texts: r.texts.clone(),
            });
            y += r.h;
        }
        if all {
            out.lines.push(([0.0, top, w, top], HAIR));
            let down = part.head_down.iter();
            out.lines
                .extend(down.map(|(a, b, x)| ([*x, top + a, *x, top + b], HAIR)));
        }
        if self.grid != Grid::None {
            // A name over several columns has a line under it, to say which.
            let across = part.head_across.iter();
            out.lines
                .extend(across.map(|(a, b, y)| ([*a, top + y, *b, top + y], HAIR)));
            out.lines.push(([0.0, y, w, y], THICK));
        }

        let body = y;
        for i in rows.clone() {
            let row = &part.rows[i];
            let r = if i == first { row.starting() } else { row };
            if let Some(fill) = r.fill {
                let left = part.edges[r.span.start];
                out.fills.push(([left, y, w - left, r.h], fill));
            }
            if self.grid != Grid::None && i > first {
                out.lines.push(([part.edges[r.from], y, w, y], HAIR));
            }
            if all {
                for (k, x) in part.edges[1..part.names].iter().enumerate() {
                    // Not through a name that runs over it.
                    if k < r.span.start {
                        out.lines.push(([*x, y, *x, y + r.h], HAIR));
                    }
                }
            }
            out.rows.push(PieceRow {
                y,
                w,
                header: false,
                repeated: false,
                opens: false,
                cells: r.cells.clone(),
                texts: r.texts.clone(),
            });
            y += r.h;
        }
        if self.grid != Grid::None {
            out.lines.push(([0.0, y, w, y], HAIR));
        }
        if all {
            out.lines.push(([0.0, top, 0.0, y], HAIR));
            for x in &part.edges[part.names..] {
                out.lines.push(([*x, body, *x, y], HAIR));
            }
        }
        out.h = y;
    }

    pub fn color(&self) -> Color {
        self.color
    }
}

impl Row {
    fn starting(&self) -> &Row {
        self.again.as_deref().unwrap_or(self)
    }
}
