using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using PrimeLayout;

var (root, at) = (args[0], args[1]);

foreach (var file in Directory.GetFiles(Path.Combine(root, "ui/site/examples"), "*.plyt"))
{
    var template = File.ReadAllText(file);
    var json = JsonNode.Parse(File.ReadAllText(Path.ChangeExtension(file, ".json")));
    var to = Path.Combine(at, "reports", Path.GetFileName(file));
    File.WriteAllBytes(Path.ChangeExtension(to, ".pdf"), Report.RenderPdf(template, json));
    File.WriteAllText(Path.ChangeExtension(to, ".html"), Report.RenderHtml(template, json));
}

var first = File.ReadAllText(Path.Combine(root, "examples/first.plyt"));
var data = new { number = "è/€/😀", lines = Array.Empty<object>() };
Check(Report.RenderPdf(first, data).AsSpan().StartsWith("%PDF-"u8), "a PDF");
Check(Report.RenderHtml(first, data).Contains("è/€"), "the data in the page");

var camel = new ReportOptions { Json = new JsonSerializerOptions(JsonSerializerDefaults.Web) };
Check(Report.RenderHtml(first, new Invoice("7/2026", []), camel).Contains("7/2026"), "names as asked");

var error = Refused("template", "#primelayout 0.2\n\n@nonsense\n", null, null);
Check(error.Line == 3 && error.Message.StartsWith("line 3: "), error.Message);
Refused("params", first, data, new() { Params = new Dictionary<string, object?> { ["nobody"] = 1 } });
Refused("fonts", first, data, new() { Fonts = [Encoding.UTF8.GetBytes("text")] });
Check(Refused("check", first, data, new() { Strict = true }).Issues[0].Message != "", "the problems found");

var inter = File.ReadAllBytes(Path.Combine(root, "ui/site/fonts/Inter-Regular.otf"));
var plain = Report.RenderPdf(first, data);
Check(Report.RenderPdf(first, data, new() { Fonts = [inter] }).SequenceEqual(plain), "the font given");
Check(Enumerable.Range(0, 32).AsParallel().All(_ => Report.RenderPdf(first, data).SequenceEqual(plain)), "in parallel");

static ReportException Refused(string stage, string template, object? data, ReportOptions? options)
{
    try
    {
        Report.RenderPdf(template, data, options);
    }
    catch (ReportException e)
    {
        Check(e.Stage == stage, $"{stage}, not {e.Stage}");
        return e;
    }
    throw new Exception($"no error: {stage}");
}

static void Check(bool holds, string what)
{
    if (!holds) throw new Exception($"wrong: {what}");
}

record Invoice(string Number, object[] Lines);
