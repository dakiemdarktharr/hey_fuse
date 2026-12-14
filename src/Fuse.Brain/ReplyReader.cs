using System.Globalization;
using System.Text;
using System.Text.Json;
using Fuse.Contracts;

namespace Fuse.Brain;

/// <summary>Turns parsed tags into events, checking every number and id against the image and control list that were sent.</summary>
internal sealed class ReplyReader(BrainRequest request, Screenshot? image, IReadOnlyList<UiElement> controls, IDesignAdvisor advisor, Action<string> report)
{
    private static readonly Dictionary<string, string> Colors = new()
    { ["red"] = "#E5484D", ["orange"] = "#F76B15", ["yellow"] = "#FFC53D", ["green"] = "#30A46C", ["blue"] = "#0090FF", ["purple"] = "#8E4EC6" };

    private readonly ReplyParser _parser = new();
    private bool _triedFlaws;

    public IEnumerable<BrainEvent> Push(string chunk) => Read(_parser.Push(chunk));
    public IEnumerable<BrainEvent> Finish() => Read(_parser.Finish());

    private IEnumerable<BrainEvent> Read(IEnumerable<ReplyPart> parts)
    {
        foreach (var part in parts)
        {
            switch (part)
            {
                case ReplyPart.Text t: yield return new BrainEvent.TextDelta(t.Value); break;
                case ReplyPart.Block b: yield return ReadBlock(b); break;
                case ReplyPart.Unfinished { IsBlock: true } u: throw Unusable($"The answer ended inside [{u.Name}].");
                case ReplyPart.Unfinished u: report($"The answer ended inside [{u.Name}:"); break;
                case ReplyPart.Tag tag:
                    // A bad pointer is dropped rather than drawn in the wrong place; the sentence next to it still stands.
                    if (ReadTag(tag) is { } e) yield return e;
                    else report($"Unusable tag [{tag.Name}:{tag.Body}]");
                    break;
            }
            if (part is ReplyPart.Block) _triedFlaws = false;
        }
        if (!_triedFlaws && _parser.Open is { Name: "REVIEW" } review && ReadFlaws(review.Body) is { } flaws) yield return flaws;
    }

    /// <summary>
    /// Flaws come first in a review and the rest takes many seconds more, so they are shown as soon as their list is complete.
    /// Null while it is not, and when it can't be used alone: the whole block decides later whether the answer is damaged.
    /// </summary>
    private BrainEvent.Suggestions? ReadFlaws(string body)
    {
        try
        {
            if (CompleteFlaws(body) is not { } list) return null;
            _triedFlaws = true;
            return image is null ? null : new BrainEvent.Suggestions(advisor.ParseReview($"{{\"flaws\":{list}}}", image));
        }
        catch (Exception e) when (e is FormatException or JsonException)
        {
            _triedFlaws = true;
            return null;
        }
    }

    /// <returns>The "flaws" value of a JSON object that may still be arriving, or null until all of it is there.</returns>
    private static string? CompleteFlaws(string body)
    {
        var start = body.IndexOf('{'); // a Markdown fence may come before it
        if (start < 0) return null;
        var bytes = Encoding.UTF8.GetBytes(body[start..]);
        var json = new Utf8JsonReader(bytes, isFinalBlock: false, new JsonReaderState(new JsonReaderOptions { AllowTrailingCommas = true, CommentHandling = JsonCommentHandling.Skip }));
        if (!json.Read()) return null;
        while (json.Read() && json.TokenType == JsonTokenType.PropertyName)
        {
            var isFlaws = json.ValueTextEquals("flaws");
            if (!json.Read()) return null;
            var from = (int)json.TokenStartIndex;
            if (!json.TrySkip()) return null;
            if (isFlaws) return Encoding.UTF8.GetString(bytes, from, (int)json.BytesConsumed - from);
        }
        return null;
    }

    private BrainEvent? ReadTag(ReplyPart.Tag tag)
    {
        if (image is null) return null;
        var body = tag.Body;
        string? color = null;
        if (body.LastIndexOf('|') is >= 0 and var bar && Colors.TryGetValue(body[(bar + 1)..].Trim().ToLowerInvariant(), out color)) body = body[..bar];
        var colon = body.IndexOf(':');
        var place = (colon < 0 ? body : body[..colon]).Trim();
        var label = colon < 0 ? "" : body[(colon + 1)..].Trim();

        if (tag.Name == "POINT")
        {
            if (place.StartsWith('#'))
            {
                if (!int.TryParse(place.AsSpan(1), NumberStyles.None, CultureInfo.InvariantCulture, out var id)
                    || controls.FirstOrDefault(c => c.Id == id) is not { } control) return null;
                var bounds = RegionImage.ToImage(image, control.Bounds)!.Value;
                return new BrainEvent.Point(new PointTarget(id, ToOriginal(bounds).Center, label.Length > 0 ? label : control.Name));
            }
            return Numbers(place, 2) is { } p && p[0] < image.Width && p[1] < image.Height
                ? new BrainEvent.Point(new PointTarget(null, ToOriginal(new PixelRect(p[0], p[1], 1, 1)).Center, label)) : null;
        }
        if (Numbers(place, 4) is not { } n || Inside(n) is not { } box) return null;
        var kind = Enum.Parse<MarkKind>(tag.Name, ignoreCase: true);
        return new BrainEvent.Mark(new ScreenMark(kind, ToOriginal(box), label.Length > 0 ? label : null, color));
    }

    /// <summary>A box may run slightly past the edge; one that starts outside or has no size is wrong.</summary>
    private PixelRect? Inside(int[] n) =>
        n[0] >= image!.Width || n[1] >= image.Height || n[2] == 0 || n[3] == 0 ? null
            : new PixelRect(n[0], n[1], Math.Min(n[2], image.Width - n[0]), Math.Min(n[3], image.Height - n[1]));

    private static int[]? Numbers(string text, int count)
    {
        var pieces = text.Split(',', StringSplitOptions.TrimEntries);
        if (pieces.Length != count) return null;
        var numbers = new int[count];
        for (var i = 0; i < count; i++)
            if (!int.TryParse(pieces[i], NumberStyles.None, CultureInfo.InvariantCulture, out numbers[i])) return null;
        return numbers;
    }

    /// <summary>Reviews look at a crop, but points and marks are promised in pixels of the request's own screenshot.</summary>
    private PixelRect ToOriginal(PixelRect r)
    {
        var original = request.Screen!.Screenshot;
        if (ReferenceEquals(original, image)) return r;
        var s = image!.ScreenBounds;
        double sx = (double)s.Width / image.Width, sy = (double)s.Height / image.Height;
        int x = s.X + (int)Math.Round(r.X * sx), y = s.Y + (int)Math.Round(r.Y * sy);
        var screen = new PixelRect(x, y, Math.Max(1, s.X + (int)Math.Round((r.X + r.Width) * sx) - x), Math.Max(1, s.Y + (int)Math.Round((r.Y + r.Height) * sy) - y));
        return RegionImage.ToImage(original, screen)!.Value;
    }

    private BrainEvent ReadBlock(ReplyPart.Block block)
    {
        try
        {
            if (block.Name == "REVIEW")
                return new BrainEvent.Suggestions(advisor.ParseReview(block.Body, image ?? throw new FormatException("A review needs a screenshot.")));
            using var json = JsonDocument.Parse(block.Body);
            return block.Name == "PLAN" ? ReadPlan(json.RootElement) : ReadImage(json.RootElement);
        }
        catch (Exception e) when (e is FormatException or JsonException or KeyNotFoundException or InvalidOperationException)
        {
            throw Unusable($"[{block.Name}] {e.Message}", e);
        }
    }

    private BrainEvent.Plan ReadPlan(JsonElement json)
    {
        var steps = json.GetProperty("steps").EnumerateArray().Select(s => new EditStep(
            Required(s, "description"), Required(s, "action"),
            s.TryGetProperty("arguments", out var a)
                ? a.EnumerateObject().ToDictionary(p => p.Name, p => p.Value.ValueKind == JsonValueKind.String ? p.Value.GetString()! : p.Value.GetRawText())
                : [])).ToList();
        if (steps.Count == 0) throw new FormatException("The plan has no steps.");
        return new BrainEvent.Plan(new EditPlan(Required(json, "summary"), request.Screen?.App.App ?? DesignApp.Unknown, steps));
    }

    private static BrainEvent.ImageNeeded ReadImage(JsonElement json) =>
        new(Required(json, "prompt"), json.GetProperty("portrait").GetBoolean(), json.GetProperty("usesScreen").GetBoolean());

    private static string Required(JsonElement json, string name) =>
        json.GetProperty(name).GetString() is { } s && !string.IsNullOrWhiteSpace(s) ? s : throw new FormatException($"\"{name}\" is empty.");

    private BrainException Unusable(string detail, Exception? inner = null) => new(Say.In(request.Language,
        "Câu trả lời bị lỗi nên Fuse không dùng được. Hãy hỏi lại.",
        "The answer came back damaged, so Fuse can't use it. Ask again."), detail, inner);
}
