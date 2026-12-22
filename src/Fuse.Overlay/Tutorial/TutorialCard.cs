using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Tutorial;

/// <summary>
/// The first-launch practice: a sample poster large enough to circle, the step to do now above it, and a way out.
/// The poster is someone else's design with a weak footer, so the practice review has something real to find.
/// </summary>
internal sealed class TutorialCard : Border
{
    public const double PosterWidth = 420, PosterHeight = 560;
    private readonly TextBlock _step, _notice;
    private readonly PaperButton _skipButton, _finishButton;
    private readonly SamplePoster _poster = new();
    private readonly Action _skip, _finish;

    /// <param name="skip">The user left before the end.</param>
    /// <param name="finish">The user closed the last step.</param>
    public TutorialCard(Action skip, Action finish)
    {
        (_skip, _finish) = (skip, finish);
        Background = Ink.Paper;
        BorderBrush = Ink.Iron;
        BorderThickness = new(2.5);
        CornerRadius = new(14, 8, 16, 10);
        Padding = new(18, 12, 18, 18);
        Resources = Paper.NewTheme();
        System.Windows.Documents.TextElement.SetFontFamily(this, Ink.Body);
        System.Windows.Documents.TextElement.SetForeground(this, Ink.Iron);
        _step = new TextBlock { FontSize = 16, FontWeight = FontWeights.Bold, TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center, Margin = new(0, 0, 12, 0) }.Id("TutorialStep");
        System.Windows.Automation.AutomationProperties.SetLiveSetting(_step, System.Windows.Automation.AutomationLiveSetting.Assertive);
        _skipButton = new PaperButton(ButtonLook.Quiet, "", () => _skip()) { VerticalAlignment = VerticalAlignment.Center }.Id("TutorialSkip");
        // At the end there is nothing left to skip: one button closes the practice.
        _finishButton = new PaperButton(ButtonLook.Main, "", () => _finish()) { VerticalAlignment = VerticalAlignment.Center, Visibility = Visibility.Collapsed }.Id("TutorialFinish");
        var leave = new Grid { Children = { _skipButton, _finishButton } };
        DockPanel.SetDock(leave, Dock.Right);
        var top = new DockPanel { Width = PosterWidth, Margin = new(0, 0, 0, 12), Children = { leave, _step } };
        // A quiet line at the end, where a first-time user surely reads it.
        _notice = new TextBlock { FontSize = 12, Foreground = Ink.Muted, TextWrapping = TextWrapping.Wrap, Width = PosterWidth, Margin = new(0, -4, 0, 12), Visibility = Visibility.Collapsed }.Id("UsageNotice");
        Child = new StackPanel { Children = { top, _notice, _poster } };
        // Clicks here are the practice's, not the app's underneath.
        MouseLeftButtonDown += (_, e) => e.Handled = true;
    }

    /// <summary>Measures the card, with the poster drawn smaller if it would be higher than this. The words keep their size.</summary>
    public void Fit(double height)
    {
        _poster.LayoutTransform = Transform.Identity;
        MeasureNow();
        var over = DesiredSize.Height - height;
        if (over <= 0) return;
        var scale = Math.Max(.4, 1 - over / PosterHeight);
        _poster.LayoutTransform = new ScaleTransform(scale, scale);
        MeasureNow();

        void MeasureNow()
        {
            // A change inside reaches the card at the next layout, and until then it would give the size it had.
            Invalidate(this);
            Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        }

        static void Invalidate(UIElement element)
        {
            element.InvalidateMeasure();
            for (var i = 0; i < VisualTreeHelper.GetChildrenCount(element); i++)
                if (VisualTreeHelper.GetChild(element, i) is UIElement child) Invalidate(child);
        }
    }

    public TutorialStep Step { get; private set; }
    internal string StepText => _step.Text;
    internal SamplePoster Poster => _poster;

    /// <param name="summonKey">The single key the user chose, said beside Ctrl+Win+Alt.</param>
    internal string? Notice => _notice.Visibility == Visibility.Visible ? _notice.Text : null;

    /// <param name="sharesUsage">Anonymous usage stats are on: the last step says so, and where to turn them off.</param>
    public void Show(TutorialStep step, SummonKey summonKey, bool sharesUsage)
    {
        Step = step;
        // Set at every step, so that a change of language shows at once.
        (_skipButton.Text, _finishButton.Text, _notice.Text) = (Words.Get("TutorialSkip"), Words.Get("TutorialFinish"), Words.Get("UsageNotice"));
        System.Windows.Automation.AutomationProperties.SetName(_skipButton, _skipButton.Text);
        System.Windows.Automation.AutomationProperties.SetName(_finishButton, _finishButton.Text);
        System.Windows.Automation.AutomationProperties.SetName(_poster, Words.Get("TutorialPoster"));
        _step.Text = step == TutorialStep.HoldKeys && summonKey != SummonKey.None
            ? Words.Get("TutorialHoldKeysOr", Words.Get("SummonKey_" + summonKey))
            : Words.Get("Tutorial" + step);
        _skipButton.Visibility = step == TutorialStep.Done ? Visibility.Collapsed : Visibility.Visible;
        _finishButton.Visibility = step == TutorialStep.Done ? Visibility.Visible : Visibility.Collapsed;
        _poster.ShowsTarget = step == TutorialStep.Circle;
        _notice.Visibility = step == TutorialStep.Done && sharesUsage ? Visibility.Visible : Visibility.Collapsed;
    }
}

/// <summary>
/// A concert poster drawn in vectors, at its own size in units. Its footer is small and faint on purpose:
/// that is the flaw the practice circles. While circling is the step, a dashed ring shows where.
/// </summary>
internal sealed class SamplePoster : FrameworkElement
{
    private static readonly Color Night = Color.FromRgb(0x12, 0x3A, 0x44), Sun = Color.FromRgb(0xF2, 0xA6, 0x3B), Cream = Color.FromRgb(0xF6, 0xEC, 0xD6), Faint = Color.FromRgb(0x3E, 0x62, 0x6A);
    private bool _showsTarget;

    public SamplePoster()
    {
        Width = TutorialCard.PosterWidth;
        Height = TutorialCard.PosterHeight;
    }

    /// <summary>The footer, in units of the poster: what the practice asks to circle.</summary>
    public static Rect Footer => new(36, 486, 348, 40);

    public bool ShowsTarget
    {
        get => _showsTarget;
        set
        {
            if (_showsTarget == value) return;
            _showsTarget = value;
            InvalidateVisual();
        }
    }

    protected override void OnRender(DrawingContext dc)
    {
        var page = new Rect(0, 0, Width, Height);
        dc.DrawRoundedRectangle(Ink.Solid(Night), null, page, 6, 6);
        dc.PushClip(new RectangleGeometry(page, 6, 6));
        // A low sun behind hills.
        dc.DrawEllipse(Ink.Solid(Sun), null, new Point(270, 300), 120, 120);
        var hills = new StreamGeometry();
        using (var g = hills.Open())
        {
            g.BeginFigure(new Point(0, 330), true, true);
            g.BezierTo(new Point(110, 270), new Point(190, 380), new Point(280, 340), true, true);
            g.BezierTo(new Point(340, 312), new Point(390, 330), new Point(420, 318), true, true);
            g.LineTo(new Point(420, 560), true, false);
            g.LineTo(new Point(0, 560), true, false);
        }
        hills.Freeze();
        dc.DrawGeometry(Ink.Solid(Color.FromRgb(0x0B, 0x29, 0x31)), null, hills);
        dc.Pop();

        Write(dc, "LIVE MUSIC", 34, 46, 22, FontWeights.Bold, Sun);
        Write(dc, "Autumn", 34, 74, 68, FontWeights.Black, Cream);
        Write(dc, "On the Hill", 36, 150, 40, FontWeights.Light, Cream);
        Write(dc, "Saturday, September 26", 36, 420, 19, FontWeights.SemiBold, Cream);
        // The flaw: small, faint, and hard to read on the dark ground.
        Write(dc, "Tickets at the door from 6:30 pm, Hillside Culture House, 4 Garden Street", 38, 494, 11, FontWeights.Normal, Faint, 340);

        if (!_showsTarget) return;
        var ring = Footer;
        ring.Inflate(10, 8);
        dc.DrawRoundedRectangle(null, Ink.Pen(Ink.Paper, 3.5, PenLineCap.Flat, new DashStyle([2.5, 2], 0)), ring, 12, 12);
        dc.DrawRoundedRectangle(null, Ink.Pen(Ink.Orange, 2, PenLineCap.Flat, new DashStyle([4, 3.5], 0)), ring, 12, 12);
    }

    private void Write(DrawingContext dc, string text, double x, double y, double size, FontWeight weight, Color color, double width = 360)
    {
        var formatted = new FormattedText(text, CultureInfo.GetCultureInfo("vi"), FlowDirection.LeftToRight, new Typeface(Ink.Body, FontStyles.Normal, weight, FontStretches.Normal), size, Ink.Solid(color), VisualTreeHelper.GetDpi(this).PixelsPerDip)
        { MaxTextWidth = width };
        dc.DrawText(formatted, new Point(x, y));
    }
}
