using System;
using System.Collections.Generic;

namespace PrimeLayout.Client;

/// <summary>A problem that <see cref="RenderOptions.Strict"/> found in the finished report.</summary>
public sealed class Issue
{
    internal Issue(int? page, string message)
    {
        Page = page;
        Message = message;
    }

    /// <summary>The page it is on; null when it is not about one.</summary>
    public int? Page { get; }

    /// <summary>What it is.</summary>
    public string Message { get; }
}

/// <summary>Why there is no report.</summary>
public sealed class PrimeLayoutException : Exception
{
    internal PrimeLayoutException(string stage, string message, int? status = null, Exception? inner = null)
        : base(message, inner)
    {
        Stage = stage;
        Status = status;
    }

    /// <summary>
    /// What went wrong: <c>template</c>, <c>params</c>, <c>layout</c>, <c>limits</c> and so on,
    /// as in the API's guide, or <c>connection</c> when the service did not answer.
    /// </summary>
    public string Stage { get; }

    /// <summary>The HTTP status, if there was an answer.</summary>
    public int? Status { get; }

    /// <summary>The line of the template, when the problem is on one.</summary>
    public int? Line { get; internal set; }

    /// <summary>What <see cref="RenderOptions.Strict"/> found.</summary>
    public IReadOnlyList<Issue> Issues { get; internal set; } = Array.Empty<Issue>();

    /// <summary>How long to wait before trying again, when the service says so.</summary>
    public TimeSpan? RetryAfter { get; internal set; }
}
