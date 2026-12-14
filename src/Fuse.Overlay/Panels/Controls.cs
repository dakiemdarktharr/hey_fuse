using System.Globalization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Threading;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>Main is the one thing to do on a panel. Quiet is everything else that can be pressed.</summary>
internal enum ButtonLook { Main, Quiet, Tab, Close, Menu, Send, Swatch }

/// <summary>A button cut from paper. It draws itself, so it has no template and no system look.</summary>
internal sealed class PaperButton : Button
{
    private static readonly Geometry SendIcon = Geometry.Parse("M12,20V4M5,11l7,-7 7,7");
    private readonly ButtonLook _look;
    private readonly Geometry? _icon;
    private string _text;
    private bool _isSelected;
    private DispatcherTimer? _pause;

    /// <summary>Long enough to notice that what the button acts on is not what it was.</summary>
    public static readonly TimeSpan PauseLength = TimeSpan.FromSeconds(1.5);

    public PaperButton(ButtonLook look, string text, Action click, Geometry? icon = null)
    {
        (_look, _text, _icon) = (look, text, look == ButtonLook.Send ? SendIcon : icon);
        OverridesDefaultStyle = true;
        FocusVisualStyle = null;
        Cursor = Cursors.Hand;
        HorizontalAlignment = HorizontalAlignment.Left;
        AutomationProperties.SetName(this, text);
        Click += (_, _) =>
        {
            if (_pause is not { IsEnabled: true }) click();
        };
        IsEnabledChanged += (_, _) => InvalidateVisual();
        if (look is not (ButtonLook.Close or ButtonLook.Swatch)) Paper.SetSlip(this, look == ButtonLook.Menu ? SlipKind.Tilt : look == ButtonLook.Send ? SlipKind.None : SlipKind.Any);
    }

    public string Text
    {
        get => _text;
        set
        {
            _text = value;
            InvalidateMeasure();
            InvalidateVisual();
        }
    }

    public bool IsSelected
    {
        get => _isSelected;
        set
        {
            _isSelected = value;
            InvalidateVisual();
        }
    }

    /// <summary>
    /// Pale and deaf for a moment, because what it acts on just changed and a press meant for the old must not approve the new.
    /// Not disabled, which would take the keyboard away from it.
    /// </summary>
    public void Pause()
    {
        // A press already under way is for the old one.
        ReleaseMouseCapture();
        Opacity = .4;
        if (_pause is null)
        {
            _pause = new() { Interval = PauseLength };
            _pause.Tick += (_, _) =>
            {
                _pause.Stop();
                Opacity = 1;
            };
        }
        _pause.Stop();
        _pause.Start();
    }

    /// <summary>The menu entry offered first, a little taller.</summary>
    public bool IsFeatured { get; init; }

    private bool IsHot => IsSelected || IsMouseOver;

    private FormattedText Format(Brush brush) => _look switch
    {
        ButtonLook.Menu => Paper.Format(this, _text, 15, brush, FontWeights.Bold),
        ButtonLook.Swatch => Paper.Format(this, _text, 10, brush, FontWeights.Bold, Ink.Code),
        _ => Paper.Format(this, _text, 12, brush, FontWeights.Bold),
    };

    protected override Size MeasureOverride(Size constraint)
    {
        var text = Format(Ink.Iron);
        return _look switch
        {
            ButtonLook.Close => new(26, 26),
            ButtonLook.Send => new(42, 40),
            ButtonLook.Menu => new(Math.Max(204, text.Width + 62), IsFeatured ? 45 : 42),
            ButtonLook.Tab => new(text.Width + 22, 29),
            ButtonLook.Quiet => new(text.Width + 8, 34),
            ButtonLook.Swatch => new(text.Width, 60),
            _ => new(text.Width + 28, 36),
        };
    }

    protected override void OnRender(DrawingContext dc)
    {
        double w = ActualWidth, h = ActualHeight;
        if (w <= 0 || h <= 0) return;
        dc.DrawRectangle(Brushes.Transparent, null, new Rect(0, 0, w, h));
        var ink = Foreground;
        switch (_look)
        {
            case ButtonLook.Menu:
                DrawMenuEntry(dc, w, h);
                break;
            case ButtonLook.Main or ButtonLook.Send:
                DrawMain(dc, w, h);
                break;
            case ButtonLook.Tab:
                if (IsSelected) dc.DrawGeometry(Ink.Orange, Ink.Pen(Ink.Iron, 2), Hand.CutGeometry(PaperShape.Cut, w, h, "tab"));
                Center(dc, Format(IsSelected ? Ink.Iron : ink), w, h);
                if (!IsSelected && IsMouseOver) Underline(dc, 11, w - 11, h / 2 + 11, 2, ink);
                break;
            case ButtonLook.Quiet:
                Center(dc, Format(ink), w, h);
                Underline(dc, 4, w - 4, h / 2 + 11, IsMouseOver ? 4 : 2, IsMouseOver ? Ink.Orange : ink);
                break;
            case ButtonLook.Close:
                if (IsMouseOver) dc.DrawEllipse(Ink.Orange, null, new(13, 13), 13, 13);
                // Two strokes of slightly different length and angle, like two quick cuts.
                Cross(dc, IsMouseOver ? Ink.Iron : ink, 48, 6.5);
                Cross(dc, IsMouseOver ? Ink.Iron : ink, -43, 6);
                break;
            case ButtonLook.Swatch:
                var code = Format(ink);
                dc.DrawText(code, new Point(0, h - code.Height));
                if (IsMouseOver) Underline(dc, 0, code.Width, h, 2, ink);
                break;
        }
        // Only for people using the keyboard; a ring after every click would be noise.
        if (IsKeyboardFocused && _look != ButtonLook.Menu && InputManager.Current.MostRecentInputDevice is KeyboardDevice)
            dc.DrawRoundedRectangle(null, Ink.Pen(ink, 2), new Rect(-4, -4, w + 8, h + 8), 7, 7);
    }

    private void DrawMain(DrawingContext dc, double w, double h)
    {
        var shape = Hand.CutGeometry(PaperShape.Cut, w, h, "main" + _text.Length);
        if (!IsEnabled)
        {
            dc.DrawGeometry(null, Ink.Pen(Ink.Line, 2), shape);
            Center(dc, _look == ButtonLook.Send ? null : Format(Ink.Muted), w, h, Ink.Line);
            return;
        }
        if (!IsPressed)
        {
            dc.PushTransform(new TranslateTransform(2.5, 3.5));
            dc.DrawGeometry(Ink.Iron, null, shape);
            dc.Pop();
        }
        dc.PushTransform(IsPressed ? new TranslateTransform(2, 3) : IsMouseOver ? new TranslateTransform(-1, -1) : Transform.Identity);
        dc.DrawGeometry(Ink.Orange, Ink.Pen(Ink.Iron, 2), shape);
        Center(dc, _look == ButtonLook.Send ? null : Format(Ink.Iron), w, h, Ink.Iron);
        dc.Pop();
    }

    private void DrawMenuEntry(DrawingContext dc, double w, double h)
    {
        var shape = Hand.CutGeometry(PaperShape.Cut, w, h, "menu" + _text.Length);
        if (IsPressed) dc.PushTransform(new ScaleTransform(.98, .98, w / 2, h / 2));
        if (IsHot)
        {
            // Orange meets iron with no line between them, so the two smear.
            Smudge.Small.Draw(dc, $"menu {_text.Length} {w:0.#} {h:0.#}", new Rect(0, -2, w + 3, h + 6), VisualTreeHelper.GetDpi(this).DpiScaleX, d =>
            {
                d.PushTransform(new TranslateTransform(2.5, 3.5));
                d.DrawGeometry(Ink.Iron, null, shape);
                d.Pop();
                d.DrawGeometry(Ink.Orange, null, shape);
            });
        }
        else
        {
            dc.PushTransform(new TranslateTransform(2.5, 3.5));
            dc.DrawGeometry(Ink.SoftCast, null, shape);
            dc.Pop();
            dc.DrawGeometry(Ink.Iron, null, shape);
        }
        var ink = IsHot ? Ink.Iron : Ink.Paper;
        dc.PushTransform(new MatrixTransform(.75, 0, 0, .75, 15, h / 2 - 9));
        dc.DrawGeometry(null, Ink.Pen(ink, 2.2), _icon);
        dc.Pop();
        var text = Format(ink);
        dc.DrawText(text, new Point(44, (h - text.Height) / 2));
        if (IsPressed) dc.Pop();
    }

    private void Center(DrawingContext dc, FormattedText? text, double w, double h, Brush? icon = null)
    {
        if (text is not null)
        {
            dc.DrawText(text, new Point((w - text.Width) / 2, (h - text.Height) / 2));
            return;
        }
        dc.PushTransform(new MatrixTransform(.71, 0, 0, .71, w / 2 - 8.5, h / 2 - 8.5));
        dc.DrawGeometry(null, Ink.Pen(icon!, 2.6), _icon);
        dc.Pop();
    }

    private static void Underline(DrawingContext dc, double from, double to, double y, double width, Brush ink) =>
        dc.DrawLine(Ink.Pen(ink, width, PenLineCap.Flat), new Point(from, y), new Point(to, y));

    private static void Cross(DrawingContext dc, Brush ink, double angle, double reach)
    {
        dc.PushTransform(new RotateTransform(angle, 13, 13));
        dc.DrawLine(Ink.Pen(ink, 2.4), new Point(13 - reach, 13), new Point(13 + reach, 13));
        dc.Pop();
    }

    protected override void OnPropertyChanged(DependencyPropertyChangedEventArgs e)
    {
        base.OnPropertyChanged(e);
        if (e.Property == IsMouseOverProperty || e.Property == IsPressedProperty || e.Property == IsKeyboardFocusedProperty) InvalidateVisual();
    }
}

/// <summary>A setting that is on or off.</summary>
internal sealed class PaperCheck : CheckBox
{
    private readonly string _text;

    public PaperCheck(string text, bool isChecked, Action<bool> changed)
    {
        _text = text;
        OverridesDefaultStyle = true;
        FocusVisualStyle = null;
        Cursor = Cursors.Hand;
        IsChecked = isChecked;
        AutomationProperties.SetName(this, text);
        Checked += (_, _) => changed(true);
        Unchecked += (_, _) => changed(false);
    }

    private FormattedText Format(double width)
    {
        var text = Paper.Format(this, _text, 13.5, Ink.Iron, FontWeights.Normal);
        text.MaxTextWidth = Math.Max(40, width - 34);
        return text;
    }

    protected override Size MeasureOverride(Size constraint)
    {
        var text = Format(double.IsInfinity(constraint.Width) ? 1000 : constraint.Width);
        return new(text.Width + 34, Math.Max(30, text.Height + 8));
    }

    protected override void OnRender(DrawingContext dc)
    {
        dc.DrawRectangle(Brushes.Transparent, null, new Rect(RenderSize));
        dc.PushTransform(new TranslateTransform(1, 5));
        if (IsChecked == true) Smudge.Small.Draw(dc, "check", new Rect(3, 3, 14, 14), VisualTreeHelper.GetDpi(this).DpiScaleX, d => d.DrawRectangle(Ink.Orange, null, new Rect(3, 3, 14, 14)));
        dc.DrawGeometry(null, Ink.Pen(Ink.Iron, 2), Hand.CutGeometry(PaperShape.Square, 20, 20, "check" + _text.Length));
        if (IsChecked == true) dc.DrawGeometry(null, Ink.Pen(Ink.Iron, 2.6), Paper.Tick);
        dc.Pop();
        dc.DrawText(Format(ActualWidth), new Point(34, 6));
        if (IsKeyboardFocused && InputManager.Current.MostRecentInputDevice is KeyboardDevice) dc.DrawRoundedRectangle(null, Ink.Pen(Ink.Iron, 2), new Rect(-4, 0, ActualWidth + 8, ActualHeight), 7, 7);
    }

    protected override void OnPropertyChanged(DependencyPropertyChangedEventArgs e)
    {
        base.OnPropertyChanged(e);
        if (e.Property == IsCheckedProperty || e.Property == IsKeyboardFocusedProperty) InvalidateVisual();
    }
}

/// <summary>An orange dab of paint with a number, or a tick when the step is done. Without paint, just the number.</summary>
internal sealed class Dab(int number, bool painted = true, bool ticked = false) : FrameworkElement
{
    protected override Size MeasureOverride(Size availableSize) => new(30, 30);

    protected override void OnRender(DrawingContext dc)
    {
        if (painted)
            Smudge.Large.Draw(dc, "dab " + number % 2, new Rect(1, 1, 28, 28), VisualTreeHelper.GetDpi(this).DpiScaleX,
                d => d.DrawGeometry(Ink.Orange, null, number % 2 == 0 ? Hand.CutGeometry(PaperShape.Round, 28, 28, "dab") : new EllipseGeometry(new Rect(1, 1, 28, 28))));
        if (ticked)
        {
            dc.PushTransform(new TranslateTransform(5, 5));
            dc.DrawGeometry(null, Ink.Pen(Ink.Iron, 2.6), Paper.Tick);
            return;
        }
        var text = Paper.Format(this, number.ToString(CultureInfo.InvariantCulture), 14, Ink.Iron, FontWeights.Black, Ink.Display);
        dc.DrawText(text, new Point((30 - text.Width) / 2, (30 - text.Height) / 2));
    }
}

/// <summary>Shared pieces: text, slips, and the few system controls with their chrome removed.</summary>
internal static class Paper
{
    public static readonly Geometry Tick = Geometry.Parse("M4,11L8.5,16 16,4");

    private static readonly DependencyProperty SlipProperty = DependencyProperty.RegisterAttached("Slip", typeof(SlipKind), typeof(Paper), new PropertyMetadata(SlipKind.None));
    public static void SetSlip(UIElement element, SlipKind kind) => element.SetValue(SlipProperty, kind);
    public static SlipKind GetSlip(UIElement element) => (SlipKind)element.GetValue(SlipProperty);

    public static FormattedText Format(Visual on, string text, double size, Brush brush, FontWeight weight, FontFamily? family = null) =>
        new(text, Words.Culture, FlowDirection.LeftToRight, new Typeface(family ?? Ink.Body, FontStyles.Normal, weight, FontStretches.Normal), size, brush, VisualTreeHelper.GetDpi(on).PixelsPerDip);

    /// <summary>Wrapped text. Understands the **bold** and `code` a model writes; everything else is shown as it is.</summary>
    public static TextBlock Text(string text, SlipKind slip = SlipKind.Wide, double size = 13.5)
    {
        var block = new TextBlock { TextWrapping = TextWrapping.Wrap, FontSize = size, LineHeight = size * 1.5 };
        SetText(block, text);
        SetSlip(block, slip);
        return block;
    }

    public static void SetText(TextBlock block, string text)
    {
        block.Inlines.Clear();
        var rest = text.AsSpan();
        while (rest.Length > 0)
        {
            int bold = rest.IndexOf("**"), code = rest.IndexOf('`');
            var isBold = bold >= 0 && (code < 0 || bold < code);
            var start = isBold ? bold : code;
            var mark = isBold ? 2 : 1;
            var length = start < 0 ? -1 : rest[(start + mark)..].IndexOf(isBold ? "**" : "`");
            // An opening mark without its end is ordinary text, or still on its way.
            if (length <= 0)
            {
                block.Inlines.Add(new Run(rest.ToString()));
                return;
            }
            if (start > 0) block.Inlines.Add(new Run(rest[..start].ToString()));
            var run = new Run(rest.Slice(start + mark, length).ToString());
            if (isBold) run.FontWeight = FontWeights.Bold;
            else run.FontFamily = Ink.Code;
            block.Inlines.Add(run);
            rest = rest[(start + mark * 2 + length)..];
        }
    }

    public static StackPanel Column(double gap, params UIElement?[] items) => Stack(Orientation.Vertical, gap, items);
    public static StackPanel Row(double gap, params UIElement?[] items) => Stack(Orientation.Horizontal, gap, items);

    private static StackPanel Stack(Orientation orientation, double gap, UIElement?[] items)
    {
        var stack = new StackPanel { Orientation = orientation };
        foreach (var item in items)
        {
            if (item is null) continue;
            if (stack.Children.Count > 0 && item is FrameworkElement e)
                e.Margin = orientation == Orientation.Vertical ? new(e.Margin.Left, e.Margin.Top + gap, e.Margin.Right, e.Margin.Bottom) : new(e.Margin.Left + gap, e.Margin.Top, e.Margin.Right, e.Margin.Bottom);
            stack.Children.Add(item);
        }
        return stack;
    }

    /// <summary>A number or tick beside a sentence.</summary>
    public static Grid Numbered(Dab dab, FrameworkElement text)
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new());
        text.Margin = new(12, 0, 0, 0);
        text.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(text, 1);
        grid.Children.Add(dab);
        grid.Children.Add(text);
        SetSlip(text, SlipKind.None);
        SetSlip(grid, SlipKind.Any);
        return grid;
    }

    private const string Xaml = """
        <ResourceDictionary xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
          <Style x:Key="Thumb" TargetType="Thumb">
            <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="Thumb">
              <Border Background="#8A867C" CornerRadius="2.5" Width="5" HorizontalAlignment="Center"/>
            </ControlTemplate></Setter.Value></Setter>
          </Style>
          <Style x:Key="Blank" TargetType="RepeatButton">
            <Setter Property="Focusable" Value="False"/>
            <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="RepeatButton"><Border Background="Transparent"/></ControlTemplate></Setter.Value></Setter>
          </Style>
          <Style TargetType="ScrollBar">
            <Setter Property="Width" Value="9"/><Setter Property="MinWidth" Value="9"/>
            <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ScrollBar">
              <Track x:Name="PART_Track" IsDirectionReversed="True">
                <Track.DecreaseRepeatButton><RepeatButton Style="{StaticResource Blank}" Command="ScrollBar.PageUpCommand"/></Track.DecreaseRepeatButton>
                <Track.IncreaseRepeatButton><RepeatButton Style="{StaticResource Blank}" Command="ScrollBar.PageDownCommand"/></Track.IncreaseRepeatButton>
                <Track.Thumb><Thumb Style="{StaticResource Thumb}"/></Track.Thumb>
              </Track>
            </ControlTemplate></Setter.Value></Setter>
          </Style>
          <ControlTemplate x:Key="TextBox" TargetType="TextBox"><ScrollViewer x:Name="PART_ContentHost" Focusable="False"/></ControlTemplate>
        </ResourceDictionary>
        """;

    public static ResourceDictionary NewTheme() => (ResourceDictionary)XamlReader.Parse(Xaml);

    /// <summary>A line to write on. Grows to a few lines, then scrolls.</summary>
    public static Grid Input(TextBox box, string hint, double size = 13)
    {
        box.Template = (ControlTemplate)NewTheme()["TextBox"];
        box.FocusVisualStyle = null;
        box.Background = Brushes.Transparent;
        box.Foreground = Ink.Iron;
        box.CaretBrush = Ink.Iron;
        box.SelectionBrush = Ink.Orange;
        box.SelectionOpacity = .45;
        box.FontSize = size;
        box.TextWrapping = TextWrapping.Wrap;
        box.Padding = new(2, 8, 2, 8);
        box.VerticalScrollBarVisibility = ScrollBarVisibility.Auto;
        AutomationProperties.SetName(box, hint);
        var placeholder = new TextBlock { Text = hint, FontSize = size, Foreground = Ink.Muted, Margin = new(4, 8, 2, 8), IsHitTestVisible = false, TextTrimming = TextTrimming.CharacterEllipsis };
        var line = new Border { BorderBrush = Ink.Iron, BorderThickness = new(0, 0, 0, 2.5), IsHitTestVisible = false };
        box.TextChanged += (_, _) => placeholder.Visibility = box.Text.Length == 0 ? Visibility.Visible : Visibility.Hidden;
        box.IsKeyboardFocusedChanged += (_, _) => line.BorderBrush = box.IsKeyboardFocused ? Ink.Orange : Ink.Iron;
        return new Grid { Children = { placeholder, box, line } };
    }
}
