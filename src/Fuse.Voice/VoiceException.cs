using Fuse.Contracts;

namespace Fuse.Voice;

/// <summary>A voice failure with a message that can be shown to the user in either language. Text input keeps working.</summary>
public sealed class VoiceException(UiLanguage language, string vietnamese, string english, Exception? inner = null)
    : Exception(language == UiLanguage.Vietnamese ? vietnamese : english, inner)
{
    public string Vietnamese { get; } = vietnamese;
    public string English { get; } = english;
}
