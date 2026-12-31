using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Ideas;

/// <summary>A site that shows good design, and where it searches.</summary>
internal sealed record DesignSite(string Name, string Address)
{
    public static readonly DesignSite[] All =
    [
        new("Dribbble", "https://dribbble.com/search/{0}"),
        new("Behance", "https://www.behance.net/search/projects/{0}"),
        new("Awwwards", "https://www.awwwards.com/websites/?text={0}"),
        new("Land-book", "https://land-book.com/?search={0}"),
        new("Pinterest", "https://www.pinterest.com/search/pins/?q={0}"),
    ];

    public Uri For(string query) => new(string.Format(Address, Uri.EscapeDataString(query)));
}

/// <summary>Everything in the ideas window except the browser itself, so it can be tested without one.</summary>
internal sealed class IdeasView : Grid
{
    private readonly PaperButton[] _tabs;
    private readonly Grid _layouts = new() { Margin = new(20, 6, 20, 20) };
    private readonly TextBlock _note;
    private readonly ScrollViewer _scroll;
    private readonly List<IdeaCard> _cards = [];
    private bool _hasPicked, _isDrawing;
    /// <summary>Why no layouts came.</summary>
    private string? _problem;

    /// <param name="web">Shown under the tabs of the sites.</param>
    public IdeasView(UIElement web, Action close)
    {
        Web = web;
        Resources = Paper.NewTheme();
        Background = Ink.Iron;
        TextElement.SetForeground(this, Ink.Paper);
        RowDefinitions.Add(new() { Height = GridLength.Auto });
        RowDefinitions.Add(new() { Height = GridLength.Auto });
        RowDefinitions.Add(new());
        RowDefinitions.Add(new() { Height = GridLength.Auto });

        _tabs = [new PaperButton(ButtonLook.Tab, Words.Get("IdeasLayouts"), () => Pick(0)).Id("IdeasTab0"),
            .. DesignSite.All.Select((s, i) => new PaperButton(ButtonLook.Tab, s.Name, () => Pick(i + 1)).Id($"IdeasTab{i + 1}"))];
        Use = new PaperButton(ButtonLook.Main, Words.Get("IdeasUse"), () => Used?.Invoke()).Id("IdeasUse");
        var bar = new DockPanel { Margin = new(16, 12, 14, 8), Background = Brushes.Transparent, LastChildFill = true };
        var right = Paper.Row(10, Use, new PaperButton(ButtonLook.Close, Words.Get("IdeasClose"), close).Id("IdeasClose"));
        right.VerticalAlignment = VerticalAlignment.Center;
        DockPanel.SetDock(right, Dock.Right);
        bar.Children.Add(right);
        var tabs = Paper.Row(4, _tabs);
        tabs.VerticalAlignment = VerticalAlignment.Center;
        bar.Children.Add(tabs);
        Bar = bar;
        Children.Add(bar);

        _note = new TextBlock { FontSize = 13, Foreground = Ink.Soft, TextWrapping = TextWrapping.Wrap, Margin = new(24, 0, 24, 10) }.Id("IdeasNote");
        SetRow(_note, 1);
        Children.Add(_note);
        _layouts.ColumnDefinitions.Add(new());
        _layouts.ColumnDefinitions.Add(new());
        _scroll = new ScrollViewer { Content = _layouts, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Focusable = false };
        SetRow(_scroll, 2);
        Children.Add(_scroll);
        SetRow(web, 2);
        Children.Add(web);
        Look = new LookStrip(() => PictureWanted?.Invoke());
        SetRow(Look, 3);
        Children.Add(Look);
        Clear();
    }

    public UIElement Web { get; }
    public LookStrip Look { get; }
    /// <summary>The window is moved by it.</summary>
    public FrameworkElement Bar { get; }
    public PaperButton Use { get; }
    /// <summary>0 for the layouts, then the sites in order.</summary>
    public int Tab { get; private set; }
    public LayoutIdea? Chosen => _cards.FirstOrDefault(c => c.IsChosen)?.Idea;
    public string Query { get; private set; } = "";
    public IReadOnlyList<IdeaCard> Cards => _cards;
    public string Note => _note.Text;

    public event Action? Used;
    /// <summary>The user wants the colours of a picture of theirs.</summary>
    public event Action? PictureWanted;
    /// <summary>A site's tab is in front.</summary>
    public event Action<DesignSite>? SiteWanted;

    public void Clear()
    {
        _cards.Clear();
        Look.Clear();
        _layouts.Children.Clear();
        _layouts.RowDefinitions.Clear();
        (Query, _hasPicked, _isDrawing, _problem) = ("", false, true, null);
        for (var i = 1; i < _tabs.Length; i++) _tabs[i].Visibility = Visibility.Collapsed;
        _tabs[0].Text = Words.Get("IdeasLayouts");
        Show(0);
        Say(Words.Get("IdeasDrawing"));
    }

    /// <summary>The sites are there at once while the layouts are still being drawn, so the first site is shown, unless the user already chose a tab.</summary>
    public void Search(string query)
    {
        Query = query;
        for (var i = 1; i < _tabs.Length; i++) _tabs[i].Visibility = Visibility.Visible;
        if (!_hasPicked && _cards.Count == 0) Show(1);
    }

    public void Add(LayoutIdea idea)
    {
        var card = new IdeaCard(idea, _cards.Count + 1);
        card.Click += (_, _) => Choose(card);
        card.MouseDoubleClick += (_, _) => Used?.Invoke();
        if (_cards.Count % 2 == 0) _layouts.RowDefinitions.Add(new() { Height = GridLength.Auto });
        SetColumn(card, _cards.Count % 2);
        SetRow(card, _cards.Count / 2);
        card.Margin = new(_cards.Count % 2 == 0 ? 0 : 9, 0, _cards.Count % 2 == 0 ? 9 : 0, 18);
        _layouts.Children.Add(card);
        _cards.Add(card);
        _tabs[0].Text = $"{Words.Get("IdeasLayouts")} {_cards.Count}";
        UpdateUse();
    }

    public void EndLayouts(string? problem)
    {
        (_isDrawing, _problem) = (false, problem);
        Say(problem ?? Words.Get("IdeasHint"));
    }

    public void Say(string words) => _note.Text = words;

    private void Choose(IdeaCard card)
    {
        foreach (var c in _cards) c.IsChosen = c == card;
        UpdateUse();
    }

    private void Pick(int tab)
    {
        _hasPicked = true;
        Show(tab);
    }

    private void Show(int tab)
    {
        Tab = tab;
        for (var i = 0; i < _tabs.Length; i++) _tabs[i].IsSelected = i == tab;
        _scroll.Visibility = tab == 0 ? Visibility.Visible : Visibility.Collapsed;
        // Hidden, not collapsed: the browser keeps its size and does not lay the page out again.
        Web.Visibility = tab == 0 ? Visibility.Hidden : Visibility.Visible;
        Say(tab > 0 ? Words.Get("IdeasHint") : _isDrawing ? Words.Get("IdeasDrawing") : _problem ?? Words.Get("IdeasHint"));
        UpdateUse();
        if (tab > 0) SiteWanted?.Invoke(DesignSite.All[tab - 1]);
    }

    private void UpdateUse() => Use.IsEnabled = Tab > 0 || Chosen is not null;
}

/// <summary>One layout Fuse drew: the picture, its name and why.</summary>
internal sealed class IdeaCard : Button
{
    private readonly ImageSource? _picture;
    private readonly double _shape = 450.0 / 720;
    private bool _isChosen;

    public IdeaCard(LayoutIdea idea, int number)
    {
        this.Id("Idea" + number);
        Idea = idea;
        OverridesDefaultStyle = true;
        FocusVisualStyle = null;
        Cursor = Cursors.Hand;
        AutomationProperties.SetName(this, idea.Title);
        AutomationProperties.SetHelpText(this, idea.Why);
        try
        {
            var (drawing, box) = SvgDrawing.Parse(idea.PreviewSvg);
            _shape = Math.Clamp(box.Height / box.Width, .4, 1.4);
            _picture = new DrawingImage(new DrawingGroup { ClipGeometry = new RectangleGeometry(box), Children = { new GeometryDrawing(Brushes.White, null, new RectangleGeometry(box)), drawing } });
            _picture.Freeze();
        }
        catch (FormatException)
        {
            AutomationProperties.SetHelpText(this, Words.Get("PreviewFailed"));
        }
    }

    public LayoutIdea Idea { get; }
    public bool IsChosen
    {
        get => _isChosen;
        set
        {
            _isChosen = value;
            InvalidateVisual();
        }
    }

    private FormattedText Words2(string text, double size, FontWeight weight, Brush ink, double width) =>
        new(text, Words.Culture, FlowDirection.LeftToRight, new Typeface(Ink.Body, FontStyles.Normal, weight, FontStretches.Normal), size, ink, VisualTreeHelper.GetDpi(this).PixelsPerDip)
        { MaxTextWidth = Math.Max(20, width), MaxLineCount = 2, Trimming = TextTrimming.CharacterEllipsis };

    protected override Size MeasureOverride(Size constraint)
    {
        var width = double.IsInfinity(constraint.Width) ? 360 : constraint.Width;
        return new(width, width * _shape + 12 + Words2(Idea.Title, 14.5, FontWeights.Bold, Ink.Paper, width).Height + 2 + Words2(Idea.Why, 12.5, FontWeights.Normal, Ink.Soft, width).Height);
    }

    protected override void OnRender(DrawingContext dc)
    {
        double w = ActualWidth, h = w * _shape;
        dc.DrawRectangle(Brushes.Transparent, null, new Rect(RenderSize));
        var frame = new Rect(0, 0, w, h);
        dc.PushClip(new RectangleGeometry(frame, 10, 10));
        dc.DrawRectangle(Ink.Field, null, frame);
        if (_picture is not null) dc.DrawImage(_picture, frame);
        dc.Pop();
        if (IsChosen || IsMouseOver || IsKeyboardFocused) dc.DrawRoundedRectangle(null, Ink.Pen(IsChosen ? Ink.Orange : Ink.Soft, IsChosen ? 4 : 2), Rect.Inflate(frame, -1, -1), 10, 10);
        var title = Words2(Idea.Title, 14.5, FontWeights.Bold, Ink.Paper, w);
        dc.DrawText(title, new(0, h + 10));
        dc.DrawText(Words2(Idea.Why, 12.5, FontWeights.Normal, Ink.Soft, w), new(0, h + 12 + title.Height));
    }

    protected override void OnMouseEnter(MouseEventArgs e) { base.OnMouseEnter(e); InvalidateVisual(); }
    protected override void OnMouseLeave(MouseEventArgs e) { base.OnMouseLeave(e); InvalidateVisual(); }
    protected override void OnGotKeyboardFocus(KeyboardFocusChangedEventArgs e) { base.OnGotKeyboardFocus(e); InvalidateVisual(); }
    protected override void OnLostKeyboardFocus(KeyboardFocusChangedEventArgs e) { base.OnLostKeyboardFocus(e); InvalidateVisual(); }
}
