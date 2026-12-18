using System.Globalization;
using System.Text;
using Fuse.Contracts;

namespace Fuse.App;

/// <param name="Words">What the user may type or say, Vietnamese and English.</param>
/// <param name="IsAvailable">Null means always.</param>
/// <param name="Rank">Place among the actions offered in an empty text box, lower first; 0 means only when typed. Read each time the list is published.</param>
internal sealed record Command(string Id, string Vi, string En, IReadOnlyList<string> Words, Action Run, Func<bool>? IsAvailable = null, Func<int>? Rank = null);

/// <summary>
/// Everything Fuse does besides answering, reachable by words: the text box matches them as the user types, voice runs an exact one,
/// and the tray and panels call the same entries. One list, so a feature is never only behind a button.
/// </summary>
internal sealed class CommandBoard
{
    private readonly List<Command> _all = [];
    private readonly Lock _lock = new();
    private readonly IOverlay overlay;
    private readonly Func<UiLanguage> language;
    private readonly Action<string> log;

    /// <summary>Runs what the user picks in the text box.</summary>
    public CommandBoard(IOverlay overlay, Func<UiLanguage> language, Action<string> log)
    {
        (this.overlay, this.language, this.log) = (overlay, language, log);
        overlay.CommandChosen += id => Run(id);
    }

    public void Add(Command command)
    {
        lock (_lock)
        {
            if (_all.Any(c => c.Id == command.Id)) throw new ArgumentException($"Command {command.Id} is already listed.", nameof(command));
            _all.Add(command);
        }
    }

    internal IReadOnlyList<Command> All { get { lock (_lock) return [.. _all]; } }

    private IEnumerable<Command> Available() => All.Where(c => c.IsAvailable?.Invoke() ?? true);

    /// <summary>Whether an empty box lists every command, for someone new to Fuse.</summary>
    public Func<bool> ListAll { get; init; } = () => false;

    /// <summary>Anonymous usage events: which command ran and how it was asked for.</summary>
    public Action<string, IReadOnlyDictionary<string, object?>?> Track { get; init; } = (_, _) => { };

    /// <summary>Puts a spoken command on the UI thread: speech is heard on a background one, where windows, the clipboard and quitting fail.</summary>
    public Action<Action> OnUi { get; init; } = run => run();

    /// <summary>Hands the overlay what can be done right now, in the user's language. Call before the text box opens.</summary>
    public void Publish()
    {
        var vietnamese = language() == UiLanguage.Vietnamese;
        overlay.SetCommands([.. Available().Select(c => new CommandEntry(c.Id, vietnamese ? c.Vi : c.En, c.Words, c.Rank?.Invoke() ?? 0))], ListAll());
    }

    /// <returns>False when the command is unknown or not available now.</returns>
    public bool Run(string id)
    {
        if (Available().FirstOrDefault(c => c.Id == id) is not { } command)
        {
            log($"Command {id} is not available.");
            return false;
        }
        Track("command", new Dictionary<string, object?> { ["id"] = Usage.Name(command.Id), ["via"] = "box" });
        command.Run();
        return true;
    }

    /// <summary>Speech runs a command only when the whole utterance is one of its words, so a question that merely mentions one is still asked.</summary>
    public bool TryRunSpoken(string said)
    {
        var heard = Normalize(said);
        if (heard.Length == 0) return false;
        var match = Available().FirstOrDefault(c => c.Words.Any(w => Normalize(w) == heard));
        if (match is null) return false;
        Track("command", new Dictionary<string, object?> { ["id"] = Usage.Name(match.Id), ["via"] = "voice" });
        OnUi(match.Run);
        return true;
    }

    /// <summary>Lower case, no accents (đ becomes d), punctuation and extra spaces removed.</summary>
    internal static string Normalize(string text)
    {
        var plain = new StringBuilder();
        foreach (var ch in text.Normalize(NormalizationForm.FormD))
        {
            if (CharUnicodeInfo.GetUnicodeCategory(ch) == UnicodeCategory.NonSpacingMark) continue;
            var c = char.ToLowerInvariant(ch) switch { 'đ' => 'd', var other => other };
            plain.Append(char.IsLetterOrDigit(c) ? c : ' ');
        }
        return string.Join(' ', plain.ToString().Split(' ', StringSplitOptions.RemoveEmptyEntries));
    }
}
