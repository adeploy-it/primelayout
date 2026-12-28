# Writing templates

A tour of what a template can do, by example. The language in full is in
[SPEC.md](../SPEC.md). The designer writes all of this for you, and shows it in
its *Text* tab.

## The first one

A template is made of bands: some print once, the `detail` one for each record
of the data.

```
#primelayout 0.2

@meta
  title: Invoice {{ doc.number }}
  lang: en
  locale: en-GB

@font body
  family: Inter, Segoe UI, Helvetica, Arial, DejaVu Sans, Liberation Sans

@style h1
  font: body
  size: 18pt
  role: h1

@style text
  font: body
  size: 10pt

@page
  size: A4
  margin: 20mm

@band report-header
  text style:h1 | Invoice {{ doc.number }}
  space 6mm

@band detail source:{{ doc.lines }}
  row
    cell w:120mm style:text | {{ row.desc }}
    cell w:20mm  style:text align:right | {{ row.qty | num(0) }}
    cell w:30mm  style:text align:right | {{ row.amount | money }}

@band report-footer over:{{ doc.lines }}
  rule
  text style:text align:right | Total: {{ sum(row.amount) | money }}

@band page-footer
  text style:text align:right | Page {{ page.number }} of {{ page.total }}
```

It is `examples/first.plyt`, and prints the lines of `invoice.json`:

```sh
primelayout render examples/first.plyt ui/site/examples/invoice.json -o out/first.pdf
```

## Placing objects

Bands can also have a height and hold objects placed by coordinates — text
boxes, lines, rectangles — with computed values and conditions:

```
@band detail source:{{ doc.lines }} h:7mm
  text at:0mm,0mm size:80mm,7mm style:text valign:middle | {{ row.desc }}
  text at:90mm,0mm size:30mm,7mm style:text align:right | {{ row.qty * row.price | money }}
  rect at:0mm,1mm size:1mm,5mm stroke:0pt fill:#e07a1f when:{{ row.qty * row.price >= 1000 }}
```

`examples/invoice-free.plyt` is the example invoice designed that way.

## Filters, sorting, groups, parameters

A `@data` set filters, sorts and groups the records before they print, and a
`@param` is a value asked for each run:

```
@param min
  type: number
  label: Lowest amount
  default: 0

@data sales
  source: {{ doc.sales }}
  where: {{ row.amount >= param.min }}
  group: region by:{{ row.region }} repeat
  sort: {{ row.date }}

@band group-header region h:8mm
  text at:0mm,0mm size:80mm,6mm style:h2 | {{ row.region }}

@band detail source:{{ data.sales }} h:5mm
  text at:0mm,0mm size:80mm,5mm style:text | {{ row.item }}

@band group-footer region h:7mm
  text at:0mm,1mm size:120mm,5mm style:text | Total {{ row.region }}: {{ sum(row.amount) | money }}
```

```sh
primelayout render examples/sales.plyt examples/sales.json -o out/sales.pdf -p min=1000
```

Groups nest, can be kept on one page or start on a new one, and become the
bookmarks of the PDF. They can go by their total and keep only the largest
(`order:{{ sum(row.amount) }} desc first:10`), and `running(row.amount)` adds up
record by record, or from page to page in a page header or footer.
`examples/sales.plyt` does all of this.

## Pictures and barcodes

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

## Charts

Charts are drawn by the engine too, with real text and no picture in between:
columns, bars, lines, areas, pies and donuts, one or more series, stacked or as
shares, the largest few with the others put together:

```
  chart at:0mm,0mm size:87mm,70mm type:bar source:data.sales by:row.customer desc first:6 others:{{ 'Others' }} labels | Best customers
    value of:{{ sum(row.amount) | money(0) }}
```

`examples/dashboard.plyt` is a page of them, over the data of `sales.json`.

## Crosstabs

A crosstab makes its rows and its columns out of the data, with totals both
ways, and goes on over as many pages as it takes ([SPEC §6.10](../SPEC.md)):

```
  crosstab at:0mm,0mm size:180mm,30mm source:{{ data.sales }}
    row by:{{ row.region }} total:{{ 'Total' }} | Region
    row by:{{ row.customer }} total:{{ 'Total ' & row.region }} | Customer
    column by:{{ row.date | date('mm/yyyy') }} total:{{ 'Year' }}
    value of:{{ sum(row.amount) | money(0) }}
```

`examples/crosstab.plyt` has three, one of them in every group.

## Subreports

A subreport is a report of its own, with its parameters, filter and groups, that
prints inside each record of another and goes on over as many pages as it takes
([SPEC §6.11](../SPEC.md)):

```
@report orders
  @param customer
    type: number
  @data mine
    source: {{ doc.orders }}
    where: {{ row.customer = param.customer }}
  @band detail source:{{ data.mine }} h:5mm
    text at:0mm,0mm size:80mm,5mm style:text | {{ row.item }}

@band detail source:{{ doc.customers }} h:20mm
  text at:0mm,0mm size:120mm,6mm style:h1 | {{ row.name }}
  subreport at:0mm,8mm size:110mm,10mm report:orders
    param customer of:{{ row.id }}
```

`examples/customers.plyt` has three for each customer, two of them side by side.

## Rendering

The format follows the extension (or `--format pdf|html`). Problems a reader
would see — a character the font cannot draw, text off the page — are
printed as warnings; `--strict` makes them fail the render.

## Fonts

Fonts come from the machine: a template names families (`family: Inter, Segoe
UI, Arial`) and the engine embeds the first one installed here. `primelayout
fonts [filter]` lists what that is. A report that must not depend on what is
installed pins a file instead, with `file: <path>` — `--font <path>` on
`render` and the studio sets `$PRIMELAYOUT_FONT` for templates written that
way.
