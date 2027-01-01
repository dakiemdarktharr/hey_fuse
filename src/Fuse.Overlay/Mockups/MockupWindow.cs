using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Mockups;

/// <summary>
/// The rebuilt screen in a window of its own over the monitor it came from. The user changes it by hand,
/// or circles a spot and tells Fuse what to do there; Fuse's answer comes back through <see cref="Update"/>.
/// </summary>
internal sealed class MockupWindow : IDisposable
{
    private readonly IStage _stage;
    private readonly ISurface _surface;
    private readonly Pasting _pasting;
    private readonly Action<MockupRevision> _revise;
    private readonly Action<BitmapSource, string> _copy;
    private readonly string _exportFolder;
    private MonitorArea _monitor;
    /// <summary>Fuse's last version: what the brief says the user changed from.</summary>
    private Mockup _rebuild;
    private readonly System.Diagnostics.Stopwatch _open = System.Diagnostics.Stopwatch.StartNew();
    private int _notes, _copies;

    /// <param name="revise">Called with what Fuse should change; Fuse answers with <see cref="Update"/> or <see cref="Fail"/>.</param>
    /// <param name="copy">Puts the picture and the brief that goes with it on the clipboard, together.</param>
    /// <param name="exportFolder">Where the copied picture is also saved, so an AI that reads files can open it.</param>
    /// <exception cref="ArgumentException">The mockup cannot be drawn: a colour that is not one, or a source picture that is not the size it says.</exception>
    /// <param name="flaws">A review's flaws to pin on the page, in the same image pixels as the mockup's source.</param>
    public MockupWindow(IStage stage, Mockup mockup, Pasting pasting, Action<MockupRevision> revise, Action<BitmapSource, string> copy, string exportFolder, Action close, IReadOnlyList<DesignFlaw>? flaws = null)
    {
        MockupArt.Check(mockup);
        var source = PanelFactory.ReadImage(mockup.Source.Png);
        if (source.PixelWidth != mockup.Source.Width || source.PixelHeight != mockup.Source.Height)
            throw new ArgumentException($"The mockup's source picture is {source.PixelWidth} x {source.PixelHeight} pixels but says it is {mockup.Source.Width} x {mockup.Source.Height}.", nameof(mockup));
        (_stage, _pasting, _revise, _copy, _exportFolder, _rebuild) = (stage, pasting, revise, copy, exportFolder, mockup);
        Art = new MockupArt(source, mockup.IsLive ? new LiveSheet(source, mockup) : null);
        Editor = new MockupEditor(mockup);
        _monitor = Placement.MonitorAt(stage.Monitors, mockup.Source.ScreenBounds.Center);
        View = new MockupView(Editor, Art, _monitor, Copy, close);
        Editor.Circled += OpenNote;
        View.NoteWanted += () =>
        {
            if (View.Note is null) OpenNote();
        };
        View.NoteClosed += CloseNote;
        View.ShowFlaws(flaws ?? []);
        if (mockup.IsLive) View.Tell(Words.Get("LiveHint"));
        _surface = stage.Create(View, SurfaceLayer.Board);
        _surface.PutAway += close;
        _stage.DisplayChanged += Place;
    }

    public MockupEditor Editor { get; }
    public MockupView View { get; }
    public MockupArt Art { get; }
    /// <summary>A revision was sent and Fuse has not answered yet.</summary>
    public bool IsWaiting => View.Note?.IsWaiting == true;

    public void Show()
    {
        Place();
        _surface.Activate();
        View.Focus();
    }

    private void Place()
    {
        _monitor = Placement.MonitorAt(_stage.Monitors, _monitor.Bounds.Center);
        View.Place(_monitor);
        _surface.Show(_monitor.Bounds);
    }

    /// <summary>What the user sees at rest, the size of the source picture.</summary>
    public BitmapSource Picture() => Art.Picture(Editor.State, Editor.InDrawingOrder, Editor.Homes);

    /// <summary>
    /// The picture that is copied. On a live page it carries the user's circles, their notes and the list of changes too, because many
    /// chats keep only the picture of a copy and drop the words that came with it.
    /// </summary>
    public BitmapSource CopiedPicture()
        => Editor.State.IsLive ? NoteSheet.Draw(Picture(), Editor.State.Notes, [.. AiBrief.Pending(_rebuild, Editor.State, Left).Select(AiBrief.Left), .. AiBrief.LiveChanges(_rebuild, Editor.State)], Left.Length + 1) : Picture();

    /// <summary>The review's flaws, or what an earlier check found still not right, without the user's own notes.</summary>
    private PinState[] Left => [.. View.Pins.Where(p => p.Note is null).Select(p => new PinState(p.Number, p.Flaw, p.IsDone))];

    /// <summary>A live page was copied: as it was, and as the user wants it.</summary>
    public event Action<Mockup, Mockup>? Copied;

    /// <summary>
    /// The picture and a brief for the user's own AI, in one copy: the picture is also saved as a file and the brief names it.
    /// When the file cannot be saved the copy still goes, and the line says why the path is missing.
    /// </summary>
    private void Copy()
    {
        View.FinishRetyping();
        // A note still open goes with the copy, as if it had been sent.
        if (Editor.State.IsLive && View.Note is { IsReady: true } open) Send(open);
        var picture = CopiedPicture();
        string? path = null, saveProblem = null;
        try
        {
            Directory.CreateDirectory(_exportFolder);
            path = Path.Combine(_exportFolder, $"fuse-{DateTime.Now:yyyyMMdd-HHmmss-fff}.png");
            File.WriteAllBytes(path, MockupArt.Encode(picture));
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            (path, saveProblem) = (null, e.Message);
        }
        var brief = Brief(path);
        try
        {
            _copy(picture, brief);
            _copies++;
        }
        catch (ExternalException e)
        {
            // Another program holds the clipboard.
            View.Tell(Words.Get("BriefNotCopied", e.Message));
            return;
        }
        if (Editor.State.IsLive) Copied?.Invoke(_rebuild, Editor.State);
        View.Tell(saveProblem is null ? Words.Get(Editor.State.IsLive ? "LiveCopied" : "BriefCopied") : Words.Get("BriefCopiedNoFile", saveProblem));
    }

    /// <summary>The brief as it would be copied now, without saving or copying anything.</summary>
    internal string Brief(string? picturePath = null)
    {
        return Editor.State.IsLive ? AiBrief.WriteLive(_rebuild, Editor.State, Left, picturePath) : AiBrief.Write(_rebuild, Editor.State, Left, picturePath);
    }

    // ---- Telling Fuse

    private void OpenNote()
    {
        View.FinishRetyping();
        if (View.Note is { IsWaiting: true } waiting)
        {
            // Fuse's answer still has to land here.
            Editor.Circle(waiting.Loop);
            return;
        }
        // What was written about the circle before stays there. Fuse can do only one at a time, so elsewhere the words go along to the new one.
        if (View.Note is { IsReady: true } written)
        {
            if (Editor.State.IsLive) Keep(written);
            else
            {
                Open(written);
                return;
            }
        }
        var note = new NoteBox(_pasting, _stage.MotionEnabled, Editor.State.IsLive ? Words.Get("LiveNote") : null);
        note.Sent += () => Send(note);
        note.Closed += CloseNote;
        Open(note);
    }

    private void Open(NoteBox note)
    {
        note.IsAbout(Editor);
        View.OpenNote(note);
        note.Box.Focus();
    }

    private void CloseNote()
    {
        // While Fuse works the note stays, so its answer has somewhere to land.
        if (View.Note is { IsWaiting: true }) return;
        View.CloseNote();
        Editor.ForgetLoop();
        View.Focus();
    }

    private void Send(NoteBox note)
    {
        View.FinishRetyping();
        if (Editor.State.IsLive)
        {
            Keep(note);
            CloseNote();
            return;
        }
        var revision = new MockupRevision(Editor.State, MockupArt.Encode(Picture()), note.Note, note.Area, Editor.FocusIds(note.Loop), [.. note.References]);
        note.Wait();
        _notes++;
        View.Tell(null);
        _revise(revision);
    }

    /// <summary>On a live page there is nothing to wait for: the note goes with the copy.</summary>
    private void Keep(NoteBox note)
    {
        _notes++;
        Editor.AddNote(new(note.Note, note.Area, [.. note.References]) { Loop = note.Loop });
    }

    /// <summary>Fuse's version, as one step the user can undo, with a line saying what it did.</summary>
    public void Update(MockupChange change)
    {
        MockupArt.Check(change.Result);
        if (change.Result.Source.Width != Editor.Width || change.Result.Source.Height != Editor.Height)
            throw new ArgumentException($"Fuse's mockup is {change.Result.Source.Width} x {change.Result.Source.Height} pixels but the one on screen is {Editor.Width} x {Editor.Height}.", nameof(change));
        View.EndCord(CordEnd.Pop, _stage.MotionEnabled);
        View.CloseNote();
        Editor.ForgetLoop();
        Editor.Replace(change.Result);
        _rebuild = change.Result;
        View.Tell(string.IsNullOrWhiteSpace(change.Summary) ? null : change.Summary.Trim());
        if (_stage.MotionEnabled && change.Result.Elements.Any(e => e.Motion != MockupMotion.None)) View.Play();
        View.Focus();
    }

    /// <summary>Fuse could not do it: the note keeps its words, with the reason above them.</summary>
    public void Fail(string userMessage)
    {
        View.EndCord(CordEnd.Fizzle, _stage.MotionEnabled);
        if (View.Note is { IsWaiting: true } note) note.Fail(userMessage);
        else View.Tell(userMessage);
    }

    /// <summary>How this editor was used, as counts only: the user's own actions, and the pins ticked done as they are now.</summary>
    public MockupSession Session() => new(Editor.Moves, Editor.Resizes, Editor.Retypes, Editor.MotionsSet, _notes, View.Pins.Count(p => p.IsDone), _copies, _open.Elapsed);

    public void Dispose()
    {
        _stage.DisplayChanged -= Place;
        _surface.Hide();
        _surface.Dispose();
    }
}
