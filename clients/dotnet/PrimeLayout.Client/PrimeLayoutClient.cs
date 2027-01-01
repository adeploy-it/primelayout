using System;
using System.Collections.Generic;
using System.IO;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace PrimeLayout.Client;

/// <summary>
/// Makes reports through the PrimeLayout API. Keep one and use it for every report, from any thread.
/// </summary>
public sealed class PrimeLayoutClient : IDisposable
{
    private static readonly string Agent =
        "primelayout-client-dotnet/" + typeof(PrimeLayoutClient).Assembly.GetName().Version!.ToString(3);

    private readonly Uri address;
    private readonly TimeSpan timeout;
    private readonly HttpClient http;
    private readonly bool ownsHttp;

    /// <summary>A client with an <see cref="HttpClient"/> of its own.</summary>
    public PrimeLayoutClient(PrimeLayoutClientOptions? options = null)
        : this(options, new HttpClient { Timeout = Timeout.InfiniteTimeSpan }, true)
    {
    }

    /// <summary>
    /// A client that uses yours, such as one from <c>IHttpClientFactory</c>, and leaves it open.
    /// The shorter of the two timeouts counts.
    /// </summary>
    public PrimeLayoutClient(PrimeLayoutClientOptions? options, HttpClient http)
        : this(options, http ?? throw new ArgumentNullException(nameof(http)), false)
    {
    }

    private PrimeLayoutClient(PrimeLayoutClientOptions? options, HttpClient http, bool ownsHttp)
    {
        options ??= new PrimeLayoutClientOptions();
        address = new Uri(options.Url.TrimEnd('/') + "/v1/render");
        timeout = options.Timeout;
        this.http = http;
        this.ownsHttp = ownsHttp;
    }

    /// <summary>The report as a PDF.</summary>
    /// <param name="template">The text of a <c>.plyt</c> file.</param>
    /// <param name="data">The data, anything <see cref="JsonSerializer"/> takes.</param>
    /// <param name="options">Parameters and checks.</param>
    /// <param name="cancellationToken">To give up early.</param>
    /// <exception cref="PrimeLayoutException">There is no report, and why.</exception>
    public Task<byte[]> RenderPdfAsync(
        string template,
        object? data = null,
        RenderOptions? options = null,
        CancellationToken cancellationToken = default) =>
        RenderAsync("pdf", "application/pdf", template, data, options, cancellationToken);

    /// <summary>The same report as a web page, whole in one text.</summary>
    /// <inheritdoc cref="RenderPdfAsync"/>
    public async Task<string> RenderHtmlAsync(
        string template,
        object? data = null,
        RenderOptions? options = null,
        CancellationToken cancellationToken = default) =>
        Encoding.UTF8.GetString(
            await RenderAsync("html", "text/html", template, data, options, cancellationToken).ConfigureAwait(false));

    /// <summary>Closes the connections, unless the <see cref="HttpClient"/> is yours.</summary>
    public void Dispose()
    {
        if (ownsHttp)
        {
            http.Dispose();
        }
    }

    private async Task<byte[]> RenderAsync(
        string format,
        string type,
        string template,
        object? data,
        RenderOptions? options,
        CancellationToken cancellationToken)
    {
        using var request = new HttpRequestMessage(HttpMethod.Post, address);
        request.Content = new ByteArrayContent(Body(format, template, data, options));
        request.Content.Headers.ContentType = new MediaTypeHeaderValue("application/json");
        request.Headers.TryAddWithoutValidation("User-Agent", Agent);

        using var late = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        late.CancelAfter(timeout);
        try
        {
            using var answer = await http.SendAsync(request, late.Token).ConfigureAwait(false);
            var bytes = await answer.Content.ReadAsByteArrayAsync().ConfigureAwait(false);
            if (answer.IsSuccessStatusCode && answer.Content.Headers.ContentType?.MediaType == type)
            {
                return bytes;
            }
            throw Refusal(answer, bytes);
        }
        catch (OperationCanceledException e) when (!cancellationToken.IsCancellationRequested)
        {
            throw new PrimeLayoutException("connection", $"no answer in time from {address}", inner: e);
        }
        catch (Exception e) when (e is HttpRequestException or IOException)
        {
            throw new PrimeLayoutException("connection", $"cannot reach {address}: {e.Message}", inner: e);
        }
    }

    private static byte[] Body(string format, string template, object? data, RenderOptions? options)
    {
        var request = new Dictionary<string, object?> { ["template"] = template };
        if (data is not null)
        {
            request["data"] = data;
        }
        if (options?.Params is not null)
        {
            request["params"] = options.Params;
        }
        request["format"] = format;
        if (options?.Strict == true)
        {
            request["strict"] = true;
        }
        return JsonSerializer.SerializeToUtf8Bytes(request);
    }

    private static PrimeLayoutException Refusal(HttpResponseMessage answer, byte[] body)
    {
        var status = (int)answer.StatusCode;
        PrimeLayoutException refusal;
        try
        {
            using var json = JsonDocument.Parse(body);
            var error = json.RootElement.GetProperty("error");
            var message = error.GetProperty("message").GetString()!;
            int? line = error.TryGetProperty("line", out var on) ? on.GetInt32() : null;
            refusal = new PrimeLayoutException(
                error.GetProperty("stage").GetString()!, line is null ? message : $"line {line}: {message}", status)
            {
                Line = line,
            };
            if (error.TryGetProperty("issues", out var found))
            {
                var issues = new List<Issue>();
                foreach (var issue in found.EnumerateArray())
                {
                    var page = issue.GetProperty("page");
                    issues.Add(new Issue(
                        page.ValueKind == JsonValueKind.Number ? page.GetInt32() : null,
                        issue.GetProperty("message").GetString()!));
                }
                refusal.Issues = issues;
            }
        }
        catch (Exception e) when (e is JsonException or KeyNotFoundException or InvalidOperationException)
        {
            // Not the service's: a proxy's page, or another site.
            refusal = new PrimeLayoutException("connection", $"unexpected answer, with status {status}", status);
        }
        refusal.RetryAfter = answer.Headers.RetryAfter?.Delta;
        return refusal;
    }
}
