using Fuse.Contracts;

namespace Fuse.Editing;

/// <summary>An edit that could not be done, with a sentence the user can act on.</summary>
public sealed class EditException(string userMessage, string detail, Exception? inner = null) : Exception(detail, inner)
{
    public string UserMessage { get; } = userMessage;
}

internal static class Say
{
    public static EditException Fail(string message, string detail, Exception? inner = null) => new(message, detail, inner);
}
