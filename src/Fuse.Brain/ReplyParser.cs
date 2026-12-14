using System.Text;

namespace Fuse.Brain;

internal abstract record ReplyPart
{
    public sealed record Text(string Value) : ReplyPart;
    /// <summary>[NAME:body]</summary>
    public sealed record Tag(string Name, string Body) : ReplyPart;
    /// <summary>[NAME]body[/NAME], holding JSON.</summary>
    public sealed record Block(string Name, string Body) : ReplyPart;
    /// <summary>The answer ended inside a tag or block.</summary>
    public sealed record Unfinished(string Name, bool IsBlock) : ReplyPart;
}

/// <summary>Splits a streamed answer into text and tags. Chunks may end anywhere, so anything that could still become a tag is held back.</summary>
internal sealed class ReplyParser
{
    public static readonly string[] Tags = ["POINT", "CIRCLE", "BOX", "ARROW", "UNDERLINE", "HIGHLIGHT", "NOTE"];
    public static readonly string[] Blocks = ["REVIEW", "PLAN", "IMAGE"];
    private static readonly (string Opening, string Name, bool IsBlock)[] Openings =
        [.. Tags.Select(t => ($"[{t}:", t, false)), .. Blocks.Select(b => ($"[{b}]", b, true))];

    private readonly StringBuilder _pending = new();
    // A block can be thousands of characters in hundreds of chunks, so its text is kept apart and only its end is searched again.
    private readonly StringBuilder _body = new();
    private string? _blockName;

    /// <summary>A block whose end has not arrived yet, with the part of it that the last chunk brought.</summary>
    public ReplyPart.Block? Open { get; private set; }

    public IReadOnlyList<ReplyPart> Push(string chunk)
    {
        Open = null;
        if (_blockName is not { } name)
        {
            _pending.Append(chunk);
            return Read([], atEnd: false);
        }
        var closing = $"[/{name}]";
        var from = Math.Max(0, _body.Length - closing.Length + 1);
        _body.Append(chunk);
        var end = _body.ToString(from, _body.Length - from).IndexOf(closing, StringComparison.Ordinal);
        if (end < 0)
        {
            Open = new ReplyPart.Block(name, chunk);
            return [];
        }
        end += from;
        var block = new ReplyPart.Block(name, _body.ToString(0, end));
        _pending.Append(_body, end + closing.Length, _body.Length - end - closing.Length);
        _body.Clear();
        _blockName = null;
        return Read([block], atEnd: false);
    }

    public IReadOnlyList<ReplyPart> Finish() => _blockName is { } name ? [new ReplyPart.Unfinished(name, IsBlock: true)] : Read([], atEnd: true);

    private List<ReplyPart> Read(List<ReplyPart> parts, bool atEnd)
    {
        var text = new StringBuilder();
        var input = _pending.ToString();
        var at = 0;
        void EndText()
        {
            if (text.Length == 0) return;
            parts.Add(new ReplyPart.Text(text.ToString()));
            text.Clear();
        }

        while (at < input.Length)
        {
            var bracket = input.IndexOf('[', at);
            if (bracket < 0) bracket = input.Length;
            text.Append(input, at, bracket - at);
            at = bracket;
            if (at == input.Length) break;

            var rest = input.AsSpan(at);
            var match = Array.FindIndex(Openings, o => input.AsSpan(at).StartsWith(o.Opening, StringComparison.Ordinal));
            if (match < 0)
            {
                var couldBecomeTag = false;
                foreach (var o in Openings) couldBecomeTag |= o.Opening.AsSpan().StartsWith(rest, StringComparison.Ordinal);
                if (couldBecomeTag && !atEnd) break;
                text.Append('[');
                at++;
                continue;
            }

            var (opening, name, isBlock) = Openings[match];
            var closing = isBlock ? $"[/{name}]" : "]";
            var bodyStart = at + opening.Length;
            var end = input.IndexOf(closing, bodyStart, StringComparison.Ordinal);
            if (end < 0)
            {
                if (!atEnd)
                {
                    if (!isBlock) break;
                    _blockName = name;
                    _body.Append(input, bodyStart, input.Length - bodyStart);
                    Open = new ReplyPart.Block(name, input[bodyStart..]);
                    at = input.Length;
                    break;
                }
                EndText();
                parts.Add(new ReplyPart.Unfinished(name, isBlock));
                at = input.Length;
                break;
            }
            EndText();
            var body = input[bodyStart..end];
            parts.Add(isBlock ? new ReplyPart.Block(name, body) : new ReplyPart.Tag(name, body));
            at = end + closing.Length;
        }
        EndText();
        _pending.Clear().Append(input, at, input.Length - at);
        return parts;
    }
}
