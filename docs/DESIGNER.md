# The designer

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
more can be added ([ui/README.md](../ui/README.md)).

## As a web site

The same designer runs without a server, with the engine as WebAssembly in the
page: reports and data never leave the browser. [`ui/README.md`](../ui/README.md)
says how to build and publish it.

## Desktop app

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
