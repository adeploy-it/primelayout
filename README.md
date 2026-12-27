# PrimeLayout

**A report engine: a template and JSON data in, a PDF or HTML report out.**

PrimeLayout takes a plain-text template and a JSON data source and lays the
report out once — every line broken, every page decided, every glyph placed —
then draws that layout as a PDF, as HTML, or both. The two show the same
line breaks at the same positions, because they are drawn from the same
measurements.

```
data.json   ┐                         ┌─▶ invoice.pdf    tagged, fonts subset
            ├─▶ primelayout render ───┤
invoice.plyt┘                         └─▶ invoice.html   same layout, text stays text
```

Think Crystal Reports — bands, data binding, aggregates, page furniture —
with the report definition in a text file you can diff, review and keep in
git, and a studio to edit it visually.

- **PDF** written with [krilla](https://github.com/LaurenzV/krilla): fonts
  subset to the glyphs used (the example invoice is 25 KB), and a structure
  tree — headings, paragraphs, tables with header cells, headers and footers
  marked as artifacts — so the PDF is readable by screen readers and
  extracts cleanly.
- **HTML** as one self-contained page with an SVG per report page and a print
  stylesheet: open it in a browser, select and search the text, print it on
  the right paper size.
- **Deterministic**: the same template, data and fonts give byte-identical
  files.

The template language is specified in [SPEC.md](SPEC.md). How layout works
is in [docs/ENGINE.md](docs/ENGINE.md).

## A template

```
#primelayout 0.2

@meta
  title: Invoice {{ doc.number }}
  lang: it
  locale: it-IT

@font body
  family: Inter, Segoe UI, Arial

@style h1
  font: body
  size: 18pt
  role: h1

@style cellx
  font: body
  size: 10pt

@page
  size: A4
  margin: 20mm

@band report-header
  text style:h1 | Fattura n. {{ doc.number }}
  space 6mm

@band detail source:{{ doc.lines }}
  row
    cell w:100mm style:cellx | {{ row.desc }}
    cell w:20mm  style:cellx align:right | {{ row.qty | num(0) }}
    cell w:30mm  style:cellx align:right | {{ row.amount | money }}

@band report-footer
  rule
  text style:cellx align:right | Totale: {{ sum(row.amount) | money }}

@band page-footer
  text style:cellx align:right | Pagina {{ page.number }} di {{ page.total }}
```

```sh
primelayout render examples/invoice.plyt examples/invoice.json -o out/invoice.pdf
primelayout render examples/invoice.plyt examples/invoice.json -o out/invoice.html
```

Bands can also have a height and hold objects placed by coordinates — text
boxes, lines, rectangles — with computed values and conditions:

```
@band detail source:{{ doc.lines }} h:7mm
  text at:0mm,0mm size:80mm,7mm style:cellx valign:middle | {{ row.desc }}
  text at:90mm,0mm size:30mm,7mm style:cellx align:right | {{ row.qty * row.price | money }}
  rect at:0mm,1mm size:1mm,5mm stroke:0pt fill:#e07a1f when:{{ row.qty * row.price >= 1000 }}
```

`examples/invoice-free.plyt` is the example invoice designed that way.

A `@data` set filters, sorts and groups the records before they print, and a
`@param` is a value asked for each run:

```
@param min
  type: number
  label: Importo minimo
  default: 0

@data sales
  source: {{ doc.sales }}
  where: {{ row.amount >= param.min }}
  group: region by:{{ row.region }} repeat
  sort: {{ row.date }}

@band group-header region h:8mm
  text at:0mm,0mm size:80mm,6mm style:h2 | {{ row.region }}

@band detail source:{{ data.sales }} h:5mm
  text at:0mm,0mm size:80mm,5mm style:cellx | {{ row.item }}

@band group-footer region h:7mm
  text at:0mm,1mm size:120mm,5mm style:cellx | Totale {{ row.region }}: {{ sum(row.amount) | money }}
```

```sh
primelayout render examples/sales.plyt examples/sales.json -o out/sales.pdf -p min=1000
```

Groups nest, can be kept on one page or start on a new one, and become the
bookmarks of the PDF. They can go by their total and keep only the largest
(`order:{{ sum(row.amount) }} desc first:10`), and `running(row.amount)` adds up
record by record, or from page to page in a page header or footer.
`examples/sales.plyt` does all of this.

Pictures are PNG or JPEG in base64: kept in the template (`@image`), so that a
report stays one file, or coming from the data. Barcodes are drawn as shapes,
sharp at any size:

```
  image at:0mm,0mm size:15mm,15mm src:logo alt:{{ 'ACME' }}
  image at:0mm,20mm size:30mm,30mm | {{ row.photo }}
  barcode at:35mm,20mm size:44mm,20mm type:ean13 caption | {{ row.ean }}
  barcode at:85mm,20mm size:26mm,26mm type:qr | https://example.com/{{ row.code }}
```

`examples/catalog.plyt` uses all four.

Charts are drawn by the engine too, with real text and no picture in between:
columns, bars, lines, areas, pies and donuts, one or more series, stacked or as
shares, the largest few with the others put together:

```
  chart at:0mm,0mm size:87mm,70mm type:bar source:data.sales by:row.customer desc first:6 others:{{ 'Others' }} labels | Best customers
    value of:{{ sum(row.amount) | money(0) }}
```

`examples/dashboard.plyt` is a page of them, over the data of `sales.json`.

A crosstab makes its rows and its columns out of the data, with totals both
ways, and goes on over as many pages as it takes (SPEC §6.10):

```
  crosstab at:0mm,0mm size:180mm,30mm source:{{ data.sales }}
    row by:{{ row.region }} total:{{ 'Total' }} | Region
    row by:{{ row.customer }} total:{{ 'Total ' & row.region }} | Customer
    column by:{{ row.date | date('mm/yyyy') }} total:{{ 'Year' }}
    value of:{{ sum(row.amount) | money(0) }}
```

`examples/crosstab.plyt` has three, one of them in every group.

A subreport is a report of its own, with its parameters, filter and groups, that
prints inside each record of another and goes on over as many pages as it takes
(SPEC §6.11):

```
@report orders
  @param customer
    type: number
  @data mine
    source: {{ doc.orders }}
    where: {{ row.customer = param.customer }}
  @band detail source:{{ data.mine }} h:5mm
    text at:0mm,0mm size:80mm,5mm style:cellx | {{ row.item }}

@band detail source:{{ doc.customers }} h:20mm
  text at:0mm,0mm size:120mm,6mm style:h1 | {{ row.name }}
  subreport at:0mm,8mm size:110mm,10mm report:orders
    param customer of:{{ row.id }}
```

`examples/customers.plyt` has three for each customer, two of them side by side.

The format follows the extension (or `--format pdf|html`). Problems a reader
would see — a character the font cannot draw, text off the page — are
printed as warnings; `--strict` makes them fail the render.

## What works today

Current state:

| Piece                                          | State        |
|------------------------------------------------|--------------|
| Template grammar and parser (`.plyt`)          | implemented  |
| Expressions: paths, aggregates, filters        | implemented  |
| Arithmetic, comparisons, `if`, `round`         | implemented  |
| Free placement: text boxes, lines, rectangles  | implemented  |
| Conditional printing (`when:`)                 | implemented  |
| Parameters, record filter, sorting             | implemented  |
| Groups: totals, keep together, repeated header | implemented  |
| Running totals, carried from page to page      | implemented  |
| Groups ordered by a total, the first N of them | implemented  |
| PDF bookmarks from groups                      | implemented  |
| Images, from the template or the data          | implemented  |
| Barcodes: Code 128, Code 39, EAN-13, EAN-8, QR | implemented  |
| Charts: column, bar, line, area, pie, donut    | implemented  |
| Fonts resolved by family, embedded in the file | implemented  |
| Text measurement and greedy line breaking      | implemented  |
| Bands, pagination, page furniture              | implemented  |
| PDF writer: subset fonts, tagged structure     | implemented  |
| HTML writer: SVG pages, print stylesheet       | implemented  |
| Checks: missing glyphs, off-page geometry      | implemented  |
| Designer: visual editing, preview, export      | implemented  |
| Designer as a static web site (WebAssembly)    | implemented  |
| Desktop app (Tauri)                            | first version|
| Crosstabs: levels, totals, shares, over pages  | implemented  |
| Subreports: linked or nested, over pages       | implemented  |
| Shaping (ligatures, GPOS kerning, RTL)         | not yet      |

The gaps are listed, with reasons, in [SPEC.md §10](SPEC.md#10-open-questions).

## The studio

A report designer, in the browser or as a desktop app. The sheet shows the
report's sections one under the other, filled with the first record of the
data, and objects are moved, resized, aligned and typed in directly:

- **Design**: drag fields from the data onto a section, draw texts, lines
  and frames, snap to edges, align and space several objects, undo and redo.
  The right panel has the properties of what is selected, the left one the
  fields, the structure and the problems found. Any formula opens in an
  editor that tries it on the data as it is typed. *Groups and sorting*
  chooses which records print, in what order and in which groups. A subreport
  starts linked to the records around it, and a double click opens it.
- **Preview**: the finished pages, exactly as they print, with the report's
  parameters to fill in and an index of its groups.
- **Text** and **Data**: the template and the JSON as text. Text and design
  are two views of the same template, comments included.

The menus at the top have everything the designer does, with the keys that do
the same; under them are the tools for drawing, and on the right the language,
**Export** and **Save**. Zoom and real data are at the bottom right.

A section of the older, flowing kind shows its items stacked, with a
*Convert* button that turns them into free objects printed in the same
place. **Export PDF** and **Export HTML** ask where to save,
and write exactly what `primelayout render` writes; a browser with no such
window (Firefox, Safari) downloads the file.

```sh
cargo run -p primelayout-studio -- examples/invoice-free.plyt examples/invoice.json --write
# → http://127.0.0.1:8787
```

`--write` lets the page save, over the files it opened or under another name;
without it the studio is read-only. It binds to loopback, answers only its own
page, and opens and writes only `.plyt` and `.json` files. It still reads
whatever fonts a template names, which is right for a tool on your machine and
wrong for anything listening on a public interface.

The designer is in Italian and English, and starts in the browser's language;
more can be added ([ui/README.md](ui/README.md)).

### As a web site

The same designer runs without a server, with the engine as WebAssembly in the
page: reports and data never leave the browser. [`ui/README.md`](ui/README.md)
says how to build and publish it.

### Desktop app

`primelayout-desktop` is the same studio in its own window
([Tauri 2](https://tauri.app/), WebView2 on Windows). It starts the studio on
a private loopback port and opens it; saving is on.

```sh
cargo run -p primelayout-desktop -- examples/invoice.plyt examples/invoice.json
```

With no arguments it opens `Documents/PrimeLayout/fattura.plyt` and its data,
creating both from the bundled example the first time. To build an installer
(`.msi` / NSIS `.exe`), install the Tauri CLI (`cargo install tauri-cli
--version "^2"`) and run `cargo tauri build` in `crates/primelayout-desktop`.

## Building

```sh
cargo build --release
cargo test
cargo clippy --workspace --all-targets -- -D warnings
```

Rust 1.92 or newer. Plain `cargo build` and `cargo test` cover the engine,
the CLI and the studio; the desktop app needs a system webview to build
(always present on Windows 10/11; `libwebkit2gtk-4.1-dev` on Linux) and is
built with `-p primelayout-desktop`.

Fonts come from the machine: a template names families (`family: Inter, Segoe
UI, Arial`) and the engine embeds the first one installed here. `primelayout
fonts [filter]` lists what that is. A report that must not depend on what is
installed pins a file instead, with `file: <path>` — `--font <path>` on
`render` and the studio sets `$PRIMELAYOUT_FONT` for templates written that
way.

## Layout of this repository

| Path                        | What                                          |
|-----------------------------|-----------------------------------------------|
| `SPEC.md`                   | The template language, normative              |
| `docs/ENGINE.md`            | How layout and pagination actually work       |
| `crates/primelayout-core`   | Parser, expressions, layout, PDF and HTML     |
| `crates/primelayout-cli`    | The `primelayout` command                     |
| `crates/primelayout-design` | What the designer asks the engine             |
| `crates/primelayout-studio` | The designer over loopback HTTP, and its files|
| `crates/primelayout-wasm`   | The engine for the designer as a web site     |
| `ui/`                       | The designer's page (Angular)                 |
| `crates/primelayout-desktop`| The designer as a desktop app (Tauri)         |
| `examples/`                 | Two invoices, sales by group, in charts and in crosstabs, a catalogue, customers with subreports |

## Licence

PrimeLayout is free software under the [GNU AGPL, version 3](LICENSE). To put
it in a closed product, or in an online service whose source you keep to
yourself, there is a commercial licence. The reports you make are yours either
way, and so are your templates. [LICENSING.md](LICENSING.md) says it in full,
and [CONTRIBUTING.md](CONTRIBUTING.md) what to know before sending a change.

The specification is CC-BY-4.0.
