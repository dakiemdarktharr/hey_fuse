using System.IO;
using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Board;

/// <summary>One open reference board: the frozen picture over the monitor and its panel beside Tia.</summary>
internal sealed class BoardWindow : IDisposable
{
    /// <summary>The generators take no mask, so the hole is shown to them as a color no background has.</summary>
    private const string FillPrompt = "The solid magenta rectangle is a hole in this picture. Paint over it so that the background around it continues naturally through it. "
        + "Put no object, text, border or magenta there. Keep the framing and everything outside the hole exactly as they are.";
    private static readonly Brush HoleColor = Ink.Solid(Color.FromRgb(255, 0, 255));

    private readonly IStage _stage;
    private readonly ScreenContext _context;
    private readonly PixelRect _region;
    private readonly IImageGenerator? _images;
    private readonly Action<ReferenceBoardResult?> _answer;
    private readonly ISurface _surface;
    private readonly PaperButton _use, _undo;
    private readonly Action<string?> _tell;
    private readonly CancellationTokenSource _closed = new();
    private bool _isFilling;

    /// <param name="images">Null hides the button for a generated filling.</param>
    public BoardWindow(IStage stage, ScreenContext context, PixelRect region, IImageGenerator? images, Action<ReferenceBoardResult?> answer)
    {
        (_stage, _context, _region, _images, _answer) = (stage, context, region, images, answer);
        var shot = context.Screenshot;
        var picture = PanelFactory.ReadImage(shot.Png);
        if (picture.PixelWidth != shot.Width || picture.PixelHeight != shot.Height)
            throw new ArgumentException($"The screenshot says {shot.Width} x {shot.Height} but its picture is {picture.PixelWidth} x {picture.PixelHeight}.", nameof(context));
        var monitor = Placement.MonitorAt(stage.Monitors, region.Center);
        Editor = new(new(picture, monitor.Scale * shot.Width / shot.ScreenBounds.Width), ToImage(shot, region), context.Elements.Select(e => new BoardElement(e.Name, ToImage(shot, e.Bounds))));
        View = new(Editor, shot, monitor, images is null ? null : (piece, _) => Fill(piece));
        _surface = stage.Create(View, SurfaceLayer.Board);

        (Panel, _use, _undo, _tell) = PanelFactory.Board(tool =>
        {
            View.FinishWriting();
            Editor.Use(tool);
        }, Use, () =>
        {
            View.FinishWriting();
            Editor.Undo();
        }, Escape, () => answer(null), Eyes);
        Eyes.Changed += View.ShowFreshView;
        View.FreshViewEnded += () => Eyes.View = FreshView.Normal;
        Editor.Changed += () => _undo.Visibility = Editor.CanUndo ? Visibility.Visible : Visibility.Hidden;
        Panel.PreviewKeyDown += (_, e) => e.Handled = e.Handled || View.OnSharedKey(e.Key, HeldKeys.Now);
        View.KeyDown += (_, e) =>
        {
            if (e.Key != Key.Escape) return;
            e.Handled = true;
            Escape();
        };
        stage.DisplayChanged += Place;
    }

    public FreshEyesButton Eyes { get; } = new FreshEyesButton().Id("FreshEyes");
    public BoardEditor Editor { get; }
    public BoardView View { get; }
    public PanelView Panel { get; }

    private MonitorArea Monitor => Placement.MonitorAt(_stage.Monitors, _region.Center);

    public void Show()
    {
        Place();
        // Opened by the user's own loop, and Delete, Ctrl+Z and the arrows should work at once.
        _surface.Activate();
        View.Focus();
    }

    private void Place()
    {
        var monitor = Monitor;
        View.Place(monitor);
        _surface.Show(monitor.Bounds);
    }

    /// <summary>Off the region if she and the panel fit beside it, otherwise in the corner, where they hide the least.</summary>
    public PixelPoint TiaPlace(PixelPoint now)
    {
        var monitor = Monitor;
        var at = Placement.BesideRegion(_region, new Size(290, 240), now, monitor);
        return Placement.Overlap(Placement.TiaBody(at, monitor), _region) ? Placement.KeepTia(new(monitor.Work.X + monitor.Work.Width, monitor.Work.Y + monitor.Work.Height), monitor) : at;
    }

    /// <summary>Esc never throws work away; only the close button does.</summary>
    /// <summary>The board as the user left it last time, with a line saying so.</summary>
    public void Restore(BoardState state)
    {
        Editor.Restore(state);
        _tell(Words.Get("BoardBack"));
    }

    private void Escape()
    {
        if (!Editor.CanUndo) _answer(null);
    }

    private async void Use()
    {
        View.FinishWriting();
        _use.IsEnabled = false;
        _tell(null);
        try
        {
            var shot = _context.Screenshot;
            var changes = Editor.Describe();
            if (changes.Count > 0)
            {
                var picture = Editor.Art.Flatten(Editor.State);
                // Packing a 4K picture takes a moment; the board stays smooth meanwhile.
                shot = shot with { Png = await Task.Run(() => Encode(picture)) };
            }
            _answer(new(shot, changes));
        }
        catch (Exception e)
        {
            // A large picture can fail in many ways, most of them for want of memory. The work is kept, and Use can be pressed again.
            _use.IsEnabled = true;
            _tell(Words.Get("BoardUseFailed", e.Message));
        }
    }

    /// <summary>Tests make it fail.</summary>
    internal Func<BitmapSource, byte[]> Encode { get; set; } = BoardArt.Encode;

    // ---- Generated filling

    private async void Fill(int piece)
    {
        if (_isFilling || Editor.Hole is not { } hole || hole.Piece != piece) return;
        _isFilling = true;
        _tell(null);
        View.ShowFilling(true);
        try
        {
            var fill = await GenerateAsync(hole.Layer, hole.Home);
            if (!_closed.IsCancellationRequested) Editor.Fill(piece, fill);
        }
        catch (OperationCanceledException) when (_closed.IsCancellationRequested)
        {
            // The board was closed.
        }
        catch (Exception e)
        {
            // Every generator fails with a sentence for the user.
            _tell(Words.Get("BoardFillFailed", e.Message));
        }
        finally
        {
            _isFilling = false;
            View.ShowFilling(false);
        }
    }

    private async Task<BitmapSource> GenerateAsync(Piece? layer, PixelRect hole)
    {
        const int longest = 1536, shortest = 1024;
        var art = Editor.Art;
        var isPortrait = HoleFill.IsPortrait(hole);
        var frame = HoleFill.Frame(hole, art.Width, art.Height);
        // Only this layer, so nothing lying over the hole ends up in the background.
        var seen = art.Crop(Editor.State, layer, frame, isPortrait ? new(shortest, longest) : new(longest, shortest), dc => dc.DrawRectangle(HoleColor, null, BoardArt.ToRect(hole)));
        var png = await Task.Run(() => BoardArt.Encode(seen), _closed.Token);
        var image = await _images!.GenerateAsync(new(FillPrompt, ImageTier.Draft, [png], null, isPortrait), _closed.Token);
        try
        {
            return BoardArt.CutFilling(PanelFactory.ReadImage(image.Png), frame, hole);
        }
        catch (Exception e) when (e is NotSupportedException or FileFormatException or ArgumentException or OverflowException or System.Runtime.InteropServices.COMException)
        {
            throw new InvalidDataException(Words.Get("BoardFillBroken"), e);
        }
    }

    private static PixelRect ToImage(Screenshot shot, PixelRect screen)
    {
        double sx = (double)shot.Width / shot.ScreenBounds.Width, sy = (double)shot.Height / shot.ScreenBounds.Height;
        int left = (int)Math.Round((screen.X - shot.ScreenBounds.X) * sx), top = (int)Math.Round((screen.Y - shot.ScreenBounds.Y) * sy);
        return new(left, top, (int)Math.Round((screen.X + screen.Width - shot.ScreenBounds.X) * sx) - left, (int)Math.Round((screen.Y + screen.Height - shot.ScreenBounds.Y) * sy) - top);
    }

    public void Dispose()
    {
        _closed.Cancel();
        _stage.DisplayChanged -= Place;
        _surface.Hide();
        _surface.Dispose();
    }
}
