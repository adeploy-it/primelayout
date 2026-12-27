# PrimeLayout — Template Specification v0.2 (draft)

**PrimeLayout** is a report engine: it takes a **template** (`.plyt`) and a
**normalized JSON data source**, and produces a finished **PDF** or **HTML**
document whose layout is computed once — every line broken, every page
decided, every glyph placed — and drawn identically in both.

It is for the class of documents that are generated rather than written:
invoices, delivery notes, statements, certificates, price lists, contracts
assembled from data.

```
data.json  ┐                       ┌─▶ report.pdf   (tagged, fonts subset)
           ├─▶ PrimeLayout ─▶ layout
report.plyt┘                       └─▶ report.html  (same positions, text stays text)
```

The comparison people reach for is Crystal Reports, and it is fair: bands,
data binding, aggregates, page furniture. What is different is where the
report's definition lives. A PrimeLayout template is a plain-text file that
states the whole report — readable, diffable, reviewable in a pull request —
and the engine is small enough that its behaviour is specified here rather
than discovered.

## Status of this document

Draft v0.2, written before the implementation is finished, and expected to
change while it is. It adds to v0.1 bands with objects placed by coordinates
(§6.4), conditional printing (§6.5), arithmetic, comparisons and conditions in
expressions (§5.5–§5.7), parameters (§4.4), data sets that filter, sort and
group (§4.5), the group bands that print them (§6.6), and reports inside the
report (§4.7). Every v0.1 template is still valid and
produces the same pages. Open questions are collected in [§10](#10-open-questions).

This specification is licensed under
[CC-BY-4.0](https://creativecommons.org/licenses/by/4.0/). The reference
implementation in this repository is not: see [LICENSING.md](LICENSING.md).

---

## 1. Design goals and non-goals

### Goals

- **G1 — Determinism.** The same template, the same data and the same fonts
  produce **byte-identical** output, on any machine, in any order. Nothing in
  the language reads a clock, a locale database, an environment variable or a
  random number. A report that is regenerated must be diffable against the
  one it replaces, and a diff that shows noise is a diff nobody reads. The
  machine contributes exactly one thing — which font *file* a `family:`
  resolves to (§4.1) — and the document records and embeds what it got (§8).
- **G2 — Semantics and geometry from one pass.** The engine never places text
  on a page that it has not already written into the document's semantic
  layer. Content (text in reading order, with roles) and geometry are
  produced together, and every positioned run references a character range
  of content the engine itself produced. "What the page shows and what the
  document says cannot drift apart" is therefore not something the compiler
  must remember to honour — it is the only thing it can do. It is what lets
  the PDF carry a faithful structure tree.
- **G3 — Static shape, data-driven extent.** A template declares *which*
  bands exist; the data decides *how many* instances each has. The engine
  knows the document's structure before it evaluates a single value, which is
  what makes pagination, repeated headers and totals possible without
  guessing.
- **G4 — A small, closed language.** Expressions have paths, literals,
  operators, a fixed set of functions, aggregates and filters. No
  user-defined functions, no assignment, no loops, no imports, no I/O. A template is a description, not a
  program: it cannot loop forever, cannot read a file, and cannot do anything
  a reader of the template cannot see it doing.
- **G5 — Data arrives normalized.** The input is one JSON document, already
  shaped for the report. PrimeLayout has no database drivers, no query
  language and no network client. Whoever owns the data owns the query; this
  engine owns the page.
- **G6 — Errors carry a line.** A template is a file a person edits. Every
  diagnostic names the line it happened on and what was expected there.
- **G7 — Portable by construction.** The template grammar is line-oriented
  and the layout model is a handful of primitives, so a second implementation
  is a reading exercise, not a reverse-engineering one.

### Non-goals

- **N1 — Not a page-description format.** PrimeLayout writes PDF and HTML;
  it does not define a file format of its own for finished pages.
- **N2 — Not a query engine.** A data set (§4.5) picks, sorts and groups the
  records of *one* array, because that is part of how a report reads. There
  are no joins and no computed tables: whoever owns the data combines it
  before handing the JSON over.
- **N3 — Not tied to a GUI.** A visual designer is built *on top* of this
  format, and free placement (§6.4) exists so that it can be — but the text
  file is the source of truth, and it must stay hand-editable.
- **N4 — No scripting.** See G4. An expression computes one value from
  others; a template that needs an algorithm is asking the wrong component,
  and that belongs in the JSON.
- **N5 — Not an authoring format for prose.** A contract with hand-written
  paragraphs is a job for a typesetter (Typst, LaTeX, a word processor). PrimeLayout is for documents whose
  structure is fixed and whose content is data.

---

## 2. File structure

### 2.1 Encoding and lexical basics

A template is a single UTF-8 text file:

- Encoding UTF-8, no BOM. Line terminator LF (`\n`); a trailing CR is
  tolerated on input and never written.
- The first line is the **magic line**:

  ```
  #primelayout 0.2
  ```

  `#primelayout 0.1` is accepted too, and promises that the file uses only
  what v0.1 had: anything newer in such a file is an error naming the line.

- A **section** starts with `@name` at column 0, optionally followed by
  arguments, and owns every following line indented by at least two spaces,
  up to the next line at column 0.
- Indentation is exactly **two spaces per level**. Tabs are rejected.
- Blank lines are ignored. Lines whose first non-space characters are `//`
  are comments and are ignored at any indentation.
- Trailing whitespace is stripped from every line before parsing.

### 2.2 Sections

| Section  | Cardinality | Purpose                                        |
|----------|-------------|------------------------------------------------|
| `@meta`  | 0 or 1      | Document metadata, copied into the output      |
| `@font`  | 1 or more   | A face the finished document will carry        |
| `@style` | 1 or more   | A named text style                             |
| `@page`  | 0 or 1      | Page size and margins                          |
| `@param` | any number  | A value asked for when the report is run       |
| `@data`  | any number  | An array, filtered, sorted and grouped         |
| `@report` | any number | A report to print inside this one              |
| `@band`  | 1 or more   | A band: what to draw, and when                 |

Sections may appear in any order — a template is authored by hand and grouping related declarations matters more
than a canonical sequence. Bands, however, are laid out in the order given
within each kind (§6.1).

### 2.3 Values

| Type      | Syntax                | Notes                                     |
|-----------|-----------------------|-------------------------------------------|
| length    | `12mm`, `8.5pt`       | `mm` or `pt`; 1 pt = 1/72 inch             |
| colour    | `#rrggbb`             | sRGB                                       |
| name      | `kebab-case`          | Font ids, style names, `[a-z0-9-]+`        |
| attribute | `key:value`           | No spaces around `:`                       |
| point     | `10mm,5mm`            | Two lengths, across then down; no space     |
| flag      | a bare word           | `header`, `grow`                           |
| text      | after a `|`           | Literal characters and `{{ … }}`           |

A **length** carries its unit. Font sizes and stroke widths are written in
`pt` because that is how type is specified; everything positional is in `mm`
because that is how paper is. Both units are accepted in both places and
converted; nothing is unitless.

---

## 3. Metadata — `@meta`

```
@meta
  title: Invoice {{ doc.number }}
  lang: it
  locale: it-IT
  author: ACME S.r.l.
```

Every key is copied into the output document's `@meta`, with `{{ … }}`
resolved against the data. Two keys are read by the engine as well as copied:

- **`lang:`** — BCP 47 tag: the PDF's `/Lang` and the HTML's `lang`. Screen
  readers need it to pronounce the text, so a template that omits it gets
  `en`.
- **`locale:`** — chooses digit grouping and decimal separators for the
  `money`, `num` and `date` filters (§5.4). Defaults to `lang:`.

`locale:` is a template decision, never the machine's: a report is a
document, and the same document must not print `1.234,56` in Milan and
`1,234.56` in Dublin.

---

## 4. Resources and styles

### 4.1 `@font`

```
@font body
  family: Inter, Segoe UI, Helvetica, Arial
  style: regular
```

| Key       | Required | Meaning                                              |
|-----------|----------|------------------------------------------------------|
| `family:` | no       | Families to try, in order; defaults to the section id |
| `style:`  | no       | `regular`, `bold`, `italic`, `bold-italic`; default `regular` |
| `file:`   | no       | An explicit path, which pins the face and skips matching |

A template **names families, not files**. Designing a report is choosing a
typeface, not locating a file on a disk, and the engine resolves the name
against the fonts installed on the machine that compiles it. The list is a
preference order, like a CSS font stack: the first family with a matching
face wins, so a template that asks for `Inter, Arial` still prints where only
Arial exists.

Matching is by family name (case-insensitive) and by the four styles above,
read from the face's own `name` table. A face inside a `.ttc` collection
other than the first is not a candidate — the writers read face 0 of the
bytes they embed, so choosing any other would measure one typeface and draw
another. Extracting a face from a collection belongs with
subsetting in [§10](#10-open-questions).

**Whatever is resolved is embedded**, and the `@font` header of the output
records the family that was actually used, not the list that was asked for. A
document therefore never depends on the fonts installed where it is *read* —
only on those installed where it was *compiled*, which is the same trade
every report generator makes, and the reason the resolved name is written
down rather than inferred later.

`file:` remains for the case where that trade is not acceptable: a report
whose face must not vary between build machines pins one. The path is
resolved **relative to the template**, and `$NAME` / `${NAME}` is expanded
from the environment first. A variable nobody set is an **error naming the
variable**, not an empty string: expanding it away turns the path into the
template's own directory and reports "cannot find the path", which is an
accurate message about the wrong problem.

Neither resolution nor reading is a parsing step: `primelayout check` parses a
template without touching the filesystem or the font index, and only the
compile step needs either. The face ends up in the output, so the finished
document renders with no fonts installed anywhere: the PDF embeds a
**subset** (only the glyphs the report uses), the standalone HTML embeds the
face whole as a `data:` URL.

### 4.2 `@style`

```
@style h1
  font: title
  size: 18pt
  color: #111111
  leading: 1.2
  align: left
  role: h1
```

| Key        | Default    | Meaning                                          |
|------------|------------|--------------------------------------------------|
| `font:`    | *required* | Id of a `@font` in this template                  |
| `size:`    | `10pt`     | Font size                                        |
| `color:`   | `#000000`  | Fill colour                                      |
| `leading:` | `1.25`     | Line advance, as a multiple of `size:`           |
| `align:`   | `left`     | `left`, `center`, `right`                        |
| `role:`    | `p`        | `p` or `h1`…`h6`                                 |

`role:` is the only place a template says something about *meaning* rather
than appearance, and it is load-bearing: it decides whether the text lands in
`@content` as a paragraph or as a heading, which is what a screen reader
announces, what a PDF's structure tree contains, and what an extractor sees.
A style is a pair — how it looks, and what it is.

### 4.3 `@page`

```
@page
  size: A4
  margin: 20mm 18mm 22mm 18mm
```

- **`size:`** — `A4`, `A5`, `Letter`, `Legal`, or two lengths (`210mm 297mm`).
  A keyword is also the paper size the HTML asks the browser to print on.
- **`margin:`** — one length for all four sides, or four: `top right bottom
  left`.

The area between the margins is the **content width** every band is laid out
in, and the area between the top and bottom margins, minus the page header
and page footer, is the **body** (§6.2).

### 4.4 `@param`

A value the report asks for when it is run: a threshold, a period, a customer.

```
@param threshold
  type: number
  label: Minimum amount
  default: 1000
```

| Key        | Default        | Meaning                                            |
|------------|----------------|----------------------------------------------------|
| `type:`    | `text`         | `text`, `number`, `date` (`YYYY-MM-DD`) or `yesno`   |
| `label:`   | the name       | What to call it when asking a person                 |
| `default:` | none           | The value when none is given                         |

Expressions read it as `param.threshold`, everywhere including `@meta`. A
value given from outside is checked against the type, and one that does not
fit, or that belongs to no `@param`, is an error. `yesno` is `true` or `false`.

A parameter with neither a value nor a default is **null**, which is how a
filter is made optional: `not param.city or row.city = param.city`.

Values are part of the input: the same template, data *and parameters* give
the same bytes (§8).

### 4.5 `@data`

A data set is an array from the document, made ready to print: the records
that count, in the order they are read, in groups.

```
@data sales
  source: {{ doc.sales }}
  where: {{ row.amount >= param.threshold }}
  group: region by:{{ row.region }}
  group: customer by:{{ row.customer }} desc together
  sort: {{ row.date }} desc
  sort: {{ row.number }}
```

| Key       | Times | Meaning                                                       |
|-----------|-------|---------------------------------------------------------------|
| `source:` | once  | The array. It may be another data set, declared above          |
| `where:`  | 0–1   | Keep the records for which this holds (§5.6)                   |
| `group:`  | 0–8   | A name, what the records have in common, and flags; outermost first |
| `sort:`   | 0–8   | Order inside the innermost group; the first decides, the next break ties |

Expressions read the result as `data.sales`: an array like any other, so
`source:{{ data.sales }}` prints it and `over:{{ data.sales }}` totals exactly
the records that print. In `where:`, `by:` and `sort:`, `row` is the record
being looked at.

A sort key takes `asc` (the default) or `desc`. So does a group, which is how
its groups are ordered; with `unsorted` they stay as they come, and every run
of neighbours with the same key is a group.

**Order.** Missing values come first, then numbers (and text that is one, as
in §5.5) by value, then text, then everything else; `desc` is the exact
reverse. Text is ordered as in an index: ignoring case and accents, which
only break ties. Records that tie keep the order of the document. Two records
are in the same group when their keys are equal in the sense of §5.5.

**`order:`** puts the groups in the order of something worked out over the
records of each, instead of their key, and **`first:`** keeps only that many,
a number from 1 up:

```
  group: region by:{{ row.region }} order:{{ sum(row.amount) }} desc first:10
```

Groups that come out equal stay in the order of their key. `first:` takes an
expression too, `first:{{ param.top }}`, and null keeps them all. The groups
it leaves out are not in the data set: they neither print nor count in its
totals, so a share of everything divides by `doc.sales`. Inner groups are
settled first, and an outer one is ordered by what is left in it. `order:`
does not go with `unsorted`.

The other flags of a group decide how it meets the page (§6.6): `together`,
`repeat` and `new-page`.

### 4.6 `@image`

A picture that belongs to the report rather than to its data: a logo, a stamp.

```
@image logo
  data: iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAIAAADwyuo0AAAAEklEQVR4nGM8
  data: ISfHAANMDEgAABlYAQijcLdOAAAAAElFTkSuQmCC
```

`data:` is the base64 of a PNG or JPEG file, on as many lines as it takes.
The picture is *in* the template, not beside it: a report is one file that
prints the same wherever it is opened, a browser included, and a template
cannot be used to read files from the machine that compiles it. It is checked
when the template is parsed.

### 4.7 `@report`

A report to print inside this one, as often as a `subreport` object (§6.11)
asks for it:

```
@report orders
  @param customer
    type: number

  @data mine
    source: {{ doc.orders }}
    where: {{ row.customer = param.customer }}

  @band detail source:{{ data.mine }} h:5mm
    text at:0mm,0mm size:20mm,5mm style:td | {{ row.number }}
    text at:30mm,0mm size:30mm,5mm style:td align:right | {{ row.total | money }}
```

Its sections are written one level further in, and are only `@param`, `@data`
and `@band`: fonts, styles, images and the page are the template's. They are as
anywhere else, and see nothing of the report around: `param.` and `data.` are
its own, and `doc` is the document it is given. It has no `page-header` and no
`page-footer`, since it prints on the pages of the report around it, and no
`subreport` inside.

---

## 5. Expressions

Anything between `{{` and `}}` is an expression. Expressions appear in text
lines, in `@meta` values, in `@data`, in a band's `source:` and `over:`, and in
`when:`.

### 5.1 Roots

A path starts at exactly one of six roots, so that reading a template never
requires working out where a name came from:

| Root    | Is                                                          |
|---------|-------------------------------------------------------------|
| `doc`   | The whole JSON document handed to the engine                 |
| `row`   | The record the enclosing `detail` band is on                 |
| `page`  | `page.number` and `page.total`                               |
| `param` | The parameters (§4.4)                                        |
| `data`  | The data sets (§4.5), by name                                |
| `group` | The records of the groups being printed, by name (§6.6)      |

A name after `param`, `data` or `group` that the template does not declare is
an error, unlike a missing key in the data.

`row` outside a band with a `source:` is an error, not an empty string: there
is no current record, and pretending otherwise hides a template bug in a
document that looks fine.

### 5.2 Paths

`doc.customer.name`, `doc.lines[0].sku`, `row.amount`.

After a dot, a key is letters, digits, `_` and `-`. Any other key goes in
quotes and brackets: `row['Codice cliente']`. Because `-` can be part of a
name, a subtraction needs spaces around it: `row.gross - row.net`.
(`row.gross-row.net` is an error that says so.)

A path that does not exist evaluates to **null**, which renders as the empty
string. This is deliberate: reports run over real data, real data has holes,
and a hole must leave a gap on the page rather than stop the run. A strict
mode that rejects missing paths is [§10](#10-open-questions).

### 5.3 Aggregates

`sum(row.amount)`, `count()`, `avg(row.hours)`, `min(…)`, `max(…)`.

An aggregate is evaluated over the **row set of the enclosing band**,
regardless of which row is current. A band's row set is what its `source:`
resolved to; a band that does not iterate declares one with `over:`:

```
@band report-footer over:{{ doc.lines }}
  text align:right | Total: {{ sum(row.amount) | money }}
```

`source:` and `over:` name the same array in two roles — *iterate this*, and
*total this* — and a `detail` band's `source:` implies its `over:`. A band
with neither has an empty row set, so `count()` is `0` and `sum(…)` is `0`;
that is a template that forgot to say what it is totalling, and it says so on
the page rather than inventing a scope.

Values that are not numbers do not contribute. A null in a sum is an *absent*
amount, not a zero: counting it would drag an average down and report a
number nobody has.

Strings that parse as numbers *do* contribute, because database drivers that
refuse to lose precision hand out decimals as strings, and a report engine
that ignored them would silently total zero.

**Other rows.** A second argument says what to total instead: any array.
`sum(row.amount, group.region)` is the region's total and
`sum(row.amount, data.sales)` the report's, so a share is
`sum(row.amount) / sum(row.amount, data.sales)`. `count(group.region)` counts
an array directly.

**Running totals.** `running(row.amount)` is the sum up to the current record,
that one included, over the same rows `sum` would go through:
`running(row.amount, group.region)` starts again with every region, and
`running(1)` numbers the records. In a group footer the current record is the
group's last. A band without a record counts what has been printed:

- in a `page-header`, up to the last record of the page before — what a
  ledger calls *brought forward*;
- in a `page-footer`, up to the last record that is whole on this page —
  *carried forward*;
- in any other, up to the last record printed so far.

Before the first record it is `0`. The rows must be some the report has: a
list of the document, a data set or a group, not an array made by an
expression.

### 5.4 Filters

`{{ row.amount | money }}`, `{{ doc.date | date('dd/mm/yyyy') }}`,
`{{ row.name | upper }}`.

| Filter      | Arguments        | Result                                            |
|-------------|------------------|---------------------------------------------------|
| `money`     | decimals (`2`)   | Grouped thousands, locale separators               |
| `num`       | decimals (`0`)   | Ungrouped, locale decimal separator                |
| `upper`     | —                | Uppercase                                          |
| `lower`     | —                | Lowercase                                          |
| `date`      | format           | Reformats an ISO `YYYY-MM-DD`; `dd`,`mm`,`yyyy`    |
| `default`   | value            | The argument when the value is null or empty       |

`date` passes anything that is not an ISO date through untouched: a template
must not be able to turn an unparsable value into a plausible wrong one.

Filters chain left to right: `{{ row.note | default('—') | upper }}`.

A filter applies to everything on its left: `row.qty * row.price | money`
formats the product. To filter one operand, use parentheses:
`(row.discount | default(0)) + 1`.

### 5.5 Operators

From loosest to tightest:

| Operators                  | Meaning                                         |
|----------------------------|-------------------------------------------------|
| `|`                        | Filter (§5.4)                                   |
| `or`                       | Either                                          |
| `and`                      | Both                                            |
| `not`                      | The opposite                                    |
| `=` `!=` `<` `<=` `>` `>=` | Comparison; `==` and `<>` are read as `=`, `!=` |
| `&`                        | Join as text                                    |
| `+` `-`                    | Add, subtract                                   |
| `*` `/`                    | Multiply, divide                                |
| `-x`                       | Negate                                          |

Operators of equal strength group to the left. Comparisons do not chain:
`1 < x < 5` is an error, `1 < x and x < 5` is not. `true`, `false` and `null`
are literals.

**Arithmetic** takes numbers, and text that is a number (§5.3 says why). If
either side is missing — null or empty text — the result is null: an unknown
price times a quantity is unknown, and prints as a gap. Say
`(row.x | default(0))` where a gap should count as zero. Division by zero is
null too. Text that is not a number is an error, with its line: that is not a
hole in the data, it is the wrong field.

**`+` never joins text.** Decimals often arrive as text, and `"10" + "5"` must
have one answer. `&` joins: `row.name & ' ' & row.surname`; a missing value
joins as nothing.

**Equality** compares as numbers when at least one side is a number, and as
text when both are text — so the code `'007'` is not the code `'7'`. Null and
empty text are equal to each other and to nothing else.

**Ordering** compares as numbers when both sides are numbers or text that is
one, and otherwise as text, which orders ISO dates correctly. When a side is
missing, or the two cannot be ordered, the comparison is false.

Numbers with a fractional part compare equal when they differ by less than
one part in 10¹² (or by 10⁻⁹): `0.1 + 0.2 = 0.3` holds.

### 5.6 Conditions

Where a yes or no is wanted — `when:`, `if`, `and`, `or`, `not` — null,
`false`, zero, empty text and an empty array are no, and everything else is
yes. `when:{{ row.note }}` therefore means "if there is a note".

`and` and `or` evaluate their right side only when the left one does not
already decide, and `if` evaluates only the branch it takes.

### 5.7 Functions

| Function             | Result                                                |
|----------------------|-------------------------------------------------------|
| `if(cond, a, b)`     | `a` when `cond` holds, `b` otherwise                  |
| `round(x)`           | `x` to a whole number, halves away from zero          |
| `round(x, decimals)` | `x` to that many decimals; negative rounds to tens, … |
| `abs(x)`             | `x` without its sign                                  |

`round` works on the decimal number the reader sees: `round(1.005, 2)` is
`1.01`. The `money` and `num` filters round the same way, so `1.005 | money`
prints `1.01` too. They round what is printed and not the value: an amount
that is added up later should be rounded where it is computed, as in
`round(row.net * 0.22, 2)`, or the total may differ from the sum of what is
printed.

### 5.8 What is not in the language

No loops, no assignment, no function definitions. This is G4, and it is a
boundary rather than a backlog.

---

## 6. Bands

A band is a horizontal slice of the report: a rectangle the width of the
content area, whose height is whatever its items need. Bands are the reason
the engine can paginate — the document is a sequence of band instances, and a
page is as many of them as fit.

### 6.1 Kinds

| Kind            | Instances                                  | Where            |
|-----------------|--------------------------------------------|------------------|
| `report-header` | once, at the start                          | top of the flow  |
| `page-header`   | once per page                               | above the body   |
| `group-header`  | once per group, before its records          | in the flow      |
| `detail`        | once per row of its `source:`               | in the flow      |
| `group-footer`  | once per group, after its records           | in the flow      |
| `page-footer`   | once per page                               | below the body   |
| `report-footer` | once, at the end                            | end of the flow  |

At most one `page-header` and one `page-footer` may be declared: they are the
furniture of *every* page, and two of them would be a question about which
one wins. Any number of the other bands may be declared, and they are laid
out in the order written; §6.6 says how group bands and the details of a data
set go together.

A `detail` band without a `source:` produces exactly one instance. A `source:`
that resolves to something that is not an array is an error; an empty array
produces no instances, and no page.

These attributes may appear on a band:

| Attribute | On            | Meaning                                        |
|-----------|---------------|------------------------------------------------|
| `source:` | `detail`      | The array to iterate, one instance per element  |
| `over:`   | all but group bands | The row set aggregates see (§5.3)         |
| `h:`      | any band      | A height, which makes it a free band (§6.4)     |
| `fill:`   | a free band   | Background colour, across the content width     |
| `when:`   | any band      | Print only if this holds (§6.5)                 |

### 6.2 Layout order and pagination

```
                  ┌─────────────────────────┐
   margin.top ──▶ │  page-header            │  once per page
                  ├─────────────────────────┤
                  │  report-header          │  first page only
                  │  detail (row 1)         │
        body ──▶  │  detail (row 2)         │  as many as fit
                  │  …                      │
                  │  report-footer          │  last page
                  ├─────────────────────────┤
                  │  page-footer            │  once per page
 margin.bottom ─▶ └─────────────────────────┘
```

The engine keeps a cursor at the top of the body. For each item of each band
instance, in order:

1. Lay the item out at the content width to learn its height.
2. If it does not fit in the remaining body, close the page, open the next
   one (which draws its own header and footer), and reset the cursor to the
   top of the body.
3. Place it, and advance the cursor by its height.

A free band (§6.4) is one item for this purpose: it is never split,
unless a crosstab or a subreport makes it longer than a page (§6.10, §6.11).

Pagination therefore breaks **between items**, not inside them: a
paragraph or a row that is taller than the body overflows rather than
splitting. Keep-together and splittable text are [§10](#10-open-questions).

### 6.3 Items of a flowing band

```
@band detail source:{{ doc.lines }}
  text style:small align:right | {{ row.note }}
  row
    cell w:90mm | {{ row.desc }}
    cell w:20mm align:right | {{ row.qty | num(0) }}
    cell w:30mm align:right | {{ row.amount | money }}
  rule stroke:0.4pt color:#dddddd
  space 3mm
```

| Item    | Attributes                        | Draws                                  |
|---------|-----------------------------------|-----------------------------------------|
| `text`  | `style:`, `align:`                | One text block, wrapped to the width    |
| `row`   | `style:`, `header` flag           | Cells side by side                      |
| `cell`  | `w:` (required), `style:`, `align:`| One column of a row                     |
| `rule`  | `stroke:`, `color:`               | A horizontal line across the width      |
| `space` | a length                          | Nothing; advances the cursor            |

`cell` lines are indented under their `row`. A row's height is the height of
its tallest cell; cells wrap independently at their own widths.

The `header` flag on a row marks it as labelling the columns beneath it — a
`TH` cell in the PDF's structure tree, which is what makes a table readable
to a screen reader.

Text alignment comes from the style, and an item's `align:` overrides it.

### 6.4 Free bands

A band with `h:` has a height of its own, and what it contains is *placed*
rather than stacked:

```
@band report-header h:40mm fill:#f5f7fa
  text at:0mm,2mm size:100mm,8mm style:h1 | {{ doc.seller.name }}
  text at:0mm,12mm size:80mm,6mm font-size:9pt color:#666666 grow | {{ doc.seller.note }}
  rect at:110mm,2mm size:70mm,30mm stroke:0.4pt color:#cccccc fill:#ffffff
  line at:0mm,38mm to:180mm,38mm stroke:1pt color:#1f4e79
```

| Object | Required        | Optional                                                                                   |
|--------|-----------------|--------------------------------------------------------------------------------------------|
| `text` | `at:`, `size:`  | `style:`, `font:`, `font-size:`, `color:`, `align:`, `valign:`, `fill:`, `grow`, `when:`     |
| `line` | `at:`, `to:`    | `stroke:`, `color:`, `grow`, `when:`                                                       |
| `rect` | `at:`, `size:`  | `stroke:`, `color:`, `fill:`, `grow`, `when:`                                              |
| `image` | `at:`, `size:` | `src:`, `fit:`, `align:`, `valign:`, `alt:`, `when:` (§6.7)                                |
| `barcode` | `at:`, `size:` | `type:`, `caption`, `style:`, `color:`, `fill:`, `when:` (§6.8)                          |
| `crosstab` | `at:`, `size:`       | `source:`, `cell:`, `style:`, `head:`, `totals:`, `grid:`, `color:`, `fill:`, `head-fill:`, `total-fill:`, `when:`, flag `stretch` (§6.10) |
| `subreport` | `at:`, `size:`, `report:` | `data:`, `when:` (§6.11)                                                          |
| `chart`   | `at:`, `size:`, `by:` | `type:`, `source:`, `series:`, `first:`, `others:`, `legend:`, `colors:`, `style:`, `fill:`, `when:`, flags (§6.9) |

A band is one or the other: flowing items in a band with `h:`, or placed
objects in a band without, are errors.

- Points are measured from the band's top left corner, which horizontally is
  the left margin. An object must lie between the band's top and its `h:`.
  Horizontally it may reach into the margins, and a check (§7.4) reports it
  if it leaves the page.
- Objects are drawn in the order written, so a later one covers an earlier
  one. Reading order (§7.1) is by position instead: top to bottom, then left
  to right.
- A text box takes its look from `style:`; `font:` (the id of a `@font`),
  `font-size:`, `color:` and `align:` override single parts of it. `valign:`
  is `top` (default), `middle` or `bottom`.
- `stroke:` and `color:` default to those of `rule`. A `rect` with
  `stroke:0pt` has no border.

**Text that does not fit.** A box without `grow` shows the lines that fit —
always at least one — and the rest is dropped from the page *and* from the
content, so the two still agree; the engine reports the box as cut (§7.4).

**`grow`.** A text box with `grow` gets as tall as its text needs, never
shorter than its `size:`. Everything in the band that starts at or below its
lower edge moves down by as much, and so does the end of the band. Boxes that
grow side by side push by the furthest of them, not by the sum. A `rect` or
`line` with `grow` has its lower end follow whatever that growth moved, which
is how a frame keeps enclosing what it was drawn around.

### 6.5 Conditional printing — `when:`

`when:` on a band, an item or an object prints it only if the condition
(§5.6) holds. What is not printed takes no room and leaves nothing in the
content:

```
@band page-footer h:8mm when:{{ page.number = page.total }}
@band detail source:{{ doc.lines }}
  text style:small when:{{ row.note }} | {{ row.note }}
```

The braces may be left out when the condition has no spaces. On a `detail`
band `when:` is asked for every row. Aggregates still see the whole row set:
hiding a row does not take it out of a total. To leave records out of the
report altogether, use `where:` (§4.5).

### 6.6 Groups

`@band group-header <group>` and `@band group-footer <group>` print around the
records of one group of a data set:

```
@band group-header region h:8mm
  text at:0mm,0mm size:100mm,6mm style:h2 | {{ row.region }}
@band detail source:{{ data.sales }} h:5mm
  text at:0mm,0mm size:100mm,5mm | {{ row.customer }}
@band group-footer region h:7mm
  text at:0mm,0mm size:180mm,5mm align:right | {{ sum(row.amount) | money }}
```

The bands of a data set — its group bands, and every `detail` whose `source:`
is exactly `data.<name>` — print as one thing, at the place of the first
`detail` or group band of that set in the template. For each group, from the outermost: its
headers, then its inner groups or its records, then its footers. Several
bands of the same kind follow each other in the order written, so two
`detail` bands on one data set are two parts of the same record. A data set
with group bands and no `detail` prints a summary.

In a group band, `row` is the group's first record in a header and its last
in a footer, and aggregates see the group's records. In a `detail` they still
see the whole data set, and `group.<name>` is the way to the group's. A group
band sees its own group and those around it, not the ones inside.

How groups meet the page:

- **A header is never left alone.** Before printing headers, the engine makes
  sure that they, the headers of the groups that begin with them, and the
  first record fit; if not, they start on the next page. When the first group
  inside is a `together` one, it is that group which has to fit.
- **`together`** moves a group that does not fit in what is left of the page
  to the next one, if it fits there whole. A longer one stays where it is.
- **`repeat`** prints the group's headers again at the top of every page the
  group continues on. Repeated headers are artifacts (§7.1): the document says
  them once. They are left out where they would leave no room for what
  follows them.
- **`new-page`** starts every group but the first on a page of its own.

### 6.7 Images

```
  image at:0mm,0mm size:40mm,15mm src:logo alt:{{ 'ACME' }}
  image at:0mm,20mm size:30mm,30mm align:center valign:middle | {{ row.photo }}
```

An `image` shows either an `@image` of the template (`src:`) or what its text
comes to: a PNG or JPEG in base64, or a `data:` URL holding one. Not both.

- **`fit:`** is `contain` (default), which keeps the proportions and places
  the picture in the box by `align:` and `valign:` — top left unless told
  otherwise — or `stretch`, which fills the box.
- **`alt:`** is an expression that says what the picture shows, for who cannot
  see it. An image without one, or with an empty one, is decoration.

No value draws nothing. A value that is not a picture draws nothing either,
and is reported (§7.4) rather than being an error: one damaged photograph must
not stop a catalogue of a thousand. A picture used many times is in the output
once. The rotation a camera notes in a JPEG (Exif) is not applied.

### 6.8 Barcodes

```
  barcode at:0mm,0mm size:50mm,15mm caption style:small | {{ row.sku }}
  barcode at:60mm,0mm size:25mm,25mm type:qr | https://example.com/{{ doc.number }}
```

| `type:`              | Holds                                                               |
|----------------------|---------------------------------------------------------------------|
| `code128` (default)  | Up to 80 printable ASCII characters                                 |
| `code39`             | Up to 80 of `A`–`Z`, digits and `-. $/+%`; small letters are raised |
| `ean13`, `ean8`      | 13 or 8 digits; one fewer gets its check digit, a wrong one is refused |
| `qr`                 | Up to 2331 bytes of UTF-8, at error correction level M              |

Bars fill the box; a QR code is the largest square in the middle of it. The
**blank margin** the standards ask for is inside the box, so a code that fits
its box can be read whatever is next to it. `color:` is that of the bars and
`fill:` that of the box. With `caption` the value is printed under the bars,
in `style:`.

A twelve-digit UPC-A must be written with a leading zero, as the `ean13` it
is: without one it is taken for an EAN that lacks its check digit.

A value the code cannot hold leaves it out, and one that makes the bars
narrower than 0.17 mm (the squares of a QR code, 0.25 mm) prints but may not
scan; the checks report both.

### 6.9 Charts

```
  chart at:0mm,0mm size:87mm,70mm type:bar source:{{ data.sales }} by:{{ row.customer }} desc first:6 others:{{ 'Others' }} labels | Best customers
    value of:{{ sum(row.amount) | money(0) }}
  chart at:93mm,0mm size:87mm,70mm type:column by:{{ row.date | date('mm/yyyy') }} | Sales and costs
    value of:{{ sum(row.amount) }} | Sales
    value of:{{ sum(row.cost) }} | Costs
```

`type:` is `column` (default), `bar`, `line`, `area`, `pie` or `donut`. The
text after the `|` is the title.

**The records** are those of `source:`, or, without one, those the band's own
totals go through (§5.3): in a group band, the group. Records for which `by:`
comes out the same go together and make one column, point or slice, in the
order they are met.

**The values** are nested lines, up to eight, each a series:
`value of:{{ … }} | Name`. `of:` sees the records of its column as a group
band sees its group's, so it is normally a total; `running` is refused. What
is drawn is its number, and the filters at its end are how that number prints.
A value that is not a number leaves a hole. `series:` makes one series out of
each thing it comes to, and then there is one value. A pie or a donut has one
value and no `series:`; its negative values are left out and reported.

| Attribute           | Meaning                                                             |
|---------------------|---------------------------------------------------------------------|
| `asc`, `desc`       | Order by the first value instead of as the records come             |
| `first:`            | Keep this many, in that order; null keeps all                       |
| `others:`           | Put the rest together under this name, their value worked out over all their records. Without it they are left out |
| `stacked`           | Columns, bars and areas: series one over the other                  |
| `percent`           | The same, each stack as shares of a hundred                         |
| `labels`            | Print the values: on every mark of a single series, inside stacked ones where they fit, at the end of each of several lines. On a pie, the share beside the slice and the value in the legend. One that would cover another is not printed |
| `legend:`           | `none`, `top`, `right`, `bottom`. By default at the right of a pie and below several series |
| `colors:`           | `#rrggbb,…`, in place of the first of the eight standard ones       |
| `style:`, `fill:`   | The style of every text (by default the first style, at 8pt at most), and the background |

Slices take their colours in the order the records are met, not in the order
they are drawn, so two charts of the same things agree; `others:` is grey. A
series or slice past the eighth is grey too, which the checks report.

The axis has round numbers and starts from zero, but for a line whose values
all lie within a narrow range far from it. Names that do not fit under their
columns wrap, and then turn upwards; along a line or an area some are left out.

A chart with no records draws nothing. One of more than 2,000 values, or in a
box too small to show anything, is left out and reported.

### 6.10 Crosstabs

```
  crosstab at:0mm,20mm size:180mm,36mm source:{{ data.sales }} style:cell head:strong totals:strong head-fill:#e8efeb
    row by:{{ row.region }} total:{{ 'Total' }} | Region
    row by:{{ row.customer }} order:{{ sum(row.amount) }} desc first:{{ 5 }} others:{{ 'Others' }} total:{{ 'Total ' & row.region }} | Customer
    column by:{{ row.date | date('mm/yyyy') }} total:{{ 'Year' }}
    value of:{{ sum(row.amount) | money(0) }} | Amount
    value of:{{ sum(row.amount) }} share:column | Share
```

A table whose rows and columns come from the data. Its records are those of
`source:`, or those the band's own totals go through, as for a chart (§6.9).

**Rows and columns** are nested lines, the outermost first: one to four `row`
and up to three `column`. Records for which `by:` prints the same go together.
The text after the `|` is the heading over a row's names; a `column` has none.
Without a `column`, there is one column for each value.

| Attribute                 | Meaning                                                       |
|---------------------------|---------------------------------------------------------------|
| `asc`, `desc`, `unsorted` | By what they go by, or as the records come. The order is that of the value before the filters that say how it prints, so months go by date; where that runs one into another (the same month of two years) it is that of the name |
| `order:`                  | By this instead, worked out over the records of each          |
| `first:`                  | Keep this many, in that order; null keeps all. The rest is out of the totals too |
| `others:`                 | Put the rest together under this name, undivided              |
| `total:`                  | Print a line after them that totals them all, with this name. It sees the records it totals, the first as `row`. Without it there is none |

**The values** are up to eight, side by side in every column. `of:` sees the
records of its cell, so a total is worked out over the records and not over the
cells: the mean of a row is not the mean of its means. `running` is refused. A
cell without records is empty. `share:` prints the value as a percentage of
that of its `row`, of its `column` or of `all`; a filter then says how the
number before the `%` prints. The names of the values are printed when there
are several, or no columns.

**The size.** Every column is as wide as what it holds, and at least `cell:`;
columns of the same value are alike if that fits. `stretch` widens them to fill
the box. Columns past the width of the box go on below, under the names of the
rows again; the names take at most half of it. The height of the box is the
least: a longer crosstab pushes down what is below it, as a text with `grow`
does (§6.4).

**The pages.** A band that fits on a page is not split. One that no page can
hold because of its crosstab is: what is above and beside it prints on the first
page, its rows go on over as many as it takes, and what is below follows the
last row. Every page repeats the header and the names the first row is under,
and none starts with a total if a row can go with it. A band takes one crosstab,
and page headers and footers none.

**The look.** `style:` is of the cells (by default the first style, at 8pt at
most), `head:` of the headers and `totals:` of the totals, both by default as
the cells. `grid:` is `rows` (default), `all` or `none`, and `color:` that of
its lines. `fill:`, `head-fill:` and `total-fill:` are backgrounds.

One of more than 100,000 values is left out and reported.

### 6.11 Subreports

```
@band detail source:{{ doc.customers }} h:30mm
  text at:0mm,0mm size:120mm,6mm style:h2 | {{ row.name }}
  subreport at:0mm,8mm size:110mm,10mm report:orders
    param customer of:{{ row.id }}
  subreport at:120mm,8mm size:60mm,10mm report:contacts data:{{ row }}
```

Prints a `@report` (§4.7) where it is, each time the band prints.

**What it is given.** `data:` is its `doc`; without it, that of the report
around it. Each `param` line gives a parameter of the `@report` a value of the
parameter's type; one that is not given, or is given null, takes its `default:`.
Both are worked out where the object is, so they see its `row`.

There are two ways to print the records that go with one, then. When it carries
them in a list of its own, `data:{{ row }}` hands them over as they are. When they
are in another list, a parameter and a `where:` pick them, which goes through all
of that list at every printing: with thousands of records on both sides, nested
data is much the faster.

**The size.** It is as wide as its box, which is what its bands have for a
content width. The height is the least: a longer one pushes down what is below
it, as a text with `grow` does (§6.4).

**The pages.** A band that fits on a page is not split. One that no page can hold
because of its subreports is: what is above them prints on the first page, they
go on over as many as it takes, and what is below follows the last line of the
longest. Those side by side start together and share the pages; one that is lower
down starts where those above it ended. Every page has the furniture of the
report and the headers its groups repeat, and under them those the subreport's
own groups do. `new-page` and `together` (§6.6) hold inside too. The `fill:` of
the band covers its part of every page.

`page.number` and `page.total` are those of the report. Its groups are not
bookmarks (§7.5). A `subreport` does not go in a page header or footer, nor in a
band with a crosstab.

---

## 7. The output document

This section is normative about the *mapping*, because it is where the value
of the whole pipeline is either preserved or thrown away.

### 7.1 Content

Every item that draws text first writes an element into the report's
content, in reading order; the page geometry then references it:

| Template            | Content element             | PDF structure      | HTML                 |
|---------------------|-----------------------------|--------------------|----------------------|
| `text` (role `p`)   | paragraph                   | `P`                | text group           |
| `text` (role `h2`)  | heading, level 2            | `H2`               | `role="heading"`     |
| `row` of a band     | row of one table per run    | `Table`/`TR`/`TD`  | `role="row"`         |
| `row header`        | header row                  | `TR`/`TH`          | `role="row"`         |
| `text` in furniture | paragraph, artifact         | artifact           | `aria-hidden`        |
| `image` with `alt:` | figure, with that text      | `Figure`           | `role="img"`         |
| `image` without     | nothing                     | artifact           | `aria-hidden`        |
| `barcode`           | figure, with its value      | `Figure`           | `role="img"`         |
| `barcode caption`   | paragraph: the value        | `P`                | text group           |
| `subreport`         | those of what it prints, in place | |  |
| `crosstab`          | table, one for each run of columns; a header said again on a later page is an artifact | `Table`/`TR`/`TH`/`TD` | `role="row"` |
| `chart`             | figure: its title and every value, in words | `Figure` | `role="img"`, and each value on its mark |

Rows form a table by **adjacency**: consecutive rows in the emitted flow —
with rules and spacing between them, but no text element — belong to one
table, and a text element closes it. A header row declared in a
`report-header` band and the rows of the `detail` band that follows are
therefore one table, printed across as many pages as it takes, which is what
they are. A paragraph between two runs of rows makes two tables, which is
also what they are.

Page headers and footers, and the headers a group repeats, are
**artifacts**, and do not interrupt a table. Text extraction, reading order
and screen readers skip them, which is the correct treatment of a page
number: it is on the page, it is not the document.

### 7.2 Layout

Each text item becomes one frame bound to its content element, with one line
per laid-out line and one run per line — or, for a row, one run per cell,
positioned with an `x` offset and referencing the character range of that
cell inside the row's plain text (a row's plain text is its cells' text
joined by a single space).

### 7.3 Text measurement

Line breaking and drawing use the same metrics: character to glyph via the
face's `cmap`, advances from `hmtx` plus pair kerning from `kern`, one glyph
per character. The PDF writer places each glyph at the advance the line
breaker measured, and the HTML writer gives every character its own `x`, so
neither the PDF viewer nor the browser re-measures a line. Any other
implementation MUST measure the same way, for the same reason.

Breaking is greedy at spaces: the longest prefix that fits, then the next.
A word longer than the box is split at the last character that fits — no
hyphenation, no justification, no shaping (ligatures, GPOS kerning, complex
scripts) in v0.1.

### 7.4 Checks

After layout the engine checks the finished report for problems a reader
would see and the template cannot express: characters the font has no glyph
for (they print as boxes), geometry that leaves the page, text boxes that
cut their text (§6.4), and images, barcodes, charts and crosstabs that could not be drawn
or read (§6.7–§6.10), inside subreports too. These are
warnings; `primelayout render --strict` turns them into a failure.

### 7.5 Bookmarks

Every group printed, but for those of a subreport, is an entry in the PDF's bookmarks, nested as the groups
are and named by its key as text would show it, pointing at its first header.

### 7.6 `page.total`, and why layout runs twice

`{{ page.total }}` is a value the layout cannot know until the layout is
done, and its width changes what fits on a line. The engine therefore
iterates: lay the report out with a guess, count the pages, lay it out again
with the count, and repeat while the count changes, up to three passes. The
result is a fixpoint or the last pass, and the pass count is bounded so that
a pathological template cannot loop.

This is also why `page.total` may not be used in a way that changes
pagination in a bistable manner — a footer whose height depends on the page
count can oscillate. The engine takes the last pass rather than failing, and
the case is a diagnostic candidate for v0.2.

A `running(…)` in a page footer is the same kind of value, because footers are
laid out when their page opens: it too is taken from the pass before, and the
report is settled when neither changes.

---

## 8. Determinism

Given the same template, the same JSON and the same font files, the output is
byte-identical. Concretely:

- No clock (a date the report needs is data, or a parameter), no random source, no locale from the machine.
- The machine decides one thing and one thing only: **which font file** a
  `family:` resolves to (§4.1), and `$VAR` expansion of a `file:` path. Both
  choose a *file*, never a value that reaches the page. Two machines with the
  same face installed produce the same bytes; two machines with different
  Arials produce different documents, each of which says which Arial it
  carries and embeds it.
- Iteration is over JSON arrays in document order, or in the order a `@data`
  gives, which is stable and does not depend on the machine; object keys are only ever
  addressed by name.
- Every number written to the output is formatted with a fixed number of
  decimals rather than a shortest-round-trip representation.
- The PDF carries no creation date and no random document id; the HTML
  carries no timestamp.

Byte-identity is not fastidiousness: it is what lets a regenerated report be
compared against the one it replaces, and a test assert on a whole file.

---

## 9. Limits

The engine treats a template and a data file as untrusted input — a template
may be uploaded by a customer, and JSON always comes from somewhere else. It
therefore bounds its own work:

| Limit                                   | Value       |
|-----------------------------------------|-------------|
| Template size                           | 4 MiB       |
| Indentation levels                      | 8           |
| Expression length                       | 4 KiB       |
| Nesting inside an expression            | 32          |
| Operators in an expression              | 256         |
| Cells per row                           | 64          |
| Objects per free band                   | 1,024       |
| Images in a template                    | 64          |
| Values in a chart; series by `value`     | 2,000; 8    |
| Values in a crosstab                     | 100,000     |
| Its levels of rows; of columns; values   | 4; 3; 8     |
| Pixels in a picture                     | 50,000,000  |
| Parameters; data sets, of the report or of a subreport | 64; 16 |
| `@report`s                              | 32          |
| Groups per data set; sort keys          | 8; 8        |
| Band instances per report               | 1,000,000   |
| Pages per report                        | 65,536      |
| Layout passes for `page.total`          | 3           |


---

## 10. Open questions

1. **More on groups.** The groups `first:` leaves out as one more group,
   "others". In a crosstab, colours by value, and values one under the other.
2. **Tables from free bands.** Each text of a free `detail` band is a
   paragraph in the structure tree; the rows a reader sees are not a table
   there, as those of `row` are.
3. **Keep-together and splitting.** Several flowing items that must stay on
   one page; a paragraph that may split. Today a flowing band breaks between
   any two items, and a free band only inside a crosstab or a subreport.
4. **More on images.** In a flowing band; vector (SVG); from a file beside
   the template. Barcodes with a chosen QR correction level, GS1-128 and ITF.
5. **More on charts.** A target line; two kinds in one chart; limits of the
   axis chosen by hand; points by two numbers.
6. **More on subreports.** One inside another; one kept in a file of its own
   and shared by several templates; totals handed back to the report around it.
7. **Faces inside collections, and subsetting for HTML.** The PDF embeds a
   subset; the standalone HTML still embeds whole faces (a browser needs the
   `cmap`, which a PDF subset drops). Lifting a face out of a `.ttc` would
   admit most of the fonts macOS ships.
8. **Real font matching.** Family plus one of four styles is a coarse query:
   no weights between regular and bold, no widths, no variable-font axes, no
   synthetic oblique. A template that wants SemiBold names the family the
   face declares (`Inter SemiBold`) and gets it, which works but is not the
   same thing as asking for a weight.
9. **Strict data.** Reject missing paths instead of rendering them empty,
   for templates in production where a silent blank is worse than a failure.
   (`--strict` today covers the finished page, §7.4, not the data.)
10. **Page-scoped aggregates.** `sum` over the rows *on this page* needs the
    pagination result, which the two-pass loop could provide.
