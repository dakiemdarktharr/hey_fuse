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
using Fuse.Overlay.Island;
using Fuse.Overlay.Mockups;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Sounds;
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
    /// <summary>A review, an error, a bubble. A new one is news, so it also takes the place of the welcome.</summary>
    private PanelView? Result
    {
        get;
        set
        {
            field = value;
            if (value is not null) _welcome = null;
        }
    }
    private PanelView? _reply;

    private readonly StringBuilder _replyText = new();
    private Action<string>? _setReplyText;
    private PaperButton? _nextStep;
    private Action<int?>? _setStep;
    /// <summary>The guide step being shown, counted from 1 while the user keeps pressing Next; null outside a guide.</summary>
    private int? _guideStep;
    private int _guideSteps;
    private bool _nextAsked;
    private bool _ignoreReply;
    private RunningPlan? _plan;
    // The bubble that offers to undo the last plan, with its sentence, so it can be made again when a comparison arrives for it.
    private (PanelView View, string Text)? _undoBubble;
    private (Screenshot Before, Screenshot After)? _comparison;
    private PanelView? _comparePanel;
    // Laid over the result: help asked for while a review is open gives the review back.
    private PanelView? _welcome;
    // An error that only tells, with no Undo on it.
    private (PanelView View, string Text)? _plainError;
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

    private readonly bool _adjustOnly;

    private sealed record RunningPlan(EditPlan Plan, int Finished, bool Stopped);

    /// <param name="images">Lets the board fill holes with a generated picture. Without it that button is not offered.</param>
    /// <param name="adjustOnly">Adjust page is all Fuse does: the island has no menu, and a click on it adjusts the page.</param>
    public FuseOverlay(ISettingsStore settings, IImageGenerator? images = null, bool adjustOnly = false) : this(settings, images, new WindowStage(), new WavPlayer(), adjustOnly)
    {
        _clearsExports = true;
        // Later, so that whoever keeps the log hears of a folder that could not be cleared.
        Post(EmptyExports);
    }

    /// <param name="player">Plays the sounds; off screen, as in tests, nothing does.</param>
    internal FuseOverlay(ISettingsStore settings, IImageGenerator? images, IStage stage, ISoundPlayer? player = null, bool adjustOnly = false)
    {
        (_settings, _images, _stage, _adjustOnly) = (settings, images, stage, adjustOnly);
        _layer = new(stage);
        if (adjustOnly) _layer.Island.Offer = "IslandAdjust";
        _host = new(stage, _layer);
        _host.PanelShowing += MenuMakesWay;
        _layer.TiaClicked += OnTiaClicked;
        _layer.Island.Chosen += Choose;
        _layer.Settle(settings.Current.IslandEdge, settings.Current.IslandAt);
        _layer.IslandDropped += KeepIslandPlace;
        _sounds = new(player ?? new NoSound(), () => new(_settings.Current.SoundEnabled, _settings.Current.SoundVolume));
        _layer.Island.Moved = _sounds.Play;
        // Any button or keycap clicks as it is pressed, by the pointer or by Space and Enter.
        foreach (var root in new UIElement[] { _host.Root, _layer.Island })
        {
            // The left-button event goes to one element only; the general one passes through the whole panel.
            root.AddHandler(UIElement.PreviewMouseDownEvent, new MouseButtonEventHandler((_, e) =>
            {
                if (e.ChangedButton == MouseButton.Left) Pressed(e.OriginalSource);
            }), true);
            root.AddHandler(UIElement.PreviewKeyDownEvent, new KeyEventHandler((_, e) =>
            {
                if (e.Key is Key.Space or Key.Enter && !e.IsRepeat) Pressed(e.OriginalSource);
            }), true);
        }
        // A sound that cannot be played is said when Fuse starts, never skipped quietly.
        if (player is WavPlayer wav) wav.Failed += problem => Noted?.Invoke(problem);
        if (player is WavPlayer { Problems.Count: > 0 } broken)
            Post(() =>
            {
                Noted?.Invoke("Sounds failed to load: " + string.Join("; ", broken.Problems));
                ShowError(Words.Get("SoundsBroken", string.Join(", ", broken.Problems.Select(p => p.Split(' ')[0]))));
            });
        _layer.Noted += note => Noted?.Invoke(note);
        stage.Noted += note => Noted?.Invoke(note);
        settings.Changed += OnSettingsChanged;
        stage.DisplayChanged += PlaceTutorial;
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
    /// <summary>Puts a picture and its brief on the clipboard as one copy, so a chat takes the picture and a terminal takes the words.</summary>
    internal Action<System.Windows.Media.Imaging.BitmapSource, string> CopyForAi { get; init; } = (picture, brief) =>
    {
        var data = new DataObject();
        data.SetImage(picture);
        data.SetText(brief, TextDataFormat.UnicodeText);
        Clipboard.SetDataObject(data, copy: true);
    };
    /// <summary>Copied mockups are the user's work: none stays behind from the last run, nor after this one.</summary>
    internal void EmptyExports()
    {
        try
        {
            if (System.IO.Directory.Exists(ExportFolder)) System.IO.Directory.Delete(ExportFolder, recursive: true);
        }
        catch (Exception e) when (e is System.IO.IOException or UnauthorizedAccessException)
        {
            Noted?.Invoke($"Could not clear the copied pictures in {ExportFolder}: {e.Message}");
        }
    }

    /// <summary>The overlay the user runs, not one a test made, so only it clears the real folder.</summary>
    private readonly bool _clearsExports;

    /// <summary>Where copied mockups are saved as files.</summary>
    internal string ExportFolder { get; init; } = System.IO.Path.Combine(System.IO.Path.GetTempPath(), "Fuse", "export");
    internal MockupWindow? Mockup => _mockup;
    /// <summary>The page editor is open. Safe to ask from any thread.</summary>
    public bool IsEditing => Volatile.Read(ref _mockup) is not null;
    private MockupWindow? _mockup;

    public event Action<LayoutIdea>? IdeaChosen;
    /// <summary>A keycap on the island's menu: adjust the page, ask, or look up a term.</summary>
    public event Action<MenuChoice>? MenuChosen;
    public event Action<IReadOnlyList<DesignFlaw>>? FixRequested;
    public event Action? NextStepRequested;
    public event Action? CancelRequested;
    public event Action? UndoRequested;
    public event Action? NewConversationRequested;

    private void OnSettingsChanged(FuseSettings settings) => Post(() =>
    {
        var before = Words.Culture;
        _layer.Island.Relabel();
        _layer.Settle(settings.IslandEdge, settings.IslandAt);
        _mockup?.View.KeepClearOf(settings.IslandEdge, settings.IslandAt);
        if (!Equals(before, Words.Culture)) Retell();
    });

    /// <summary>The user dragged the island there: it is there the next time too.</summary>
    private async void KeepIslandPlace(ScreenEdge edge, double at)
    {
        try
        {
            await _settings.SaveAsync(_settings.Current with { IslandEdge = edge, IslandAt = at });
        }
        catch (Exception e) when (e is System.IO.IOException or UnauthorizedAccessException)
        {
            Noted?.Invoke("The island's place could not be saved: " + e.Message);
            ShowError(Words.Get("IslandPlaceNotSaved"));
        }
    }

    /// <summary>
    /// Another language while panels are open. Those that Fuse words itself and that stay for long are told again: the setup, the practice
    /// and a running plan. A review, an answer and an error were written in the old language, and keep it to the end, buttons too.
    /// </summary>
    private void Retell()
    {
        if (_setup is not null) BuildSetup();
        if (_plan is { Stopped: false } plan && Result?.Cord is { } cord) ShowRunning(plan, cord);
        if (_tutorial is { } t) ShowStep(t.Card.Step);
        Refresh();
    }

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
        if (on)
        {
            CloseWelcome();
            // Called again: what was marked for the last answer may be long gone, and a new question gets new marks.
            if (Result is null) _layer.ShowMarks([]);
            _layer.LastLoop = null;
        }
        _layer.SetGlow(on);
        // The menu that opens while the keys are held answers 1, 2 and 3 with them still down. Letting go puts it away.
        if (on && _layer.Island.State == IslandState.Menu) WatchMenuKeys(Summoned(_settings.Current.SummonKey));
        else if (!on && _isMenuHeld) CloseMenu();
    });

    /// <summary>The modifier keys held to call Fuse, which the menu keys come with.</summary>
    internal static ModifierKeys Summoned(SummonKey key) => key switch
    {
        SummonKey.None => ModifierKeys.Control | ModifierKeys.Windows | ModifierKeys.Alt,
        SummonKey.RightCtrl => ModifierKeys.Control,
        SummonKey.RightAlt => ModifierKeys.Alt,
        _ => ModifierKeys.None,
    };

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

    public void SetMood(MascotMood mood) => Post(() =>
    {
        _layer.SetMood(mood);
        // Every job ends at rest or confused, also one that was cancelled and says nothing else.
        if (mood is MascotMood.Idle or MascotMood.Confused or MascotMood.Thinking) _review?.Working(mood == MascotMood.Thinking);
        // A wait whose job ended without a word, such as one another command took the place of, would stay for good.
        if (mood is MascotMood.Idle or MascotMood.Confused && _reply is not null && _setReplyText is null)
        {
            _reply = null;
            Refresh();
        }
    });

    public Task PointAtAsync(PixelRect target, string label, CancellationToken ct = default) => Call(async () =>
    {
        _nextStep?.Visibility = Visibility.Collapsed;
        _host.KeepClear = target;
        _guideStep = ++_guideSteps;
        _setStep?.Invoke(_guideStep);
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
        (_nextStep, _setStep, _guideStep) = (null, null, null);
        // Next keeps counting; any other question starts a guide from 1.
        if (!_nextAsked) _guideSteps = 0;
        _nextAsked = false;
        _layer.EndPointing();
        // A plan that is still running keeps its panel and its stop button.
        if (_plan is null or { Stopped: true }) Result = null;
        _reply = PanelFactory.Bubble(Words.Get("Thinking"), new FuseCord(_stage.MotionEnabled), (Words.Get("Stop"), "Stop"), CloseReply, CloseReply, false);
        // The wait and the answer go beside what was just circled, never over it.
        if (_layer.LastLoop is { } loop)
        {
            _layer.LastLoop = null;
            _host.KeepClear = loop;
        }
        Refresh();
    });

    public void AppendReply(string text) => Post(() =>
    {
        if (_ignoreReply || text.Length == 0) return;
        _replyText.Append(text);
        if (_setReplyText is null)
        {
            (_reply, _setReplyText, _nextStep, _setStep) = PanelFactory.Reply(() =>
            {
                _nextAsked = true;
                Raise(NextStepRequested);
            }, () =>
            {
                CloseReply();
                Raise(NewConversationRequested);
            }, CloseReply);
            if (_layer.IsPointing) _nextStep.Visibility = Visibility.Visible;
            if (_guideStep is not null) _setStep(_guideStep);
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
        (_nextStep, _setStep, _guideStep, _guideSteps, _nextAsked) = (null, null, null, 0, false);
        _layer.EndPointing();
        // Its marks go with it: left behind, they float over whatever comes there next.
        _layer.ShowMarks([]);
        _host.KeepClear = null;
        Refresh();
        Raise(CancelRequested);
    }

    public event Action<string>? CommandChosen;
    public event Action? RebuildRequested;
    /// <summary>The command App publishes when Fuse can rebuild.</summary>
    internal const string RebuildCommand = "rebuild";
    public event Action<string>? DiagnosticAction;
    public event Action? CopyReportRequested;
    public event Action? OpenLogRequested;

    // ---- The rebuilt screen

    /// <summary>Opens the editor in a window of its own, replacing one already open.</summary>
    /// <exception cref="ArgumentException">Thrown here, before anything shows, when a colour or a size in the mockup is not one.</exception>
    public void ShowMockup(Mockup mockup) => ShowMockup(mockup, []);

    /// <summary>The editor with a review's flaws pinned where they were found. The pins are notes only, never in the copied picture.</summary>
    public void ShowMockup(Mockup mockup, IReadOnlyList<DesignFlaw> flaws) => ShowMockup(mockup, flaws, null);

    /// <param name="say">One line in the editor's strip.</param>
    public void ShowMockup(Mockup mockup, IReadOnlyList<DesignFlaw> flaws, string? say)
    {
        ArgumentNullException.ThrowIfNull(flaws);
        MockupArt.Check(mockup);
        flaws = [.. flaws];
        Post(() => OpenMockup(mockup, flaws, say));
    }

    public async Task<bool> ShowMockupAsync(Mockup mockup, IReadOnlyList<DesignFlaw> flaws, string? say, CancellationToken ct = default)
    {
        ArgumentNullException.ThrowIfNull(flaws);
        MockupArt.Check(mockup);
        flaws = [.. flaws];
        lock (_trailLock) _trail = null;
        // Cancelled while it waits for its turn, it never runs. What the caller does next is not for the UI thread.
        return await _ui.InvokeAsync(() => OpenMockup(mockup, flaws, say), DispatcherPriority.Normal, ct).Task.ConfigureAwait(ConfigureAwaitOptions.ForceYielding);
    }

    /// <returns>False when it cannot be drawn, which is then said.</returns>
    private bool OpenMockup(Mockup mockup, IReadOnlyList<DesignFlaw> flaws, string? say)
    {
        CloseMockup();
        _progress = null;
        // The page is open after all: what an earlier try said no longer holds.
        if (_plainError is { } error && Result == error.View) Result = null;
        Refresh();
        MockupWindow? window = null;
        try
        {
            window = new MockupWindow(_stage, mockup, Pasting, revision => MockupRevisionRequested?.Invoke(revision), CopyForAi, ExportFolder, CloseMockup, flaws);
            window.Copied += (before, wanted) => MockupCopied?.Invoke(before, wanted);
            window.View.KeepClearOf(_settings.Current.IslandEdge, _settings.Current.IslandAt);
            if (say is not null) window.View.Tell(say);
            _mockup = window;
            window.Show();
            return true;
        }
        catch (Exception e)
        {
            // Never seen, so there is no session to tell of; left as the open editor it would keep every later one from opening.
            _mockup = null;
            window?.Dispose();
            if (e is not (ArgumentException or NotSupportedException or System.IO.FileFormatException or COMException or OverflowException)) throw;
            // The picture Fuse made cannot be read: say so instead of showing half a page.
            Result = PanelFactory.Error(Words.Get("MockupBroken", e.Message), null, CloseResult);
            Refresh();
            return false;
        }
    }

    // A replacement may already be queued when the answer arrives. Check again on the UI thread.
    private void PostToEditor(Action action)
    {
        var recipient = Volatile.Read(ref _mockup);
        Post(() =>
        {
            if (ReferenceEquals(recipient, _mockup)) action();
        });
    }

    /// <summary>Fuse's answer to the last revision. Ignored when the user closed the editor in the meantime.</summary>
    public void UpdateMockup(MockupChange change)
    {
        ArgumentNullException.ThrowIfNull(change);
        MockupArt.Check(change.Result);
        PostToEditor(() =>
        {
            if (_mockup is null)
            {
                Noted?.Invoke("A mockup change arrived after the editor was closed; it was dropped.");
                return;
            }
            try
            {
                _mockup.Update(change);
            }
            catch (Exception e) when (e is ArgumentException or NotSupportedException or System.IO.FileFormatException or COMException or OverflowException)
            {
                // The page stays as it was and its note is free again: one left waiting can be neither sent nor closed.
                Noted?.Invoke("Fuse's change to the mockup was not applied: " + e.Message);
                _mockup.Fail(Words.Get("MockupWrongSize"));
            }
        });
    }

    public void ShowMockupProblem(string userMessage) => PostToEditor(() =>
    {
        if (_mockup is { } mockup) mockup.Fail(userMessage);
        else ShowError(userMessage);
    });

    /// <summary>Raised on the UI thread; the editor stays in front while Fuse works.</summary>
    public event Action<MockupRevision>? MockupRevisionRequested;
    public event Action<Mockup, Mockup>? MockupCopied;

    /// <summary>Closes the editor, if one is open, and says how it was used: once per editor, whether closed, replaced or disposed.</summary>
    private void CloseMockup()
    {
        if (_mockup is not { } window) return;
        _mockup = null;
        var session = window.Session();
        window.Dispose();
        MockupClosed?.Invoke(session);
    }

    // ---- Connecting Claude Code

    private PanelView? _setup;
    /// <summary>What <see cref="_setup"/> shows.</summary>
    private ClaudeSetup? _setupNow;
    private DispatcherTimer? _setupClosing;
    /// <summary>How long "connected" stays before the panel closes itself. Tests make it short.</summary>
    /// <summary>Long enough to read the line and the usage notice under it.</summary>
    internal TimeSpan SetupReadyStays { get; set; } = TimeSpan.FromSeconds(5);

    public void ShowClaudeSetup(ClaudeSetup? setup)
    {
        if (setup is { Done: { } share } && (double.IsNaN(share) || share is < 0 or > 1)) throw new ArgumentOutOfRangeException(nameof(setup), share, "Done is a share from 0 to 1.");
        Post(() =>
        {
            _setupClosing?.Stop();
            if (setup is null)
            {
                CloseSetup();
                return;
            }
            var before = _setup;
            var was = before is null ? null : _setupNow;
            _setupNow = setup;
            // More of the same install: the spark moves on in the panel already there, which would otherwise come in anew at every report.
            if (before?.Cord is { } running && was?.Stage == setup.Stage && setup.Done is { } more)
            {
                running.Measure(more, 0);
                foreach (var fuse in before.Children.OfType<EdgeFuse>()) fuse.InvalidateVisual();
                return;
            }
            // Installed, with only the sign-in left, is a wait that ended well.
            if (!SetupPanel.Waits(setup.Stage) && before?.Cord is not null)
                _host.EndCord(setup.Stage == ClaudeSetupStage.Ready || (was?.Stage, setup.Stage) == (ClaudeSetupStage.Installing, ClaudeSetupStage.NotSignedIn) ? CordEnd.Pop : CordEnd.Fizzle);
            BuildSetup();
            Refresh(takeFocus: SetupPanel.Actions(setup.Stage).Main is not null);
            if (setup.Stage != ClaudeSetupStage.Ready) return;
            // Connected: said for a moment, then out of the way.
            _setupClosing = new DispatcherTimer(DispatcherPriority.Normal, _ui) { Interval = SetupReadyStays };
            _setupClosing.Tick += (_, _) => CloseSetup();
            _setupClosing.Start();
        });
    }

    /// <summary>The panel for <see cref="_setupNow"/>.</summary>
    private void BuildSetup()
    {
        var setup = _setupNow!;
        FuseCord? cord = null;
        if (SetupPanel.Waits(setup.Stage))
        {
            // One cord across the stages that wait, so the spark does not start again at each.
            cord = new FuseCord(_stage.MotionEnabled, after: _setup?.Cord);
            if (setup.Done is { } done) cord.Measure(done, 0);
        }
        _setup = SetupPanel.Build(setup, cord, action =>
        {
            if (action == ClaudeSetupAction.Later) CloseSetup();
            Raise(() => ClaudeSetupChosen?.Invoke(action));
        }, CloseSetup, _settings.Current.ShareUsage ? Words.Get("UsageNotice") : null);
    }

    private void CloseSetup()
    {
        _setupClosing?.Stop();
        if (_setup is null) return;
        _setup = null;
        Refresh();
    }

    public event Action<ClaudeSetupAction>? ClaudeSetupChosen;

    // ---- The first-launch practice

    private (Tutorial.TutorialCard Card, ISurface Surface)? _tutorial;
    internal Tutorial.TutorialCard? TutorialCard => _tutorial?.Card;

    public void ShowTutorial(TutorialStep? step) => Post(() =>
    {
        if (step is not { } now)
        {
            CloseTutorial();
            return;
        }
        if (_tutorial is null)
        {
            var card = new Tutorial.TutorialCard(() =>
            {
                CloseTutorial();
                Raise(TutorialSkipped);
            }, CloseTutorial);
            var surface = _stage.Create(card, SurfaceLayer.Board);
            // Clicks on Skip reach it while the user's own window stays in front.
            surface.KeepsAppInFront = true;
            _tutorial = (card, surface);
        }
        ShowStep(now);
    });

    private void ShowStep(TutorialStep step)
    {
        _tutorial!.Value.Card.Show(step, _settings.Current.SummonKey, _settings.Current.ShareUsage);
        PlaceTutorial();
    }

    /// <summary>On the monitor with the pointer, in its left part, so Tia and the review have the right part. All of it above the taskbar: what to circle is near its foot.</summary>
    private void PlaceTutorial()
    {
        if (_tutorial is not { } t) return;
        var monitor = Placement.MonitorAt(_stage.Monitors, _stage.Cursor ?? Placement.Primary(_stage.Monitors).Work.Center);
        var work = monitor.Work;
        var (x, y, width, height) = Fit(work);
        // On a narrow screen the card reaches under the island, which would cover the way out at its top right: there it hangs lower.
        // On another edge it moves clear of the island the same way.
        var edge = _layer.Island.Edge;
        var island = _layer.RectFor(IslandView.HoverFor(edge));
        if (Placement.Overlap(new(x, y, width, height), island))
        {
            var foot = island.Y + island.Height;
            (x, y, width, height) = Fit(edge switch
            {
                ScreenEdge.Bottom => work with { Height = island.Y - work.Y },
                ScreenEdge.Left => new(island.X + island.Width, work.Y, work.Width - island.Width, work.Height),
                ScreenEdge.Right => work with { Width = island.X - work.X },
                _ => new(work.X, foot, work.Width, work.Y + work.Height - foot),
            });
        }
        t.Surface.Show(new(x, y, width, height));

        (int X, int Y, int Width, int Height) Fit(PixelRect room)
        {
            t.Card.Fit(room.Height / monitor.Scale - 16);
            var size = t.Card.DesiredSize;
            int w = (int)Math.Ceiling(size.Width * monitor.Scale), h = (int)Math.Ceiling(size.Height * monitor.Scale);
            return (room.X + Math.Max(0, Math.Min(room.Width / 8, room.Width - w)), room.Y + Math.Max(0, (room.Height - h) / 2), w, h);
        }
    }

    private void CloseTutorial()
    {
        if (_tutorial is not { } t) return;
        _tutorial = null;
        t.Surface.Hide();
        t.Surface.Dispose();
    }

    public event Action? TutorialSkipped;

    // ---- Hello

    private PanelView? _hello;
    private DispatcherTimer? _helloClosing;
    /// <summary>How long the line stays. Tests make it short.</summary>
    internal TimeSpan HelloStays { get; set; } = TimeSpan.FromSeconds(6);

    /// <summary>Tia by the tray with one line, then back to rest. Never over something the user is doing: then it is only logged.</summary>
    public void ShowHello(string text) => ShowHello(text, null);

    /// <param name="stays">How long, when not the usual few seconds.</param>
    public void ShowHello(string text, TimeSpan? stays)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(text);
        Post(() =>
        {
            if (_host.Current is not null && _host.Current != _hello)
            {
                Noted?.Invoke("A hello was not shown because a panel was open.");
                return;
            }
            var monitor = Placement.Primary(_stage.Monitors);
            var line = new System.Windows.Controls.TextBlock { Text = text.Trim(), FontSize = 13.5, FontWeight = FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap, MaxWidth = 300 }.Id("Hello");
            var shown = _hello = new PanelView(PanelKind.Island, text.Trim(), line, CloseHello, showClose: false) { LeastHeight = 44 };
            if (_adjustOnly)
            {
                // The line lies over the island and says to click it, so a click on the line is that click.
                shown.Background ??= Brushes.Transparent;
                shown.Cursor = Cursors.Hand;
                shown.MouseLeftButtonUp += (_, _) =>
                {
                    CloseHello();
                    Choose(MenuChoice.Adjust);
                };
            }
            Refresh();
            _helloClosing?.Stop();
            _helloClosing = new DispatcherTimer(DispatcherPriority.Normal, _ui) { Interval = stays ?? HelloStays };
            _helloClosing.Tick += (_, _) =>
            {
                _helloClosing?.Stop();
                if (_hello == shown) CloseHello();
            };
            _helloClosing.Start();
        });
    }

    private void CloseHello()
    {
        if (_hello is null) return;
        _hello = null;
        Refresh();
    }

    public event Action<MockupSession>? MockupClosed;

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
            if (Result == _review.Panel) _review.Update(review);
            return;
        }
        _sounds.Play(UiMoment.ReviewArrived);
        // Text that arrives from now on waits behind the review.
        if (_setReplyText is null) _reply = null;
        else (_reply, _setReplyText, _nextStep, _setStep) = (null, null, null, null);
        _replyText.Clear();

        ReviewPanel? opened = null;
        void Close()
        {
            if (Result == opened?.Panel) Result = null;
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
            if (opened is null || Result == opened.Panel) _layer.ShowMarks(_flawBoxes(flaws));
        }, view => Look(region, view), () =>
        {
            // Put away by the user, like a reply: the work still coming for it stops.
            Close();
            Raise(CancelRequested);
        }, _commands.Any(c => c.Id == RebuildCommand) ? () =>
        {
            Close();
            Raise(RebuildRequested);
        } : null, text =>
        {
            // The box keeps the keyboard: the user may well say more.
            _sounds.Play(UiMoment.ObjectionSent);
            ObjectionSent?.Invoke(new Objection(text));
        });
        Result = opened.Panel;
        _layer.EndPointing();
        var area = region.ScreenBounds;
        _host.KeepClear = area;
        _host.EndCord(CordEnd.Pop);
        Refresh();
    });

    public event Action<Objection>? ObjectionSent;

    public void ShowObjectionReply(ObjectionReply reply) => Post(() =>
    {
        // The review it answers was put away, or another took its place: the answer has nowhere to go.
        if (_review is not { } review || Result != review.Panel || _isReviewDone)
        {
            Noted?.Invoke("An answer to an objection arrived with no review open; it was dropped.");
            return;
        }
        review.Answer(reply);
        _sounds.Play(UiMoment.ObjectionAnswered);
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

    /// <returns>What the swatch says for a moment.</returns>
    private string CopyColor(string hex)
    {
        try
        {
            Copy(hex);
            return Words.Get("Copied");
        }
        catch (ExternalException)
        {
            // Another program is holding the clipboard.
            return Words.Get("CopyFailed");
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
            if (_undoBubble is { } bubble && Result == bubble.View)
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
        var bubble = PanelFactory.Bubble(text, null, (Words.Get("Undo"), "Undo"), Undo, CloseResult, true, compare);
        Result = bubble;
        _undoBubble = (bubble, text);
    }

    private void ShowComparison(Screenshot before, Screenshot after)
    {
        Result = _comparePanel = PanelFactory.Compare(before, after, Undo, CloseResult);
        Refresh();
    }
    public void ShowWelcome(IReadOnlyList<string> problems)
    {
        ArgumentNullException.ThrowIfNull(problems);
        string[] lines = [.. problems];
        Post(() =>
        {
            _welcome = PanelFactory.Welcome(lines, CloseWelcome);
            Refresh();
        });
    }

    /// <summary>Once the user has called Fuse, they know how.</summary>
    private void CloseWelcome()
    {
        if (_welcome is null) return;
        _welcome = null;
        Refresh();
    }

    public void ShowError(string userMessage) => Post(() =>
    {
        // Only while the plan runs is the error its own. One stopped long ago offered Undo when it stopped.
        var canUndo = _plan is { Finished: > 0, Stopped: false };
        EndPlan();
        _progress = null;
        // No answer is coming: the spark goes out.
        _host.EndCord(CordEnd.Fizzle);
        // Still only dots: there will be no answer.
        if (_setReplyText is null) _reply = null;
        if (_review is { } review && Result == review.Panel)
        {
            _welcome = null;
            review.Fail(userMessage);
            Refresh();
            return;
        }
        var error = PanelFactory.Error(userMessage, canUndo ? Undo : null, CloseResult);
        Result = error;
        _plainError = canUndo ? null : (error, userMessage);
        Refresh();
    });

    private void CloseResult()
    {
        Result = null;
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
            // "I will change..." is out of date once the plan runs; it would come back after Undo as if nothing had happened.
            (_reply, _setReplyText, _nextStep, _setStep) = (null, null, null, null);
            _replyText.Clear();
        }
        _plan = new(plan, finishedSteps, stopped);
        if (finishedSteps >= plan.Steps.Count)
        {
            EndPlan();
            _host.EndCord(CordEnd.Pop);
            ShowUndoBubble(plan.Steps.Count == 1 ? Words.Get("PlanDoneOne") : Words.Get("PlanDoneMany", plan.Steps.Count));
        }
        else if (stopped) ShowStopped();
        else ShowRunning(_plan, isSameRun ? Result?.Cord : null);
        Refresh();
    });

    /// <param name="after">The cord of the panel before it, so the spark goes on from where it was.</param>
    private void ShowRunning(RunningPlan run, FuseCord? after) =>
        Result = PanelFactory.Plan(run.Plan, run.Finished, StopPlan, StopPlan, new FuseCord(_stage.MotionEnabled, after));

    private void StopPlan()
    {
        if (_plan is null or { Stopped: true }) return;
        _plan = _plan with { Stopped = true };
        ShowStopped();
        Refresh();
        Raise(CancelRequested);
    }

    private void ShowStopped()
    {
        var (plan, finished, _) = _plan!;
        var text = Words.Get("PlanStopped", finished, plan.Steps.Count);
        if (finished > 0) ShowUndoBubble(text);
        else Result = PanelFactory.Bubble(text, null, (Words.Get("Close"), "Close"), CloseResult, CloseResult, false);
    }

    private void EndPlan() => _plan = null;

    // ---- Diagnostics

    private PanelView? _diagnostics;

    public void ShowDiagnostics(IReadOnlyList<DiagnosticRow> rows) => ShowDiagnostics(rows, onlyIfOpen: false);
    public void UpdateDiagnostics(IReadOnlyList<DiagnosticRow> rows) => ShowDiagnostics(rows, onlyIfOpen: true);

    private void ShowDiagnostics(IReadOnlyList<DiagnosticRow> rows, bool onlyIfOpen)
    {
        ArgumentNullException.ThrowIfNull(rows);
        var copy = rows.ToArray();
        Post(() =>
        {
            if (onlyIfOpen && (_diagnostics is null || Result != _diagnostics)) return;
            CloseWelcome();
            // The panel stays open while its rows act, so a fixed row can be seen fixed.
            Result = _diagnostics = PanelFactory.Diagnostics(copy, action => Raise(() => DiagnosticAction?.Invoke(action)),
                () => Raise(CopyReportRequested), () => Raise(OpenLogRequested), CloseResult);
            Refresh();
        });
    }

    // ---- Questions

    public Task<TypedRequest?> AskForTextAsync(PixelPoint near, CancellationToken ct = default) => AskAsync<TypedRequest?>(answer =>
    {
        _layer.EndPointing();
        // A different hint each time, so the words and the dropping of files are found without a button for them.
        var hint = Words.Get(Hints[_asked++ % Hints.Length]);
        // An error on screen as the box opens, such as a voice that is not ready, is said in the box. Under it, it could not be read, and
        // it would come back when the box closes.
        string? notice = null;
        if (_plainError is { } error && Result == error.View) (notice, Result) = (error.Text, null);
        return PanelFactory.Ask(_draft, answer, () => answer(null), () => _commands, id =>
        {
            answer(null);
            Raise(() => CommandChosen?.Invoke(id));
        }, hint, Pasting, notice, () => _sounds.Play(UiMoment.ButtonPressed), _layer.Island.Edge);
    }, null, ct, takeFocus: true);

    private static readonly string[] Hints = ["AskHint", "AskHintWords", "AskHintFiles", "AskHintKeys"];

    public void SetCommands(IReadOnlyList<CommandEntry> commands) => SetCommands(commands, false);

    /// <param name="listAll">Makes no difference: the empty box is a fan of every command, for everyone.</param>
    public void SetCommands(IReadOnlyList<CommandEntry> commands, bool listAll)
    {
        ArgumentNullException.ThrowIfNull(commands);
        var copy = commands.ToArray();
        Post(() => _commands = copy);
    }

    public Task<SearchPermission> ConfirmSearchAsync(string query, CancellationToken ct = default) =>
        AskAsync(answer => PanelFactory.Search(query, answer), SearchPermission.Deny, ct);

    public Task<bool> ConfirmPictureAsync(Screenshot picture, string prompt, CancellationToken ct = default) =>
        AskAsync(answer => PanelFactory.SendPicture(picture, prompt, answer), false, ct);

    public Task<bool> ConfirmAsync(string question, CancellationToken ct = default) =>
        AskAsync(answer => PanelFactory.Confirm(question, answer), false, ct);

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

    /// <summary>Clicking the island puts away what hangs on it; with nothing open it opens the menu.</summary>
    private void OnTiaClicked()
    {
        if (_host.Current is not { } open)
        {
            if (_adjustOnly) Choose(MenuChoice.Adjust);
            else OpenMenu();
            return;
        }
        // A running plan is stopped on purpose, with its button or Esc, never by a stray click.
        if (open.Escaped is not null) return;
        if (_plan is null or { Stopped: true }) open.Closed?.Invoke();
    }

    private IDisposable? _menuKeys, _menuClicks;
    private bool _isMenuHeld;

    /// <summary>
    /// The three keycaps, answered by a click; a click elsewhere puts them away. Opened by a click, the menu borrows no keys: the user
    /// may go back to typing in their app, and its 1, 2, 3 and Esc stay theirs. Keys choose only while the keys that called Fuse are held.
    /// </summary>
    private void OpenMenu()
    {
        CloseWelcome();
        MenuMakesWay();
        _layer.Island.KeysWork = false;
        _layer.Island.Show(IslandState.Menu);
        _menuClicks = _stage.WatchClicksElsewhere(CloseMenu);
    }

    /// <summary>A panel takes the island: the menu's keys and clicks go, and the island keeps the panel's shape.</summary>
    private void MenuMakesWay()
    {
        _menuKeys?.Dispose();
        _menuClicks?.Dispose();
        (_menuKeys, _menuClicks, _isMenuHeld) = (null, null, false);
        _layer.Island.Note = null;
    }

    /// <summary>The menu's keys while the keys that called Fuse are down; letting go puts it away. Esc is not among them: Ctrl+Esc and its kin belong to Windows.</summary>
    /// <param name="with">The modifier keys among those held, which 1, 2 and 3 come with.</param>
    private void WatchMenuKeys(ModifierKeys with)
    {
        MenuMakesWay();
        _isMenuHeld = _layer.Island.KeysWork = true;
        var taken = new List<string>();
        _menuKeys = _stage.WatchKeys([Key.D1, Key.NumPad1, Key.D2, Key.NumPad2, Key.D3, Key.NumPad3], key =>
        {
            _sounds.Play(UiMoment.ButtonPressed);
            Choose(key is Key.D1 or Key.NumPad1 ? MenuChoice.Adjust : key is Key.D2 or Key.NumPad2 ? MenuChoice.Ask : MenuChoice.Terms);
        }, with, (key, mods) =>
        {
            var name = KeyName(key, mods);
            Noted?.Invoke($"Menu key {name} is registered by another app, so it cannot choose from Fuse's menu.");
            if (!taken.Contains(name) && !_saidTaken.Contains(name)) taken.Add(name);
        });
        // Said once in a run, in the menu itself; the log has every time.
        if (taken.Count == 0) return;
        _saidTaken.UnionWith(taken);
        _layer.Island.Note = Words.Get("MenuKeyTaken", string.Join(", ", taken));
    }

    private readonly HashSet<string> _saidTaken = [];

    /// <summary>A key as the user presses it, such as "Ctrl+Win+Alt+2". Number pad digits are "Num 1".</summary>
    internal static string KeyName(Key key, ModifierKeys mods)
    {
        var name = key switch
        {
            >= Key.D0 and <= Key.D9 => ((int)(key - Key.D0)).ToString(CultureInfo.InvariantCulture),
            >= Key.NumPad0 and <= Key.NumPad9 => "Num " + (int)(key - Key.NumPad0),
            _ => key.ToString(),
        };
        string[] held = [.. new[] { (ModifierKeys.Control, "Ctrl"), (ModifierKeys.Windows, "Win"), (ModifierKeys.Alt, "Alt"), (ModifierKeys.Shift, "Shift") }.Where(m => mods.HasFlag(m.Item1)).Select(m => m.Item2)];
        return string.Join("+", [.. held, name]);
    }

    private void CloseMenu()
    {
        MenuMakesWay();
        // Under a panel the island is the panel's; only the menu goes.
        if (!_layer.IsGlowing && _host.Current is null) _layer.Island.Show(IslandState.Idle);
    }

    private readonly Sounds.Sounds _sounds;

    private void Pressed(object source)
    {
        for (var at = source as DependencyObject; at is not null; at = at is Visual or System.Windows.Media.Media3D.Visual3D ? VisualTreeHelper.GetParent(at) : LogicalTreeHelper.GetParent(at))
            if (at is System.Windows.Controls.Primitives.ButtonBase { IsEnabled: true })
            {
                _sounds.Play(UiMoment.ButtonPressed);
                return;
            }
    }

    private void Choose(MenuChoice choice)
    {
        CloseMenu();
        Raise(() => MenuChosen?.Invoke(choice));
    }

    private void Refresh(bool takeFocus = false)
    {
        _host.Show(_question?.View ?? _setup ?? _progress ?? _welcome ?? Result ?? _reply ?? _hello, takeFocus);
        WatchEscape();
    }

    private IDisposable? _escape;
    private bool _isDisposed;

    /// <summary>
    /// Esc belongs to whichever app the user is in, so it is borrowed only while it stops something: Fuse changing their work, or a wait
    /// on the screen that says Esc. One watch for both, because Windows gives a key to the first who asks and refuses the second.
    /// </summary>
    private void WatchEscape()
    {
        // A question let go as Fuse quits still refreshes once.
        var wanted = !_isDisposed && (_plan is { Stopped: false } || _host.Current is { StopsOnEscape: true });
        if (wanted == _escape is not null) return;
        _escape?.Dispose();
        _escape = !wanted ? null : _stage.WatchKeys([Key.Escape], _ =>
        {
            if (_plan is { Stopped: false }) StopPlan();
            else if (_host.Current is { StopsOnEscape: true } waiting) waiting.Closed?.Invoke();
        }, taken: (_, _) => Noted?.Invoke("Esc is registered by another app, so it cannot stop Fuse from there; the Stop button can."));
    }

    /// <summary>The app gets control with the user's own window in front, so what it captures or edits is theirs.</summary>
    private void Raise(Action? handlers)
    {
        _host.ReleaseFocus();
        handlers?.Invoke();
    }

    public void Dispose()
    {
        _isDisposed = true;
        _settings.Changed -= OnSettingsChanged;
        _stage.DisplayChanged -= PlaceTutorial;
        _menuKeys?.Dispose();
        _menuClicks?.Dispose();
        _question?.Dismiss();
        _escape?.Dispose();
        EndPlan();
        CloseMockup();
        CloseTutorial();
        _setupClosing?.Stop();
        _helloClosing?.Stop();
        _host.Dispose();
        _layer.Dispose();
        (_stage as IDisposable)?.Dispose();
        if (_clearsExports) EmptyExports();
    }
}
