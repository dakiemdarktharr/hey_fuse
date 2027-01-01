using System.Security.Cryptography;
using System.Text.RegularExpressions;
using Fuse.Contracts;

namespace Fuse.FreeStyle;

/// <param name="Goal">What to reach.</param>
/// <param name="At">A place in the window to work in. FreeStyle stays in that program.</param>
/// <param name="Target">What the result should look like, as a PNG.</param>
/// <param name="Paste">A finished design to put on the canvas when Claude writes "paste".</param>
/// <param name="StaysOn">For a browser: the web app to stay on. Leaving it ends the work.</param>
public sealed record FreeStyleJob(string Goal, PixelPoint At, byte[]? Target = null, string? Paste = null, DesignApp? StaysOn = null);

/// <summary>TookOver: the user moved the mouse, clicked, or pressed a key.</summary>
public enum FreeStyleEnd { Done, Stuck, TookOver }

/// <param name="Text">What Claude said at the end, or why it stopped.</param>
/// <param name="Actions">How many lines acted on the app.</param>
public sealed record FreeStyleResult(FreeStyleEnd End, string Text, int Turns, int Actions);

/// <summary>
/// Look, plan, act, look again: Claude sees the screen and writes one command per line, each line passes the <see cref="Gate"/> and is
/// done with the real mouse and keyboard, and the next look shows what came of it. Adapted for design work from freefall
/// (MIT, walidboulanouar/freefall); see THIRD_PARTY_NOTICES.md.
/// </summary>
public sealed partial class FreeStyleRunner(IFreeStyleBrain brain, IScreenCapture capture, IScreenReader reader, IUserInputWatch watch)
{
    internal const int MaxTurns = 40, MaxRefusals = 6, MaxSameTurns = 3;
    /// <summary>Screen pixels. Less than this and Windows calls it a click.</summary>
    private const int MinDrag = 8;
    /// <summary>Characters typed between two looks at where the keyboard is: about a seventh of a second.</summary>
    private const int TypedAtOnce = 16;
    private static readonly TimeSpan ReadBudget = TimeSpan.FromMilliseconds(800);

    internal IEyes Eyes { get; init; } = new WindowsEyes();
    internal IHand Hand { get; init; } = new WindowsHand();
    /// <summary>After a line, for the app to react; after the last one, for it to redraw before the next look.</summary>
    internal (int Line, int Turn) SettleMs { get; init; } = (140, 500);

    /// <summary>How long the app may take to put on the clipboard what it was told to copy.</summary>
    internal TimeSpan CopyPatience { get; init; } = TimeSpan.FromSeconds(1);

    /// <summary>How long the user has to bring the window back when Fuse cannot.</summary>
    internal TimeSpan ReturnPatience { get; init; } = TimeSpan.FromMinutes(2);

    /// <summary>Every line and what became of it. For the log; typed text is left out.</summary>
    public event Action<string>? Diagnostic;

    /// <param name="say">A few words about what is happening, for the user.</param>
    /// <param name="ask">Puts a question to the user before something is sent, published or deleted.</param>
    /// <exception cref="FreeStyleException">It could not start or go on.</exception>
    /// <exception cref="OperationCanceledException"><paramref name="ct"/> was cancelled.</exception>
    public async Task<FreeStyleResult> RunAsync(FreeStyleJob job, Action<string> say, Func<string, CancellationToken, Task<bool>> ask, CancellationToken ct = default)
    {
        using var stop = CancellationTokenSource.CreateLinkedTokenSource(ct);
        string? takenBy = null;
        using var takeover = new Takeover(watch, why =>
        {
            takenBy ??= why;
            try { stop.Cancel(); } catch (ObjectDisposedException) { } // it had just finished
        });
        var run = new Run(this, job, say, ask, takeover);
        try
        {
            var result = await run.LoopAsync(stop.Token);
            Diagnostic?.Invoke($"FreeStyle ended after {result.Turns} looks and {result.Actions} actions: {result.End}.");
            return result;
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            Diagnostic?.Invoke("FreeStyle was stopped from Fuse.");
            throw;
        }
        catch (OperationCanceledException) when (takenBy is not null && !ct.IsCancellationRequested)
        {
            Diagnostic?.Invoke($"FreeStyle stopped: the user used {takenBy}.");
            return new(FreeStyleEnd.TookOver, takenBy, run.Turns, run.Actions);
        }
        finally
        {
            Hand.LetGo();
        }
    }

    private sealed class Run(FreeStyleRunner owner, FreeStyleJob job, Action<string> say, Func<string, CancellationToken, Task<bool>> ask, Takeover takeover)
    {
        private int _process, _refusals;
        /// <summary>Pastes that can still be undone. An undo beyond them could take back the user's work. A paste alone counts, because it
        /// surely makes a step to undo; a drag that caught nothing or a key that did nothing makes none, and Fuse cannot tell.</summary>
        private int _pasted;
        private readonly Typed _typed = new();
        /// <summary>The number the clipboard had when FreeStyle's own copy was on it; 0 when it never was. Any later number is somebody else's copy.</summary>
        private uint _ownCopy;
        private bool _isEditor, _isDesignApp;
        /// <summary>The key pressed last, until something is clicked.</summary>
        private string? _pressed;
        /// <summary>In a browser, what the work was started, and perhaps agreed to, on: this window, this app, this site.</summary>
        private string? _site;
        private (nint Window, DesignApp App) _begunOn;
        private string? _question;

        public int Turns { get; private set; }
        public int Actions { get; private set; }

        public async Task<FreeStyleResult> LoopAsync(CancellationToken ct)
        {
            IReadOnlyList<string> results = [];
            string? lastTurn = null;
            int same = 0, away = 0;
            while (Turns < MaxTurns)
            {
                Turns++;
                var (screen, app, elements) = await LookAsync(ct);
                if (Turns == 1) await SettleAsync(app, ct);
                else if (IsAway(app))
                {
                    // One look can catch a page while it loads. After that Fuse fetches its window, and if it cannot, the user does.
                    away++;
                    owner.Diagnostic?.Invoke($"FreeStyle {Turns}: {app.ProcessName}, {app.App} is in front instead ({away})");
                    if (away == 2) await owner.Eyes.BringForwardAsync(_begunOn.Window, ct);
                    if (away >= 3) await WaitForWindowAsync(app, ct);
                    else await Task.Delay(owner.SettleMs.Turn, ct);
                    continue;
                }
                away = 0;

                var said = new List<string>();
                var outcome = new List<string>();
                var acted = false;
                var skip = false;
                Act? end = null;
                await foreach (var line in owner.Plan(new(job.Goal, screen, app, elements, results, Turns == 1 ? job.Target : null, job.Paste is not null, Turns), ct))
                {
                    if (Lines.Parse(line, screen.Width, screen.Height) is not { } act || end is not null) continue;
                    said.Add(act.Line);
                    if (act is Act.Done or Act.Stuck)
                    {
                        // Success is something seen, not something hoped for: the last action needs one more look.
                        if (act is Act.Stuck || !acted && !skip) end = act;
                        else outcome.Add("done: not yet. Look at the new picture first, then say done if it is right");
                        continue;
                    }
                    if (skip)
                    {
                        outcome.Add($"{Shown(act)}: skipped, because an earlier line did not work");
                        continue;
                    }
                    var (ok, text) = await DoAsync(act, screen, app.WindowTitle, elements, ct);
                    if (text.Length > 0)
                    {
                        outcome.Add($"{Shown(act)}: {text}");
                        owner.Diagnostic?.Invoke($"FreeStyle {Turns}: {Shown(act)}: {text}");
                    }
                    skip = !ok;
                    // A question belongs to its own line, so it is not put to the user about another one later.
                    if (skip && _question is not null)
                    {
                        _question = null;
                        outcome.Add("ask: the user was not asked, because the line it belongs to did not work. Ask again right before that line");
                    }
                    acted |= act is not Act.Say;
                }
                ct.ThrowIfCancellationRequested();
                switch (end)
                {
                    case Act.Done done: return new(FreeStyleEnd.Done, done.Text, Turns, Actions);
                    case Act.Stuck stuck: return new(FreeStyleEnd.Stuck, stuck.Text, Turns, Actions);
                }
                if (said.Count == 0) outcome.Add("There was no command in that answer. Write one command per line.");

                // The same lines on the same picture lead nowhere, however often they are tried.
                var turn = string.Join('\n', said) + Convert.ToHexString(SHA256.HashData(screen.Png));
                same = turn == lastTurn ? same + 1 : 1;
                lastTurn = turn;
                if (same >= MaxSameTurns) return new(FreeStyleEnd.Stuck, "The same step kept having no effect.", Turns, Actions);
                results = outcome;
                await Task.Delay(owner.SettleMs.Turn, ct);
            }
            return new(FreeStyleEnd.Stuck, $"It took more than {MaxTurns} looks.", Turns, Actions);
        }

        private bool IsAway(ForegroundApp app) =>
            app.WindowHandle != 0 && owner.Eyes.ProcessOf(app.WindowHandle) != _process || _site is null && job.StaysOn is { } site && app.App != site
            || _site is not null && app.WindowHandle != 0 && (app.WindowHandle, app.App) != _begunOn;

        /// <summary>The user brings the window back with the mouse or keyboard, which is no takeover then.</summary>
        private async Task WaitForWindowAsync(ForegroundApp app, CancellationToken ct)
        {
            var until = Environment.TickCount64 + (long)owner.ReturnPatience.TotalMilliseconds;
            takeover.Pause();
            say("Bring your design back to the front…");
            try
            {
                while (IsAway(app))
                {
                    if (Environment.TickCount64 >= until)
                        throw new FreeStyleException("The window Fuse was working in is no longer in front, so it stopped. Bring it back, then ask again.", $"Now in front: {app.ProcessName}, {app.App}");
                    await Task.Delay(Math.Max(1, owner.SettleMs.Turn), ct);
                    (app, _) = await owner.Read(job.At, ct);
                }
            }
            finally
            {
                takeover.Resume();
            }
            say("Going on…");
        }

        private async Task<(Screenshot, ForegroundApp, IReadOnlyList<UiElement>)> LookAsync(CancellationToken ct)
        {
            var shot = owner.Capture(job.At, ct);
            var read = owner.Read(job.At, ct);
            await Task.WhenAll(shot, read);
            var (app, elements) = await read;
            return (await shot, app, elements);
        }

        private async Task SettleAsync(ForegroundApp app, CancellationToken ct)
        {
            _process = owner.Eyes.ProcessOf(app.WindowHandle);
            var isStoreApp = app.ProcessName.Equals(Gate.FrameHost, StringComparison.OrdinalIgnoreCase);
            // When the app in the frame cannot be told, the frame's own name stays, and that is barred.
            var process = (isStoreApp ? owner.Eyes.ProcessName(_process) : null) ?? app.ProcessName;
            if (_process == 0 && !isStoreApp || app.WindowHandle == 0) throw new FreeStyleException("There's no window here to work in. Open your design, then ask again.", "No window at the starting point");
            _begunOn = (app.WindowHandle, app.App);
            if (_process == Environment.ProcessId || Gate.WorkIn(process, app.App) == Ruling.Refuse)
                throw new FreeStyleException("FreeStyle works in design apps only. Click your design, then ask again.", $"Barred: {process}");
            // A web editor in a program of an unknown name is still a page in a browser, and so is any program that shows a page.
            var isBrowser = Browsers.IsBrowser(process) || app.App is DesignApp.FigmaWeb or DesignApp.Canva && process.ToLowerInvariant() is not ("figma" or "canva");
            if (isBrowser || Gate.WorkIn(process, app.App) == Ruling.Ask) _site = await SiteAsync(app, isBrowser, process, ct);
            if (isBrowser && _site is null)
                throw new FreeStyleException("Fuse couldn't read which page this is. Click inside the page, then ask again.", $"No page address at the starting point in {process}");
            // The address decides which app a page is, not its title.
            var on = _site is null ? app.App : Gate.AppOn(_site);
            _isEditor = on is DesignApp.FigmaWeb or DesignApp.Canva;
            _isDesignApp = Gate.WorkIn(process, on) == Ruling.Allow;
            if (job.StaysOn is { } wanted && on != wanted)
                throw new FreeStyleException($"Open {(wanted == DesignApp.FigmaWeb ? "a Figma file" : wanted.ToString())} first, then ask again.", $"Expected {wanted}, found {on} in {process}");
            var name = app.WindowTitle.Length <= 80 ? app.WindowTitle : app.WindowTitle[..80] + "…";
            if (Gate.WorkIn(process, on) == Ruling.Ask && !await AskAsync(_site is null ? $"Let Fuse work in \"{name}\"?" : $"Let Fuse work on {new Uri(_site).Host}?", ct))
                throw new FreeStyleException("Fuse didn't touch this window. Open your design app, then ask again.", $"The user said no to {process}");
        }

        /// <summary>A browser starts describing its pages only once somebody asks, so the first answers may lack the page.</summary>
        private async Task<string?> SiteAsync(ForegroundApp app, bool isBrowser, string process, CancellationToken ct)
        {
            for (var i = 0; i < 4; i++)
            {
                if (i > 0) await Task.Delay(owner.SettleMs.Turn, ct);
                if (await owner.Eyes.ControlAtAsync(job.At, ct) is { Site: { } site }) return site;
            }
            // What lies at the point did not lead to the page, so look for the page in the window, then at the browser's address bar.
            var found = await owner.Eyes.SiteInAsync(app.WindowHandle, job.At, isBrowser && Browsers.IsBrowser(process), ct);
            owner.Diagnostic?.Invoke($"FreeStyle: the page's address came from {(found is null ? "nowhere" : "the window, not from the point")}.");
            return found;
        }

        private async Task<bool> AskAsync(string question, CancellationToken ct)
        {
            takeover.Pause();
            var agreed = await ask(question, ct);
            takeover.Resume();
            return agreed;
        }

        private async Task<(bool Ok, string Result)> DoAsync(Act act, Screenshot screen, string title, IReadOnlyList<UiElement> elements, CancellationToken ct)
        {
            ct.ThrowIfCancellationRequested();
            switch (act)
            {
                case Act.Rejected bad:
                    return (false, "not understood: " + bad.Reason);
                case Act.Say words:
                    say(words.Text);
                    return (true, "");
                case Act.AskFirst question:
                    _question = question.Question; // asked together with the line it is about
                    return (true, "");
                // Other programs listen for Esc wherever it is pressed, and may stop something or come forward.
                case Act.Press { Keys: [.., "esc"] }:
                    return (false, "Fuse has no esc key. Click an empty part of the canvas instead.");
                case Act.Wait wait:
                    await Task.Delay(wait.Ms, ct);
                    return (true, "ok");
            }

            // Where it acts, checked now rather than when the picture was taken.
            var places = new List<PixelPoint>();
            foreach (var spot in act switch { Act.Move m => [m.At], Act.Click c => [c.At], Act.Scroll s => [s.At], Act.Drag d => [d.From, d.To], _ => (Spot[])[] })
            {
                if (spot.Element is { } id)
                {
                    if (elements.FirstOrDefault(e => e.Id == id) is not { } element) return (false, $"there is no control #{id} in the list");
                    places.Add(element.Bounds.Center);
                }
                else places.Add(screen.ToScreen(new(spot.X, spot.Y)));
            }
            if (act is Act.Drag && Math.Abs(places[0].X - places[1].X) + Math.Abs(places[0].Y - places[1].Y) < MinDrag) return (false, "that is a click, not a drag");
            if (act is not Act.Type type) return Counted(await StepAsync(act, places, title, ct));

            // Enter and Tab move to another field or send, so each part of the text is judged where it lands.
            foreach (var part in Breaks().Split(type.Text.Replace("\r\n", "\n")).Where(p => p.Length > 0))
            {
                var step = await StepAsync(part is "\n" or "\t" ? new Act.Press([part == "\n" ? "enter" : "tab"], type.Line) : new Act.Type(part, type.Line), places, title, ct);
                if (!step.Ok) return step;
            }
            return Counted((true, "ok"));
        }

        private (bool Ok, string Result) Counted((bool Ok, string Result) step)
        {
            if (step.Ok) Actions++;
            return step;
        }

        /// <summary>Checks where one thing would land, asks if it has to, and does it.</summary>
        private async Task<(bool Ok, string Result)> StepAsync(Act act, IReadOnlyList<PixelPoint> places, string title, CancellationToken ct)
        {
            var (around, problem) = await AroundAsync(act, places, title, ct);
            if (around is null) return problem;
            var undoes = Gate.Undoes(act, around);
            if (undoes > _pasted) return (false, "only a paste of yours can be undone; what came before may be the user's. Put it right another way, such as dragging it back.");
            var verdict = Gate.Judge(act, around);
            if (verdict.Ruling == Ruling.Refuse) return Refuse(verdict.Reason);
            var toAsk = verdict.Ruling == Ruling.Ask ? verdict.Reason : _question;
            _question = null;
            if (toAsk is not null)
            {
                if (!await AskAsync(toAsk, ct)) return (false, "the user said no. Reach the goal without it, or write stuck.");
                // The user agreed to what was there then; the screen had time to change.
                (var now, problem) = await AroundAsync(act, places, title, ct);
                if (now is null) return problem;
                if (!now.Places.SequenceEqual(around.Places) || now.Focus != around.Focus || now.HasOwnCopy != around.HasOwnCopy || now.Pasted != around.Pasted) return (false, "the screen changed while the user was asked. Look again.");
            }

            var clipboard = owner.Eyes.Clipboard();
            // Before it is done: when it stops halfway, some of them may have been pressed.
            _pasted -= undoes;
            switch (act)
            {
                case Act.Move: await owner.Hand.MoveAsync(places[0], ct); break;
                case Act.Click click: await owner.Hand.ClickAsync(places[0], click.Button, click.Count, click.Shift, ct); break;
                case Act.Drag drag: await owner.Hand.DragAsync(places[0], places[1], drag.Shift, ct); break;
                case Act.Scroll scroll: await owner.Hand.ScrollAsync(places[0], scroll.Right, scroll.Down, ct); break;
                case Act.Type type:
                    if (await TypeAsync(type, around.Focus, title, ct) is { } stopped) return stopped;
                    break;
                case Act.Press press: await owner.Hand.PressAsync(press.Keys, ct); break;
                case Act.Paste when job.Paste is { } design: await owner.Hand.PasteAsync(design, ct); break;
                case Act.Paste: return (false, "there is nothing to paste");
            }
            if (act is Act.Press { Keys: var keys }) _pressed = keys.Count == 1 ? keys[0] : null;
            else if (act is not (Act.Move or Act.Scroll)) _pressed = null;
            if (act is not Act.Type) _typed.Note(act, around.Focus, around.Places);
            _typed.NotePasted(around.Pasted, act, around.Focus);
            if (act is Act.Paste) _pasted++;
            if (Gate.Copies(act, around)) await WaitForCopyAsync(clipboard, ct);
            await Task.Delay(owner.SettleMs.Line, ct);
            NoteCopy(act, around, clipboard);
            return (true, "ok");
        }

        /// <summary>Types a little at a time and looks in between, because a window that comes up meanwhile gets the rest of the keys.
        /// What was typed is noted as it goes, so it counts also when the rest is not. Null when all of it was typed.</summary>
        private async Task<(bool Ok, string Result)?> TypeAsync(Act.Type type, Control focus, string title, CancellationToken ct)
        {
            var window = owner.Eyes.WindowInFront();
            var text = type.Text;
            for (var done = 0; done < text.Length;)
            {
                if (done > 0 && !await IsStillInAsync(window, focus, title, ct))
                    return (false, $"the keyboard left this place after {done} characters, so the rest was not typed. Look again, then type what is missing.");
                var end = Math.Min(done + TypedAtOnce, text.Length);
                // The two halves of an emoji stay together.
                if (end < text.Length && char.IsLowSurrogate(text[end])) end++;
                var some = text[done..end];
                await owner.Hand.TypeAsync(some, ct);
                _typed.Note(type with { Text = some }, focus, []);
                done = end;
            }
            return null;
        }

        /// <summary>Whether the keyboard is where it was when the text was judged. Never fetches the window: what came up may need the user.</summary>
        private async Task<bool> IsStillInAsync(nint window, Control focus, string title, CancellationToken ct) =>
            owner.Eyes.WindowInFront() == window && owner.Eyes.ProcessInFront() == _process && (_site is null || owner.Eyes.TitleInFront() == title)
            && await owner.Eyes.FocusAsync(ct) == focus;

        private async Task WaitForCopyAsync(ClipboardState before, CancellationToken ct)
        {
            var until = Environment.TickCount64 + (long)owner.CopyPatience.TotalMilliseconds;
            while (owner.Eyes.Clipboard().Number == before.Number && Environment.TickCount64 < until) await Task.Delay(40, ct);
        }

        /// <summary>Remembers the clipboard as FreeStyle's own when it made this app put something there.</summary>
        private void NoteCopy(Act act, Surroundings around, ClipboardState before)
        {
            var now = owner.Eyes.Clipboard();
            if (now.Number == before.Number) return;
            var isByApp = now.Owner == _process;
            // Some apps do not say that it was them. That will do right after a copy, when nobody else is expected.
            var isCopied = Gate.Copies(act, around) && (isByApp || now.Owner == 0);
            // Some apps put the real thing there only when it is first pasted, which counts as a change too.
            var isDelivered = around.HasOwnCopy && Gate.Pastes(act, around) > 0 && isByApp && before.Owner == now.Owner;
            if (isCopied || isDelivered) _ownCopy = now.Number;
        }

        private async Task<(Surroundings? Around, (bool Ok, string Result) Problem)> AroundAsync(Act act, IReadOnlyList<PixelPoint> places, string title, CancellationToken ct)
        {
            foreach (var place in places)
            {
                var there = owner.Eyes.ProcessAt(place);
                if (there == _process) continue;
                return (null, Refuse(there == Environment.ProcessId ? "Fuse's own panel lies over this place. Use another place." : "another program's window is there. Stay in this one."));
            }
            var controls = new List<Control>();
            var hasOwnCopy = _ownCopy != 0 && _ownCopy == owner.Eyes.Clipboard().Number;
            if (act is Act.Click or Act.Drag)
            {
                foreach (var place in places)
                {
                    if (await owner.Eyes.ControlAtAsync(place, ct) is not { } control) return (null, (false, "Windows did not say what is there, so nothing was done. Look again."));
                    controls.Add(control);
                }
            }
            if (act is not (Act.Type or Act.Press or Act.Paste)) return await WithPastedAsync(act, new(controls, Site: _site, IsEditor: _isEditor, TypedBefore: _typed.SoFar, HasOwnCopy: hasOwnCopy, IsDesignApp: _isDesignApp, PastedSomewhere: _typed.Loose, HereWithPastes: _typed.IfPastedHere(null)));
            if (owner.Eyes.ProcessInFront() != _process && !await owner.Eyes.BringForwardAsync(_begunOn.Window, ct)) return (null, (false, "the keyboard is not in this window. Click an empty part of it first."));
            // A browser's title names its page. Another page may be another site, so the keys wait for the next look.
            if (_site is not null && owner.Eyes.TitleInFront() != title) return (null, (false, "the page changed. Look again."));
            if (await owner.Eyes.FocusAsync(ct) is not { } focus) return (null, (false, "Windows did not say where the keyboard is, so nothing was typed. Click the place first."));
            return await WithPastedAsync(act, new(controls, focus, _site, _typed.IsTakenBackIn(focus), _isEditor, _typed.Before(focus), hasOwnCopy, _isDesignApp, PastedSomewhere: _typed.Loose, HereWithPastes: _typed.IfPastedHere(focus),
                XDeletes: _site is null && _begunOn.App == DesignApp.Blender && _pressed is not ("g" or "r" or "s" or "e")));
        }

        /// <summary>Reads what the line would paste, if it pastes FreeStyle's own copy: the rules look at that as at what is typed.</summary>
        private async Task<(Surroundings? Around, (bool Ok, string Result) Problem)> WithPastedAsync(Act act, Surroundings around)
        {
            // More of it would tell the rules nothing new: every digit of the longest number is there by then.
            var times = Math.Min(20, Gate.Pastes(act, around));
            if (!around.HasOwnCopy || times == 0) return (around, default);
            if (await owner.Eyes.CopiedTextAsync() is not { } text) return (null, (false, "the clipboard could not be read, so nothing was pasted. Try again."));
            // A field of one line joins the lines.
            return (around with { Pasted = string.Concat(Enumerable.Repeat(text.Replace('\r', ' ').Replace('\n', ' ').Replace('\t', ' '), times)) }, default);
        }

        private (bool, string) Refuse(string reason)
        {
            if (++_refusals >= MaxRefusals)
                throw new FreeStyleException("Fuse kept reaching for things it isn't allowed to do, so it stopped. Say more exactly what to change, then try again.", $"Last refusal: {reason}");
            return (false, "refused: " + reason);
        }

        /// <summary>What was to be typed stays out of the log and the answers, also when the line could not be read.</summary>
        private static string Shown(Act act) => act is Act.Type type ? $"type ({type.Text.Length} characters)" : act is Act.Rejected { Verb: "type" } ? "type" : act.Line.Length > 120 ? act.Line[..120] + "…" : act.Line;
    }

    [GeneratedRegex(@"([\n\t])")] private static partial Regex Breaks();
    private IAsyncEnumerable<string> Plan(FreeStyleTurn turn, CancellationToken ct) => brain.PlanAsync(turn, ct);
    private Task<Screenshot> Capture(PixelPoint at, CancellationToken ct) => capture.CaptureMonitorAsync(at, ct);
    private Task<(ForegroundApp App, IReadOnlyList<UiElement> Elements)> Read(PixelPoint at, CancellationToken ct) => reader.ReadAsync(at, ReadBudget, ct);
}
