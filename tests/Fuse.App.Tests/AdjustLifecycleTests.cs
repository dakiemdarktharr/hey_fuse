using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;
using Fuse.Contracts;
using Fuse.Overlay;
using Fuse.Overlay.Mockups;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Windows;

namespace Fuse.App.Tests;

// The launch edition from the click on the island to the closed editor, with the real overlay and editor on a pretend desktop:
// no window is shown, nothing is captured, and the clipboard is a variable.
public partial class ConductorTests
{
    private sealed class Desk : IScreenReader, IDisposable
    {
        private static readonly Dispatcher Ui = StartUi();
        private static readonly List<Exception> Unhandled = [];
        private readonly string _folder = Path.Combine(Path.GetTempPath(), "FuseTests", Guid.NewGuid().ToString("N"));
        private readonly FakeKeys _keys = new();
        private (Screenshot Shot, ForegroundApp App, IReadOnlyList<UiElement> Elements) _front;
        private bool _isClosed;

        public readonly OffscreenStage Stage = new();
        public readonly FuseOverlay Overlay;
        public readonly LaunchConductor Conductor;
        public readonly List<(string Name, IReadOnlyDictionary<string, object> With)> Events = [];
        public readonly List<string> Briefs = [];
        public bool IsClipboardTaken;
        public int Revisions;

        public Desk()
        {
            lock (Unhandled) Unhandled.Clear();
            Overlay = Ui.Invoke(() => new FuseOverlay(new FakeSettings(), null, Stage, adjustOnly: true)
            {
                CopyForAi = (_, brief) =>
                {
                    if (IsClipboardTaken) throw new COMException("Another program holds the clipboard.");
                    Briefs.Add(brief);
                },
                ExportFolder = Path.Combine(_folder, "export"),
            });
            Overlay.MockupRevisionRequested += _ => Revisions++;
            var adjuster = new PageAdjuster(Overlay, this, () => _front.App.WindowHandle, () => _front.Shot.ScreenBounds, (_, _, _) => Task.FromResult(_front.Shot), _ => { }, Track) { NoParts = LaunchConductor.NoParts };
            Conductor = new(_keys, Overlay, this, adjuster, () => Overlay.IsEditing, _ => null, _ => { }, Track);
        }

        private void Track(string name, IReadOnlyDictionary<string, object?>? with)
        {
            lock (Events) Events.Add((name, Usage.Clean(with ?? new Dictionary<string, object?>()).ToDictionary()));
        }

        public string[] Outcomes { get { lock (Events) return [.. Events.Where(e => e.Name == "adjust").Select(e => (string)e.With["outcome"])]; } }
        public IReadOnlyDictionary<string, object>[] Closings { get { lock (Events) return [.. Events.Where(e => e.Name == "editor_closed").Select(e => e.With)]; } }
        public bool HasMessage => Ui.Invoke(() => Overlay.Host.Current is not null);
        public Exception[] Crashes { get { lock (Unhandled) return [.. Unhandled]; } }

        public Task<(ForegroundApp App, IReadOnlyList<UiElement> Elements)> ReadAsync(PixelPoint at, TimeSpan budget, CancellationToken ct = default) => Task.FromResult((_front.App, _front.Elements));

        /// <summary>Another page comes to the front, or the same one after something changed it.</summary>
        public void Open(IEnumerable<LiveSamples.Part> page, string title) => _front = Ui.Invoke(() => LiveSamples.Window(page, title));

        /// <summary>A click on the island, until the editor is there or Fuse said why not.</summary>
        public async Task Adjust()
        {
            Ui.Invoke(() => Overlay.Layer.Island.Click());
            await Settle();
            await Conductor.Job.WaitAsync(TimeSpan.FromSeconds(20));
            await Settle();
        }

        public static async Task Settle() => await Ui.InvokeAsync(() => { }, DispatcherPriority.ApplicationIdle);
        public T See<T>(Func<MockupWindow, T> look) => Ui.Invoke(() => look(Overlay.Mockup!));
        public string? Said => See(m => m.View.Told);
        public string[] Pinned => See(m => m.View.Pins.Select(p => p.Flaw.Title).ToArray());

        public void Edit(string text, Action<MockupEditor, MockupElement> how) => See(m =>
        {
            var part = m.Editor.State.Elements.First(e => e.Text == text && e.Kind != MockupKind.Box);
            m.Editor.Select(part.Id);
            how(m.Editor, part);
            return 0;
        });

        public PixelRect Place(string text) => See(m => m.Editor.State.Elements.First(e => e.Text == text && e.Kind != MockupKind.Box).Bounds);
        public void Copy() => Press("CopyForAi");
        public void Close() => Press("Close");
        private void Press(string id) => See(m =>
        {
            All(m.View).OfType<ButtonBase>().Single(b => AutomationProperties.GetAutomationId(b) == id).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            return 0;
        });

        public Task ClickMessageAway()
        {
            Ui.Invoke(() => Overlay.Host.Current!.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice, 0, MouseButton.Left) { RoutedEvent = UIElement.MouseLeftButtonUpEvent }));
            return Settle();
        }

        public Task PressAltF4()
        {
            Ui.Invoke(() => Stage.Visible(SurfaceLayer.Board)!.PressAltF4());
            return Settle();
        }

        public Task Late(MockupChange change)
        {
            Overlay.UpdateMockup(change);
            return Settle();
        }

        private static IEnumerable<DependencyObject> All(DependencyObject from) =>
            Enumerable.Range(0, VisualTreeHelper.GetChildrenCount(from)).Select(i => VisualTreeHelper.GetChild(from, i)).SelectMany(c => All(c).Prepend(c));

        private static Dispatcher StartUi()
        {
            // The keys the person at this PC happens to hold are not the test's.
            HeldKeys.Read = () => ModifierKeys.None;
            var ready = new TaskCompletionSource<Dispatcher>();
            var thread = new Thread(() =>
            {
                // As App does: said and logged, and Fuse goes on.
                Dispatcher.CurrentDispatcher.UnhandledException += (_, x) =>
                {
                    lock (Unhandled) Unhandled.Add(x.Exception);
                    x.Handled = true;
                };
                ready.SetResult(Dispatcher.CurrentDispatcher);
                Dispatcher.Run();
            }) { IsBackground = true };
            thread.SetApartmentState(ApartmentState.STA);
            thread.Start();
            return ready.Task.Result;
        }

        /// <summary>In the order App puts its parts away when Fuse quits: the last made goes first.</summary>
        public void Dispose()
        {
            if (_isClosed) return;
            _isClosed = true;
            Ui.Invoke(() =>
            {
                Conductor.Dispose();
                Overlay.Dispose();
            });
            if (Directory.Exists(_folder)) Directory.Delete(_folder, recursive: true);
        }
    }

    private const string Cafe = "Repair café - Google Chrome";
    private static LiveSamples.Part[] With(IEnumerable<LiveSamples.Part> page, string name, Func<LiveSamples.Part, LiveSamples.Part> how) => [.. page.Select(p => p.Name == name ? how(p) : p)];
    private static LiveSamples.Part At(LiveSamples.Part p, PixelRect r) => p with { Place = new(r.X, r.Y, r.Width, r.Height) };

    [Fact]
    public async Task From_the_first_drag_to_the_last_change_only_what_is_still_missing_is_shown()
    {
        using var desk = new Desk();
        desk.Open(LiveSamples.Page, Cafe);
        await desk.Adjust();
        Assert.Empty(desk.Pinned);

        // Wider by its right edge, and the link lower.
        desk.Edit("Book a seat", (editor, button) =>
        {
            editor.Press(new(button.Bounds.X + button.Bounds.Width, button.Bounds.Center.Y));
            editor.Drag(new(button.Bounds.X + button.Bounds.Width + 90, button.Bounds.Center.Y));
            editor.Release();
        });
        desk.Edit("See the dates", (editor, _) => editor.Nudge(0, 110));
        var (wide, low) = (desk.Place("Book a seat"), desk.Place("See the dates"));
        Assert.InRange(wide.Width, 250, 290);
        desk.Copy();
        Assert.Contains("Book a seat", Assert.Single(desk.Briefs));
        desk.Close();
        Assert.False(desk.Overlay.IsEditing);
        var closed = Assert.Single(desk.Closings);
        Assert.Equal((1L, 1L, 1L), (closed["moves"], closed["resizes"], closed["copies_for_ai"]));
        Assert.Equal(["copies_for_ai", "motions", "moves", "notes", "open_s", "pins_done", "resizes", "retypes"], closed.Keys.Order());

        // Their AI did half of it.
        var half = With(LiveSamples.Page, "Book a seat", p => At(p, wide));
        desk.Open(half, Cafe);
        await desk.Adjust();
        Assert.Equal("1 of 2 changes are there.", desk.Said);
        Assert.Contains("See the dates", Assert.Single(desk.Pinned));
        desk.Close();

        // Looking did not use it up: the same half is still asked for, until it is there.
        await desk.Adjust();
        Assert.Contains("See the dates", Assert.Single(desk.Pinned));
        desk.Close();
        desk.Open(With(half, "See the dates", p => At(p, low)), Cafe);
        await desk.Adjust();
        Assert.Equal("Every change is there.", desk.Said);
        Assert.Empty(desk.Pinned);
        desk.Close();
        await desk.Adjust();
        Assert.DoesNotContain("change", desk.Said);
        desk.Close();

        Assert.Equal(Enumerable.Repeat("success", 5), desk.Outcomes);
        Assert.Equal([1L, 0L, 0L, 0L, 0L], desk.Closings.Select(c => c["copies_for_ai"]));
        Assert.Equal(0, desk.Revisions);
    }

    private static readonly LiveSamples.Part[] Buttons =
    [
        new("Button", "Save", new(40, 40, 80, 30), LiveSamples.Green, Colors.White, 16),
        new("Link", "Help", new(200, 40, 60, 20), null, LiveSamples.Green, 16),
        new("Link", "About", new(300, 70, 60, 20), null, LiveSamples.Green, 16),
        new("Link", "FAQ", new(400, 100, 60, 20), null, LiveSamples.Green, 16),
    ];

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task An_unrelated_copy_does_not_ask_to_restore_a_removed_button(bool together)
    {
        using var desk = new Desk();
        desk.Open(Buttons, Cafe);
        await desk.Adjust();
        desk.Edit("Save", (editor, _) => editor.Remove());
        desk.Copy();
        desk.Close();
        await desk.Adjust();
        desk.Edit("Help", (editor, _) => editor.Nudge(0, 100));
        desk.Copy();
        desk.Close();
        var remaining = Buttons.Skip(1);
        if (!together)
        {
            desk.Open(remaining, Cafe);
            await desk.Adjust();
            Assert.Contains("Help", Assert.Single(desk.Pinned));
            desk.Close();
        }
        var moved = With(remaining, "Help", p => p with { Place = new(200, 140, 60, 20) });
        desk.Open(moved, Cafe);
        await desk.Adjust();
        Assert.Empty(desk.Pinned);
        Assert.Equal("Every change is there.", desk.Said);
        desk.Close();
        await desk.Adjust();
        // With no remaining check the live editor displays its normal hint.
        Assert.Equal("Drag anything. Circle a spot to write a note.", desk.Said);
        Assert.Empty(desk.Pinned);
    }

    [Fact]
    public async Task Losing_another_control_is_still_reported()
    {
        using var desk = new Desk();
        desk.Open(Buttons, Cafe);
        await desk.Adjust();
        desk.Edit("Save", (editor, _) => editor.Remove());
        desk.Copy();
        desk.Close();
        await desk.Adjust();
        desk.Edit("Help", (editor, _) => editor.Nudge(0, 100));
        desk.Copy();
        desk.Close();
        desk.Open(With(Buttons.Skip(1).Take(2), "Help", p => p with { Place = new(200, 140, 60, 20) }), Cafe);
        await desk.Adjust();
        Assert.Contains("FAQ", Assert.Single(desk.Pinned));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task A_cleared_label_is_recognized_across_copies_only_near_the_button(bool moveFirst)
    {
        using var desk = new Desk();
        desk.Open(Buttons, Cafe);
        foreach (var moving in new[] { moveFirst, !moveFirst })
        {
            await desk.Adjust();
            if (moving) desk.Edit("Save", (editor, _) => editor.Nudge(0, 10));
            else desk.Edit("Save", (editor, button) => editor.Retype(button.Id, ""));
            desk.Copy();
            desk.Close();
        }
        foreach (var y in new[] { 400, 50 })
        {
            desk.Open(With(Buttons, "Save", p => p with { Name = "", Place = new(40, y, 80, 30) }), Cafe);
            await desk.Adjust();
            if (y == 400) Assert.Contains(desk.Pinned, title => title.Contains("gone", StringComparison.Ordinal));
            else
            {
                Assert.Equal("Every change is there.", desk.Said);
                Assert.Empty(desk.Pinned);
            }
            desk.Close();
        }
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task A_move_survives_a_second_rename_after_a_partial_edit(bool stillWaiting)
    {
        using var desk = new Desk();
        desk.Open(Buttons, Cafe);
        await desk.Adjust();
        desk.Edit("Save", (editor, button) =>
        {
            editor.Retype(button.Id, "Keep");
            editor.Nudge(0, 140);
        });
        var down = desk.Place("Keep");
        desk.Copy();
        desk.Close();
        desk.Open(With(Buttons, "Save", p => p with { Name = "Keep" }), Cafe);
        await desk.Adjust();
        desk.Edit("Keep", (editor, button) => editor.Retype(button.Id, "Store"));
        desk.Copy();
        desk.Close();
        var renamed = With(Buttons, "Save", p => p with { Name = "Store" });
        if (stillWaiting)
        {
            desk.Open(renamed, Cafe);
            await desk.Adjust();
            Assert.Single(desk.Pinned);
            desk.Close();
        }
        desk.Open(With(renamed, "Store", p => At(p, down)), Cafe);
        await desk.Adjust();
        Assert.Equal("Every change is there.", desk.Said);
        Assert.Empty(desk.Pinned);
        desk.Close();
        await desk.Adjust();
        Assert.DoesNotContain("change", desk.Said);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task A_move_and_a_rename_in_separate_copies_both_count(bool moveFirst)
    {
        using var desk = new Desk();
        desk.Open(LiveSamples.Page, Cafe);
        PixelRect down = default;
        foreach (var move in new[] { moveFirst, !moveFirst })
        {
            await desk.Adjust();
            if (move)
            {
                desk.Edit("Book a seat", (editor, _) => editor.Nudge(0, 60));
                down = desk.Place("Book a seat");
            }
            else desk.Edit("Book a seat", (editor, button) => editor.Retype(button.Id, "Book a bench"));
            desk.Copy();
            desk.Close();
        }
        var moved = With(LiveSamples.Page, "Book a seat", p => At(p, down));
        var renamed = With(LiveSamples.Page, "Book a seat", p => p with { Name = "Book a bench" });
        desk.Open(moveFirst ? renamed : moved, Cafe);
        await desk.Adjust();
        Assert.Equal("1 of 2 changes are there.", desk.Said);
        Assert.Single(desk.Pinned);
        desk.Close();
        desk.Open(With(moved, "Book a seat", p => p with { Name = "Book a bench" }), Cafe);
        await desk.Adjust();
        Assert.Equal("Every change is there.", desk.Said);
        Assert.Empty(desk.Pinned);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task Moving_a_renamed_button_replaces_the_first_move(bool twice)
    {
        using var desk = new Desk();
        desk.Open(LiveSamples.Page, Cafe);
        await desk.Adjust();
        desk.Edit("Book a seat", (editor, _) => editor.Nudge(0, 60));
        desk.Copy();
        desk.Close();
        await desk.Adjust();
        desk.Edit("Book a seat", (editor, button) => editor.Retype(button.Id, "Keep"));
        desk.Copy();
        desk.Close();
        var renamed = With(LiveSamples.Page, "Book a seat", p => p with { Name = "Keep" });
        desk.Open(renamed, Cafe);
        await desk.Adjust();
        Assert.Equal("1 of 2 changes are there.", desk.Said);
        if (twice)
        {
            desk.Edit("Keep", (editor, button) => editor.Retype(button.Id, "Store"));
            desk.Copy();
            desk.Close();
            renamed = With(renamed, "Keep", p => p with { Name = "Store" });
            desk.Open(renamed, Cafe);
            await desk.Adjust();
            Assert.Equal("1 of 2 changes are there.", desk.Said);
        }
        var label = twice ? "Store" : "Keep";
        desk.Edit(label, (editor, _) => editor.Nudge(0, 140));
        var latest = desk.Place(label);
        desk.Copy();
        desk.Close();
        desk.Open(With(renamed, label, p => At(p, latest)), Cafe);
        await desk.Adjust();
        Assert.Equal("Every change is there.", desk.Said);
        Assert.Empty(desk.Pinned);
        desk.Close();
        await desk.Adjust();
        Assert.DoesNotContain("change", desk.Said);
    }

    [Fact]
    public async Task A_newer_wish_for_the_same_part_replaces_the_older_one()
    {
        using var desk = new Desk();
        desk.Open(LiveSamples.Page, Cafe);
        await desk.Adjust();
        desk.Edit("See the dates", (editor, _) => editor.Nudge(0, 110));
        desk.Edit("Book a seat", (editor, button) => editor.Retype(button.Id, "Book a bench"));
        desk.Copy();
        desk.Close();
        // They thought better of the link, and of nothing else.
        await desk.Adjust();
        desk.Edit("See the dates", (editor, _) => editor.Nudge(300, 0));
        var right = desk.Place("See the dates");
        desk.Copy();
        desk.Close();
        var moved = With(LiveSamples.Page, "See the dates", p => At(p, right));
        desk.Open(moved, Cafe);
        await desk.Adjust();
        Assert.Equal("1 of 2 changes are there.", desk.Said);
        Assert.Contains("Book a seat", Assert.Single(desk.Pinned));
        desk.Close();
        // The newer copy is done and forgotten, and the older wish for the link does not come back.
        await desk.Adjust();
        Assert.Equal("0 of 1 changes are there.", desk.Said);
        desk.Close();
        desk.Open(With(moved, "Book a seat", p => p with { Name = "Book a bench" }), Cafe);
        await desk.Adjust();
        Assert.Equal("Every change is there.", desk.Said);
    }

    [Fact]
    public async Task What_cannot_be_checked_is_never_called_done()
    {
        using var desk = new Desk();
        desk.Open([.. LiveSamples.Page, new("Picture", "", new(700, 480, 160, 90), Colors.OrangeRed)], Cafe);
        await desk.Adjust();
        desk.See(m =>
        {
            m.Editor.Select(m.Editor.State.Elements.Single(e => e.Kind == MockupKind.Image && e.Text is null).Id);
            m.Editor.Remove();
            return 0;
        });
        desk.Copy();
        desk.Close();
        await desk.Adjust();
        Assert.Equal("1 change can't be checked.", desk.Said);
    }

    [Fact]
    public async Task A_copy_with_only_a_note_is_not_counted_as_changes()
    {
        using var desk = new Desk();
        desk.Open(LiveSamples.Page, Cafe);
        await desk.Adjust();
        desk.See(m => { m.Editor.AddNote(new("Warmer", null, [])); return 0; });
        desk.Copy();
        desk.Close();
        await desk.Adjust();
        Assert.Equal("What to look at is pinned on the page.", desk.Said);
        Assert.Equal("Warmer", Assert.Single(desk.Pinned));
    }

    /// <summary>Two papers of one app: the same bar and the same places, other words.</summary>
    private static LiveSamples.Part[] Invoice(string number, string who, string sum) =>
    [
        .. new[] { "Save", "Share", "Print", "Export" }.Select((b, i) => new LiveSamples.Part("Button", b, new(40 + i * 130, 20, 110, 40), LiveSamples.Green, Colors.White, 16)),
        new("Text", "Invoice " + number, new(40, 110, 400, 50), null, LiveSamples.Dark, 36),
        new("Text", who, new(40, 200, 300, 26), null, LiveSamples.Dark, 18),
        new("Text", sum, new(40, 260, 300, 26), null, LiveSamples.Dark, 18),
        new("Link", "Payment terms", new(40, 420, 160, 24), null, LiveSamples.Green, 17),
    ];

    [Fact]
    public async Task Another_document_that_looks_alike_gets_none_of_the_first_ones_changes_and_uses_none_up()
    {
        LiveSamples.Part[] first = Invoice("17", "Lan Pham", "1,250,000"), second = Invoice("18", "Minh Tran", "830,000");
        const string firstTitle = "Invoice 17 - Books - Google Chrome", secondTitle = "Invoice 18 - Books - Google Chrome";
        using var desk = new Desk();
        desk.Open(first, firstTitle);
        await desk.Adjust();
        desk.Edit("Save", (editor, _) => editor.Nudge(0, 300));
        var saveLow = desk.Place("Save");
        desk.Copy();
        desk.Close();

        desk.Open(second, secondTitle);
        await desk.Adjust();
        Assert.Empty(desk.Pinned);
        Assert.DoesNotContain("changes are there", desk.Said);
        // It is the page itself, not the first one's wish laid over it.
        Assert.Equal(second.First(p => p.Name == "Save").Place.Y, desk.Place("Save").Y);
        desk.Close();

        // There, by chance, Save already stands where the first one wants it. That finishes nothing.
        desk.Open(With(second, "Save", p => At(p, saveLow)), secondTitle);
        await desk.Adjust();
        Assert.DoesNotContain("change", desk.Said);
        desk.Close();

        desk.Open(first, firstTitle);
        await desk.Adjust();
        Assert.Equal("0 of 1 changes are there.", desk.Said);
        Assert.Contains("Save", Assert.Single(desk.Pinned));
        Assert.Equal(Enumerable.Repeat("success", 4), desk.Outcomes);
    }

    [Fact]
    public async Task The_same_page_is_known_again_under_a_new_title()
    {
        using var desk = new Desk();
        desk.Open(LiveSamples.Page, Cafe);
        await desk.Adjust();
        desk.Edit("See the dates", (editor, _) => editor.Nudge(0, 110));
        desk.Copy();
        desk.Close();
        desk.Open(LiveSamples.Page, "(2) " + Cafe);
        await desk.Adjust();
        Assert.Equal("0 of 1 changes are there.", desk.Said);
    }

    [Fact]
    public async Task In_the_launch_edition_no_reply_can_change_a_page()
    {
        using var desk = new Desk();
        desk.Open(Invoice("17", "Lan Pham", "1,250,000"), "Invoice 17");
        await desk.Adjust();
        var first = desk.See(m => m.Editor.State);
        // A note stays with the page for the copy; nothing is asked of an AI, so there is no reply to wait for.
        desk.See(m => { m.Editor.AddNote(new("Warmer", null, [])); return 0; });
        desk.Copy();
        desk.Close();
        Assert.Equal(0, desk.Revisions);
        await desk.Late(new(first, "Late"));
        Assert.False(desk.Overlay.IsEditing);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task An_editor_Windows_will_not_show_is_an_error_and_leaves_Fuse_ready_for_another_try(bool isAtCreation)
    {
        using var desk = new Desk();
        desk.Open(LiveSamples.Page, Cafe);
        await desk.Adjust();
        desk.Edit("See the dates", (editor, _) => editor.Nudge(0, 110));
        var low = desk.Place("See the dates");
        desk.Copy();
        desk.Close();

        desk.Open(With(LiveSamples.Page, "See the dates", p => At(p, low)), Cafe);
        Exception? Refuse(SurfaceLayer layer) => layer != SurfaceLayer.Board ? null : isAtCreation ? new COMException("no window") : new InvalidOperationException("not brought up");
        if (isAtCreation) desk.Stage.CreateFails = Refuse;
        else desk.Stage.ActivateFails = Refuse;
        await desk.Adjust();
        Assert.Equal(["success", "error"], desk.Outcomes);
        lock (desk.Events) Assert.True((long)desk.Events.Last(e => e.Name == "adjust").With["parts"] > 0);
        Assert.False(desk.Overlay.IsEditing);
        Assert.Null(desk.Stage.Visible(SurfaceLayer.Board));
        Assert.True(desk.HasMessage);
        Assert.Empty(desk.Crashes);
        // Nobody used it, so nothing is counted as used.
        Assert.Single(desk.Closings);

        // Nor was the good news: it was never seen.
        (desk.Stage.CreateFails, desk.Stage.ActivateFails) = (null, null);
        await desk.ClickMessageAway();
        await desk.Adjust();
        Assert.Equal("Every change is there.", desk.Said);
        Assert.Equal(["success", "error", "success"], desk.Outcomes);
    }

    [Fact]
    public async Task Quitting_with_the_editor_open_still_says_once_how_it_was_used()
    {
        var desk = new Desk();
        desk.Open(LiveSamples.Page, Cafe);
        await desk.Adjust();
        desk.Copy();
        desk.Dispose();
        Assert.Equal(1L, Assert.Single(desk.Closings)["copies_for_ai"]);
    }

    [Fact]
    public async Task Alt_F4_closes_the_editor_and_the_next_click_opens_a_new_one()
    {
        using var desk = new Desk();
        desk.Open(LiveSamples.Page, Cafe);
        await desk.Adjust();
        desk.Copy();
        await desk.PressAltF4();
        Assert.False(desk.Overlay.IsEditing);
        Assert.Equal(1L, Assert.Single(desk.Closings)["copies_for_ai"]);
        await desk.Adjust();
        Assert.True(desk.Overlay.IsEditing);
        Assert.Equal(["success", "success"], desk.Outcomes);
    }

    [Fact]
    public async Task A_copy_the_clipboard_refused_is_not_counted_and_nothing_is_checked_for_it()
    {
        using var desk = new Desk { IsClipboardTaken = true };
        desk.Open(LiveSamples.Page, Cafe);
        await desk.Adjust();
        desk.Edit("See the dates", (editor, _) => editor.Nudge(0, 110));
        desk.Copy();
        desk.Close();
        Assert.Equal(0L, Assert.Single(desk.Closings)["copies_for_ai"]);
        await desk.Adjust();
        Assert.Empty(desk.Pinned);
    }
}
