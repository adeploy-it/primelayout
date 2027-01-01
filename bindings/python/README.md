# PrimeLayout for Python

Make PDF and HTML reports from a template and JSON data.
The engine runs inside your program: it works offline, and your data goes
nowhere. Templates are text files, drawn with the
[designer](https://primelayout.adeploy.it/designer) or
[written by hand](https://github.com/adeploy-it/primelayout/blob/main/docs/TEMPLATES.md).

```python
from pathlib import Path
from primelayout import render_pdf

template = Path("invoice.plyt").read_text(encoding="utf-8")
pdf = render_pdf(template, {
    "number": "7/2026",
    "lines": [{"desc": "Hosting", "qty": 2, "amount": 80}],
})
Path("invoice.pdf").write_bytes(pdf)
```

`render_html` takes the same and gives the same pages as HTML. Python 3.9 or
newer, on Windows, macOS and Linux (glibc 2.28 or newer); no dependencies.

[All the options, fonts and errors](https://github.com/adeploy-it/primelayout/blob/main/docs/LIBRARIES.md).

## License

The [GNU AGPL, version 3](https://github.com/adeploy-it/primelayout/blob/main/LICENSE):
if you give others a program with PrimeLayout inside, they must get the source
of the whole program. For closed products there is a
[commercial license](https://github.com/adeploy-it/primelayout/blob/main/LICENSING.md).
The reports you make are yours.
