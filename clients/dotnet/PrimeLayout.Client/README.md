# PrimeLayout.Client

PDF and HTML reports from a template and JSON data, in .NET. It calls the
[PrimeLayout](https://primelayout.adeploy.it)
[API](https://github.com/adeploy-it/primelayout/blob/main/docs/API.md), so
there is no engine to install. It is for .NET 8 or newer, and for .NET
Framework 4.6.2 or newer through .NET Standard 2.0.

```sh
dotnet add package PrimeLayout.Client
```

```csharp
using PrimeLayout.Client;

using var client = new PrimeLayoutClient();
var template = File.ReadAllText("invoice.plyt");
var data = new { number = "7/2026", lines = new[] { new { desc = "Hosting", qty = 2, amount = 80m } } };

File.WriteAllBytes("invoice.pdf", await client.RenderPdfAsync(template, data));
string page = await client.RenderHtmlAsync(template, data);
```

The template is a text file: draw it in the
[designer](https://primelayout.adeploy.it/designer), or
[write it](https://github.com/adeploy-it/primelayout/blob/main/docs/TEMPLATES.md).
The data is anything `System.Text.Json` can write, with the names of its
properties as they are: for `doc.number` the property is `number`, or has
`[JsonPropertyName("number")]`.

Keep one client and use it for every report. With `IHttpClientFactory`, give it
the `HttpClient`: `new PrimeLayoutClient(options, http)`.

## Options

```csharp
var client = new PrimeLayoutClient(new PrimeLayoutClientOptions
{
    Url = "https://reports.example.com",
    Timeout = TimeSpan.FromSeconds(30),
});
var options = new RenderOptions { Params = new { year = 2026 }, Strict = true };
await client.RenderPdfAsync(template, data, options, cancellationToken);
```

- `Url`: your own copy of the service; ours when absent.
- `Timeout`: how long to wait for a report, 60 seconds when absent.
- `Params`: the values of the report's `@param`s.
- `Strict`: fail if a reader would see problems, such as cut text.

## Errors

When there is no report, the call throws a `PrimeLayoutException`:

```csharp
try
{
    await client.RenderPdfAsync(template, data);
}
catch (PrimeLayoutException e)
{
    Console.Error.WriteLine($"{e.Stage} {e.Message}"); // template line 12: …
}
```

`Stage` says what went wrong, [as in the API](https://github.com/adeploy-it/primelayout/blob/main/docs/API.md#errors),
or is `connection` when the service did not answer. There are also `Status`,
`Line`, `Issues` (what `Strict` found) and `RetryAfter`, how long to wait when you have
asked too much: our service makes 30 reports a minute for each address. The
client does not try again by itself.

The template and the data travel to the service, which does not keep them:
[privacy](https://github.com/adeploy-it/primelayout/blob/main/docs/API.md#privacy).

## License

[MIT](https://opensource.org/license/mit), in closed products too. The engine behind the service has
[a licence of its own](https://github.com/adeploy-it/primelayout/blob/main/LICENSING.md).
