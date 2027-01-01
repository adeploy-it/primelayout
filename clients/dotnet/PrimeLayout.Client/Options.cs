using System;

namespace PrimeLayout.Client;

/// <summary>Which service to call, and for how long.</summary>
public sealed class PrimeLayoutClientOptions
{
    /// <summary>The address of the service, when it is one of your own.</summary>
    public string Url { get; set; } = "https://api.primelayout.adeploy.it";

    /// <summary>How long to wait for a report.</summary>
    public TimeSpan Timeout { get; set; } = TimeSpan.FromSeconds(60);
}

/// <summary>What one report may ask for, besides its template and data.</summary>
public sealed class RenderOptions
{
    /// <summary>
    /// The values of the report's <c>@param</c>s, by name: an object with those properties, or a dictionary.
    /// </summary>
    public object? Params { get; set; }

    /// <summary>Fail when the report has problems a reader would see, such as cut text.</summary>
    public bool Strict { get; set; }
}
