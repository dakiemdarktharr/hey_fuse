using Fuse.Contracts;

namespace Fuse.Brain;

/// <summary>A failure with a sentence the user can act on.</summary>
public sealed class BrainException(string userMessage, string detail, Exception? inner = null) : Exception(detail, inner)
{
    public string UserMessage { get; } = userMessage;
}

internal static class Say
{
    public static string In(UiLanguage language, string vi, string en) => language == UiLanguage.Vietnamese ? vi : en;

    /// <summary>Where JSON is broken, for logs, without the words around it.</summary>
    public static string Where(System.Text.Json.JsonException e) => $"Not valid JSON at line {e.LineNumber + 1}, byte {e.BytePositionInLine}.";
}
