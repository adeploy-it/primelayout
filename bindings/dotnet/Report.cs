using System.Buffers.Binary;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace PrimeLayout;

/// <summary>What a report may be given besides its template and data.</summary>
public sealed class ReportOptions
{
    /// <summary>The values of the report's <c>@param</c>s, by name.</summary>
    public IReadOnlyDictionary<string, object?>? Params { get; init; }

    /// <summary>Throw, instead of making a report with problems a reader would see.</summary>
    public bool Strict { get; init; }

    /// <summary>
    /// Font files (.ttf, .otf), for the families the template names. A family
    /// that is not here is set in Inter.
    /// </summary>
    public IReadOnlyList<byte[]> Fonts { get; init; } = [];

    /// <summary>How <c>data</c> becomes JSON: the names of the properties, above all.</summary>
    public JsonSerializerOptions? Json { get; init; }
}

/// <summary>Reports, made in this process.</summary>
public static class Report
{
    /// <summary>The report as a PDF.</summary>
    /// <param name="template">The text of a <c>.plyt</c> file.</param>
    /// <param name="data">
    /// Anything System.Text.Json writes. For data that is JSON already, a
    /// <see cref="JsonElement"/> or a <c>JsonNode</c>, not its text.
    /// </param>
    /// <param name="options">Parameters, fonts and the rest.</param>
    /// <exception cref="ReportException">The report cannot be made as it is.</exception>
    public static byte[] RenderPdf(string template, object? data = null, ReportOptions? options = null) =>
        Render("pdf", template, data, options);

    /// <summary>The report as one page of HTML that holds all of its pages.</summary>
    /// <inheritdoc cref="RenderPdf"/>
    public static string RenderHtml(string template, object? data = null, ReportOptions? options = null) =>
        Encoding.UTF8.GetString(Render("html", template, data, options));

    private static byte[] Render(string format, string template, object? data, ReportOptions? options)
    {
        ArgumentNullException.ThrowIfNull(template);
        options ??= new ReportOptions();
        var request = JsonSerializer.SerializeToUtf8Bytes(new Dictionary<string, object?>
        {
            ["template"] = template,
            ["data"] = JsonSerializer.SerializeToElement(data ?? new object(), options.Json),
            ["params"] = options.Params,
            ["strict"] = options.Strict,
            ["format"] = format,
        });

        var answer = Call(Message([request, .. options.Fonts]));
        var body = answer.AsSpan(1);
        if (answer[0] == (byte)'E')
        {
            throw new ReportException(JsonSerializer.Deserialize<Refusal>(body)!.Error);
        }
        return body.ToArray();
    }

    // The bytes are described in crates/primelayout-engine/src/lib.rs.
    private static byte[] Message(byte[][] parts)
    {
        var message = new byte[parts.Sum(p => 4 + p.Length)];
        var rest = message.AsSpan();
        foreach (var part in parts)
        {
            BinaryPrimitives.WriteInt32LittleEndian(rest, part.Length);
            part.CopyTo(rest[4..]);
            rest = rest[(4 + part.Length)..];
        }
        return message;
    }

    private static byte[] Call(byte[] message)
    {
        var answer = primelayout_call(message, (nuint)message.Length, out var length);
        try
        {
            var bytes = new byte[checked((int)length)];
            Marshal.Copy(answer, bytes, 0, bytes.Length);
            return bytes;
        }
        finally
        {
            primelayout_free(answer, length);
        }
    }

    [DllImport("primelayout_engine")]
    private static extern nint primelayout_call(byte[] message, nuint length, out nuint answerLength);

    [DllImport("primelayout_engine")]
    private static extern void primelayout_free(nint bytes, nuint length);

    private sealed record Refusal([property: JsonPropertyName("error")] RefusalError Error);
}

/// <summary>A problem a reader of the report would see.</summary>
/// <param name="Page">The page it is on; null when it is of the whole report.</param>
/// <param name="Message">What it is.</param>
public sealed record Issue(
    [property: JsonPropertyName("page")] int? Page,
    [property: JsonPropertyName("message")] string Message);

internal sealed record RefusalError(
    [property: JsonPropertyName("stage")] string Stage,
    [property: JsonPropertyName("message")] string Message,
    [property: JsonPropertyName("line")] int? Line,
    [property: JsonPropertyName("issues")] IReadOnlyList<Issue>? Issues);

/// <summary>The report cannot be made as it is.</summary>
public sealed class ReportException : Exception
{
    internal ReportException(RefusalError error)
        : base(error.Line is int line ? $"line {line}: {error.Message}" : error.Message)
    {
        Stage = error.Stage;
        Line = error.Line;
        Issues = error.Issues ?? [];
    }

    /// <summary>
    /// Where: <c>request</c>, <c>template</c>, <c>params</c>, <c>fonts</c>,
    /// <c>layout</c>, <c>draw</c>, <c>check</c> or <c>internal</c>.
    /// </summary>
    public string Stage { get; }

    /// <summary>The line of the template, when the problem is on one.</summary>
    public int? Line { get; }

    /// <summary>With <see cref="ReportOptions.Strict"/>, the problems found.</summary>
    public IReadOnlyList<Issue> Issues { get; }
}
