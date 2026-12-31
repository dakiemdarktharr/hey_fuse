using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Mockups;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Ideas;

/// <summary>One row to pick colours and a font for the page. Whatever is left alone, Fuse chooses.</summary>
internal sealed class LookStrip : WrapPanel
{
    /// <summary>Ground, words, main and second colour.</summary>
    private static readonly string[][] Palettes =
    [
        ["#FFFFFF", "#14213D", "#D7263D", "#F2C14E"],
        ["#E3ECF2", "#1B2A41", "#2F6690", "#F4A259"],
        ["#DCEAD9", "#16302B", "#2E6F40", "#F26B38"],
        ["#F9D5D3", "#3A1022", "#B3123B", "#FFFFFF"],
        ["#FFD23F", "#1D1A12", "#1F5FBF", "#FFFFFF"],
        ["#23302E", "#EAF1EC", "#F08A5D", "#7FB7A6"],
    ];

    /// <summary>The kind of letter, a face of this PC that shows it, and how it is asked for.</summary>
    private static readonly (string Key, string Face, string Wish)[] Fonts =
    [
        ("Sans", "Segoe UI", "a plain sans serif"),
        ("Serif", "Georgia", "a serif"),
        ("Slab", "Rockwell, Sitka Text", "a slab serif"),
        ("Condensed", "Bahnschrift Condensed, Arial Narrow", "a condensed sans serif"),
        ("Mono", "Consolas", "a monospaced font"),
    ];

    private readonly List<Pick> _colours = [], _fonts = [];
    private readonly Pick _picture;

    /// <param name="pictureWanted">The user wants the colours of a picture of theirs.</param>
    public LookStrip(Action pictureWanted)
    {
        Margin = new(20, 4, 20, 14);
        foreach (var (i, palette) in Palettes.Index()) Add(_colours, new Pick(palette, null, Words.Get("LookColours", string.Join(", ", palette))).Id("LookColours" + (i + 1)));
        _picture = new Pick([], new(Words.Get("LookPicture"), Ink.Body), Words.Get("LookPicture")).Id("LookPicture");
        _picture.Click += (_, _) =>
        {
            if (_picture.IsChosen) (_picture.Colours, _picture.IsChosen) = ([], false);
            else pictureWanted();
        };
        _colours.Add(_picture);
        Children.Add(_picture);
        Children.Add(new Border { Width = 10 });
        foreach (var (key, face, _) in Fonts) Add(_fonts, new Pick([], (Words.Get("Font" + key), new FontFamily(face)), Words.Get("Font" + key)).Id("Font" + key));
        Font = new TextBox { MaxLength = 40, Width = 108 }.Id("FontName");
        var input = Paper.IronInput(Font, Words.Get("LookFont"));
        // A name typed is the choice; a kind picked before would argue with it.
        Font.TextChanged += (_, _) =>
        {
            if (Font.Text.Trim().Length > 0) Choose(_fonts, null);
        };
        input.Margin = new(2, 0, 0, 6);
        input.VerticalAlignment = VerticalAlignment.Center;
        Children.Add(input);
    }

    public TextBox Font { get; }
    public IReadOnlyList<Pick> Picks => [.. _colours, .. _fonts];

    /// <summary>What the user picked, in their voice.</summary>
    public IReadOnlyList<string> Wishes
    {
        get
        {
            var wishes = new List<string>();
            if (_colours.FirstOrDefault(c => c.IsChosen) is { } look)
                wishes.Add(look == _picture
                    ? $"My brand's colours, taken from a picture of mine, the most used first: {string.Join(", ", look.Colours)}. Use these and shades of them, no other hues."
                    : $"The colours I picked: ground {look.Colours[0]}, words {look.Colours[1]}, main colour {look.Colours[2]}, second colour {look.Colours[3]}. Use these and shades of them, no other hues.");
            var name = AiBrief.Clean(Font.Text, 40);
            if (name.Length > 0) wishes.Add($"The font I picked: {name}.");
            else if (_fonts.FindIndex(f => f.IsChosen) is var i and >= 0) wishes.Add($"The font I picked: {Fonts[i].Wish}.");
            return wishes;
        }
    }

    public void Clear()
    {
        Choose(_colours, null);
        Choose(_fonts, null);
        _picture.Colours = [];
        Font.Text = "";
    }

    /// <returns>False for a picture without any, such as one that is all see-through.</returns>
    public bool TakeColours(BitmapSource picture)
    {
        if (ColoursOf(picture) is not { Count: > 0 } colours) return false;
        _picture.Colours = colours;
        Choose(_colours, _picture);
        return true;
    }

    /// <summary>The colours that make a picture what it is: the most used ones, no two alike, with a strong colour counting more than a grey.</summary>
    internal static IReadOnlyList<string> ColoursOf(BitmapSource picture)
    {
        const int most = 5;
        var pixels = Pixels.From(picture);
        var step = Math.Max(1, (int)Math.Sqrt((double)pixels.Width * pixels.Height / 40_000));
        var seen = new Dictionary<int, (int Count, long R, long G, long B)>();
        var all = 0;
        for (var y = step / 2; y < pixels.Height; y += step)
            for (var x = step / 2; x < pixels.Width; x += step)
            {
                // What shows through is not part of a logo.
                if (pixels.Data[(y * pixels.Width + x) * 4 + 3] < 128) continue;
                var c = pixels.At(x, y);
                var key = c.R >> 4 << 8 | c.G >> 4 << 4 | c.B >> 4;
                var s = seen.GetValueOrDefault(key);
                seen[key] = (s.Count + 1, s.R + c.R, s.G + c.G, s.B + c.B);
                all++;
            }
        var colours = new List<Color>();
        // In a smooth blend no colour is used often.
        var often = seen.Values.Where(s => s.Count >= all * .004).ToArray();
        foreach (var (c, _) in (often.Length > 0 ? often : [.. seen.Values])
            .Select(s => (Colour: Color.FromRgb((byte)(s.R / s.Count), (byte)(s.G / s.Count), (byte)(s.B / s.Count)), s.Count))
            .OrderByDescending(s => s.Count * (1 + 4.0 * (Math.Max(s.Colour.R, Math.Max(s.Colour.G, s.Colour.B)) - Math.Min(s.Colour.R, Math.Min(s.Colour.G, s.Colour.B))) / 255)))
            if (colours.Count < most && colours.All(o => Pixels.Distance(o, c) > 40)) colours.Add(c);
        return [.. colours.Select(Pixels.Hex)];
    }

    private void Add(List<Pick> group, Pick pick)
    {
        pick.Click += (_, _) =>
        {
            // Clicked again, the choice goes back to Fuse.
            Choose(group, pick.IsChosen ? null : pick);
            if (group == _fonts && pick.IsChosen) Font.Text = "";
        };
        group.Add(pick);
        Children.Add(pick);
    }

    private static void Choose(List<Pick> group, Pick? one)
    {
        foreach (var p in group) p.IsChosen = p == one;
    }

    /// <summary>A few colours side by side, or a word in its own letters.</summary>
    internal sealed class Pick : ButtonBase
    {
        private const double High = 34, Swatch = 17;
        private readonly (string Text, FontFamily Face)? _word;
        private IReadOnlyList<string> _colours;
        private bool _isChosen;

        public Pick(IReadOnlyList<string> colours, (string Text, FontFamily Face)? word, string name)
        {
            (_colours, _word) = (colours, word);
            OverridesDefaultStyle = true;
            FocusVisualStyle = null;
            Cursor = Cursors.Hand;
            Margin = new(0, 0, 6, 6);
            AutomationProperties.SetName(this, name);
        }

        public IReadOnlyList<string> Colours
        {
            get => _colours;
            set
            {
                _colours = value;
                InvalidateMeasure();
                InvalidateVisual();
            }
        }

        public bool IsChosen
        {
            get => _isChosen;
            set
            {
                _isChosen = value;
                InvalidateVisual();
            }
        }

        private FormattedText? Word => _word is not { } w || _colours.Count > 0 ? null
            : new(w.Text, Words.Culture, FlowDirection.LeftToRight, new Typeface(w.Face, FontStyles.Normal, FontWeights.Normal, FontStretches.Normal), 15, Ink.Paper, VisualTreeHelper.GetDpi(this).PixelsPerDip);

        protected override Size MeasureOverride(Size constraint) => new(Word is { } word ? word.Width + 20 : _colours.Count * Swatch + 12, High);

        protected override void OnRender(DrawingContext dc)
        {
            var frame = new Rect(1.5, 1.5, ActualWidth - 3, High - 3);
            var isLit = IsMouseOver || IsKeyboardFocused;
            dc.DrawRoundedRectangle(Brushes.Transparent, Ink.Pen(IsChosen ? Ink.Orange : isLit ? Ink.Paper : Ink.Soft, IsChosen ? 3 : 1), frame, 8, 8);
            if (Word is { } word) dc.DrawText(word, new(10, (High - word.Height) / 2));
            foreach (var (i, hex) in _colours.Index()) dc.DrawRectangle(Ink.Solid(MockupArt.Parse(hex)!.Value), null, new Rect(6 + i * Swatch, 7, Swatch, High - 14));
        }

        protected override void OnMouseEnter(MouseEventArgs e) { base.OnMouseEnter(e); InvalidateVisual(); }
        protected override void OnMouseLeave(MouseEventArgs e) { base.OnMouseLeave(e); InvalidateVisual(); }
        protected override void OnIsKeyboardFocusedChanged(DependencyPropertyChangedEventArgs e) { base.OnIsKeyboardFocusedChanged(e); InvalidateVisual(); }
    }
}
