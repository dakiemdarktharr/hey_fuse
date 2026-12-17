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
    private readonly Action<BitmapSource> _copy;
    private MonitorArea _monitor;

    /// <param name="revise">Called with what Fuse should change; Fuse answers with <see cref="Update"/> or <see cref="Fail"/>.</param>
    /// <param name="copy">Puts the picture of the mockup on the clipboard.</param>
    /// <exception cref="ArgumentException">The mockup cannot be drawn: a colour that is not one, or a source picture that is not the size it says.</exception>
    /// <param name="flaws">A review's flaws to pin on the page, in the same image pixels as the mockup's source.</param>
    public MockupWindow(IStage stage, Mockup mockup, Pasting pasting, Action<MockupRevision> revise, Action<BitmapSource> copy, Action close, IReadOnlyList<DesignFlaw>? flaws = null)
    {
        MockupArt.Check(mockup);
        var source = PanelFactory.ReadImage(mockup.Source.Png);
        if (source.PixelWidth != mockup.Source.Width || source.PixelHeight != mockup.Source.Height)
            throw new ArgumentException($"The mockup's source picture is {source.PixelWidth} x {source.PixelHeight} pixels but says it is {mockup.Source.Width} x {mockup.Source.Height}.", nameof(mockup));
        (_stage, _pasting, _revise, _copy) = (stage, pasting, revise, copy);
        Art = new MockupArt(source);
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
    public BitmapSource Picture() => Art.Picture(Editor.State, Editor.InDrawingOrder, Editor.Homes);

    private void Copy()
    {
        View.FinishRetyping();
        _copy(Picture());
        View.Tell(Words.Get("PictureCopied"));
    }

    // ---- Telling Fuse

    private NoteBox OpenNote()
    {
        View.FinishRetyping();
        var note = new NoteBox(_pasting, _stage.MotionEnabled);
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
        var revision = new MockupRevision(Editor.State, MockupArt.Encode(Picture()), note.Note, Editor.Focus, Editor.FocusIds(), [.. note.References],
            Words.Culture.TwoLetterISOLanguageName == "en" ? UiLanguage.English : UiLanguage.Vietnamese);
        note.Wait();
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

    public void Dispose()
    {
        _stage.DisplayChanged -= Place;
        _surface.Hide();
        _surface.Dispose();
    }
}
