# How the engine works

[SPEC.md](../SPEC.md) says what a template means. This says how the reference
implementation gets from a template to a PDF or HTML report, and why it is
built the way it is. It is a companion to the code, not a second
specification: where the two disagree, the specification wins and the code is
wrong.

## The pipeline

```
  invoice.plyt ──parse──▶ Template ────┐                 ┌─pdf.rs──▶ invoice.pdf
                                       ├──compile──▶ Out ┼─html.rs─▶ invoice.html
  invoice.json ──serde──▶ Value ───────┤                 └─check.rs▶ warnings
                                       │
  Inter.ttf ─────────────▶ FontStore ──┘
```

| Stage     | Module        | Produces                                        |
|-----------|---------------|-------------------------------------------------|
| parse     | `parse.rs`    | `Template` — bands, styles, fonts, page setup   |
| bind      | `expr.rs`     | Values, per band instance                       |
| prepare   | `params.rs`, `sets.rs` | Parameter values; records filtered, sorted, grouped |
| measure   | `measure.rs`  | Glyphs, advances, ascents, wrap points          |
| draw codes| `barcode.rs`, `qr.rs` | A value as modules, dark or not          |
| chart     | `chart.rs`            | Records as shapes and labels, in mm      |
| crosstab  | `crosstab.rs`         | Records as a table, cut to fit the pages |
| check in  | `picture.rs`  | Pictures known to be whole, and their size      |
| lay out   | `compile.rs`  | `Out` — content elements and page primitives    |
| check     | `check.rs`    | Missing glyphs, geometry off the page           |
| draw      | `pdf.rs`      | A tagged PDF with subset fonts (krilla)         |
| draw      | `html.rs`     | One HTML page, an inline SVG per report page    |

`Out` is the seam. It is the finished report in two layers — content (text in
reading order, with roles) and pages (frames, lines and runs that point into
that content by character range) — with nothing left to decide. Keeping it
separate from the writers is what lets the layout code be tested without
reading a PDF, and what makes a third writer a day's work.

## Measurement

Layout starts with one question — how wide is this text, in this face, at
this size — and every wrong answer to it becomes a line that overflows its
box.

`Faces::shape` answers it, and it is the *only* place the answer comes from:
character to glyph through the face's `cmap`, advances from `hmtx`, pair
kerning from `kern`, one glyph per character. The line breaker sums those
advances; the PDF writer hands the same glyphs and the same advances to
krilla; the HTML writer gives every character the `x` those advances add up
to. The browser and the PDF viewer never re-measure a line, so a line that
fit when it was broken fits when it is drawn, in both.

One glyph per character is a deliberate limit: it keeps a character range
and a glyph range the same thing. Ligatures, GPOS kerning and complex
scripts need a shaper, and a shaper means cluster mapping between the two —
that is SPEC §10 work.

Faces are loaded once into a `FontStore` (owned bytes, keyed by font id) and
borrowed as `Faces<'_>` for the duration of a compile. The split exists
because `ttf_parser::Face` borrows the bytes it parses, and a struct that
owned both would be self-referential.

## Wrapping

Greedy, at ASCII spaces: take the longest prefix that fits the box, break,
continue. A word wider than the box on its own is split at the last character
that fits, because leaving it to overflow would silently produce a page that
does not match its own description.

Wrapping returns **character ranges**, not strings. That is deliberate: a
run is an offset range into its element's plain text, so nothing is
re-derived later, and a run can never reference text that differs from the
content it points at.

The space at a break point belongs to neither line. It stays in the content
(it is part of the paragraph) and no run covers it, which is what makes
copy-paste out of the PDF and the structure tree come back correct.

## Content and geometry, together

The engine never draws text it has not already written. Laying out a text
item does, in this order:

1. Resolve its segments against the current scope to a single string.
2. Append a content element with a fresh id, holding that string.
3. Wrap the string; each line becomes a `line` with one `run` per
   line, referencing a range of that element.

For a row, the same thing happens once for the row: the cells' strings are
joined by a single space — SPEC §7.2 defines a row's plain text as
exactly that — and each cell becomes a `run` with its own `x:` offset,
referencing its slice of the joined text. One frame, one content element, N
runs.

The consequence is the property the whole pipeline exists for: it is *not
possible* for this engine to emit a page that says something the content
layer does not. There is no code path that draws without appending first.

### Ids

Content ids are generated, stable within a run, and readable:
`p1`, `p2`, … for text elements, `t1` for the table a band produces and
`t1-r4` for its rows. The same report with the same data gets the same ids.

## Bands and pagination

A page is a list of primitives plus a cursor. The loop is small enough to
state completely:

```
start_page():
    draw the page-header at margin.top      → body_top   = margin.top + header height
    draw the page-footer above margin.bottom→ body_bottom = page.h - margin.bottom - footer height
    cursor = body_top

place(item):
    h = height of item laid out at content width
    if cursor + h > body_bottom and the page is not empty:
        start_page()
        resolve the item again — `page.number` has changed
    emit the item at (margin.left, cursor)
    cursor += h
```

A free band (`h:`) goes through the same loop as a single item. A band or
item whose `when:` does not hold never reaches it.

Both furniture bands are laid out **when the page opens**, not when it
closes, which is possible only because `page.number` and `page.total` are
known by then (see below). It also means the body's extent is known before
any body item is placed, so nothing has to be moved afterwards.

The report's items are the concatenation, in order, of: every
`report-header` band's items, then one instance per row of every `detail`
band, then every `report-footer` band's items.

### Free bands

`plan_free` measures a whole band before anything is drawn. Hidden objects
drop out, each text is wrapped to its box, and boxes without `grow` lose the
lines that do not fit. Then growth: going through the objects from the top,
each box that needs more height records its designed lower edge and how far
that edge moved. The push at any height is the furthest any edge above it
moved, so every coordinate in the band — tops, the lower ends of `grow`
shapes, the band's own height — is mapped by one function, `Growth::at`.

`emit_free` writes content first, in reading order, and then draws in template
order. The two orders differ on purpose: the first is for whoever listens to
the document, the second decides what covers what.

### Groups

`sets.rs` turns each `@data` set into a tree before layout starts: records
filtered, then sorted, then split into groups, level by level; groups that go
by a total are put in order from the inside out, once they have one. Laying it out
is a walk of that tree: header, children, footer. Three rules bend the walk:

- a header needs room for itself and what comes first after it, so it is
  never the last thing on a page;
- a `together` group is measured first and moved whole to a new page when it
  fits on one but not in what is left of this one;
- on a new page the headers marked `repeat` print again, as artifacts: a
  screen reader meets each group once.

Totals are computed on the tree's rows, never on what a page holds, and each
one once per group. A running total is worked out once for all its rows, and
looked up by where the current record is among them, which its address says.
A band with no record goes by the last one printed (`Pass::reached`); a page
footer, drawn when its page opens, by what the previous pass had there. Every group leaves a mark (`Out::marks`), which the PDF
writer turns into bookmarks and the designer into an index.

### Pictures and barcodes

`picture.rs` reads a picture's size and checks that it is whole without
decoding its pixels, so a bad one is found before the writers meet it. An
`Album` keeps each one once, however many records show it. `barcode.rs` and
`qr.rs` turn a value into rectangles, and both writers draw those as one path,
so there are no seams between modules and nothing to resample.

`chart.rs` works in two halves. The first puts records in piles by `by:` and
`series:` and evaluates each value over its pile, with a scope of its own and no
cache of totals (that knows rows by address, and piles are temporary). The second
lays the numbers out and answers with paths and positioned labels: the PDF, the
HTML and the designer's surface only trace them, so they cannot differ.
Coordinates are rounded to 0.1 µm, because sines are not the same to the last
bit on every machine and output has to be.

None of them can stop a report. A photograph that is damaged, or a value a barcode
cannot hold, is left out and noted in `Out::faults` for the checks.

`crosstab.rs` reads, lays out and then cuts. `read` divides the records by each
axis into a tree, flattens each tree into lines (totals after what they add up)
and works every cell out over its own records. `Layout` decides widths over the
whole table, so that they do not change from page to page. `Table::piece` hands
out as many rows as a page has room for, and `print_long` in `compile.rs` asks
for one after the other.

A subreport is laid out by the same code as the report around it, as a template
of its own (`Template::inside`) on a page as wide as its box. `sketch` and
`nested_height` measure it that way first, so that a band that fits is placed
whole. When no page can hold it, `print_nested` prints it straight onto the pages:
where the report would close a page, the inner layout asks the one `Around` it to
turn it, and goes on under the headers that repeat. Those side by side are printed
one after the other over the same pages, as layers, and the band ends where the
longest does. These two, crosstabs and subreports, are the only placed bands that
are ever split.

### `page.total`

A footer that says "page 2 of 7" needs a number that layout produces. The
engine runs the whole layout up to three times: guess 1, count the pages, run
again with that count, stop when the count stops changing. Text width depends
on the number ("7" and "10" are not the same width), so this genuinely is a
fixpoint iteration and not bookkeeping.

Three passes is a bound, not a convergence proof. A template whose pagination
depends on the digit count in a way that oscillates gets the last pass rather
than an error; the diagnostic for that case is listed in SPEC §10.

## Aggregates

`sum(row.amount)` in a footer is evaluated over the band's *whole* row set,
which the engine resolved before laying anything out. No accumulation during
layout, no dependence on where the page broke — which is why a total is the
same number whether it lands on page 1 or page 9.

Page-scoped aggregates would need the opposite (the pagination result feeding
the values), and that is exactly why they are an open question rather than a
feature: they turn one pass into a second fixpoint.

## The writers

Neither writer decides anything: no measurement beyond re-shaping the run
it is drawing, no layout, no rounding that moves a glyph.

**PDF** (`pdf.rs`, on [krilla](https://github.com/LaurenzV/krilla)). Glyphs
are drawn with the advances `Faces::shape` measured, so krilla's own text
shaping stays switched off. Fonts are subset to the glyphs used — the bundled
invoice is 25 KB where the face alone is 600 KB. The document is tagged:
headings become `H1`…`H6`, paragraphs `P`, rows `Table`/`TR`/`TH`/`TD` in
content order, and page furniture is marked as header or footer artifacts so
screen readers and text extraction skip it. No creation date and no random
id are written, so the same report is the same bytes.

**HTML** (`html.rs`). One page holding an inline SVG per report page, sized
in millimetres, with a print stylesheet that gives each SVG its own sheet of
paper. SVG rather than positioned `<div>`s because SVG puts text on its
baseline at a coordinate, which is what layout computed, and because each
character can carry its own `x`. Fonts are `@font-face` rules — `data:` URLs
in a standalone file, or URLs (`FontSource::Url`) for a host that serves the
faces itself. The designer draws single pages (`page_svg`) and loads each
face once, so redrawing on every keystroke does not resend a megabyte of font.

## Checks

`check.rs` looks at the finished `Out` for what a reader would notice and the
template cannot express: characters the face has no glyph for (they print as
`.notdef` boxes), anything that leaves the page, and text boxes that cut their
text (`compile.rs` notes those in `Out::cuts`). The CLI prints
them as warnings (`--strict` fails instead); the studio lists them under
*Problems*.

## The designer

`design.rs` answers what laying a report out does not: what each text shows
for the first record (`samples`), what an expression comes to (`probe`), and
what a flowing band looks like as placed objects (`place`).

`crates/primelayout-design` puts those and the engine behind one JSON call,
with the whole template as a JSON model the page can edit (`model.rs`). A
model is read back through the parser, so the designer cannot save what the
engine would refuse. The studio answers that call over loopback HTTP;
`crates/primelayout-wasm` answers it inside a web page, where every family is
the Inter the site ships, because a page cannot read the machine's fonts. The
page itself is `ui/`.

## Testing

`tests/end_to_end.rs` compiles a template against generated data with
whatever sans face the machine has, and asserts on the report rather than
its looks: the content holds one table with its header row, every run's
range lies inside the text it targets, `page.total` settles on every footer,
the checks find nothing, a missing glyph is reported, text is escaped in
HTML, and both writers produce identical bytes for identical inputs. The PDF
test also checks that the file is tagged and smaller than the face it
embeds — which only a subset can be.

`tests/data.rs` covers parameters, data sets and groups;
`tests/expressions.rs` the expression language, `tests/placement.rs`
free bands, `when:`, the version line and what the parser refuses,
`tests/pictures.rs` pictures and barcodes, `tests/charts.rs` charts, `tests/crosstabs.rs` crosstabs,
`tests/subreports.rs` subreports, a sweep of lengths included: nothing may be lost
or overlap wherever the pages happen to fall.
