using System.Diagnostics;
using System.IO;
using System.Text;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Pointing;

/// <param name="Color">Used nowhere else in the window, so the control's true place can be found in the picture of the window.</param>
sealed record SampleControl(string Name, Color Color, int X, int Y, int Width, int Height);

/// <summary>The same toolbar, dialog row and list as a WPF window and as a web page, next to a canvas without controls.</summary>
static class Sample
{
    public static readonly Color Canvas = Color.FromRgb(250, 251, 239);
    public const int Width = 1000, Height = 640;
    public static readonly PixelRect CanvasArea = new(420, 130, 540, 420);

    public static readonly IReadOnlyList<SampleControl> Controls = Make();

    private static List<SampleControl> Make()
    {
        string[] icons = ["Save", "Undo", "Redo", "Bold", "Italic", "Underline", "Align left", "Align center", "Align right", "Crop", "Mask", "Color", "Pen", "Eraser", "Shape", "Table",
            "Picture", "Icon", "Chart", "Video", "Link", "Comment", "Symbol", "Equation", "Zoom in", "Zoom out", "Grid", "Ruler"];
        string[] buttons = ["Tải lên", "Chèn ảnh", "Đổi màu nền", "Xuất PDF", "Chia sẻ", "Căn giữa"];
        var all = new List<(string Name, int X, int Y, int W, int H)>();
        // 24 px icons with 4 px gaps: the hardest case for a pointer.
        for (var i = 0; i < icons.Length; i++) all.Add((icons[i], 20 + i * 28, 20, 24, 24));
        for (var i = 0; i < buttons.Length; i++) all.Add((buttons[i], 20 + i * 150, 62, 140, 36));
        for (var i = 0; i < 12; i++) all.Add(($"Layer {i + 1}", 20, 130 + i * 32, 260, 28));
        return [.. all.Select((c, i) => new SampleControl(c.Name, Color.FromRgb((byte)(60 + i % 6 * 30), (byte)(70 + i / 6 * 18), 180), c.X, c.Y, c.W, c.H))];
    }

    public static Window Wpf()
    {
        var panel = new Canvas { Background = Brushes.White, Width = Width, Height = Height };
        foreach (var c in Controls)
        {
            // Border in a template: the standard button draws hover and focus colors.
            var button = new Button { Content = c.Width > 100 ? c.Name : c.Name[..1], Width = c.Width, Height = c.Height, Background = new SolidColorBrush(c.Color), Template = Plain() };
            AutomationProperties.SetName(button, c.Name);
            System.Windows.Controls.Canvas.SetLeft(button, c.X);
            System.Windows.Controls.Canvas.SetTop(button, c.Y);
            panel.Children.Add(button);
        }
        var canvas = new Border { Width = CanvasArea.Width, Height = CanvasArea.Height, Background = new SolidColorBrush(Canvas) };
        System.Windows.Controls.Canvas.SetLeft(canvas, CanvasArea.X);
        System.Windows.Controls.Canvas.SetTop(canvas, CanvasArea.Y);
        panel.Children.Add(canvas);
        return new Window
        {
            Title = "Fuse pointing sample", Content = panel, SizeToContent = SizeToContent.WidthAndHeight, ResizeMode = ResizeMode.NoResize, Left = 100, Top = 60,
            ShowActivated = false, ShowInTaskbar = false, UseLayoutRounding = true,
        };
    }

    private static ControlTemplate Plain()
    {
        var border = new FrameworkElementFactory(typeof(Border));
        border.SetValue(Border.BackgroundProperty, new TemplateBindingExtension(Control.BackgroundProperty));
        var content = new FrameworkElementFactory(typeof(ContentPresenter));
        content.SetValue(FrameworkElement.HorizontalAlignmentProperty, HorizontalAlignment.Center);
        content.SetValue(FrameworkElement.VerticalAlignmentProperty, VerticalAlignment.Center);
        border.AppendChild(content);
        return new ControlTemplate(typeof(Button)) { VisualTree = border };
    }

    /// <param name="heavy">Adds 300 nested cards below the canvas, most of them scrolled out of view, like a web editor's side panels.</param>
    public static string Html(bool heavy)
    {
        var html = new StringBuilder("<!doctype html><meta charset=utf-8><title>Fuse pointing sample</title><style>body{margin:0;background:#fff}button,canvas{position:absolute;border:0;padding:0;font:12px sans-serif}</style>");
        foreach (var c in Controls)
            html.Append($"<button aria-label=\"{c.Name}\" style=\"left:{c.X}px;top:{c.Y}px;width:{c.Width}px;height:{c.Height}px;background:rgb({c.Color.R},{c.Color.G},{c.Color.B})\">{(c.Width > 100 ? c.Name : c.Name[..1])}</button>");
        var a = CanvasArea;
        html.Append($"<canvas width={a.Width} height={a.Height} style=\"left:{a.X}px;top:{a.Y}px;background:rgb({Canvas.R},{Canvas.G},{Canvas.B})\"></canvas>");
        if (heavy)
        {
            html.Append("<div role=list aria-label=Cards style=\"position:absolute;left:20px;top:570px;width:940px;height:60px;overflow:auto\">");
            for (var i = 0; i < 300; i++)
                html.Append($"<div role=listitem>{string.Concat(Enumerable.Repeat("<div role=group>", 6))}<button style=\"position:static\">Card {i}</button><span>Detail {i}</span>{string.Concat(Enumerable.Repeat("</div>", 7))}");
            html.Append("</div>");
        }
        return html.ToString();
    }

    public static Process StartBrowser(string program, string folder, int port)
    {
        var path = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), program);
        var start = new ProcessStartInfo(path) { UseShellExecute = false, WindowStyle = ProcessWindowStyle.Minimized };
        foreach (var argument in (string[])[$"--user-data-dir={folder}", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--disable-sync", "--disable-background-networking",
            "--disable-features=CalculateNativeWinOcclusion,msEdgeSidebarV2", "--force-color-profile=srgb", "--window-position=100,60", "--window-size=1100,820", $"http://127.0.0.1:{port}/"]) start.ArgumentList.Add(argument);
        start.Environment["TEMP"] = start.Environment["TMP"] = folder;
        return Process.Start(start)!;
    }
}
