using System.Globalization;
using System.Text.Json;
using Fuse.Contracts;

namespace Fuse.Brain;

/// <summary>Turns parsed tags into events, checking every number and id against the image and control list that were sent.</summary>
internal sealed class ReplyReader(BrainRequest request, Screenshot? image, IReadOnlyList<UiElement> controls, IDesignAdvisor advisor, Action<string> report)
{
    private static readonly Dictionary<string, string> Colors = new()
    { ["red"] = "#E5484D", ["orange"] = "#F76B15", ["yellow"] = "#FFC53D", ["green"] = "#30A46C", ["blue"] = "#0090FF", ["purple"] = "#8E4EC6" };

    private readonly ReplyParser _parser = new();
    private const string SecondReview = "The answer has a second review, which could replace flaws the user already acted on.";
    private readonly ReviewStream _review = new();
    private DesignReview? _shown;
    private bool _isReviewed;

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
                    else report($"Unusable {tag.Name} tag of {tag.Body.Length} characters.");
                    break;
            }
        }
        if (_parser.Open is { Name: "REVIEW" } review)
        {
            if (_isReviewed) throw Unusable(SecondReview);
            if (_review.Add(review.Body) is { } soFar && ReadSoFar(soFar) is { } shown) yield return shown;
        }
    }

    /// <summary>
    /// A review takes many seconds to write, so each part is shown as soon as it is complete. Every event holds all of it so far.
    /// Null when nothing usable was added: the whole block decides later whether the answer is damaged.
    /// </summary>
    private BrainEvent.Suggestions? ReadSoFar(string json)
    {
        if (image is null) return null;
        try
        {
            var review = advisor.ParseReview(json, image);
            if (_shown is { } old && old.Flaws.SequenceEqual(review.Flaws) && (old.Palettes.Count, old.Ideas.Count) == (review.Palettes.Count, review.Ideas.Count)) return null;
            _shown = review;
            return new BrainEvent.Suggestions(review);
        }
        catch (FormatException)
        {
            return null;
        }
    }

    private BrainEvent.Suggestions ReadReview(string body)
    {
        if (_isReviewed) throw new FormatException(SecondReview);
        _isReviewed = true;
        var review = advisor.ParseReview(ReviewStream.Whole(body), image ?? throw new FormatException("A review needs a screenshot."));
        // The user may already have asked for the flaws on screen to be fixed.
        if (_shown is not null && !KeepsFlaws(_shown.Flaws, review.Flaws)) throw new FormatException("The finished review has other flaws than the ones already shown.");
        return new BrainEvent.Suggestions(review);
    }

    /// <summary>The reasons are written after the flaws, so a flaw shown early may gain them. Nothing else about it may change.</summary>
    private static bool KeepsFlaws(IReadOnlyList<DesignFlaw> shown, IReadOnlyList<DesignFlaw> whole) =>
        shown.Count == whole.Count && shown.Zip(whole).All(p => p.First == p.Second
            || p.First.Why.Length == 0 && p.First.Principle.Length == 0 && p.First == p.Second with { Why = "", Principle = "" });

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
                return ReadReview(block.Body);
            using var json = JsonDocument.Parse(block.Body);
            return block.Name == "PLAN" ? ReadPlan(json.RootElement) : ReadImage(json.RootElement);
        }
        catch (JsonException e)
        {
            // Its message quotes field names, which Claude wrote.
            throw Unusable($"[{block.Name}] {Say.Where(e)}");
        }
        catch (ArgumentException)
        {
            throw Unusable($"[{block.Name}] An argument is given twice.");
        }
        catch (Exception e) when (e is FormatException or KeyNotFoundException or InvalidOperationException)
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
