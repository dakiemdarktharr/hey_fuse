using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;
using Fuse.Contracts;
using Fuse.Overlay.Board;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Mockups;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay;

/// <summary>
/// Tia, her panels and everything drawn on the screen. Create it on the UI thread of an app with per-monitor DPI awareness V2;
/// after that every member may be called from any thread, and calls take effect in the order they were made.
/// </summary>
public sealed class FuseOverlay : IOverlay, IDisposable
{
    private readonly Dispatcher _ui = Dispatcher.CurrentDispatcher;
    private readonly ISettingsStore _settings;
    private readonly IImageGenerator? _images;
    private readonly IStage _stage;
    private readonly ScreenLayer _layer;
    private readonly PanelHost _host;

    // What is open, front to back. The front one is shown; closing it brings back the one behind.
    private (PanelView View, Action Dismiss)? _question;
    private PanelView? _progress;
    private PanelView? _result;
    private PanelView? _reply;

    private readonly StringBuilder _replyText = new();
    private Action<string>? _setReplyText;
    private PaperButton? _nextStep;
    private bool _ignoreReply;
    private RunningPlan? _plan;
    // The bubble that offers to undo the last plan, with its sentence, so it can be made again when a comparison arrives for it.
    private (PanelView View, string Text)? _undoBubble;
    private (Screenshot Before, Screenshot After)? _comparison;
    private PanelView? _comparePanel;
    private PanelView? _welcome;
    private readonly AskDraft _draft = new();
    private IReadOnlyList<CommandEntry> _commands = [];
    private int _asked;
    private KeptBoard? _keptBoard;

    /// <summary>A board closed without being used, until the next one opens.</summary>
    private sealed record KeptBoard(Screenshot Shot, PixelRect Region, BoardState State)
    {
        /// <summary>The same picture size on the same screen, and mostly the same area.</summary>
        public bool Fits(Screenshot shot, PixelRect region)
        {
            if (shot.ScreenBounds != Shot.ScreenBounds || (shot.Width, shot.Height) != (Shot.Width, Shot.Height)) return false;
            int left = Math.Max(region.X, Region.X), top = Math.Max(region.Y, Region.Y);
            int right = Math.Min(region.X + region.Width, Region.X + Region.Width), bottom = Math.Min(region.Y + region.Height, Region.Y + Region.Height);
            double shared = Math.Max(0, right - left) * (double)Math.Max(0, bottom - top);
            return shared >= .7 * ((double)region.Width * region.Height + (double)Region.Width * Region.Height - shared);
        }
    }
    // The review of the current reply. It is shown as soon as its flaws are known and updated when the rest arrives.
    private ReviewPanel? _review;
    private bool _isReviewDone;
    private Func<IReadOnlyList<ShownFlaw>, IReadOnlyList<CanvasMark>> _flawBoxes = _ => [];

    private readonly Lock _trailLock = new();
    private List<PixelPoint>? _trail;

    private sealed record RunningPlan(EditPlan Plan, int Finished, bool Stopped, IDisposable? Escape);

    /// <param name="images">Lets the board fill holes with a generated picture. Without it that button is not offered.</param>
    public FuseOverlay(ISettingsStore settings, IImageGenerator? images = null) : this(settings, images, new WindowStage())
    {
    }

    internal FuseOverlay(ISettingsStore settings, IImageGenerator? images, IStage stage)
    {
        (_settings, _images, _stage) = (settings, images, stage);
        _layer = new(stage);
        _host = new(stage, _layer);
        _layer.TiaClicked += OnTiaClicked;
        _layer.Noted += note => Noted?.Invoke(note);
        Words.Use(settings.Current.Language);
        settings.Changed += OnSettingsChanged;
    }

    /// <summary>A line for the app's log, in English. Raised on the UI thread, rarely.</summary>
    public event Action<string>? Noted;

    internal ScreenLayer Layer => _layer;
    internal PanelHost Host => _host;
    /// <summary>Tests replace this so they never touch the user's clipboard.</summary>
    internal Action<string> Copy { get; init; } = Clipboard.SetText;
    /// <summary>Tests give their own clipboard and folder for pasted pictures.</summary>
    internal Pasting Pasting { get; init; } = Pasting.FromClipboard();
    /// <summary>Tests replace this so they never touch the user's clipboard.</summary>
    internal Action<System.Windows.Media.Imaging.BitmapSource> CopyPicture { get; init; } = Clipboard.SetImage;
    internal MockupWindow? Mockup => _mockup;
    private MockupWindow? _mockup;

    public event Action<LayoutIdea>? IdeaChosen;
    /// <summary>Tia has no menu any more; what it offered are commands in the text box.</summary>
    public event Action<MenuChoice>? MenuChosen
    {
        add { }
        remove { }
    }
    public event Action<IReadOnlyList<DesignFlaw>>? FixRequested;
    public event Action? NextStepRequested;
    public event Action? CancelRequested;
    public event Action? UndoRequested;
    public event Action? NewConversationRequested;

    private void OnSettingsChanged(FuseSettings settings) => Post(() => Words.Use(settings.Language));

    private void Post(Action action)
    {
        // Points already collected belong before this call.
        lock (_trailLock) _trail = null;
        _ui.BeginInvoke(action);
    }

    // ---- Screen

    public void SetCursorGlow(bool on) => Post(() =>
    {
        // The keys are held: the welcome has done its job.
        if (on) CloseWelcome();
        _layer.SetGlow(on);
    });

    public void AddTrailPoint(PixelPoint point)
    {
        // A mouse reports up to a thousand points a second; one drawing call takes all that have arrived.
        lock (_trailLock)
        {
            if (_trail is not null)
            {
                _trail.Add(point);
                return;
            }
            List<PixelPoint> batch = _trail = [point];
            _ui.BeginInvoke(() =>
            {
                lock (_trailLock)
                    if (_trail == batch) _trail = null;
                _layer.AddTrail(batch);
            });
        }
    }

    public void ClearTrail() => Post(_layer.ClearTrail);

    public void ShowMissedLoop() => Post(() => _layer.MissTrail(Words.Get("MissedLoop")));

    public void SetMood(MascotMood mood) => Post(() => _layer.SetMood(mood));

    public Task PointAtAsync(PixelRect target, string label, CancellationToken ct = default) => Call(async () =>
    {
        _nextStep?.Visibility = Visibility.Collapsed;
        _host.KeepClear = target;
        await _layer.PointAtAsync(target, label, ct);
        if (_layer.IsPointing) _nextStep?.Visibility = Visibility.Visible;
        return true;
    }, ct);

    public void ShowMarks(Screenshot source, IReadOnlyList<ScreenMark> marks)
    {
        // Read here, so a bad color fails in the caller's hands and not later on the UI thread.
        var drawn = marks.Select(m => new CanvasMark(m.Kind, Placement.ToScreen(source, m.Bounds), m.Text, ReadColor(m.ColorHex))).ToArray();
        Post(() => _layer.ShowMarks(drawn));
    }

    private static Color? ReadColor(string? hex)
    {
        if (string.IsNullOrWhiteSpace(hex)) return null;
        var digits = hex.AsSpan().TrimStart('#');
        if (digits.Length != 6 || !uint.TryParse(digits, NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out var rgb))
            throw new ArgumentException($"\"{hex}\" is not a color like #FF5C00.", nameof(hex));
        return Color.FromRgb((byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
    }

    public void ClearMarks() => Post(() => _layer.ShowMarks([]));

    // ---- Reply

    public void BeginReply() => Post(() =>
    {
        _ignoreReply = false;
        _welcome = null;
        (_review, _isReviewDone) = (null, false);
        _layer.ShowView(default, null);
        _replyText.Clear();
        _setReplyText = null;
        _nextStep = null;
        _layer.EndPointing();
        // A plan that is still running keeps its panel and its stop button.
        if (_plan is null or { Stopped: true }) _result = null;
        _reply = PanelFactory.Bubble(Words.Get("Thinking"), new FuseCord(_stage.MotionEnabled), (Words.Get("Stop"), "Stop"), CloseReply, CloseReply, false);
        Refresh();
    });

    public void AppendReply(string text) => Post(() =>
    {
        if (_ignoreReply || text.Length == 0) return;
        _replyText.Append(text);
        if (_setReplyText is null)
        {
            (_reply, _setReplyText, _nextStep) = PanelFactory.Reply(() => Raise(NextStepRequested), () =>
            {
                CloseReply();
                Raise(NewConversationRequested);
            }, CloseReply);
            if (_layer.IsPointing) _nextStep.Visibility = Visibility.Visible;
            // The answer has come: the wait goes off over it.
            _host.EndCord(CordEnd.Pop);
        }
        _setReplyText(_replyText.ToString());
        Refresh();
    });

    private void CloseReply()
    {
        // Words still on their way belong to an answer the user has put away.
        _ignoreReply = true;
        _reply = null;
        _setReplyText = null;
        _nextStep = null;
        _layer.EndPointing();
        _host.KeepClear = null;
        Refresh();
        Raise(CancelRequested);
    }

    public event Action<string>? CommandChosen;
    /// <summary>The command App publishes for rebuilding the area just reviewed.</summary>
    internal const string RebuildCommand = "rebuild";
    public event Action<string>? DiagnosticAction;
    public event Action? CopyReportRequested;
    public event Action? OpenLogRequested;

    // ---- The rebuilt screen

    /// <summary>Opens the editor in a window of its own, replacing one already open.</summary>
    /// <exception cref="ArgumentException">Thrown here, before anything shows, when a colour or a size in the mockup is not one.</exception>
    public void ShowMockup(Mockup mockup) => ShowMockup(mockup, []);

    /// <summary>The editor with a review's flaws pinned where they were found. The pins are notes only, never in the copied picture.</summary>
    public void ShowMockup(Mockup mockup, IReadOnlyList<DesignFlaw> flaws)
    {
        ArgumentNullException.ThrowIfNull(flaws);
        MockupArt.Check(mockup);
        flaws = [.. flaws];
        Post(() =>
        {
            CloseMockup();
            _progress = null;
            Refresh();
            try
            {
                _mockup = new MockupWindow(_stage, mockup, Pasting, revision => MockupRevisionRequested?.Invoke(revision), CopyPicture, CloseMockup, flaws);
            }
            catch (Exception e) when (e is ArgumentException or NotSupportedException or System.IO.FileFormatException or COMException or OverflowException)
            {
                // The picture Fuse made cannot be read: say so instead of showing half a page.
                _result = PanelFactory.Error(Words.Get("MockupBroken", e.Message), null, CloseResult);
                Refresh();
                return;
            }
            _mockup.Show();
        });
    }

    /// <summary>Fuse's answer to the last revision. Ignored when the user closed the editor in the meantime.</summary>
    public void UpdateMockup(MockupChange change)
    {
        ArgumentNullException.ThrowIfNull(change);
        MockupArt.Check(change.Result);
        Post(() =>
        {
            if (_mockup is null)
            {
                Noted?.Invoke("A mockup change arrived after the editor was closed; it was dropped.");
                return;
            }
            _mockup.Update(change);
        });
    }

    public void ShowMockupProblem(string userMessage) => Post(() =>
    {
        if (_mockup is { } mockup) mockup.Fail(userMessage);
        else ShowError(userMessage);
    });

    /// <summary>Raised on the UI thread; the editor stays in front while Fuse works.</summary>
    public event Action<MockupRevision>? MockupRevisionRequested;

    private void CloseMockup()
    {
        _mockup?.Dispose();
        _mockup = null;
    }

    // Placeholders from the orchestrator's 0.5 contract; Design UI replaces them.
    public void ShowClaudeSetup(ClaudeSetup? setup) => throw new NotImplementedException("ShowClaudeSetup is not built yet.");
    public void ShowTutorial(TutorialStep? step) => throw new NotImplementedException("ShowTutorial is not built yet.");
    public void ShowHello(string text) => throw new NotImplementedException("ShowHello is not built yet.");
#pragma warning disable CS0067 // raised once the panels exist
    public event Action<ClaudeSetupAction>? ClaudeSetupChosen;
    public event Action? TutorialSkipped;
#pragma warning restore CS0067

    public void ShowProgress(string? message) => ShowProgress(message, null);

    public void ShowProgress(string message, double done)
    {
        ArgumentNullException.ThrowIfNull(message);
        if (double.IsNaN(done) || done < 0 || done > 1) throw new ArgumentOutOfRangeException(nameof(done), done, "The share done must be from 0 to 1.");
        ShowProgress(message, (double?)done);
    }

    private void ShowProgress(string? message, double? done) => Post(() =>
    {
        // A new line for the same work keeps its spark where it was; a known share puts it there.
        var cord = message is null ? null : new FuseCord(_stage.MotionEnabled, _progress?.Cord);
        if (done is { } share) cord?.Measure(share, 0);
        _progress = message is null ? null : PanelFactory.Bubble(message, cord, (Words.Get("Stop"), "Stop"), Stop, Stop, false);
        Refresh();

        void Stop()
        {
            _progress = null;
            Refresh();
            Raise(CancelRequested);
        }
    });

    // ---- Results

    public void ShowReview(DesignReview review, Screenshot region) => Post(() =>
    {
        // Put away, acted on or stopped since the reply began: whatever still arrives for it must not come back.
        if (_isReviewDone || _ignoreReply) return;
        _flawBoxes = flaws => [.. flaws.Select(f => new CanvasMark(MarkKind.Box, Placement.ToScreen(region, f.Flaw.Bounds), f.Number.ToString(CultureInfo.InvariantCulture), null))];
        if (_review is not null)
        {
            if (_result == _review.Panel) _review.Update(review);
            return;
        }
        // Text that arrives from now on waits behind the review.
        if (_setReplyText is null) _reply = null;
        else (_reply, _setReplyText, _nextStep) = (null, null, null);
        _replyText.Clear();

        ReviewPanel? opened = null;
        void Close()
        {
            if (_result == opened?.Panel) _result = null;
            if (_review == opened) _isReviewDone = true;
            _layer.ShowMarks([]);
            _layer.ShowView(default, null);
            _host.KeepClear = null;
            Refresh();
        }
        _review = opened = new(review, flaws =>
        {
            Close();
            Raise(() => FixRequested?.Invoke(flaws));
        }, idea =>
        {
            Close();
            Raise(() => IdeaChosen?.Invoke(idea));
        }, CopyColor, flaws =>
        {
            // Only while it is on screen: the pointer leaving a row as the panel goes must not bring its box back.
            if (opened is null || _result == opened.Panel) _layer.ShowMarks(_flawBoxes(flaws));
        }, view => Look(region, view), () =>
        {
            // Put away by the user, like a reply: the work still coming for it stops.
            Close();
            Raise(CancelRequested);
        }, _commands.Any(c => c.Id == RebuildCommand) ? () =>
        {
            Close();
            Raise(() => CommandChosen?.Invoke(RebuildCommand));
        } : null);
        _result = opened.Panel;
        _layer.EndPointing();
        var area = region.ScreenBounds;
        _layer.MoveTia(Placement.BesideRegion(area, new Size(300, 320), new(_layer.TiaBody.X, _layer.TiaBody.Y), Placement.MonitorAt(_stage.Monitors, area.Center)));
        _host.KeepClear = area;
        _host.EndCord(CordEnd.Pop);
        Refresh();
    });

    /// <returns>What went wrong, for the panel to say.</returns>
    private string? Look(Screenshot region, FreshView view)
    {
        if (view == FreshView.Normal)
        {
            _layer.ShowView(default, null);
            return null;
        }
        try
        {
            _layer.ShowView(region.ScreenBounds, FreshEyes.Apply(PanelFactory.ReadImage(region.Png), view));
            return null;
        }
        catch (Exception e) when (e is NotSupportedException or System.IO.FileFormatException or ArgumentException or OverflowException or COMException)
        {
            _layer.ShowView(default, null);
            return Words.Get("FreshEyesBroken");
        }
    }

    private void CopyColor(string hex)
    {
        string result;
        try
        {
            Copy(hex);
            result = Words.Get("Copied");
        }
        catch (ExternalException)
        {
            // Another program is holding the clipboard.
            result = Words.Get("CopyFailed");
        }
        if (_host.Current is not { } panel || FindSwatch(panel, hex) is not { } button) return;
        button.Text = result;
        var back = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1.4) };
        back.Tick += (_, _) =>
        {
            back.Stop();
            button.Text = hex;
        };
        back.Start();

        static PaperButton? FindSwatch(DependencyObject from, string hex)
        {
            for (var i = 0; i < VisualTreeHelper.GetChildrenCount(from); i++)
            {
                var child = VisualTreeHelper.GetChild(from, i);
                if (child is PaperButton b && b.Text == hex) return b;
                if (FindSwatch(child, hex) is { } found) return found;
            }
            return null;
        }
    }

    public void OfferComparison(Screenshot before, Screenshot after)
    {
        ArgumentNullException.ThrowIfNull(before);
        ArgumentNullException.ThrowIfNull(after);
        Post(() =>
        {
            _comparison = (before, after);
            // The bubble may be up already: it gets the second action in place.
            if (_undoBubble is { } bubble && _result == bubble.View)
            {
                ShowUndoBubble(bubble.Text);
                Refresh();
            }
        });
    }

    /// <summary>Undo is offered by the done bubble and, once it has closed, by the app's own commands in the text box.</summary>
    public void SetUndoAvailable(bool available) => Post(() =>
    {
        if (!available) _comparison = null;
    });

    private void ShowUndoBubble(string text)
    {
        var compare = _comparison is { } c ? (Words.Get("Compare"), "Compare", (Action)(() => ShowComparison(c.Before, c.After))) : ((string, string, Action)?)null;
        _result = PanelFactory.Bubble(text, null, (Words.Get("Undo"), "Undo"), Undo, CloseResult, true, compare);
        _undoBubble = (_result, text);
    }

    private void ShowComparison(Screenshot before, Screenshot after)
    {
        _result = _comparePanel = PanelFactory.Compare(before, after, Undo, CloseResult);
        Refresh();
    }
    public void ShowWelcome(IReadOnlyList<string> problems)
    {
        ArgumentNullException.ThrowIfNull(problems);
        string[] lines = [.. problems];
        Post(() =>
        {
            _welcome = PanelFactory.Welcome(lines, CloseWelcome);
            _result = _welcome;
            Refresh();
        });
    }

    /// <summary>Once the user has called Fuse, they know how.</summary>
    private void CloseWelcome()
    {
        if (_welcome is null) return;
        if (_result == _welcome) _result = null;
        _welcome = null;
        Refresh();
    }

    public void ShowError(string userMessage) => Post(() =>
    {
        var canUndo = _plan is { Finished: > 0 };
        EndPlan();
        _progress = null;
        // No answer is coming: the spark goes out.
        _host.EndCord(CordEnd.Fizzle);
        // Still only dots: there will be no answer.
        if (_setReplyText is null) _reply = null;
        if (_review is { } review && _result == review.Panel)
        {
            review.Tell(userMessage);
            Refresh();
            return;
        }
        _result = PanelFactory.Error(userMessage, canUndo ? Undo : null, CloseResult);
        Refresh();
    });

    private void CloseResult()
    {
        _result = null;
        Refresh();
    }

    private void Undo()
    {
        // What it showed is no longer on the screen.
        _comparison = null;
        CloseResult();
        Raise(UndoRequested);
    }

    // ---- Plans

    public Task<bool> ConfirmPlanAsync(EditPlan plan, CancellationToken ct = default) =>
        AskAsync(answer => PanelFactory.Plan(plan, null, () => answer(true), () => answer(false)), false, ct);

    public void ShowPlanProgress(EditPlan plan, int finishedSteps) => Post(() =>
    {
        var isSameRun = _plan is { } p && ReferenceEquals(p.Plan, plan) && finishedSteps > 0;
        var stopped = isSameRun && _plan!.Stopped;
        if (!isSameRun)
        {
            EndPlan();
            _comparison = null;
        }
        // Esc belongs to whichever app the user is in, so it is borrowed only while Fuse is changing their work.
        var escape = isSameRun ? _plan!.Escape : _stage.WatchKeys([Key.Escape], _ => StopPlan());
        _plan = new(plan, finishedSteps, stopped, escape);
        if (finishedSteps >= plan.Steps.Count)
        {
            EndPlan();
            _host.EndCord(CordEnd.Pop);
            ShowUndoBubble(plan.Steps.Count == 1 ? Words.Get("PlanDoneOne") : Words.Get("PlanDoneMany", plan.Steps.Count));
        }
        else if (stopped) ShowStopped();
        else _result = PanelFactory.Plan(plan, finishedSteps, StopPlan, StopPlan, new FuseCord(_stage.MotionEnabled, isSameRun ? _result?.Cord : null));
        Refresh();
    });

    private void StopPlan()
    {
        if (_plan is null or { Stopped: true }) return;
        _plan.Escape?.Dispose();
        _plan = _plan with { Stopped = true, Escape = null };
        ShowStopped();
        Refresh();
        Raise(CancelRequested);
    }

    private void ShowStopped()
    {
        var (plan, finished, _, _) = _plan!;
        var text = Words.Get("PlanStopped", finished, plan.Steps.Count);
        if (finished > 0) ShowUndoBubble(text);
        else _result = PanelFactory.Bubble(text, null, (Words.Get("Close"), "Close"), CloseResult, CloseResult, false);
    }

    private void EndPlan()
    {
        _plan?.Escape?.Dispose();
        _plan = null;
    }

    // ---- Diagnostics

    public void ShowDiagnostics(IReadOnlyList<DiagnosticRow> rows)
    {
        ArgumentNullException.ThrowIfNull(rows);
        var copy = rows.ToArray();
        Post(() =>
        {
            CloseWelcome();
            // The panel stays open while its rows act, so a fixed row can be seen fixed.
            _result = PanelFactory.Diagnostics(copy, action => Raise(() => DiagnosticAction?.Invoke(action)),
                () => Raise(CopyReportRequested), () => Raise(OpenLogRequested), CloseResult);
            Refresh();
        });
    }

    // ---- Questions

    public Task<TypedRequest?> AskForTextAsync(PixelPoint near, CancellationToken ct = default) => AskAsync<TypedRequest?>(answer =>
    {
        _layer.EndPointing();
        _layer.MoveTia(Placement.BesideCursor(near, Placement.MonitorAt(_stage.Monitors, near)));
        // A different hint each time, so the words and the dropping of files are found without a button for them.
        var hint = Words.Get(Hints[_asked++ % Hints.Length]);
        return PanelFactory.Ask(_draft, answer, () => answer(null), () => _commands, id =>
        {
            answer(null);
            Raise(() => CommandChosen?.Invoke(id));
        }, hint, Pasting);
    }, null, ct, takeFocus: true);

    private static readonly string[] Hints = ["AskHint", "AskHintWords", "AskHintFiles", "AskHintKeys"];

    public void SetCommands(IReadOnlyList<CommandEntry> commands)
    {
        ArgumentNullException.ThrowIfNull(commands);
        var copy = commands.ToArray();
        Post(() => _commands = copy);
    }

    public Task<SearchPermission> ConfirmSearchAsync(string query, CancellationToken ct = default) =>
        AskAsync(answer => PanelFactory.Search(query, answer), SearchPermission.Deny, ct);

    public Task<ImageChoice> ShowImageAsync(GeneratedImage image, CancellationToken ct = default) =>
        AskAsync(answer => PanelFactory.Image(image, answer), ImageChoice.Discard, ct);

    public Task<ReferenceBoardResult?> OpenBoardAsync(ScreenContext context, PixelRect region, CancellationToken ct = default)
    {
        BoardWindow? board = null;
        var used = false;
        return AskAsync<ReferenceBoardResult?>(answer =>
        {
            board = new(_stage, context, region, _images is { IsConfigured: true } ? _images : null, result =>
            {
                used = result is not null;
                answer(result);
            });
            if (_keptBoard is { } kept && kept.Fits(context.Screenshot, region)) board.Restore(kept.State);
            _keptBoard = null;
            _layer.EndPointing();
            _layer.ShowMarks([]);
            _layer.MoveTia(board.TiaPlace(new(_layer.TiaBody.X, _layer.TiaBody.Y)));
            _host.KeepClear = region;
            return board.Panel;
        }, null, ct, shown: () => board!.Show(), closed: () =>
        {
            if (board is null) return;
            // Closed without using it: a loop on the same area brings it back.
            if (!used && board.Editor.State != BoardState.Empty) _keptBoard = new(context.Screenshot, region, board.Editor.State);
            board.Dispose();
            if (_host.KeepClear == region) _host.KeepClear = null;
        });
    }

    /// <summary>Shows a question and waits. A newer question answers this one with <paramref name="dismissed"/>; cancelling throws.</summary>
    private Task<T> AskAsync<T>(Func<Action<T>, PanelView> build, T dismissed, CancellationToken ct, bool takeFocus = false, Action? shown = null, Action? closed = null) => Call(async () =>
    {
        _question?.Dismiss();
        CloseWelcome();
        var result = new TaskCompletionSource<T>();
        PanelView? panel = null;
        panel = build(value => result.TrySetResult(value));
        _question = (panel, () => result.TrySetResult(dismissed));
        shown?.Invoke();
        Refresh(takeFocus);
        await using var cancel = ct.Register(() => _ui.BeginInvoke(() => result.TrySetCanceled(ct)));
        try
        {
            return await result.Task;
        }
        finally
        {
            closed?.Invoke();
            // When a newer question took over, the keyboard is already its.
            if (_question?.View == panel)
            {
                _question = null;
                _host.ReleaseFocus();
                Refresh();
            }
        }
    }, ct);

    private Task<T> Call<T>(Func<Task<T>> action, CancellationToken ct)
    {
        if (ct.IsCancellationRequested) return Task.FromCanceled<T>(ct);
        var result = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
        Post(async () =>
        {
            try
            {
                ct.ThrowIfCancellationRequested();
                result.SetResult(await action());
            }
            catch (OperationCanceledException)
            {
                result.TrySetCanceled(ct);
            }
            catch (Exception e)
            {
                result.TrySetException(e);
            }
        });
        return result.Task;
    }

    // ---- Menu and shared

    /// <summary>Clicking her puts away what she holds; with nothing open she does nothing.</summary>
    private void OnTiaClicked()
    {
        // A running plan is stopped on purpose, with its button or Esc, never by a stray click.
        if (_host.Current is not { } open || open.Escaped is not null) return;
        if (_plan is null or { Stopped: true }) open.Closed?.Invoke();
    }

    private void Refresh(bool takeFocus = false) => _host.Show(_question?.View ?? _progress ?? _result ?? _reply, takeFocus);

    /// <summary>The app gets control with the user's own window in front, so what it captures or edits is theirs.</summary>
    private void Raise(Action? handlers)
    {
        _host.ReleaseFocus();
        handlers?.Invoke();
    }

    public void Dispose()
    {
        _settings.Changed -= OnSettingsChanged;
        _question?.Dismiss();
        EndPlan();
        CloseMockup();
        _host.Dispose();
        _layer.Dispose();
        (_stage as IDisposable)?.Dispose();
    }
}
