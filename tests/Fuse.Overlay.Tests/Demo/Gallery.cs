using System.Globalization;
using System.IO;
using System.Windows;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Offscreen;

namespace Fuse.Overlay.Demo;

/// <summary>Draws every state into picture files, without showing a window.</summary>
internal static class Gallery
{
    public static void Render(string folder)
    {
        Directory.CreateDirectory(folder);
        Moods(Path.Combine(folder, "moods.png"));
        Marks(Path.Combine(folder, "marks.png"));
        Pointing(Path.Combine(folder, "pointing.png"));
    }

    /// <summary>A light page with a dark half, because marks must show on both.</summary>
    public static void Page(DrawingContext dc, Rect area)
    {
        dc.DrawRectangle(Brushes.White, null, area);
        dc.DrawRectangle(new SolidColorBrush(Color.FromRgb(0x20, 0x24, 0x2C)), null, new Rect(area.Width / 2, 0, area.Width / 2, area.Height));
    }

    private static void Moods(string path)
    {
        var moods = Enum.GetValues<MascotMood>().Where(m => m != MascotMood.Hidden).ToArray();
        var monitor = OffscreenStage.Screen(moods.Length * 260, 620, 2);
        var scene = new DrawingVisual();
        using (var dc = scene.RenderOpen())
        {
            dc.DrawRectangle(new SolidColorBrush(Color.FromRgb(0xDE, 0xDF, 0xD8)), null, new Rect(0, 0, monitor.Bounds.Width, 310));
            dc.DrawRectangle(new SolidColorBrush(Color.FromRgb(0x20, 0x24, 0x2C)), null, new Rect(0, 310, monitor.Bounds.Width, 310));
            for (var i = 0; i < moods.Length; i++)
                for (var row = 0; row < 2; row++)
                {
                    var stage = new OffscreenStage(OffscreenStage.Screen(260, 310, 2)) { Cursor = new(50, 130) };
                    using var layer = new ScreenLayer(stage);
                    layer.SetMood(moods[i]);
                    layer.MoveTia(new(54, 130));
                    if (row == 1) layer.Tia.Seek(Rig.For(moods[i]), TimeSpan.FromMilliseconds(400));
                    dc.DrawImage(stage.Picture(stage.Monitors[0], (_, _) => { }), new Rect(i * 260, row * 310, 260, 310));
                }
        }
        var image = new System.Windows.Media.Imaging.RenderTargetBitmap(monitor.Bounds.Width, 620, 96, 96, PixelFormats.Pbgra32);
        image.Render(scene);
        OffscreenStage.Save(image, path);
    }

    private static void Marks(string path)
    {
        var monitor = OffscreenStage.Screen(1400, 800, 1.25);
        var stage = new OffscreenStage(monitor) { Cursor = new(640, 560) };
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Listening);
        layer.SetGlow(true);
        layer.AddTrail([.. Enumerable.Range(0, 130).Select(i => i * Math.PI * 2 / 138 - 1).Select(a => new PixelPoint(640 + (int)(130 * Math.Cos(a) + 8 * Math.Cos(3 * a)), 560 + (int)(90 * Math.Sin(a))))]);
        for (var half = 0; half < 2; half++)
        {
            var x = half * 700;
            var marks = Enum.GetValues<MarkKind>().Select((kind, i) => new CanvasMark(kind, new(x + 60 + i % 3 * 220, 80 + i / 3 * 190, 120, 40), kind == MarkKind.Note ? "Giữ khoảng cách này bằng mép trái của tiêu đề" : "Nhãn " + (i + 1), null));
            if (half == 1) layer.ShowMarks([.. layer.Marks, .. marks]);
            else layer.ShowMarks([.. marks]);
        }
        OffscreenStage.Save(stage.Picture(monitor, Page), path);
        layer.SetGlow(false);
    }

    private static void Pointing(string path)
    {
        var monitor = OffscreenStage.Screen(1400, 800, 1.5);
        var all = new DrawingVisual();
        using (var dc = all.RenderOpen())
        {
            PixelRect[] targets = [new(300, 200, 140, 48), new(1200, 120, 140, 48), new(200, 640, 140, 48), new(1180, 640, 140, 48)];
            for (var i = 0; i < targets.Length; i++)
            {
                var stage = new OffscreenStage(monitor);
                using var layer = new ScreenLayer(stage);
                layer.SetMood(MascotMood.Talking);
                layer.PointAtAsync(targets[i], "Bấm vào Align", default).GetAwaiter().GetResult();
                var target = targets[i];
                dc.DrawImage(stage.Picture(monitor, (d, area) =>
                {
                    Page(d, area);
                    d.DrawRectangle(Brushes.Gray, null, new Rect(target.X, target.Y, target.Width, target.Height));
                    d.DrawText(new FormattedText("Align", CultureInfo.InvariantCulture, FlowDirection.LeftToRight, new Typeface("Segoe UI"), 22, Brushes.White, 1), new Point(target.X + 38, target.Y + 8));
                }), new Rect(i % 2 * 700, i / 2 * 400, 700, 400));
            }
        }
        var image = new System.Windows.Media.Imaging.RenderTargetBitmap(1400, 800, 96, 96, PixelFormats.Pbgra32);
        image.Render(all);
        OffscreenStage.Save(image, path);
    }
}
