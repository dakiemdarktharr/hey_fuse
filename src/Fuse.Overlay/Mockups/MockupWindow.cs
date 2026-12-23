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
        Editor.Circled += () => OpenNote();
        View.NoteWanted += () =>
        {
            if (View.Note is null) OpenNote();
        };
        View.NoteClosed += CloseNote;
        View.ShowFlaws(flaws ?? []);
        if (mockup.IsLive) View.Tell(Words.Get("LiveHint"));
        _surface = stage.Create(View, SurfaceLayer.Board);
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
    public BitmapSource Picture()
    {
        var page = Art.Picture(Editor.State, Editor.InDrawingOrder, Editor.Homes);
        return Editor.State.Notes.Count == 0 ? page : WithNotes(page, Editor.State.Notes);
    }

    /// <summary>The user's notes as numbers on the picture, each with a line around its spot.</summary>
    private static BitmapSource WithNotes(BitmapSource page, IReadOnlyList<MockupNote> notes)
    {
        var visual = new System.Windows.Media.DrawingVisual();
        using (var dc = visual.RenderOpen())
        {
            dc.DrawImage(page, new(0, 0, page.PixelWidth, page.PixelHeight));
            foreach (var (index, note) in notes.Index())
            {
                if (note.Area is not { } a) continue;
                dc.DrawRectangle(null, Drawing.Ink.Pen(Drawing.Ink.Orange, 3, System.Windows.Media.PenLineCap.Flat, new([3, 2], 0)), new(a.X, a.Y, a.Width, a.Height));
                System.Windows.Point at = new(Math.Clamp(a.X, 14, Math.Max(14, page.PixelWidth - 14)), Math.Clamp(a.Y, 14, Math.Max(14, page.PixelHeight - 14)));
                dc.DrawEllipse(Drawing.Ink.Orange, Drawing.Ink.Pen(Drawing.Ink.Iron, 2), at, 13, 13);
                var number = new System.Windows.Media.FormattedText((index + 1).ToString(System.Globalization.CultureInfo.InvariantCulture), Words.Culture, System.Windows.FlowDirection.LeftToRight, new(Drawing.Ink.Body, System.Windows.FontStyles.Normal, System.Windows.FontWeights.Bold, System.Windows.FontStretches.Normal), 15, Drawing.Ink.Iron, 1);
                dc.DrawText(number, new(at.X - number.Width / 2, at.Y - number.Height / 2));
            }
        }
        var picture = new RenderTargetBitmap(page.PixelWidth, page.PixelHeight, 96, 96, System.Windows.Media.PixelFormats.Pbgra32);
        picture.Render(visual);
        picture.Freeze();
        return picture;
    }

    /// <summary>A live page was copied: as it was, and as the user wants it.</summary>
    public event Action<Mockup, Mockup>? Copied;

    /// <summary>
    /// The picture and a brief for the user's own AI, in one copy: the picture is also saved as a file and the brief names it.
    /// When the file cannot be saved the copy still goes, and the line says why the path is missing.
    /// </summary>
    private void Copy()
    {
        View.FinishRetyping();
        var picture = Picture();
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
        _copies++;
        try
        {
            _copy(picture, brief);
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
        PinState[] flaws = [.. View.Pins.Where(p => p.Note is null).Select(p => new PinState(p.Number, p.Flaw, p.IsDone))];
        return Editor.State.IsLive ? AiBrief.WriteLive(_rebuild, Editor.State, flaws, picturePath) : AiBrief.Write(_rebuild, Editor.State, flaws, picturePath);
    }

    // ---- Telling Fuse

    private NoteBox OpenNote()
    {
        View.FinishRetyping();
        var note = new NoteBox(_pasting, _stage.MotionEnabled, Editor.State.IsLive ? Words.Get("LiveNote") : null);
        note.Sent += () => Send(note);
        note.Closed += CloseNote;
        View.OpenNote(note);
        note.Box.Focus();
        return note;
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
            // Nothing to wait for: the note goes with the copy.
            _notes++;
            Editor.AddNote(new(note.Note, Editor.Focus, [.. note.References]));
            CloseNote();
            return;
        }
        var revision = new MockupRevision(Editor.State, MockupArt.Encode(Picture()), note.Note, Editor.Focus, Editor.FocusIds(), [.. note.References]);
        note.Wait();
        _notes++;
        View.Tell(null);
        _revise(revision);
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
