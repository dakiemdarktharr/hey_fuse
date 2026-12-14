using Fuse.Contracts;

namespace Fuse.Editing;

/// <summary>An edit that could not be done, with a sentence the user can act on.</summary>
public sealed class EditException(string userMessage, string detail, Exception? inner = null) : Exception(detail, inner)
{
    public string UserMessage { get; } = userMessage;
}

internal sealed class Say(Func<UiLanguage> language)
{
    public bool English => language() == UiLanguage.English;
    public string In(string vi, string en) => language() == UiLanguage.Vietnamese ? vi : en;
    public EditException Fail(string vi, string en, string detail, Exception? inner = null) => new(In(vi, en), detail, inner);
}
