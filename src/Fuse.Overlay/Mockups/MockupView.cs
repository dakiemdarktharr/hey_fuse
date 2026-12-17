using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Mockups;

/// <summary>
/// The editor over the whole monitor: the mockup fitted to the screen on a plain desk, its elements to move, resize and retype,
/// a loop to point Fuse at a spot, and in a corner only the copy button and the close button.
/// </summary>
internal sealed class MockupView : Canvas
{
    private const double Gap = 56, StripRoom = 76;
    private static readonly Brush Desk = Ink.Solid(Color.FromRgb(0xDE, 0xDF, 0xD8));
    private static readonly MockupMotion[] Motions = Enum.GetValues<MockupMotion>();

    private readonly MockupEditor _editor;
    private readonly MockupArt _art;
    private readonly Layers _layers = new();
    private readonly MatrixTransform _toUnits = new();
    private readonly PaperButton _motion;
    private readonly TextBlock _tell = new() { TextWrapping = TextWrapping.Wrap, FontSize = 13, MaxWidth = 420, VerticalAlignment = VerticalAlignment.Center, Margin = new(4, 0, 14, 0) };
    private readonly Border _strip;
    /// <summary>Spans the top of the view, so the strip stays at the right edge however long its line gets.</summary>
    private readonly Grid _stripHolder;
    private readonly DispatcherTimer _player = new(DispatcherPriority.Render) { Interval = TimeSpan.FromMilliseconds(16) };
    private readonly Stopwatch _playClock = new();
    private MonitorArea _monitor;
    private double _scale = 1;
    private (TextBox Box, string Id)? _retyping;
    private readonly List<FlawPin> _pins = [];
    private readonly PinNote _pinNote;
    /// <summary>Clicked open, so it stays when the pointer leaves.</summary>
    private bool _isPinNoteHeld;

    public MockupView(MockupEditor editor, MockupArt art, MonitorArea monitor, Action copy, Action close)
    {
        (_editor, _art, _monitor) = (editor, art, monitor);
        Background = Desk;
        Focusable = true;
        FocusVisualStyle = null;
        Resources = Paper.NewTheme();
        System.Windows.Documents.TextElement.SetFontFamily(this, Ink.Body);
        System.Windows.Documents.TextElement.SetForeground(this, Ink.Iron);
        System.Windows.Automation.AutomationProperties.SetName(this, Words.Get("Mockup"));
        _layers.Root.Transform = _toUnits;
        Children.Add(_layers);

        var copyButton = new PaperButton(ButtonLook.Quiet, Words.Get("CopyPicture"), copy) { VerticalAlignment = VerticalAlignment.Center }.Id("CopyPicture");
        var closeButton = new PaperButton(ButtonLook.Close, Words.Get("Close"), close) { VerticalAlignment = VerticalAlignment.Center, Margin = new(12, 0, 0, 0) }.Id("Close");
        _tell.Visibility = Visibility.Collapsed;
        _tell.Id("MockupTell");
        _strip = new Border
        {
            Background = Ink.Paper, BorderBrush = Ink.Iron, BorderThickness = new(2), CornerRadius = new(6, 10, 4, 12), Padding = new(14, 4, 8, 4),
            Child = Paper.Row(0, _tell, copyButton, closeButton),
        };
        _strip.MouseLeftButtonDown += (_, e) => e.Handled = true;
        _strip.HorizontalAlignment = HorizontalAlignment.Right;
        _stripHolder = new Grid { Children = { _strip } };
        SetTop(_stripHolder, 16);
        Children.Add(_stripHolder);

        _motion = new PaperButton(ButtonLook.Chip, "", NextMotion) { Visibility = Visibility.Collapsed }.Id("Motion");
        Children.Add(_motion);
        _pinNote = new PinNote(done =>
        {
            if (_pinNote!.Pin is { } pin) pin.IsDone = done;
        });

        _player.Tick += (_, _) =>
        {
            if (_playClock.Elapsed > PlayLength) StopPlaying();
            Draw();
        };
        _editor.Changed += Draw;
        Place(monitor);
    }

    internal MockupEditor Editor => _editor;
    /// <summary>Image pixels to units on this view.</summary>
    internal Matrix ToUnits => _toUnits.Matrix;
    internal NoteBox? Note { get; private set; }
    internal TextBox? Retyping => _retyping?.Box;
    internal string? Told => _tell.Visibility == Visibility.Visible ? _tell.Text : null;
    internal bool IsPlaying => _player.IsEnabled;
    private string? _playOnly;
    private TimeSpan PlayLength => MockupArt.MotionLength + MockupArt.MotionStagger * (_playOnly is null ? _editor.State.Elements.Count : 1);

    /// <summary>Fits the mockup into the monitor below the strip, never larger than two physical pixels per image pixel.</summary>
    public void Place(MonitorArea monitor)
    {
        _monitor = monitor;
        double width = monitor.Bounds.Width / monitor.Scale, height = monitor.Bounds.Height / monitor.Scale;
        _scale = Math.Min(Math.Min((width - Gap * 2) / _editor.Width, (height - StripRoom - Gap) / _editor.Height), 2 / monitor.Scale);
        _scale = Math.Max(_scale, .05);
        _editor.Unit = 1 / _scale;
        double x = (width - _editor.Width * _scale) / 2, y = StripRoom + (height - StripRoom - Gap - _editor.Height * _scale) / 2;
        _toUnits.Matrix = new(_scale, 0, 0, _scale, x, y);
        Width = width;
        Height = height;
        _stripHolder.Width = Math.Max(0, width - 18);
        PlacePins();
        Draw();
    }

    internal PixelPoint ToImage(Point units)
    {
        var inverse = _toUnits.Matrix;
        inverse.Invert();
        var p = inverse.Transform(units);
        return new((int)Math.Floor(p.X), (int)Math.Floor(p.Y));
    }

    private Rect ToView(PixelRect r) => Rect.Transform(new Rect(r.X, r.Y, r.Width, r.Height), _toUnits.Matrix);

    // ---- Drawing

    private void Draw()
    {
        var state = _editor.State;
        using (var dc = _layers.Sheet.RenderOpen())
        {
            // A soft cast under the page, then the page.
            var page = new Rect(0, 0, _editor.Width, _editor.Height);
            var u = _editor.Unit;
            dc.DrawRectangle(Ink.SoftCast, null, Rect.Offset(page, 4 * u, 6 * u));
            dc.PushClip(new RectangleGeometry(page));
            _art.Draw(dc, state, _editor.InDrawingOrder, _editor.Homes, IsPlaying ? _playClock.Elapsed : null, _playOnly, _retyping?.Id);
            dc.Pop();
        }
        using (var dc = _layers.Over.RenderOpen())
        {
            var u = _editor.Unit;
            if (_editor.Hover is { } hover && hover != _editor.Selected && _editor.Find(hover) is { } h) Frame(dc, h.Bounds, u, dashed: false);
            if (_editor.Find(_editor.Selected) is { } s && _retyping is null)
            {
                Frame(dc, s.Bounds, u, dashed: true);
                foreach (var (_, at) in MockupEditor.Handles(s.Bounds))
                    dc.DrawRectangle(Ink.Paper, Ink.Pen(Ink.Iron, 1.6 * u), new Rect(at.X - 4 * u, at.Y - 4 * u, 8 * u, 8 * u));
            }
            foreach (var guide in _editor.Guides)
            {
                var pen = Ink.Pen(Ink.Orange, 1.2 * u, PenLineCap.Flat, new DashStyle([4, 3], 0));
                if (guide.IsVertical) dc.DrawLine(pen, new(guide.At, 0), new(guide.At, _editor.Height));
                else dc.DrawLine(pen, new(0, guide.At), new(_editor.Width, guide.At));
            }
            if (_pinNote.Pin is { } open)
            {
                // Where the review found it, in the review's own words beside it.
                var b = open.Flaw.Bounds;
                dc.DrawRectangle(null, Ink.Pen(Ink.Iron, 2.5 * u, PenLineCap.Flat, new DashStyle([3, 2], 0)), new Rect(b.X, b.Y, b.Width, b.Height));
            }
            if (_editor.Loop is { Count: > 1 } loop)
            {
                var line = new StreamGeometry();
                using (var g = line.Open())
                {
                    g.BeginFigure(new(loop[0].X, loop[0].Y), false, Note is not null);
                    g.PolyLineTo([.. loop.Skip(1).Select(p => new Point(p.X, p.Y))], true, true);
                }
                line.Freeze();
                dc.DrawGeometry(null, Ink.Pen(Ink.Iron, 5 * u), line);
                dc.DrawGeometry(null, Ink.Pen(Ink.Orange, 3 * u), line);
            }
        }
        Cursor = _editor.Hover is not null ? Cursors.SizeAll : Cursors.Cross;
        PlaceMotion();
    }

    private static void Frame(DrawingContext dc, PixelRect bounds, double u, bool dashed)
    {
        var place = new Rect(bounds.X, bounds.Y, bounds.Width, bounds.Height);
        place.Inflate(2 * u, 2 * u);
        dc.DrawRectangle(null, Ink.Pen(Ink.Iron, (dashed ? 4 : 3) * u), place);
        dc.DrawRectangle(null, Ink.Pen(Ink.Orange, (dashed ? 2 : 1.2) * u, PenLineCap.Flat, dashed ? new DashStyle([3, 2], 0) : null), place);
    }

    // ---- Motion

    /// <summary>Under the selected element: its motion's name. A click gives it the next one and plays it.</summary>
    private void PlaceMotion()
    {
        if (_editor.Find(_editor.Selected) is not { } e || _retyping is not null || _editor.Loop is not null && Note is not null)
        {
            _motion.Visibility = Visibility.Collapsed;
            return;
        }
        _motion.Text = Words.Get("Motion_" + e.Motion);
        _motion.Visibility = Visibility.Visible;
        _motion.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        var place = ToView(e.Bounds);
        var y = place.Bottom + 10 + _motion.DesiredSize.Height <= Height - 8 ? place.Bottom + 10 : Math.Max(StripRoom, place.Top - 10 - _motion.DesiredSize.Height);
        SetLeft(_motion, Math.Clamp(place.Left, 8, Math.Max(8, Width - _motion.DesiredSize.Width - 8)));
        SetTop(_motion, y);
    }

    private void NextMotion()
    {
        if (_editor.Selected is not { } id || _editor.Find(id) is not { } e) return;
        var next = Motions[(Array.IndexOf(Motions, e.Motion) + 1) % Motions.Length];
        _editor.SetMotion(id, next);
        if (next != MockupMotion.None) Play(id);
    }

    /// <summary>Plays the entrances: of one element, or of the whole page in drawing order.</summary>
    public void Play(string? only = null)
    {
        _playOnly = only;
        _playClock.Restart();
        _player.Start();
        Draw();
    }

    private void StopPlaying()
    {
        _player.Stop();
        _playOnly = null;
    }

    // ---- Pins

    internal IReadOnlyList<FlawPin> Pins => _pins;
    internal PinNote PinNote => _pinNote;

    /// <summary>The review's flaws, numbered as they were there. They stay where they were found, whatever moves over them.</summary>
    public void ShowFlaws(IReadOnlyList<DesignFlaw> flaws)
    {
        foreach (var old in _pins) Children.Remove(old);
        _pins.Clear();
        ClosePinNote();
        foreach (var (index, flaw) in flaws.Index())
        {
            var pin = new FlawPin(index + 1, flaw);
            pin.MouseEnter += (_, _) =>
            {
                if (!_isPinNoteHeld) OpenPinNote(pin);
            };
            pin.MouseLeave += (_, _) =>
            {
                if (!_isPinNoteHeld && _pinNote.Pin == pin) ClosePinNote();
            };
            pin.Click += (_, _) =>
            {
                if (_isPinNoteHeld && _pinNote.Pin == pin) ClosePinNote();
                else
                {
                    OpenPinNote(pin);
                    _isPinNoteHeld = true;
                }
            };
            _pins.Add(pin);
            Children.Add(pin);
        }
        // The note goes over the pins.
        Children.Remove(_pinNote);
        Children.Add(_pinNote);
        PlacePins();
    }

    /// <summary>Each pin at the top left corner of its flaw, half outside it so it covers little of it, and always on the view.</summary>
    private void PlacePins()
    {
        foreach (var pin in _pins)
        {
            var place = ToView(pin.Flaw.Bounds);
            SetLeft(pin, Math.Clamp(place.Left - FlawPin.Size / 2, 0, Math.Max(0, Width - FlawPin.Size)));
            SetTop(pin, Math.Clamp(place.Top - FlawPin.Size / 2, 0, Math.Max(0, Height - FlawPin.Size)));
        }
        if (_pinNote.Pin is { } open) PlacePinNote(open);
    }

    private void OpenPinNote(FlawPin pin)
    {
        _isPinNoteHeld = false;
        _pinNote.Show(pin);
        PlacePinNote(pin);
        Draw();
    }

    /// <summary>Beside the flaw, never over it: right of it, else left of it, else under it.</summary>
    private void PlacePinNote(FlawPin pin)
    {
        _pinNote.Measure(new Size(PinNote.NoteWidth, double.PositiveInfinity));
        var size = _pinNote.DesiredSize;
        var area = ToView(pin.Flaw.Bounds);
        double x, y = area.Top;
        if (area.Right + 12 + size.Width <= Width - 8) x = area.Right + 12;
        else if (area.Left - 12 - size.Width >= 8) x = area.Left - 12 - size.Width;
        else (x, y) = (area.Left, area.Bottom + 12);
        SetLeft(_pinNote, Math.Clamp(x, 8, Math.Max(8, Width - size.Width - 8)));
        SetTop(_pinNote, Math.Clamp(y, 8, Math.Max(8, Height - size.Height - 8)));
    }

    private void ClosePinNote()
    {
        _isPinNoteHeld = false;
        if (_pinNote.Pin is null) return;
        _pinNote.Hide();
        Draw();
    }

    // ---- Telling

    public void Tell(string? message)
    {
        _tell.Text = message ?? "";
        _tell.Visibility = message is null ? Visibility.Collapsed : Visibility.Visible;
    }

    // ---- Pointer

    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e)
    {
        base.OnMouseLeftButtonDown(e);
        if (e.Handled) return;
        e.Handled = true;
        FinishRetyping();
        ClosePinNote();
        Focus();
        var at = ToImage(e.GetPosition(this));
        if (e.ClickCount == 2 && _editor.Hit(at) is { } id && _editor.Find(id) is { Text: not null } element && element.Kind is not (MockupKind.Image or MockupKind.Icon or MockupKind.Line))
        {
            StartRetyping(element);
            return;
        }
        CaptureMouse();
        _editor.Press(at, loop: HeldKeys.Alt);
    }

    /// <summary>The right button always draws a loop, even starting on an element.</summary>
    protected override void OnMouseRightButtonDown(MouseButtonEventArgs e)
    {
        base.OnMouseRightButtonDown(e);
        if (e.Handled) return;
        e.Handled = true;
        FinishRetyping();
        Focus();
        CaptureMouse();
        _editor.Press(ToImage(e.GetPosition(this)), loop: true);
    }

    protected override void OnMouseRightButtonUp(MouseButtonEventArgs e)
    {
        base.OnMouseRightButtonUp(e);
        if (!IsMouseCaptured) return;
        e.Handled = true;
        _editor.Release();
        ReleaseMouseCapture();
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        base.OnMouseMove(e);
        var at = ToImage(e.GetPosition(this));
        if (IsMouseCaptured) _editor.Drag(at);
        else _editor.Point(at);
    }

    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
    {
        base.OnMouseLeftButtonUp(e);
        if (!IsMouseCaptured) return;
        _editor.Release();
        ReleaseMouseCapture();
    }

    protected override void OnLostMouseCapture(MouseEventArgs e)
    {
        base.OnLostMouseCapture(e);
        // Taken away in the middle of a drag: what is done so far counts.
        _editor.Release();
    }

    // ---- The note

    /// <summary>Beside the loop, on whichever side has room; with no loop, at the top left of the page.</summary>
    public NoteBox OpenNote(NoteBox note)
    {
        CloseNote();
        Note = note;
        Children.Add(note);
        note.Measure(new Size(NoteBox.BoxWidth, double.PositiveInfinity));
        var page = ToView(new(0, 0, _editor.Width, _editor.Height));
        var area = _editor.Focus is { } focus ? ToView(focus) : new Rect(page.Left, page.Top, 0, 0);
        var size = note.DesiredSize;
        var x = area.Right + 16 + size.Width <= Width - 8 ? area.Right + 16 : area.Left - 16 - size.Width >= 8 ? area.Left - 16 - size.Width : Math.Clamp(area.Left, 8, Math.Max(8, Width - size.Width - 8));
        var y = Math.Clamp(area.Top, StripRoom, Math.Max(StripRoom, Height - size.Height - 8));
        SetLeft(note, x);
        SetTop(note, y);
        Draw();
        return note;
    }

    public void CloseNote()
    {
        if (Note is not { } note) return;
        Note = null;
        Children.Remove(note);
        Draw();
    }

    /// <summary>The last moment of the wait, laid over where the cord was.</summary>
    public void EndCord(CordEnd end, bool motion)
    {
        if (!motion || Note?.Cord is not { } cord || !cord.IsDescendantOf(this)) return;
        var bomb = cord.TransformToAncestor(this).Transform(FuseCord.BombCenter);
        var ending = new CordEnding(end, cord.Burnt());
        SetLeft(ending, bomb.X - CordEnding.Bomb.X);
        SetTop(ending, bomb.Y - CordEnding.Bomb.Y);
        Children.Add(ending);
        Ending = ending;
        ending.Ended += () =>
        {
            if (Ending == ending) Ending = null;
        };
    }

    internal CordEnding? Ending { get; private set; }

    // ---- Retyping

    internal void StartRetyping(MockupElement element)
    {
        FinishRetyping();
        var place = ToView(element.Bounds);
        var size = (element.FontSize > 0 ? element.FontSize : Math.Max(10, element.Bounds.Height * .5)) * _scale;
        var box = new TextBox
        {
            Text = element.Text ?? "", AcceptsReturn = element.Kind == MockupKind.Text, TextWrapping = TextWrapping.Wrap,
            Width = Math.Max(place.Width, 60), MinHeight = place.Height, FontSize = Math.Max(9, size),
            FontWeight = element.Bold || element.Kind is MockupKind.Title or MockupKind.Button ? FontWeights.Bold : FontWeights.Normal,
            Background = Ink.Paper, BorderBrush = Ink.Orange, BorderThickness = new(2), Padding = new(2),
        }.Id("MockupRetype");
        box.PreviewKeyDown += (_, e) =>
        {
            if (e.Key == Key.Enter && !(box.AcceptsReturn && HeldKeys.Shift)) FinishRetyping();
            else if (e.Key == Key.Escape) StopRetyping();
            else return;
            e.Handled = true;
            Focus();
        };
        SetLeft(box, place.Left - 4);
        SetTop(box, place.Top - 4);
        Children.Add(box);
        _retyping = (box, element.Id);
        Draw();
        box.Focus();
        box.SelectAll();
    }

    /// <summary>Keeps what was typed.</summary>
    public void FinishRetyping()
    {
        if (_retyping is not { } r) return;
        StopRetyping();
        _editor.Retype(r.Id, r.Box.Text);
    }

    private void StopRetyping()
    {
        if (_retyping is not { } r) return;
        _retyping = null;
        Children.Remove(r.Box);
        Draw();
    }

    // ---- Keys

    protected override void OnPreviewKeyDown(KeyEventArgs e)
    {
        base.OnPreviewKeyDown(e);
        // Typing in the note or over an element is not a key on the page.
        if (e.Handled || _retyping is not null || e.OriginalSource is TextBox) return;
        e.Handled = OnKey(e.Key, HeldKeys.Now);
    }

    /// <summary>Keys on the page: undo and redo, arrows to nudge, Space to play, Enter for a note about the whole page, Esc to put things down.</summary>
    internal bool OnKey(Key key, ModifierKeys modifiers)
    {
        var step = modifiers.HasFlag(ModifierKeys.Shift) ? 10 : 1;
        switch (key)
        {
            case Key.Z when modifiers == ModifierKeys.Control:
                _editor.Undo();
                return true;
            case Key.Y when modifiers == ModifierKeys.Control:
            case Key.Z when modifiers == (ModifierKeys.Control | ModifierKeys.Shift):
                _editor.Redo();
                return true;
            case Key.Left or Key.Right or Key.Up or Key.Down when _editor.Selected is not null:
                var (dx, dy) = key switch { Key.Left => (-step, 0), Key.Right => (step, 0), Key.Up => (0, -step), _ => (0, step) };
                _editor.Nudge(dx, dy);
                return true;
            case Key.Space:
                Play();
                return true;
            case Key.Enter:
                NoteWanted?.Invoke();
                return true;
            case Key.Escape when _pinNote.Pin is not null:
                ClosePinNote();
                return true;
            case Key.Escape when Note is not null:
                NoteClosed?.Invoke();
                return true;
            case Key.Escape when _editor.Selected is not null:
                _editor.Select(null);
                return true;
            default:
                return false;
        }
    }

    /// <summary>Enter on the page: a note about the whole page.</summary>
    public event Action? NoteWanted;
    public event Action? NoteClosed;

    /// <summary>The page under the elements, and the frames and handles over them, each redrawn on its own.</summary>
    private sealed class Layers : FrameworkElement
    {
        public readonly ContainerVisual Root = new();
        public readonly DrawingVisual Sheet = new(), Over = new();

        public Layers()
        {
            Root.Children.Add(Sheet);
            Root.Children.Add(Over);
            RenderOptions.SetBitmapScalingMode(Root, BitmapScalingMode.HighQuality);
            AddVisualChild(Root);
            IsHitTestVisible = false;
        }

        protected override int VisualChildrenCount => 1;
        protected override Visual GetVisualChild(int index) => Root;
    }
}
