using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using Fuse.Contracts;

namespace Fuse.Brain;

/// <summary>
/// Finds the finished parts of a review that is still being written: the flaws, their reasons, the palettes, then each layout idea.
/// Every character is looked at once. It only finds where parts end; whether they are any good is for the review's own rules.
/// </summary>
internal sealed partial class ReviewStream
{
    private readonly StringBuilder _text = new();
    private readonly List<string> _ideas = [];
    private string? _flaws, _reasons, _palettes, _key;
    private int _depth, _keyStart, _valueStart = -1, _ideaStart;
    private bool _isInString, _isEscaped, _isInList, _hasEnded;

    /// <returns>A review of everything finished so far, or null when this piece finished nothing that can be shown.</returns>
    public string? Add(string piece)
    {
        if (_hasEnded) return null;
        var from = _text.Length;
        _text.Append(piece);
        var hasNew = false;
        for (var i = 0; i < piece.Length && !_hasEnded; i++) hasNew |= Read(piece[i], from + i);
        // Without the flaws a panel would say there are none, so the rest waits for them if it was written first.
        if (!hasNew || _flaws is null) return null;
        return $$"""{"flaws":{{_flaws}},"reasons":{{_reasons ?? "[]"}},"palettes":{{_palettes ?? "[]"}},"ideas":[{{string.Join(',', _ideas)}}]}""";
    }

    /// <returns>True when this character finished a part.</returns>
    private bool Read(char c, int at)
    {
        if (_isInString)
        {
            if (_isEscaped) _isEscaped = false;
            else if (c == '\\') _isEscaped = true;
            else if (c == '"')
            {
                _isInString = false;
                if (_depth == 1 && _valueStart < 0) _key = _text.ToString(_keyStart, at - _keyStart);
            }
            return false;
        }
        switch (c)
        {
            case '"':
                _isInString = true;
                _keyStart = at + 1;
                break;
            case ':' when _depth == 1 && _valueStart < 0:
                _valueStart = at + 1;
                break;
            case ',' when _depth == 1:
                _valueStart = -1;
                break;
            case '{' or '[':
                _depth++;
                if (_depth == 2) _isInList = c == '[';
                if (_depth == 3) _ideaStart = at;
                break;
            case '}' or ']' when _depth > 0:
                _depth--;
                if (_depth == 0) _hasEnded = true;
                else if (_depth == 2 && _key == "ideas" && _isInList)
                {
                    _ideas.Add(_text.ToString(_ideaStart, at + 1 - _ideaStart));
                    return true;
                }
                else if (_depth == 1 && _key == "flaws")
                {
                    // A repeated list makes the review unusable, which is for Whole to say. Nothing more is shown.
                    if (_flaws is not null) _hasEnded = true;
                    else _flaws = _text.ToString(_valueStart, at + 1 - _valueStart);
                    return !_hasEnded;
                }
                else if (_depth == 1 && _key == "reasons")
                {
                    if (_reasons is not null) _hasEnded = true;
                    else _reasons = _text.ToString(_valueStart, at + 1 - _valueStart);
                    return !_hasEnded;
                }
                else if (_depth == 1 && _key == "palettes")
                {
                    if (_palettes is not null) _hasEnded = true;
                    else _palettes = _text.ToString(_valueStart, at + 1 - _valueStart);
                    return !_hasEnded;
                }
                break;
        }
        return false;
    }

    /// <summary>The finished block's JSON, without a Markdown fence around it.</summary>
    /// <exception cref="FormatException">A top-level name is used twice, so what was shown early may not be what the review ends up saying.</exception>
    public static string Whole(string body)
    {
        var json = Fence().Match(body) is { Success: true } fenced ? fenced.Groups["json"].Value : body.Trim();
        var names = new HashSet<string>();
        JsonDocument document;
        try { document = JsonDocument.Parse(json = ModelJson.Mend(json), new JsonDocumentOptions { AllowTrailingCommas = true, CommentHandling = JsonCommentHandling.Skip }); }
        catch (JsonException e) { throw new FormatException($"The review is not valid JSON: {e.Message}", e); }
        using (document)
        {
            if (document.RootElement.ValueKind != JsonValueKind.Object) throw new FormatException("The review is not a JSON object.");
            foreach (var part in document.RootElement.EnumerateObject())
                if (!names.Add(part.Name)) throw new FormatException($"The review has \"{part.Name}\" twice.");
        }
        return json;
    }

    [GeneratedRegex(@"^\s*```[^\n{]*\n(?<json>.*)```\s*$", RegexOptions.Singleline)]
    private static partial Regex Fence();
}
