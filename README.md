<h1 align="center">PrimeLayout</h1>

<p align="center">
  <b>Design printable reports from JSON data. Get PDF and HTML, page for page the same.</b><br>
  A visual designer and a report engine, open source, in Rust.
</p>

<p align="center">
  <a href="https://github.com/adeploy-it/primelayout/actions/workflows/ci.yml"><img src="https://github.com/adeploy-it/primelayout/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-1f4d3a" alt="License: AGPL-3.0"></a>
  <a href="#where-it-stands"><img src="https://img.shields.io/badge/status-beta-e07a1f" alt="Status: beta"></a>
</p>

![The designer: the fields of the data on the left, the page in the middle, the properties on the right](ui/site/designer.png)

Invoices, sales by region, catalogues with barcodes, dashboards: draw them on
the page, over your own data, and print them from the designer or from a
command. If you have used Crystal Reports, you know the idea: bands, groups,
totals, subreports. Here the report is a **plain text file**, to keep in git,
compare and review like the rest of your code.

## What it makes

Each of these is a template in [`ui/site/examples`](ui/site/examples), ready to
open and change.

| | | |
|:-:|:-:|:-:|
| ![An invoice](ui/site/examples/invoice.png)<br>**Invoice** | ![Sales grouped by region and customer, with running totals](ui/site/examples/sales.png)<br>**Groups and running totals** | ![A dashboard with charts](ui/site/examples/dashboard.png)<br>**Charts** |
| ![A crosstab of customers and months](ui/site/examples/crosstab.png)<br>**Crosstabs** | ![A sheet for each customer, with orders and payments side by side](ui/site/examples/customers.png)<br>**Subreports** | ![A catalogue with pictures, barcodes and QR codes](ui/site/examples/catalog.png)<br>**Pictures and barcodes** |

## Try it

The quickest way is [on the web](https://primelayout.adeploy.it/designer), with
nothing to install: reports and data stay in your browser.

On your computer there is no installer yet: you need [Rust](https://rustup.rs)
1.92 or newer. The first build takes a few minutes.

```sh
git clone https://github.com/adeploy-it/primelayout
cd primelayout
cargo run --release -p primelayout-studio -- ui/site/examples/dashboard.plyt ui/site/examples/dashboard.json --write
```

Then open <http://127.0.0.1:8787>. The designer runs on your computer and your
data stays there. `--write` lets it save over the files it opened.

To print without the designer, from a script or a server:

```sh
cargo run --release -p primelayout-cli -- render ui/site/examples/invoice.plyt ui/site/examples/invoice.json -o out/invoice.pdf
```

Change `.pdf` to `.html` for a web page with the same pages in it.

To make reports inside your own programs, offline, there are
[libraries for JavaScript, Python, C# and PHP](docs/LIBRARIES.md).

Or there is an [HTTP API](docs/API.md):
send a template and its data, get the PDF or the HTML back.

## Why PrimeLayout

- **What you see is what prints.** The engine decides every line and every page
  once, then draws them as PDF and as HTML: the two break in the same places.
- **Made for long reports.** Groups that stay together, headers repeated on
  every page, totals carried over, crosstabs and subreports that go on as long
  as they need.
- **PDFs others can read.** Real text, headings and tables marked for screen
  readers, bookmarks from the groups, and only the glyphs in use: the example
  invoice is about 35 KB.
- **The same input gives the same file**, byte for byte, with the same fonts.
- **Runs where you need it.** A command, an HTTP API, a local designer, a
  desktop app, or a web page with the engine inside (WebAssembly), where the
  data never leaves the browser.

## A report is a text file

The designer writes it for you, and you can write it by hand. Bands print once,
or once for each record:

```
@band report-header
  text style:h1 | Invoice {{ doc.number }}

@band detail source:{{ doc.lines }}
  row
    cell w:120mm style:text | {{ row.desc }}
    cell w:20mm  style:text align:right | {{ row.qty | num(0) }}
    cell w:30mm  style:text align:right | {{ row.amount | money }}

@band report-footer over:{{ doc.lines }}
  rule
  text style:text align:right | Total: {{ sum(row.amount) | money }}
```

The whole file is [`examples/first.plyt`](examples/first.plyt).
[Writing templates](docs/TEMPLATES.md) goes on from there.

## Where it stands

PrimeLayout is young. Everything on this page works and is tested, but the
template format can still change before 1.0. Not there yet:

- ligatures, kerning by font tables, and right-to-left scripts;
- a ready-made installer: the desktop app is a first version, to build yourself;
- data from anything but JSON.

[SPEC.md §10](SPEC.md#10-open-questions) has the open questions, with reasons.

## Documentation

| | |
|---|---|
| [Writing templates](docs/TEMPLATES.md) | Groups, parameters, charts, crosstabs, subreports, by example |
| [The designer](docs/DESIGNER.md) | On your computer, as a web site, as a desktop app |
| [In your program](docs/LIBRARIES.md) | The engine in JavaScript and TypeScript, Python, C# and PHP |
| [The API](docs/API.md) | Reports over HTTP: calling the service, and running your own |
| [SPEC.md](SPEC.md) | The template language, in full |
| [How layout works](docs/ENGINE.md) | From template to pages |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Building, testing, sending a change, and what is in each folder |

Found a problem, or missing something? [Open an issue](https://github.com/adeploy-it/primelayout/issues).

## License

Free software under the [GNU AGPL, version 3](LICENSE), for commercial use too.
To put PrimeLayout in a closed product, or to offer your changed version online
without publishing it, there is a **commercial license**, free until the product
earns more than EUR 100,000 a year: write to
[info@adeploy.it](mailto:info@adeploy.it). The reports you make and the
templates you write are yours either way. [LICENSING.md](LICENSING.md) says it
in full.

The PDF writer is [krilla](https://github.com/LaurenzV/krilla).
