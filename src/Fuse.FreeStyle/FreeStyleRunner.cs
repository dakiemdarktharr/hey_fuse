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
    private static readonly TimeSpan ReadBudget = TimeSpan.FromMilliseconds(800);

    internal IEyes Eyes { get; init; } = new WindowsEyes();
    internal IHand Hand { get; init; } = new WindowsHand();
    /// <summary>After a line, for the app to react; after the last one, for it to redraw before the next look.</summary>
    internal (int Line, int Turn) SettleMs { get; init; } = (140, 500);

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
        /// <summary>Changes of its own that can still be undone. An undo beyond them would take back the user's work.</summary>
        private int _changes;
        private bool _justTyped, _isEditor;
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
            if (_process == 0 || app.WindowHandle == 0) throw new FreeStyleException("There's no window here to work in. Open your design, then ask again.", "No window at the starting point");
            _begunOn = (app.WindowHandle, app.App);
            if (_process == Environment.ProcessId || Gate.WorkIn(app.ProcessName, app.App) == Ruling.Refuse)
                throw new FreeStyleException("FreeStyle works in design apps only. Click your design, then ask again.", $"Barred: {app.ProcessName}");
            // A web editor in a program of an unknown name is still a page in a browser, and so is any program that shows a page.
            var isBrowser = Browsers.IsBrowser(app.ProcessName) || app.App is DesignApp.FigmaWeb or DesignApp.Canva && app.ProcessName.ToLowerInvariant() is not ("figma" or "canva");
            if (isBrowser || Gate.WorkIn(app.ProcessName, app.App) == Ruling.Ask) _site = await SiteAsync(app, isBrowser, ct);
            if (isBrowser && _site is null)
                throw new FreeStyleException("Fuse couldn't read which page this is. Click inside the page, then ask again.", $"No page address at the starting point in {app.ProcessName}");
            // The address decides which app a page is, not its title.
            var on = _site is null ? app.App : Gate.AppOn(_site);
            _isEditor = on is DesignApp.FigmaWeb or DesignApp.Canva;
            if (job.StaysOn is { } wanted && on != wanted)
                throw new FreeStyleException($"Open {(wanted == DesignApp.FigmaWeb ? "a Figma file" : wanted.ToString())} first, then ask again.", $"Expected {wanted}, found {on} in {app.ProcessName}");
            var name = app.WindowTitle.Length <= 80 ? app.WindowTitle : app.WindowTitle[..80] + "…";
            if (Gate.WorkIn(app.ProcessName, on) == Ruling.Ask && !await AskAsync(_site is null ? $"Let Fuse work in \"{name}\"?" : $"Let Fuse work on {new Uri(_site).Host}?", ct))
                throw new FreeStyleException("Fuse didn't touch this window. Open your design app, then ask again.", $"The user said no to {app.ProcessName}");
        }

        /// <summary>A browser starts describing its pages only once somebody asks, so the first answers may lack the page.</summary>
        private async Task<string?> SiteAsync(ForegroundApp app, bool isBrowser, CancellationToken ct)
        {
            for (var i = 0; i < 4; i++)
            {
                if (i > 0) await Task.Delay(owner.SettleMs.Turn, ct);
                if (await owner.Eyes.ControlAtAsync(job.At, ct) is { Site: { } site }) return site;
            }
            // What lies at the point did not lead to the page, so look for the page in the window, then at the browser's address bar.
            var found = await owner.Eyes.SiteInAsync(app.WindowHandle, job.At, isBrowser && Browsers.IsBrowser(app.ProcessName), ct);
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
            if (act is not Act.Type type)
            {
                var done = await StepAsync(act, places, title, ct);
                if (done.Ok) _justTyped = _justTyped && act is Act.Press { Keys: ["backspace"] };
                return Counted(done);
            }

            // Enter and Tab move to another field or send, so each part of the text is judged where it lands.
            foreach (var part in Breaks().Split(type.Text.Replace("\r\n", "\n")).Where(p => p.Length > 0))
            {
                var step = await StepAsync(part is "\n" or "\t" ? new Act.Press([part == "\n" ? "enter" : "tab"], type.Line) : new Act.Type(part, type.Line), places, title, ct);
                if (!step.Ok) return step;
                _justTyped = part is not ("\n" or "\t");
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
            var isUndo = act is Act.Press { Keys: ["ctrl", "z"] };
            if (isUndo && _changes == 0) return (false, "there is no change of yours left to undo; what came before is the user's. Put it right another way.");
            var (around, problem) = await AroundAsync(act, places, title, ct);
            if (around is null) return problem;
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
                if (!now.Places.SequenceEqual(around.Places) || now.Focus != around.Focus) return (false, "the screen changed while the user was asked. Look again.");
            }

            switch (act)
            {
                case Act.Move: await owner.Hand.MoveAsync(places[0], ct); break;
                case Act.Click click: await owner.Hand.ClickAsync(places[0], click.Button, click.Count, click.Shift, ct); break;
                case Act.Drag drag: await owner.Hand.DragAsync(places[0], places[1], drag.Shift, ct); break;
                case Act.Scroll scroll: await owner.Hand.ScrollAsync(places[0], scroll.Right, scroll.Down, ct); break;
                case Act.Type type: await owner.Hand.TypeAsync(type.Text, ct); break;
                case Act.Press press: await owner.Hand.PressAsync(press.Keys, ct); break;
                case Act.Paste when job.Paste is { } design: await owner.Hand.PasteAsync(design, ct); break;
                case Act.Paste: return (false, "there is nothing to paste");
            }
            if (isUndo) _changes--;
            else if (IsChange(act)) _changes++;
            await Task.Delay(owner.SettleMs.Line, ct);
            return (true, "ok");
        }

        /// <summary>Only what surely changes the design: one too few leaves a slip of Fuse's standing, one too many takes back the user's work.</summary>
        private static bool IsChange(Act act) => act is Act.Drag or Act.Type or Act.Paste
            or Act.Press { Keys: ["delete" or "backspace" or "up" or "down" or "left" or "right"] or ["ctrl", "x" or "v" or "g" or "b" or "i"] };

        private async Task<(Surroundings? Around, (bool Ok, string Result) Problem)> AroundAsync(Act act, IReadOnlyList<PixelPoint> places, string title, CancellationToken ct)
        {
            foreach (var place in places)
            {
                var there = owner.Eyes.ProcessAt(place);
                if (there == _process) continue;
                return (null, Refuse(there == Environment.ProcessId ? "Fuse's own panel lies over this place. Use another place." : "another program's window is there. Stay in this one."));
            }
            var controls = new List<Control>();
            if (act is Act.Click or Act.Drag)
            {
                foreach (var place in places)
                {
                    if (await owner.Eyes.ControlAtAsync(place, ct) is not { } control) return (null, (false, "Windows did not say what is there, so nothing was done. Look again."));
                    controls.Add(control);
                }
            }
            if (act is not (Act.Type or Act.Press or Act.Paste)) return (new(controls, Site: _site, IsEditor: _isEditor), default);
            if (owner.Eyes.ProcessInFront() != _process && !await owner.Eyes.BringForwardAsync(_begunOn.Window, ct)) return (null, (false, "the keyboard is not in this window. Click an empty part of it first."));
            // A browser's title names its page. Another page may be another site, so the keys wait for the next look.
            if (_site is not null && owner.Eyes.TitleInFront() != title) return (null, (false, "the page changed. Look again."));
            if (await owner.Eyes.FocusAsync(ct) is not { } focus) return (null, (false, "Windows did not say where the keyboard is, so nothing was typed. Click the place first."));
            return (new(controls, focus, _site, _justTyped, _isEditor), default);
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
