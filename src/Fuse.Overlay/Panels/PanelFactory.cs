using System.Globalization;
using System.IO;
using System.Text;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using Fuse.Contracts;
using Fuse.Overlay.Board;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>Builds every panel. Nothing here keeps state or knows about windows.</summary>
internal static class PanelFactory
{
    private static readonly Geometry AskIcon = Geometry.Parse("M4,5H20V16H11L7,20V16H4Z");
    private static readonly Geometry ReviewIcon = Geometry.Parse("M4,10.5A6.5,6.5 0 1 1 17,10.5A6.5,6.5 0 1 1 4,10.5M15.5,15.5L21,21");
    private static readonly Geometry RegionIcon = Geometry.Parse("M18,6.5A8,8 0 0 0 14.8,4.5M11.5,4A8,8 0 0 0 8,5.1M5.6,7.3A8,8 0 0 0 4.1,10.6M4.1,13.8A8,8 0 0 0 5.9,17.2M8.6,19.3A8,8 0 0 0 12,20M15.3,19.3A8,8 0 0 0 18.2,17M19.6,14.3A8,8 0 0 0 20,12");

    public static PanelView Menu(Action<MenuChoice> choose, Action close)
    {
        PaperButton Entry(MenuChoice choice, string key, Geometry icon, bool featured, double left) =>
            new(ButtonLook.Menu, Words.Get(key), () => choose(choice), icon) { IsFeatured = featured, Margin = new(left, 0, 0, 0) };
        var entries = Paper.Column(7, Entry(MenuChoice.Ask, "MenuAsk", AskIcon, false, 0), Entry(MenuChoice.Review, "MenuReview", ReviewIcon, true, 0), Entry(MenuChoice.Region, "MenuRegion", RegionIcon, false, 4));
        var buttons = entries.Children.Cast<PaperButton>().ToArray();
        var at = 1;
        void Move(int step)
        {
            buttons[at].IsSelected = false;
            at = (at + step + buttons.Length) % buttons.Length;
            buttons[at].IsSelected = true;
        }
        Move(0);
        // App reads the window in front when an entry is chosen, so the menu never takes its place.
        return new(PanelKind.Menu, "Fuse", entries, close, showClose: false)
        {
            ClosesOnOutsideClick = true,
            BorrowedKeys = new Dictionary<Key, Action>
            {
                [Key.D1] = () => choose(MenuChoice.Ask), [Key.NumPad1] = () => choose(MenuChoice.Ask),
                [Key.D2] = () => choose(MenuChoice.Review), [Key.NumPad2] = () => choose(MenuChoice.Review),
                [Key.C] = () => choose(MenuChoice.Region),
                [Key.Up] = () => Move(-1), [Key.Down] = () => Move(1), [Key.Enter] = () => choose((MenuChoice)at), [Key.Escape] = close,
            },
        };
    }

    /// <summary>One line and one action, with moving dots while Fuse works.</summary>
    public static PanelView Bubble(string text, bool busy, string action, Action act, Action close, bool showClose)
    {
        var dots = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        if (busy)
            for (var i = 0; i < 3; i++)
            {
                var dot = new Ellipse { Width = i == 1 ? 5 : 6, Height = i == 1 ? 5 : 6, Fill = Ink.Orange, Margin = new(i == 0 ? 0 : 4, 0, 0, 0), RenderTransform = new TranslateTransform() };
                if (SystemParameters.ClientAreaAnimation)
                {
                    var hop = new DoubleAnimation(0, -3, TimeSpan.FromMilliseconds(400)) { AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever, BeginTime = TimeSpan.FromMilliseconds(i * 120), EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut } };
                    Timeline.SetDesiredFrameRate(hop, 20);
                    dot.RenderTransform.BeginAnimation(TranslateTransform.YProperty, hop);
                }
                dots.Children.Add(dot);
            }
        var sentence = new TextBlock { Text = text, FontSize = 13.5, FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center, TextWrapping = TextWrapping.Wrap, MaxWidth = 170 };
        var row = Paper.Row(14, sentence, busy ? dots : null, new PaperButton(ButtonLook.Quiet, action, act), showClose ? new PaperButton(ButtonLook.Close, Words.Get("Close"), close) { VerticalAlignment = VerticalAlignment.Center } : null);
        return new(PanelKind.Bubble, text, row, close, showClose: false);
    }

    public static PanelView Ask(Action<TypedRequest> send, Action close)
    {
        var files = new List<string>();
        var box = new TextBox { MaxLength = 4000, MaxHeight = 110 };
        var list = new StackPanel();
        PaperButton button = null!;
        bool Ready() => !string.IsNullOrWhiteSpace(box.Text) || files.Count > 0;
        void Send()
        {
            if (Ready()) send(new(box.Text.Trim(), [.. files]));
        }
        button = new PaperButton(ButtonLook.Send, Words.Get("Send"), Send) { VerticalAlignment = VerticalAlignment.Bottom, Margin = new(10, 0, 0, 0), IsEnabled = false };
        box.TextChanged += (_, _) => button.IsEnabled = Ready();
        box.PreviewKeyDown += (_, e) =>
        {
            if (e.Key != Key.Enter || Keyboard.Modifiers.HasFlag(ModifierKeys.Shift)) return;
            e.Handled = true;
            Send();
        };
        // Shift+Enter writes a new line.
        box.AcceptsReturn = true;

        void ListFiles()
        {
            list.Children.Clear();
            foreach (var file in files.ToArray())
            {
                var name = System.IO.Path.GetFileName(file);
                var row = new DockPanel { Margin = new(0, 4, 0, 0) };
                var remove = new PaperButton(ButtonLook.Close, Words.Get("RemoveFile", name), () =>
                {
                    files.Remove(file);
                    ListFiles();
                });
                DockPanel.SetDock(remove, Dock.Right);
                row.Children.Add(remove);
                row.Children.Add(new TextBlock { Text = name, ToolTip = file, FontSize = 12, FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis });
                list.Children.Add(row);
            }
            button.IsEnabled = Ready();
        }

        var input = Paper.Input(box, Words.Get("AskHint"));
        input.VerticalAlignment = VerticalAlignment.Bottom;
        Grid.SetColumn(button, 1);
        var line = new Grid { Margin = new(0, 0, 26, 0), Children = { input, button }, ColumnDefinitions = { new(), new() { Width = GridLength.Auto } } };
        Paper.SetSlip(line, SlipKind.Wide);
        var panel = new PanelView(PanelKind.Scrap, Words.Get("AskHint"), Paper.Column(0, line, list), close) { FirstFocus = box, AllowDrop = true, ClosesOnOutsideClick = true };
        void Over(object sender, DragEventArgs e)
        {
            e.Effects = e.Data.GetDataPresent(DataFormats.FileDrop) ? DragDropEffects.Copy : DragDropEffects.None;
            e.Handled = true;
        }
        // Preview, because the text box would otherwise take the drop as text.
        panel.PreviewDragEnter += Over;
        panel.PreviewDragOver += Over;
        panel.PreviewDrop += (_, e) =>
        {
            if (e.Data.GetData(DataFormats.FileDrop) is not string[] dropped) return;
            e.Handled = true;
            files.AddRange(dropped.Where(f => !files.Contains(f, StringComparer.OrdinalIgnoreCase)));
            ListFiles();
        };
        return panel;
    }

    /// <returns>The panel, a way to show more text, and the button that only makes sense while Fuse points at something.</returns>
    public static (PanelView Panel, Action<string> SetText, PaperButton Next) Reply(Action next, Action newConversation, Action close)
    {
        var text = Paper.Text("");
        text.Margin = new(0, 0, 10, 0);
        var nextButton = new PaperButton(ButtonLook.Main, Words.Get("NextStep"), next) { Visibility = Visibility.Collapsed, Margin = new(0, 0, 12, 0) };
        var buttons = new WrapPanel { Margin = new(0, 12, 0, 0), Children = { nextButton, new PaperButton(ButtonLook.Quiet, Words.Get("NewConversation"), newConversation) } };
        var panel = new PanelView(PanelKind.Sheet, Words.Get("Reply"), Paper.Column(0, text, buttons), close) { ExpectedHeight = 220 };
        AutomationProperties.SetLiveSetting(text, AutomationLiveSetting.Polite);
        return (panel, value =>
        {
            Paper.SetText(text, value);
            panel.ScrollToEnd();
        }, nextButton);
    }

    /// <param name="finished">Null while asking for approval, otherwise how many steps are done.</param>
    public static PanelView Plan(EditPlan plan, int? finished, Action act, Action close)
    {
        var steps = Paper.Column(5, [.. plan.Steps.Select((step, i) =>
        {
            var done = i < finished;
            var text = Paper.Text(step.Description, size: 13);
            if (done) text.Foreground = Ink.Muted;
            if (i == finished) text.FontWeight = FontWeights.Bold;
            // What the user approves is what will run, not only how the model describes it.
            return (UIElement)Paper.Numbered(new Dab(i + 1, painted: done, ticked: done), finished is null ? Paper.Column(1, text, Operation(step)) : text);
        })]);
        var button = finished is null
            ? new PaperButton(ButtonLook.Main, plan.Steps.Count == 1 ? Words.Get("RunOne") : Words.Get("RunMany", plan.Steps.Count), act)
            : new PaperButton(ButtonLook.Quiet, Words.Get("Stop"), act);
        button.Margin = new(0, 10, 0, 0);
        return new(PanelKind.Ticket, plan.Summary is { Length: > 0 } summary ? summary : Words.Get("PlanSteps"), WithFooter(steps, button, finished is null ? 18 : 0), close, showClose: finished is null);
    }

    /// <summary>The change itself, read from the step and never from the model's sentence. Every value is shown in full, as plain text.</summary>
    private static TextBlock Operation(EditStep step)
    {
        var line = new TextBlock { TextWrapping = TextWrapping.Wrap, FontSize = 11.5, LineHeight = 17, Foreground = Ink.Muted };
        var verb = Words.Find("Do_" + step.Action) ?? Plain(step.Action);
        if (step.Action.Contains("delete", StringComparison.OrdinalIgnoreCase) || step.Action.Contains("remove", StringComparison.OrdinalIgnoreCase))
            line.Inlines.Add(new Run($" {verb} ") { FontWeight = FontWeights.Bold, Foreground = Ink.Paper, Background = Ink.Iron });
        else line.Inlines.Add(new Run(verb) { FontWeight = FontWeights.Bold });
        foreach (var (name, value) in step.Arguments.OrderBy(a => IsTarget(a.Key) ? 0 : 1))
        {
            line.Inlines.Add(new Run(IsTarget(name) ? " " : $"  {Words.Find("Arg_" + name) ?? Plain(name)} "));
            // Values have their own ink and letters, so no value can pass for another argument.
            line.Inlines.Add(new Run(Plain(value)) { Foreground = Ink.Iron, FontFamily = Ink.Code });
        }
        return line;

        static bool IsTarget(string name) => name is "shape" or "object" or "node";
    }

    /// <summary>Makes everything a reader could miss visible: line breaks, characters that draw nothing or reorder the text, and spaces beyond the single ordinary ones between words.</summary>
    private static string Plain(string text)
    {
        var runes = text.ReplaceLineEndings("\n").EnumerateRunes().ToArray();
        var plain = new StringBuilder();
        for (var i = 0; i < runes.Length; i++)
        {
            var isBetweenWords = i > 0 && i < runes.Length - 1 && !Rune.IsWhiteSpace(runes[i - 1]);
            plain.Append(runes[i] switch
            {
                { Value: '\n' } => "\u21B5",
                { Value: ' ' } when isBetweenWords => " ",
                var r when Rune.GetUnicodeCategory(r) == UnicodeCategory.SpaceSeparator => "\u2423",
                var r when DrawsNothing(r) => "\uFFFD",
                var r => r.ToString(),
            });
        }
        return plain.ToString();
    }

    /// <summary>Besides controls and formats, Unicode has letters, marks and symbols without a shape: joiners, Hangul fillers, variation selectors and the empty Braille cell.</summary>
    private static bool DrawsNothing(Rune r) => Rune.GetUnicodeCategory(r) is UnicodeCategory.Control or UnicodeCategory.Format or UnicodeCategory.LineSeparator or UnicodeCategory.ParagraphSeparator
        || r.Value is 0x034F or 0x115F or 0x1160 or 0x17B4 or 0x17B5 or (>= 0x180B and <= 0x180F) or 0x2065 or 0x2800 or 0x3164 or (>= 0xFE00 and <= 0xFE0F) or 0xFFA0 or (>= 0xFFF0 and <= 0xFFF8) or (>= 0xE0000 and <= 0xE0FFF);

    public static PanelView Search(string query, Action<SearchPermission> answer)
    {
        var exact = Paper.Text("");
        // The query word for word: nothing in it is read as formatting, and nothing in it can hide.
        exact.Inlines.Add(new Run(Plain(query)) { FontWeight = FontWeights.Bold });
        exact.Margin = new(0, 2, 0, 12);
        var question = Paper.Text(Words.Get("SearchAsk"));
        question.Margin = new(0, 0, 22, 0);
        return new(PanelKind.Scrap, Words.Get("SearchAsk"), Paper.Column(0, question, exact,
            new PaperButton(ButtonLook.Main, Words.Get("SearchOnce"), () => answer(SearchPermission.Once)),
            new PaperButton(ButtonLook.Quiet, Words.Get("SearchAlways"), () => answer(SearchPermission.Conversation)) { Margin = new(0, 8, 0, 0) }), () => answer(SearchPermission.Deny));
    }

    public static PanelView Image(GeneratedImage image, Action<ImageChoice> answer)
    {
        UIElement picture;
        var isBroken = false;
        try
        {
            picture = new Image { Source = ReadImage(image.Png), MaxHeight = 300, HorizontalAlignment = HorizontalAlignment.Left, Margin = new(0, 18, 0, 12) };
        }
        catch (Exception e) when (e is NotSupportedException or FileFormatException or ArgumentException or OverflowException or System.Runtime.InteropServices.COMException)
        {
            isBroken = true;
            var message = Paper.Text(Words.Get("ImageBroken"));
            message.Margin = new(0, 0, 22, 12);
            picture = message;
        }
        var row = new WrapPanel
        {
            Children =
            {
                new PaperButton(ButtonLook.Main, Words.Get("UseImage"), () => answer(ImageChoice.Use)) { Margin = new(0, 0, 12, 0), Visibility = isBroken ? Visibility.Collapsed : Visibility.Visible },
                new PaperButton(isBroken ? ButtonLook.Main : ButtonLook.Quiet, Words.Get("TryAgain"), () => answer(ImageChoice.TryAgain)),
            },
        };
        if (image.CostUsd is { } cost) row.Children.Add(new TextBlock { Text = "$" + cost.ToString("0.00#", CultureInfo.InvariantCulture), FontSize = 12, Foreground = Ink.Iron, VerticalAlignment = VerticalAlignment.Center, Margin = new(14, 0, 0, 0) });
        return new(PanelKind.Tray, Words.Get("ImageResult"), Paper.Column(0, picture, row), () => answer(ImageChoice.Discard));
    }

    /// <returns>The panel, the undo button that shows only when there is something to undo, and a place for a message.</returns>
    public static (PanelView Panel, PaperButton Use, PaperButton Undo, Action<string?> Tell) Board(Action<BoardTool> choose, Action use, Action undo, Action escape, Action close)
    {
        var hint = Paper.Text(Words.Get("BoardHint"));
        hint.Margin = new(0, 0, 22, 0);
        Keycap Key(BoardTool tool) => new(Words.Get("Board" + tool), tool == BoardTool.Select, () => choose(tool));
        var tools = new KeyTray(Words.Get("BoardTools"), 4, Key(BoardTool.Select), Key(BoardTool.Pen), Key(BoardTool.Arrow), Key(BoardTool.Text)) { Margin = new(0, 12, 0, 0) };
        var message = Paper.Text("", SlipKind.None, 12.5);
        message.Margin = new(0, 10, 0, 0);
        message.Visibility = Visibility.Collapsed;
        AutomationProperties.SetLiveSetting(message, AutomationLiveSetting.Polite);
        var useButton = new PaperButton(ButtonLook.Main, Words.Get("BoardUse"), use) { Margin = new(0, 0, 12, 0) };
        var undoButton = new PaperButton(ButtonLook.Quiet, Words.Get("Undo"), undo) { Visibility = Visibility.Hidden };
        var panel = new PanelView(PanelKind.Tray, Words.Get("BoardTools"), Paper.Column(0, hint, tools, message, new WrapPanel { Margin = new(0, 14, 0, 0), Children = { useButton, undoButton } }), close) { Escaped = escape, Width = 330 };
        return (panel, useButton, undoButton, text =>
        {
            message.Inlines.Clear();
            if (text is not null) message.Inlines.Add(new Run(text));
            message.Visibility = text is null ? Visibility.Collapsed : Visibility.Visible;
        });
    }

    public static PanelView Error(string message, Action? undo, Action close)
    {
        var text = Paper.Text(message);
        text.Margin = new(0, 0, 18, 0);
        return new(PanelKind.Slab, Words.Get("Error"), Paper.Column(8, text, undo is null ? null : new PaperButton(ButtonLook.Main, Words.Get("Undo"), undo)), close);
    }

    /// <param name="flawsShown">Called with true while the list of flaws is open, so their places can be marked on the screen.</param>
    public static PanelView Review(DesignReview review, Action<IReadOnlyList<DesignFlaw>> fix, Action<LayoutIdea> use, Action<string> copy, Action<bool> flawsShown, Action close)
    {
        var tabs = new List<(PaperButton Button, Func<UIElement> Content)>();
        var bar = new StackPanel { Orientation = Orientation.Horizontal, Margin = new(-6, 0, 20, 10) };
        var body = new ContentControl { Focusable = false };
        var selected = -1;
        void Select(int index)
        {
            if (index == selected) return;
            selected = index;
            for (var i = 0; i < tabs.Count; i++)
            {
                tabs[i].Button.IsSelected = i == index;
                tabs[i].Button.IsTabStop = i == index;
            }
            body.Content = tabs[index].Content();
            flawsShown(index == 0 && review.Flaws.Count > 0);
        }
        void Add(string name, Func<UIElement> content)
        {
            var index = tabs.Count;
            var button = new PaperButton(ButtonLook.Tab, Words.Get(name), () => Select(index)) { Margin = new(index == 0 ? 0 : 2, 0, 0, 0) };
            tabs.Add((button, content));
            bar.Children.Add(button);
        }
        Add("TabFlaws", () => Flaws(review.Flaws, fix));
        if (review.Ideas.Count > 0) Add("TabLayouts", () => Layouts(review.Ideas, use));
        if (review.Palettes.Count > 0) Add("TabColors", () => Colors(review.Palettes, copy));
        var panel = new PanelView(PanelKind.Notebook, Words.Get("Review"), Paper.Column(0, bar, body), close);
        bar.PreviewKeyDown += (_, e) =>
        {
            int? to = e.Key switch { Key.Right => (selected + 1) % tabs.Count, Key.Left => (selected + tabs.Count - 1) % tabs.Count, Key.Home => 0, Key.End => tabs.Count - 1, _ => null };
            if (to is not { } index) return;
            e.Handled = true;
            Select(index);
            tabs[index].Button.Focus();
        };
        // Nothing to fix: start with what there is.
        Select(review.Flaws.Count == 0 && tabs.Count > 1 ? 1 : 0);
        return panel;
    }

    private static UIElement Flaws(IReadOnlyList<DesignFlaw> flaws, Action<IReadOnlyList<DesignFlaw>> fix)
    {
        if (flaws.Count == 0) return Paper.Text(Words.Get("NoFlaws"));
        var list = Paper.Column(8, [.. flaws.Select((flaw, i) => (UIElement)Paper.Numbered(new Dab(i + 1), Paper.Text(Sentence(flaw.Title) + " " + Sentence(flaw.Fix))))]);
        var button = new PaperButton(ButtonLook.Main, flaws.Count == 1 ? Words.Get("FixOne") : Words.Get("FixMany", flaws.Count), () => fix(flaws)) { Margin = new(0, 14, 0, 0) };
        return WithFooter(list, button);

        static string Sentence(string text) => text.Trim() is var t && t.Length > 0 && !".!?…".Contains(t[^1]) ? t + "." : t;
    }

    private static UIElement Layouts(IReadOnlyList<LayoutIdea> ideas, Action<LayoutIdea> use)
    {
        var choice = 0;
        var why = Paper.Text(ideas[0].Why, size: 12.5);
        why.Margin = new(0, 6, 0, 10);
        var cards = new System.Windows.Controls.Primitives.UniformGrid { Columns = Math.Min(3, ideas.Count) };
        var views = ideas.Select(idea => new LayoutCard(idea)).ToArray();
        for (var i = 0; i < views.Length; i++)
        {
            var index = i;
            views[i].IsChosen = i == 0;
            views[i].Margin = new(5, 5, 5, 8);
            views[i].Click += (_, _) =>
            {
                choice = index;
                foreach (var view in views) view.IsChosen = view == views[index];
                Paper.SetText(why, ideas[index].Why);
            };
            cards.Children.Add(views[i]);
        }
        return Paper.Column(0, cards, why, new PaperButton(ButtonLook.Main, Words.Get("UseLayout"), () => use(ideas[choice])));
    }

    private static UIElement Colors(IReadOnlyList<Palette> palettes, Action<string> copy)
    {
        var hint = Paper.Text(Words.Get("CopyHint"));
        hint.Margin = new(0, 0, 0, 4);
        return Paper.Column(10, [hint, .. palettes.Where(p => p.Colors.Count > 0).Select(p => (UIElement)new PaintStrip(p, copy))]);
    }

    /// <summary>The action stays in view while a long list above it scrolls.</summary>
    private static UIElement WithFooter(UIElement list, PaperButton button, double right = 0)
    {
        var scroll = new ScrollViewer { Content = new Border { Child = list, Padding = new(8, 4, 8 + right, 8) }, MaxHeight = 360, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Focusable = false, Margin = new(-8, -4, -8, -8) };
        return Paper.Column(0, scroll, button);
    }

    public static BitmapSource ReadImage(byte[] png)
    {
        using var stream = new MemoryStream(png);
        var frame = BitmapFrame.Create(stream, BitmapCreateOptions.PreservePixelFormat, BitmapCacheOption.OnLoad);
        frame.Freeze();
        return frame;
    }
}

/// <summary>A layout drawn small from the model's SVG. A drawing that cannot be read says so and can still be chosen by name.</summary>
internal sealed class LayoutCard : Button
{
    private readonly ImageSource? _preview;
    private readonly string _title;
    private bool _isChosen;

    public LayoutCard(LayoutIdea idea)
    {
        _title = idea.Title;
        OverridesDefaultStyle = true;
        FocusVisualStyle = null;
        Cursor = Cursors.Hand;
        AutomationProperties.SetName(this, idea.Title);
        Paper.SetSlip(this, SlipKind.Any);
        try
        {
            var (drawing, box) = SvgDrawing.Parse(idea.PreviewSvg);
            var framed = new DrawingGroup { ClipGeometry = new RectangleGeometry(box), Children = { new GeometryDrawing(Brushes.White, null, new RectangleGeometry(box)), drawing } };
            _preview = new DrawingImage(framed);
            _preview.Freeze();
        }
        catch (FormatException)
        {
            AutomationProperties.SetHelpText(this, Words.Get("PreviewFailed"));
        }
    }

    public bool HasPreview => _preview is not null;

    public bool IsChosen
    {
        get => _isChosen;
        set
        {
            _isChosen = value;
            AutomationProperties.SetItemStatus(this, value ? Words.Get("BoardSelect") : "");
            InvalidateVisual();
        }
    }

    private FormattedText Caption(string text, double size, double width, int lines)
    {
        var caption = Paper.Format(this, text, size, Ink.Iron, FontWeights.Bold);
        caption.MaxTextWidth = Math.Max(20, width);
        caption.MaxLineCount = lines;
        caption.Trimming = TextTrimming.CharacterEllipsis;
        caption.TextAlignment = TextAlignment.Center;
        return caption;
    }

    protected override Size MeasureOverride(Size constraint)
    {
        var width = double.IsInfinity(constraint.Width) ? 80 : constraint.Width;
        return new(width, Math.Min(width * .72, 90) + 8 + Caption(_title, 11.5, width, 2).Height);
    }

    protected override void OnRender(DrawingContext dc)
    {
        double w = ActualWidth, h = Math.Min(w * .72, 90);
        dc.DrawRectangle(Brushes.Transparent, null, new Rect(RenderSize));
        var frame = new Rect(0, 0, w, h);
        dc.DrawRectangle(IsMouseOver ? Ink.Line : Ink.Solid(Ink.Mix(Ink.PaperColor, Ink.IronColor, .88)), null, frame);
        if (_preview is not null)
        {
            var scale = Math.Min((w - 6) / _preview.Width, (h - 6) / _preview.Height);
            double iw = _preview.Width * scale, ih = _preview.Height * scale;
            dc.DrawImage(_preview, new Rect((w - iw) / 2, (h - ih) / 2, iw, ih));
        }
        else
        {
            var failed = Caption(Words.Get("PreviewFailed"), 10, w - 8, 4);
            dc.DrawText(failed, new Point(4, (h - failed.Height) / 2));
        }
        if (IsChosen || IsKeyboardFocused) dc.DrawGeometry(null, Ink.Pen(IsChosen ? Ink.Iron : Ink.Orange, 2.5), Chosen(w, h));
        dc.DrawText(Caption(_title, 11.5, w, 2), new Point(0, h + 8));
    }

    private static Geometry Chosen(double w, double h)
    {
        var shape = Hand.CutGeometry(PaperShape.Round, w + 10, h + 10, "chosen").Clone();
        shape.Transform = new TranslateTransform(-5, -5);
        return shape;
    }

    protected override void OnPropertyChanged(DependencyPropertyChangedEventArgs e)
    {
        base.OnPropertyChanged(e);
        if (e.Property == IsMouseOverProperty || e.Property == IsKeyboardFocusedProperty) InvalidateVisual();
    }
}

/// <summary>Dabs of wet paint that run into each other, with a code under each to copy.</summary>
internal sealed class PaintStrip : Grid
{
    private const int MostPerRow = 5;
    private readonly (string Hex, Color Color)[] _colors;

    public PaintStrip(Palette palette, Action<string> copy)
    {
        _colors = [.. palette.Colors.Select(c => (c.Hex.ToUpperInvariant(), (Color)ColorConverter.ConvertFromString(c.Hex)))];
        AutomationProperties.SetName(this, palette.Name);
        ToolTip = palette.Why;
        var buttons = new System.Windows.Controls.Primitives.UniformGrid { Columns = Math.Min(MostPerRow, _colors.Length) };
        for (var i = 0; i < _colors.Length; i++)
        {
            var hex = _colors[i].Hex;
            PaperButton button = null!;
            button = new PaperButton(ButtonLook.Swatch, hex, () => copy(hex)) { ToolTip = palette.Colors[i].Role, HorizontalAlignment = HorizontalAlignment.Stretch };
            AutomationProperties.SetName(button, Words.Get("CopyColor", hex));
            buttons.Children.Add(button);
        }
        Children.Add(buttons);
        Paper.SetSlip(this, SlipKind.Wide);
    }

    protected override void OnRender(DrawingContext dc)
    {
        var columns = Math.Min(MostPerRow, _colors.Length);
        var width = ActualWidth / columns;
        for (var i = 0; i < _colors.Length; i++)
        {
            // Each dab overlaps its neighbor a little, like strokes laid side by side.
            var dab = new Rect(i % columns * width - (i % columns == 0 ? 0 : 2), i / columns * 60 + i % 2 * 2, width + 2, 42);
            Smudge.Large.Draw(dc, $"paint {_colors[i].Color} {i} {width:0.#}", dab, VisualTreeHelper.GetDpi(this).DpiScaleX, d => d.DrawRectangle(Ink.Solid(_colors[i].Color), null, dab));
        }
    }
}
