using System.IO;
using System.Text.RegularExpressions;
using Fuse.Contracts;
using Fuse.FreeStyle;

namespace Fuse.App;

/// <param name="Work">FreeStyle: the real mouse and keyboard. Takes the job, where to say what happens, and how to ask.</param>
/// <param name="Render">A page as a PNG.</param>
/// <param name="FillIn">Puts Fuse's own artwork where a page leaves room for it.</param>
internal sealed record StudioParts(
    IPageDesigner Designer, IIdeasWindow Ideas,
    Func<FreeStyleJob, Action<string>, Func<string, CancellationToken, Task<bool>>, CancellationToken, Task<FreeStyleResult>> Work,
    Func<string, byte[]> Render, Func<string, string> FillIn)
{
    /// <summary>How long a wink or a surprise stays on Tia's face.</summary>
    public TimeSpan FaceStays { get; init; } = TimeSpan.FromSeconds(1.8);
    public TimeSpan LookAgain { get; init; } = TimeSpan.FromSeconds(1);
    /// <summary>Puts Fuse's own windows, such as Settings, out of the way of the page it is about to work on.</summary>
    public Action StepAside { get; init; } = () => { };
    /// <summary>How long Fuse waits for a Figma file to come to the front, sign-in included.</summary>
    public TimeSpan CanvasPatience { get; init; } = TimeSpan.FromMinutes(3);
}

/// <summary>
/// One page from the first wish to the finished design in Figma: ideas, the direction the user picks, the page, and their notes on it.
/// Its long work runs beside the conductor's jobs, so the user can say something about the page while it is being made.
/// </summary>
internal sealed partial class PageStudio : IDisposable
{
    private const int Gap = 160;
    private static readonly TimeSpan ReadBudget = TimeSpan.FromMilliseconds(800);

    private readonly StudioParts _with;
    private readonly Parts _parts;
    private readonly Func<Exception, string> _messageFor;
    private readonly Lock _lock = new();
    private CancellationTokenSource? _stop;
    private Task _work = Task.CompletedTask;
    private bool _isDisposed;

    // Changed under the lock; the work reads them when it starts a step.
    private PageBrief? _brief;
    private PageDirection? _direction;
    /// <summary>With the places for Fuse's artwork still open, so a later change keeps them.</summary>
    private PageDesign? _page;
    private readonly List<string> _notes = [];
    private Screenshot? _circled;
    private bool _wantsFuse, _isPlaced;
    /// <summary>This version was begun in Figma and not finished, so it may stand on the canvas already.</summary>
    private bool _isBegun;
    private int _placed;

    public PageStudio(StudioParts with, Parts parts, Func<Exception, string> messageFor)
    {
        (_with, _parts, _messageFor) = (with, parts, messageFor);
        with.Ideas.Chosen += OnChosen;
        with.Ideas.Dismissed += Forget;
    }

    /// <summary>The newest long work, for tests. Never faults.</summary>
    internal Task Work { get { lock (_lock) return _work; } }
    public bool IsWorking => !Work.IsCompleted;
    public PixelRect? IdeasBounds => _with.Ideas.Bounds;
    public void PickIdea(PixelRect region) => _with.Ideas.Pick(region);

    /// <summary>A loop on a page Fuse made is a place for a note, not a design to review.</summary>
    public async Task<bool> WantsNoteAsync(PixelPoint at, CancellationToken ct)
    {
        lock (_lock) if (_page is null) return false;
        return await AppAtAsync(at, ct) == DesignApp.FigmaWeb;
    }

    /// <summary>Takes what the user said when it is about designing a page. False leaves it to the rest of Fuse.</summary>
    public async Task<bool> TakeAsync(string said, PixelPoint at, PixelRect? region, IReadOnlyList<string> pictures, CancellationToken ct)
    {
        said = said.Trim();
        if (said.Length == 0) return false;
        var words = said.Normalize().ToLowerInvariant();
        bool isLive, hasPage, hasDirection;
        lock (_lock) (isLive, hasPage, hasDirection) = (_brief is not null, _page is not null, _direction is not null);

        var question = IsQuestion(words);
        var addition = AddsFuse().Match(words);
        var declinesFuse = isLive && addition.Success && Refuses().IsMatch(words.AsSpan(0, addition.Index));
        if (isLive)
        {
            if (words.Length < 80 && Slop().IsMatch(words) && Refuses().IsMatch(words) && !declinesFuse)
            {
                lock (_lock) _brief = _brief! with { Guidelines = [.. _brief.Guidelines, said] };
                await FaceAsync(MascotMood.Wink, "Slop? Not on my watch.", ct);
                return true;
            }
            // A refusal is a guideline or a revision in its own words. It also cancels a pending addition.
            if (declinesFuse)
            {
                lock (_lock) _wantsFuse = false;
            }
            else if (addition.Success && !question)
            {
                lock (_lock) _wantsFuse = true;
                await FaceAsync(MascotMood.Surprised, hasPage ? "Me? On the page? Give me a moment." : "Me? On the page? I'll be on it.", ct);
                if (hasPage) Begin(ReviseAsync);
                return true;
            }
            if (GoOn().IsMatch(words))
            {
                bool isWaiting;
                lock (_lock) isWaiting = hasPage && !_isPlaced && _work.IsCompleted;
                if (isWaiting)
                {
                    Begin(PlaceAsync);
                    return true;
                }
            }
        }

        if (!declinesFuse && question) return false;
        // In PowerPoint and Blender Fuse edits the open document itself.
        var follows = Follows().IsMatch(words) && await AppAtAsync(at, ct) is not (DesignApp.PowerPoint or DesignApp.Blender);
        if (region is null && NewPage().IsMatch(words) && !Existing().IsMatch(words) || follows && !hasPage)
        {
            var picture = pictures.Count > 0 ? await File.ReadAllBytesAsync(pictures[0], ct) : null;
            if (picture is null && follows)
            {
                if (await ShownAsync(at, region, ct) is not { } shown) return false;
                picture = shown.Png;
            }
            Reset(new(said, []));
            if (picture is not null) OnChosen(new(null, picture, IsTheirs: true));
            else OpenIdeas(at);
            return true;
        }
        if (region is null && pictures.Count == 0 && WantsIdeas().IsMatch(words))
        {
            // Such as "design ideas for this": what "this" is, only the screen says.
            Reset(new(said, [], (await ShownAsync(at, null, ct))?.Png));
            OpenIdeas(at);
            return true;
        }
        if (!isLive) return false;

        if (!hasPage)
        {
            // Only while the ideas are open or the page is being drawn is anything said about the page.
            if (!IsWorking && _with.Ideas.Bounds is null) return false;
            lock (_lock) _brief = _brief! with { Guidelines = [.. _brief.Guidelines, said] };
            Say("Got it.");
            if (hasDirection) Begin(DrawAsync);
            return true;
        }
        if (await AppAtAsync(at, ct) != DesignApp.FigmaWeb) return false;
        var circled = region is { } part ? await ShownAsync(at, part, ct) : null;
        lock (_lock)
        {
            // Notes the running work had not finished yet are done together with this one.
            _notes.Add(said);
            _circled = circled ?? _circled;
        }
        Begin(ReviseAsync);
        return true;
    }

    private static bool IsQuestion(string words) => !AsksFuseTo().IsMatch(words) && (words.EndsWith('?') || AsksAbout().IsMatch(words));

    private void Say(string words)
    {
        _parts.Overlay.BeginReply();
        _parts.Overlay.AppendReply(words);
    }

    private async Task FaceAsync(MascotMood mood, string words, CancellationToken ct)
    {
        Say(words);
        _parts.Overlay.SetMood(mood);
        await Task.Delay(_with.FaceStays, ct);
    }

    private void Reset(PageBrief? brief)
    {
        Stop();
        lock (_lock)
        {
            (_brief, _direction, _page, _circled, _wantsFuse, _isPlaced, _isBegun, _placed) = (brief, null, null, null, false, false, false, 0);
            _notes.Clear();
        }
    }

    /// <summary>The user closed the ideas or started over.</summary>
    public void Forget()
    {
        Reset(null);
        _with.Ideas.Close();
    }

    public void Stop()
    {
        lock (_lock) _stop?.Cancel();
    }

    private void OnChosen(PageDirection direction)
    {
        lock (_lock)
        {
            if (_brief is null) return;
            (_direction, _page) = (direction, null);
            _brief = _brief with { Guidelines = [.. _brief.Guidelines, .. direction.Wishes] };
        }
        _parts.Track("page_direction", new Dictionary<string, object?> { ["from"] = direction.Layout is not null ? "layout" : direction.IsTheirs ? "own_picture" : "site", ["wishes"] = direction.Wishes.Count });
        Begin(DrawAsync);
    }

    /// <summary>Starts long work and ends the work before it.</summary>
    private void Begin(Func<CancellationToken, Task> work)
    {
        lock (_lock)
        {
            if (_isDisposed) return;
            _stop?.Cancel();
            var stop = _stop = new CancellationTokenSource();
            var before = _work;
            _work = Task.Run(() => RunAsync(before, work, stop));
        }
    }

    private async Task RunAsync(Task before, Func<CancellationToken, Task> work, CancellationTokenSource stop)
    {
        await before; // another RunAsync, so it never throws
        var started = Environment.TickCount64;
        var outcome = "ok";
        try
        {
            stop.Token.ThrowIfCancellationRequested();
            _parts.Overlay.SetMood(MascotMood.Thinking);
            await work(stop.Token);
            _parts.Overlay.SetMood(MascotMood.Happy);
        }
        catch (OperationCanceledException) when (stop.IsCancellationRequested)
        {
            outcome = "cancelled";
            _parts.Overlay.SetMood(MascotMood.Idle);
        }
        catch (Exception e)
        {
            outcome = Usage.Name(e.GetType().Name);
            _parts.Log(e.ToString());
            _parts.Overlay.ShowError(_messageFor(e));
            _parts.Overlay.SetMood(MascotMood.Confused);
        }
        finally
        {
            _parts.Overlay.ShowProgress(null);
            _parts.Track("page_work", new Dictionary<string, object?> { ["step"] = Usage.Name(work.Method.Name), ["ms"] = Environment.TickCount64 - started, ["outcome"] = outcome });
            lock (_lock)
            {
                if (_stop == stop) _stop = null;
                stop.Dispose();
            }
        }
    }

    // ---- The steps

    private void OpenIdeas(PixelPoint at)
    {
        _with.Ideas.Open(at);
        Begin(IdeasAsync);
    }

    private async Task IdeasAsync(CancellationToken ct)
    {
        string? problem = null;
        try
        {
            await foreach (var idea in _with.Designer.IdeasAsync(Brief, ct))
            {
                ct.ThrowIfCancellationRequested();
                if (idea is PageIdea.Search search) _with.Ideas.Search(search.Query);
                else if (idea is PageIdea.Layout layout) _with.Ideas.AddLayout(layout.Idea);
            }
        }
        catch (PageDesignException e)
        {
            // The sites and a pasted picture still work.
            _parts.Log(e.ToString());
            problem = e.UserMessage;
        }
        _with.Ideas.EndLayouts(problem);
    }

    private PageBrief Brief { get { lock (_lock) return _brief ?? throw new InvalidOperationException("There is no page being designed."); } }

    private async Task DrawAsync(CancellationToken ct)
    {
        PageDirection direction;
        lock (_lock) direction = _direction!;
        _parts.Overlay.ShowProgress("Designing your page…");
        var page = await _with.Designer.DrawAsync(Brief, direction, ct);
        if (direction.Picture is not null)
        {
            _parts.Overlay.ShowProgress("Comparing it with the design you picked…");
            try
            {
                page = await _with.Designer.ReviseAsync(new(Brief, page, _with.Render(page.Svg), [], Reference: direction), ct);
            }
            catch (PageDesignException e)
            {
                // The first drawing is whole; it only was not improved.
                _parts.Log(e.ToString());
            }
        }
        bool wantsFuse;
        lock (_lock)
        {
            ct.ThrowIfCancellationRequested();
            (_page, _isPlaced, _isBegun) = (page, false, false);
            wantsFuse = _wantsFuse;
        }
        await (wantsFuse ? ReviseAsync(ct) : PlaceAsync(ct));
    }

    private async Task ReviseAsync(CancellationToken ct)
    {
        PageDesign page;
        string[] notes;
        Screenshot? circled;
        bool wantsFuse;
        lock (_lock) (page, notes, circled, wantsFuse) = (_page!, [.. _notes], _circled, _wantsFuse);
        _parts.Overlay.ShowProgress(wantsFuse ? "Finding my place on the page…" : "Changing the page…");
        var changed = await _with.Designer.ReviseAsync(new(Brief, page, _with.Render(_with.FillIn(page.Svg)), notes, circled, AddFuse: wantsFuse), ct);
        lock (_lock)
        {
            ct.ThrowIfCancellationRequested();
            _notes.RemoveRange(0, notes.Length);
            (_page, _circled, _wantsFuse, _isPlaced, _isBegun) = (changed, null, false, false, false);
        }
        if (await PlaceAsync(ct) && wantsFuse) _parts.Overlay.AppendReply("\nSo, did I give you an outcome that isn't slop?");
    }

    /// <summary>Puts the newest version on the Figma canvas, beside the ones before it, and checks it there.</summary>
    private async Task<bool> PlaceAsync(CancellationToken ct)
    {
        PageDesign page;
        int placed;
        lock (_lock) (page, placed) = (_page!, _placed);
        _with.StepAside();
        var at = await CanvasAsync(placed == 0, ct);
        _parts.Overlay.ShowProgress("Building it in Figma. Move the mouse to stop me…");
        var svg = _with.FillIn(page.Svg);
        bool isBegun;
        lock (_lock) (isBegun, _isBegun) = (_isBegun, true);
        var result = await _with.Work(new(Goal(page, placed, isBegun), at, _with.Render(svg), svg, DesignApp.FigmaWeb),
            words => _parts.Overlay.ShowProgress(words), _parts.Overlay.ConfirmAsync, ct);
        _parts.Track("freestyle", new Dictionary<string, object?> { ["end"] = result.End, ["turns"] = result.Turns, ["actions"] = result.Actions });
        _parts.Overlay.ShowProgress(null);
        switch (result.End)
        {
            case FreeStyleEnd.Done:
                lock (_lock) (_isPlaced, _isBegun, _placed) = (true, false, placed + 1);
                Say((page.Summary.Length > 0 ? page.Summary.TrimEnd('.') + ". " : "") + "Circle anything you want changed.");
                return true;
            case FreeStyleEnd.TookOver:
                Say("You took over, so I let go. Say \"go on\" and I'll finish it.");
                break;
            default:
                Say($"I couldn't finish it in Figma: {result.Text} Then say \"go on\".");
                break;
        }
        return false;
    }

    internal static string Goal(PageDesign page, int placed, bool isBegun) => $"""
        Put the finished page Fuse holds on the canvas of this Figma design file and check it.
        1. If Figma shows its start page, a sign-in page or a dialog instead of a design file with a canvas, close a dialog; for the others write stuck and say what to do.
        2. Click an empty part of the canvas, then paste. It arrives as one selected frame, {page.Width} wide and {page.Height} high.{(isBegun
            ? " An earlier try was cut short: if this same page already stands whole on the canvas, do not paste again, click it to select it and go on."
            : "")}
        3. {(placed == 0
            ? $"Leave everything already on the canvas as it is. If there is something, set the new frame's X in the right panel so that it stands {Gap} to the right of it; on an empty canvas set X 0 and Y 0."
            : $"This is version {placed + 1}. Earlier versions stay as they are: set the new frame's X in the right panel to {Gap} more than the right edge of the version before it, and Y the same as that version. If X and Y of that version are not known, click it to read them, then select the new frame again.")}
           If a window lies over the right panel or its fields do not react, press shift+1 to see everything on the canvas, then drag the frame by its name label until it stands just right of the last one with their top edges level. Look again and correct it once if it is higher, lower or on top of something. An exact number is no reason to write stuck.
        4. With the new frame selected press shift+2 so all of it is visible, then compare it with the target. Correct what is clearly off: text cut off, overlapping or on the wrong place. Another font than in the target is fine.
        Never delete, rename or change anything that was there before. Done when the page stands whole on the canvas and looks like the target.
        """;

    private async Task<PixelPoint> CanvasAsync(bool isFirst, CancellationToken ct)
    {
        var until = Environment.TickCount64 + (long)_with.CanvasPatience.TotalMilliseconds;
        var isOpened = false;
        while (true)
        {
            if (_parts.ActiveWindow() is { } window && await AppAtAsync(window.Center, ct) == DesignApp.FigmaWeb) return window.Center;
            if (Environment.TickCount64 > until)
                throw new FreeStyleException("No Figma file came to the front, so the page isn't placed yet. Open one, then say \"go on\".", "Waited for Figma in vain");
            if (!isOpened)
            {
                isOpened = true;
                // Later versions belong beside the first, in the file the user has.
                if (isFirst) _parts.OpenPage(new("https://figma.new"));
                _parts.Overlay.ShowProgress(isFirst ? "Opening a new Figma file. Sign in if it asks…" : "Bring your Figma file to the front…");
            }
            await Task.Delay(_with.LookAgain, ct);
        }
    }

    private async Task<DesignApp> AppAtAsync(PixelPoint at, CancellationToken ct) => (await _parts.Reader.ReadAsync(at, ReadBudget, ct)).App.App;

    /// <summary>The circled part of the screen, or else only the window the user works in. Null when there is none.</summary>
    private async Task<Screenshot?> ShownAsync(PixelPoint at, PixelRect? region, CancellationToken ct)
    {
        if (region is { } part) return Brain.RegionImage.Crop(await _parts.Capture.CaptureMonitorAsync(part.Center, ct), part);
        return _parts.CaptureWindow is { } capture && _parts.ActiveHandle() is not 0 and var window ? await capture(window, ct) : null;
    }

    public void Dispose()
    {
        lock (_lock) _isDisposed = true;
        Stop();
        _with.Ideas.Chosen -= OnChosen;
        _with.Ideas.Dismissed -= Forget;
    }

    // ---- What was said

    [GeneratedRegex(@"\bslop+(py)?\b|\b(look|feel|sound)s? (like )?ai\b|\bai[- ](made|generated|looking)\b")] private static partial Regex Slop();
    [GeneratedRegex(@"\b(do ?n'?o?t|don’t|not|no|never|avoid|without|đừng|không|chớ)\b")] private static partial Regex Refuses();
    [GeneratedRegex(@"\b(add|put|place|include|feature|show) (yourself|you|fuse|tia|your (own )?(logo|mascot|brand\w*|name))\b|\b(it'?s|this is|it is) your (own )?(web)?(site|page)\b|\b(thêm|cho|đưa) (cả )?(bạn|fuse|mascot|logo của bạn)\b|\b(web|trang)( web)? (này )?(là )?của bạn\b")]
    private static partial Regex AddsFuse();
    [GeneratedRegex(@"^(ok(ay)?,? )?(go on|continue|carry on|resume|finish( it)?|keep going|place it|tiếp( tục)?( đi)?|làm tiếp( đi)?)\W*$")] private static partial Regex GoOn();
    [GeneratedRegex(@"\b(need|want|make|design|create|build|give|draw|sketch|help|cần|muốn|làm|thiết kế|tạo|vẽ|dựng)\b.{0,50}?\b(landing( ?page)?|home ?page|web ?(site|page)|one-?pager|trang (đích|web|chủ)|web)\b")]
    private static partial Regex NewPage();
    [GeneratedRegex(@"\b(this|that|my|our|current|existing|the) (\w+ )?(landing( ?page)?|home ?page|web ?(site|page))\b|\b(landing( page)?|trang( web| chủ| đích)?|web(site)?) (này|đó|hiện tại|của (tôi|mình))\b")]
    private static partial Regex Existing();
    [GeneratedRegex(@"\b(design ideas?|inspiration|design directions?|ý tưởng (design|thiết kế)|cảm hứng)\b|\blên ý tưởng\b")] private static partial Regex WantsIdeas();
    [GeneratedRegex(@"\b(follow|recreate|re-create|copy|replicate|reproduce|match|build|make|làm theo|làm giống|dựng theo|dựng lại theo|vẽ lại|giống)\b.{0,30}?\b(this|that|these)( \w+)? (design|layout|page|site|website|mockup|screenshot|picture|image)\b|\b(làm theo|làm giống|dựng( lại)? theo|vẽ lại|giống( như)?)\b.{0,20}?\b(design|thiết kế|mẫu|trang|ảnh|hình|web)\b")]
    private static partial Regex Follows();
    [GeneratedRegex(@"^(can|could|would|will|please|pls) (you )?\b")] private static partial Regex AsksFuseTo();
    [GeneratedRegex(@"^(what|why|how|which|who|where|when|is|are|does|do|did|tại sao|vì sao|sao|cái gì|làm sao|thế nào|bao nhiêu)\b")] private static partial Regex AsksAbout();
}
