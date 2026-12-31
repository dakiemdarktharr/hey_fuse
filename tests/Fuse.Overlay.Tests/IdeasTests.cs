using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Ideas;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Tests;

public class IdeasTests
{
    private static readonly string? Pictures = Environment.GetEnvironmentVariable("FUSE_TEST_PICTURES");
    private const string Svg = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 450"><rect x="0" y="0" width="720" height="450" fill="#F4F0E6"/><text x="48" y="190" font-family="Georgia" font-size="64" fill="#000000">Your right hand.</text><rect x="48" y="240" width="150" height="44" fill="#FF5C00"/></svg>""";

    private static IdeasView View(out Border web)
    {
        web = new Border { Background = Brushes.DimGray };
        return new(web, () => { });
    }

    private static void Keep(FrameworkElement view, string name)
    {
        view.Measure(new(1152, 720));
        view.Arrange(new(0, 0, 1152, 720));
        view.UpdateLayout();
        if (Pictures is not { } folder) return;
        var bitmap = new RenderTargetBitmap(1152, 720, 96, 96, PixelFormats.Pbgra32);
        bitmap.Render(view);
        var png = new PngBitmapEncoder { Frames = { BitmapFrame.Create(bitmap) } };
        using var file = File.Create(Path.Combine(folder, name + ".png"));
        png.Save(file);
    }

    [Theory]
    [InlineData(0, 0, 1920, 1200, 384, 240, 1152, 720)]
    [InlineData(-2560, 100, 2560, 1440, -2048, 388, 1536, 864)]
    public void The_window_is_three_fifths_of_the_screen_in_its_middle(int x, int y, int w, int h, int left, int top, int width, int height) =>
        Assert.Equal(new(left, top, width, height), IdeasWindow.Place(new(new(x, y, w, h), new(x, y, w, h), 1.5)));

    [Fact]
    public void Layouts_arrive_one_by_one_and_one_can_be_used() => Ui.Run(() =>
    {
        var view = View(out var web);
        Assert.False(view.Use.IsEnabled);
        Assert.Equal("Drawing layouts…", view.Note);
        for (var i = 1; i < 5; i++) view.Add(new("Layout " + i, "Shows the tool at work before it says a word", Svg));
        view.EndLayouts(null);
        Keep(view, "ideas-layouts");
        Assert.Equal(Visibility.Hidden, web.Visibility);
        Assert.False(view.Use.IsEnabled);
        view.Cards[2].RaiseEvent(new(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Assert.Equal("Layout 3", view.Chosen!.Title);
        Assert.True(view.Use.IsEnabled);
        Keep(view, "ideas-chosen");
        view.Clear();
        Assert.Null(view.Chosen);
        Assert.Empty(view.Cards);
    });

    [Fact]
    public void A_site_opens_while_the_layouts_are_drawn_and_nobody_is_pulled_away_later() => Ui.Run(() =>
    {
        var view = View(out var web);
        var wanted = new List<string>();
        view.SiteWanted += s => wanted.Add(s.For(view.Query).AbsoluteUri);
        view.Search("design tool & more");
        Assert.Equal(["https://dribbble.com/search/design%20tool%20%26%20more"], wanted);
        Assert.True(view.Use.IsEnabled);
        Keep(view, "ideas-site");
        view.Add(new("One", "why", Svg));
        Assert.Equal(1, view.Tab);
        Assert.Equal(Visibility.Visible, web.Visibility);
    });

    [Fact]
    public void Another_search_opens_its_own_page_also_in_the_tab_in_front()
    {
        var (first, second) = (DesignSite.All[0], DesignSite.All[1]);
        var pages = new SitePages();
        Assert.Contains("bakery", pages.Open(first, null, "bakery").AbsoluteUri);
        // Back in a tab, the user is where they left it.
        Uri left = new("https://example.com/shot/1");
        pages.Open(second, left, "bakery");
        Assert.Equal(left, pages.Open(first, new("https://example.com/2"), "bakery"));
        pages.Forget();
        Assert.Contains("bank", pages.Open(first, left, "bank").AbsoluteUri);
        Assert.Contains("bank", pages.Open(second, null, "bank").AbsoluteUri);
    }

    [Fact]
    public void Why_no_layouts_came_is_still_said_after_looking_at_a_site() => Ui.Run(() =>
    {
        var view = View(out _);
        view.Search("bakery");
        view.EndLayouts("No layouts came.");
        void Pick(int tab) => OverlayTests.All<PaperButton>(view).First(b => b.Text == (tab == 0 ? Words.Get("IdeasLayouts") : DesignSite.All[tab - 1].Name)).RaiseEvent(new(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Pick(2);
        Assert.Equal(Words.Get("IdeasHint"), view.Note);
        Pick(0);
        Assert.Equal("No layouts came.", view.Note);
        view.Clear();
        Assert.Equal(Words.Get("IdeasDrawing"), view.Note);
    });

    [Fact]
    public void A_picture_without_colours_is_not_a_choice_and_a_smooth_blend_has_some() => Ui.Run(() =>
    {
        var view = View(out _);
        Assert.False(view.Look.TakeColours(BitmapSource.Create(64, 64, 96, 96, PixelFormats.Bgra32, null, new byte[64 * 64 * 4], 64 * 4)));
        Assert.Empty(view.Look.Wishes);
        var blend = new byte[256 * 256 * 4];
        for (var i = 0; i < 256 * 256; i++) (blend[i * 4 + 1], blend[i * 4 + 2], blend[i * 4 + 3]) = ((byte)(i / 256), (byte)(i % 256), 255);
        Assert.True(view.Look.TakeColours(BitmapSource.Create(256, 256, 96, 96, PixelFormats.Bgra32, null, blend, 256 * 4)));
        Assert.Contains("#", Assert.Single(view.Look.Wishes));
    });

    [Fact]
    public void Colours_and_a_font_can_be_picked_and_what_is_left_alone_is_not_said() => Ui.Run(() =>
    {
        var view = View(out _);
        view.Add(new("One", "why", Svg));
        void Click(string id) => view.Look.Picks.Single(p => System.Windows.Automation.AutomationProperties.GetAutomationId(p) == id).RaiseEvent(new(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Assert.Empty(view.Look.Wishes);
        Click("LookColours2");
        Click("FontSlab");
        Keep(view, "ideas-look");
        Assert.Equal(2, view.Look.Wishes.Count);
        Assert.Contains("ground #E3ECF2, words #1B2A41", view.Look.Wishes[0]);
        Assert.Contains("a slab serif", view.Look.Wishes[1]);
        view.Look.Font.Text = "Archivo Narrow";
        Assert.Equal("The font I picked: Archivo Narrow.", view.Look.Wishes[1]);
        // Clicked again, the colours are Fuse's to choose.
        Click("LookColours2");
        Assert.Single(view.Look.Wishes);
        view.Look.TakeColours(BitmapFrame.Create(new MemoryStream(PagePicture.Render(Svg)), BitmapCreateOptions.None, BitmapCacheOption.OnLoad));
        Assert.Contains("#F4F0E6", view.Look.Wishes[0]);
        Assert.Contains("#FF5C00", view.Look.Wishes[0]);
        Keep(view, "ideas-look-picture");
        Assert.Equal(Fuse.Overlay.Drawing.Ink.Paper, view.Look.Font.Foreground);
        view.Clear();
        Assert.Empty(view.Look.Wishes);
    });

    [Theory]
    [InlineData("https://dribbble.com/x", true)]
    [InlineData("http://a.example", true)]
    [InlineData("file:///C:/Windows/win.ini", false)]
    [InlineData("javascript:alert(1)", false)]
    [InlineData("ms-settings:", false)]
    [InlineData("", false)]
    public void Only_web_pages_open(string address, bool opens) => Assert.Equal(opens, IdeasWindow.IsWeb(address));

    [Fact]
    public void A_loop_takes_only_its_part_of_the_page() => Ui.Run(() =>
    {
        var page = PagePicture.Render(Svg);
        // Shown at twice its size, from 100,100.
        var part = IdeasWindow.Part(page, new(100, 100, 1440, 900), new(196, 580, 300, 88))!;
        var image = BitmapFrame.Create(new MemoryStream(part), BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
        Assert.Equal((150, 44), (image.PixelWidth, image.PixelHeight));
        Assert.Equal(Color.FromRgb(0xFF, 0x5C, 0), Ui.At(image, 75, 22));
        Assert.Null(IdeasWindow.Part(page, new(100, 100, 1440, 900), new(0, 0, 50, 50)));
    });

    [Fact]
    public void A_page_is_drawn_at_its_own_size() => Ui.Run(() =>
    {
        var image = BitmapFrame.Create(new MemoryStream(PagePicture.Render(Svg)), BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
        Assert.Equal((720, 450), (image.PixelWidth, image.PixelHeight));
        Assert.Equal(Color.FromRgb(0xFF, 0x5C, 0), Ui.At(image, 100, 260));
    });

    [Fact]
    public void Fuses_artwork_is_plain_shapes_in_the_approved_colours() => Ui.Run(() =>
    {
        foreach (var (name, svg) in new[] { ("mascot", PagePicture.Mascot), ("logo", PagePicture.Logo), ("wink", PagePicture.Plain("tia.wink.svg")), ("surprised", PagePicture.Plain("tia.surprised.svg")) })
        {
            Assert.DoesNotContain("style", svg);
            Assert.DoesNotContain("class", svg);
            Assert.DoesNotContain("<text", svg);
            foreach (var old in new[] { "#43160A", "#FF7417", "#FFC93C", "#F3E9DC", "#B4552A" }) Assert.DoesNotContain(old, svg);
            Assert.Contains("#FF5C00", svg);
            var png = PagePicture.Render(svg);
            if (Pictures is { } folder) File.WriteAllBytes(Path.Combine(folder, $"fuse-{name}.png"), png);
        }
    });
}
