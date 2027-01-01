# PrimeLayout for .NET

Make PDF and HTML reports from a template and JSON data.
The engine runs inside your program: it works offline, and your data goes
nowhere. Templates are text files, drawn with the
[designer](https://primelayout.adeploy.it/designer) or
[written by hand](https://github.com/adeploy-it/primelayout/blob/main/docs/TEMPLATES.md).

```csharp
using PrimeLayout;

var template = File.ReadAllText("invoice.plyt");
byte[] pdf = Report.RenderPdf(template, new
{
    number = "7/2026",
    lines = new[] { new { desc = "Hosting", qty = 2, amount = 80 } },
});
File.WriteAllBytes("invoice.pdf", pdf);
```

`Report.RenderHtml` takes the same and gives the same pages as HTML. .NET 8 or
newer, on Windows (x64), macOS and Linux (glibc 2.28 or newer).

[All the options, fonts and errors](https://github.com/adeploy-it/primelayout/blob/main/docs/LIBRARIES.md).

## License

The [GNU AGPL, version 3](https://github.com/adeploy-it/primelayout/blob/main/LICENSE):
if you give others a program with PrimeLayout inside, they must get the source
of the whole program. For closed products there is a
[commercial license](https://github.com/adeploy-it/primelayout/blob/main/LICENSING.md).
The reports you make are yours.
