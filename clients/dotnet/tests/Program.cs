// The tests, without a framework: `clients/test.sh dotnet` runs them.

using System.Runtime.CompilerServices;
using System.Text;
using System.Text.Json;
using PrimeLayout.Client;

var api = Environment.GetEnvironmentVariable("PRIMELAYOUT_TEST_API")!;
var stub = Environment.GetEnvironmentVariable("PRIMELAYOUT_TEST_STUB")!;
var template = File.ReadAllText(Path.Combine(Here(), "../../../examples/first.plyt"));
var data = new { number = "7/2026", lines = new[] { new { desc = "Perché no", qty = 2, amount = 80m } } };

PrimeLayoutClient At(string name) =>
    new(new PrimeLayoutClientOptions { Url = $"{stub}/{name}" });

async Task<JsonElement> Echo(object? sent = null, RenderOptions? options = null)
{
    using var client = At("echo");
    return JsonDocument.Parse(await client.RenderHtmlAsync("T", sent, options)).RootElement;
}

async Task<PrimeLayoutException> Fails(string name)
{
    using var client = At(name);
    return await Failure(client.RenderPdfAsync("T"));
}

var tests = new (string Name, Func<Task> Run)[]
{
    ("a PDF from the real API", async () =>
    {
        using var client = new PrimeLayoutClient(new PrimeLayoutClientOptions { Url = api });
        var pdf = await client.RenderPdfAsync(template, data);
        Same("%PDF-", Encoding.ASCII.GetString(pdf, 0, 5));
    }),
    ("HTML from the real API, accents and all", async () =>
    {
        using var client = new PrimeLayoutClient(new PrimeLayoutClientOptions { Url = api + "/" });
        var html = await client.RenderHtmlAsync(template, data);
        Same(true, html.StartsWith("<!doctype html>", StringComparison.OrdinalIgnoreCase));
        Same(true, html.Contains("Perché no"));
    }),
    ("a mistake in the template comes with its line", async () =>
    {
        using var client = new PrimeLayoutClient(new PrimeLayoutClientOptions { Url = api });
        var e = await Failure(client.RenderPdfAsync(template.Replace("size: 18pt", "size: huge"), data));
        Same((422, "template", 13), (e.Status, e.Stage, e.Line));
        Same(true, e.Message.StartsWith("line 13: "));
    }),
    ("strict lists what a reader would see broken", async () =>
    {
        using var client = new PrimeLayoutClient(new PrimeLayoutClientOptions { Url = api });
        var e = await Failure(client.RenderPdfAsync(template, new { number = "漢", data.lines }, new RenderOptions { Strict = true }));
        Same(("check", null), (e.Stage, e.Issues[0].Page));
        Same(true, e.Issues[0].Message.Contains("no glyph"));
    }),
    ("everything asked for is sent", async () =>
    {
        var options = new RenderOptions { Params = new { year = 2026 }, Strict = true };
        var body = (await Echo(sent: new { a = 1 }, options: options)).GetProperty("body");
        Same("""{"template": "T", "data": {"a": 1}, "params": {"year": 2026}, "format": "html", "strict": true}""", body.GetRawText());
        using var client = At("echo");
        var pdf = JsonDocument.Parse(await client.RenderPdfAsync("T", new { a = 1 })).RootElement.GetProperty("body");
        Same("""{"template": "T", "data": {"a": 1}, "format": "pdf"}""", pdf.GetRawText());
    }),
    ("it says who it is", async () =>
    {
        var version = typeof(PrimeLayoutClient).Assembly.GetName().Version!.ToString(3);
        Same($"primelayout-client-dotnet/{version}", (await Echo()).GetProperty("headers").GetProperty("user-agent").GetString());
    }),
    ("an HttpClient of the caller's is used and left open", async () =>
    {
        using var http = new HttpClient();
        for (var i = 0; i < 2; i++)
        {
            using var client = new PrimeLayoutClient(new PrimeLayoutClientOptions { Url = stub + "/echo" }, http);
            await client.RenderPdfAsync("T");
        }
    }),
    ("errors carry what the service says", async () =>
    {
        var busy = await Fails("busy");
        Same((429, "limits", "slow down", TimeSpan.FromSeconds(7)), (busy.Status, busy.Stage, busy.Message, busy.RetryAfter));
    }),
    ("an answer that is not from the service is an error too", async () =>
    {
        var gateway = await Fails("gateway");
        Same((502, "connection"), (gateway.Status, gateway.Stage));
        var website = await Fails("website");
        Same((200, "connection"), (website.Status, website.Stage));
    }),
    ("no answer: nobody there, or too slow", async () =>
    {
        using var nobody = new PrimeLayoutClient(new PrimeLayoutClientOptions { Url = "http://127.0.0.1:1" });
        var e = await Failure(nobody.RenderPdfAsync("T"));
        Same((null, "connection"), (e.Status, e.Stage));
        using var slow = new PrimeLayoutClient(new PrimeLayoutClientOptions { Url = stub + "/slow", Timeout = TimeSpan.FromSeconds(0.2) });
        e = await Failure(slow.RenderPdfAsync("T"));
        Same((null, "connection"), (e.Status, e.Stage));
    }),
    ("the caller can give up", async () =>
    {
        using var client = At("slow");
        using var stop = new CancellationTokenSource(50);
        try
        {
            await client.RenderPdfAsync("T", cancellationToken: stop.Token);
        }
        catch (OperationCanceledException)
        {
            return;
        }
        throw new Exception("it went on");
    }),
};

var failed = 0;
foreach (var (name, run) in tests)
{
    try
    {
        await run();
        Console.WriteLine($"ok    {name}");
    }
    catch (Exception e)
    {
        failed++;
        Console.WriteLine($"FAIL  {name}\n      {e.GetType().Name}: {e.Message}");
    }
}
Console.WriteLine($"{tests.Length - failed} of {tests.Length} passed");
return failed == 0 ? 0 : 1;

static string Here([CallerFilePath] string path = "") => Path.GetDirectoryName(path)!;

static void Same<T>(T expected, T found)
{
    if (!EqualityComparer<T>.Default.Equals(expected, found))
    {
        throw new Exception($"expected {expected}, found {found}");
    }
}

static async Task<PrimeLayoutException> Failure(Task call)
{
    try
    {
        await call;
    }
    catch (PrimeLayoutException e)
    {
        return e;
    }
    throw new Exception("it went well");
}
