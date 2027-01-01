# PrimeLayout in your program

The engine as a library for JavaScript and TypeScript, Python, C# and PHP. It
works offline, and templates and data stay in your program. To call a service
instead, and install nothing, there is [the HTTP API](API.md).

The packages are not on npm, PyPI, NuGet and Packagist yet. Until then, build
them from this repository ([bindings/README.md](../bindings/README.md)) and
install the files in `out/bindings/`:

| Language   | Install                                                        | Runs on |
|------------|----------------------------------------------------------------|---------|
| JavaScript | `npm install ./primelayout-0.1.0.tgz`                          | Node 18 or newer, browsers |
| Python     | `pip install ./primelayout-0.1.0-….whl`                        | Python 3.9 or newer |
| C#         | `dotnet add package PrimeLayout --source <folder>`             | .NET 8 or newer; not .NET Framework |
| PHP        | `composer config repositories.primelayout artifact <folder>`, then `composer require adeploy/primelayout` | PHP 8.1 or newer, with `proc_open` allowed; the `zip` extension to install it |

JavaScript runs wherever WebAssembly does. The others carry the engine for
Windows x64, macOS (Intel and Apple) and Linux (x64 and ARM). On Linux, Python
and C# need glibc 2.28 or newer, so not Alpine; PHP runs there too.

## Making a report

Two functions, the same everywhere. One gives a PDF, as bytes; the other the
same pages as HTML, as text.

```js
import { renderPdf, renderHtml } from 'primelayout';
const pdf = await renderPdf(template, { number: '7/2026', lines: [] });
```

```python
from primelayout import render_pdf, render_html
pdf = render_pdf(template, {"number": "7/2026", "lines": []})
```

```csharp
using PrimeLayout;
byte[] pdf = Report.RenderPdf(template, new { number = "7/2026", lines = Array.Empty<object>() });
```

```php
use PrimeLayout\Report;
$pdf = Report::renderPdf($template, ['number' => '7/2026', 'lines' => []]);
```

`template` is the text of a `.plyt` file, not its path. The data is what your
language makes JSON of: objects, dictionaries, arrays. If you have JSON as a
text, parse it first. [`examples/first.plyt`](../examples/first.plyt) goes with
the data above.

## Options

| What                                   | JavaScript         | Python       | C# (`ReportOptions`) | PHP          |
|----------------------------------------|--------------------|--------------|----------------------|--------------|
| Values of the report's `@param`s       | `{ params: {…} }`  | `params={…}` | `Params`             | `params: […]` |
| An error instead of a report with problems a reader would see | `{ strict: true }` | `strict=True` | `Strict` | `strict: true` |
| Font files                             | `{ fonts: [bytes] }` | `fonts=[bytes]` | `Fonts`         | `fonts: [$bytes]` |

C# writes the names of properties as they are in the code. For
`Number` in the code and `number` in the template, give `ReportOptions.Json` the
serializer options you want, such as `new(JsonSerializerDefaults.Web)`.

## Fonts

The engine does not read the fonts of the machine: the same report is the same
file, byte for byte, on your computer and on the server, and from any of these
languages. What a template names is set in Inter, unless you hand over the font:

```python
fonts = [Path("Arial.ttf").read_bytes(), Path("Arial-Bold.ttf").read_bytes()]
pdf = render_pdf(template, data, fonts=fonts)
```

The engine reads in each file which family and style it is. Give all the styles
the template uses: when one of a family is missing, that is an error. `.ttf` and
`.otf` are fine, collections (`.ttc`) only for their first font. Check that the
licence of the font lets you embed it. `file:` in a template is ignored.

## Errors

A report that cannot be made throws `ReportError` (JavaScript, Python) or
`ReportException` (C#, PHP), with the message of the engine and:

| What                 | What it says                                                   |
|----------------------|----------------------------------------------------------------|
| `stage`              | Where: `request`, `template`, `params`, `fonts`, `layout`, `draw`, `check`, or `internal`, which is a [defect of ours](https://github.com/adeploy-it/primelayout/issues) |
| `line` (PHP: `templateLine`) | The line of the template, when the problem is on one   |
| `issues`             | With `strict`, the problems: a `message` and its `page`, if it is on one |

## Good to know

- A small report takes a few milliseconds, a long one seconds, and the call
  waits for it. Python lets other threads work meanwhile. In JavaScript the
  promise does not help: the work holds up the page or the server, so give long
  reports to a worker.
- There are no limits on time or memory, as the API has. For templates written by
  strangers, use [the API on your server](API.md#running-your-own).
- In a browser the engine is a file of 5 MB, 2 MB compressed, fetched at the
  first report; `load()` fetches it earlier. Bundlers bring it along by
  themselves.

## Licence

The libraries contain the engine, so they have its licence, the
[GNU AGPL](../LICENSE): a program that contains them and that you give to others
must come with its whole source, under the AGPL. To put them in a closed product
you need the commercial licence: [LICENSING.md](../LICENSING.md). The reports
you make are yours.
