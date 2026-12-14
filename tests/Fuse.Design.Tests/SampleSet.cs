using System.Globalization;
using System.IO;
using System.Runtime.CompilerServices;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;

namespace Fuse.Design.Tests;

/// <param name="Bounds">x, y, w, h in the picture's pixels.</param>
/// <param name="Measurable">"contrast" or "alignment" when pixel measurement alone must find it.</param>
public sealed record KnownFlaw(string Id, string Description, string Severity, int[] Bounds, string? Measurable = null);
public sealed record Sample(string File, string Kind, string Request, List<KnownFlaw> Flaws);

/// <summary>
/// Self-drawn pictures with deliberate mistakes, so a review can be scored. The committed PNGs are the reference;
/// run the tests with FUSE_REGEN_SAMPLES=1 to draw them again after changing this file.
/// </summary>
internal static class SampleSet
{
    public static readonly JsonSerializerOptions Json = new()
    { WriteIndented = true, PropertyNamingPolicy = JsonNamingPolicy.CamelCase, Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping };

    public static string Folder => Path.Combine(AppContext.BaseDirectory, "Samples");
    public static string SourceFolder([CallerFilePath] string here = "") => Path.Combine(Path.GetDirectoryName(here)!, "Samples");

    public static List<Sample> Load() => JsonSerializer.Deserialize<List<Sample>>(File.ReadAllText(Path.Combine(Folder, "samples.json")), Json)!;

    public static Screenshot Screenshot(byte[] png)
    {
        var frame = BitmapFrame.Create(new MemoryStream(png), BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
        return new Screenshot(png, frame.PixelWidth, frame.PixelHeight, new PixelRect(0, 0, frame.PixelWidth, frame.PixelHeight));
    }

    public static List<(Sample Sample, byte[] Png)> Draw() =>
    [
        Poster(), Form(), DenseSlide(), Dialog(), Photo(), Illustration(), CrowdedPoster(), Logo(), Clean(),
    ];

    private static (Sample, byte[]) Poster()
    {
        var p = new Pen2(600, 800, "#FFFFFF");
        p.Text("ĐÊM NHẠC MÙA HÈ", 40, 60, 48, "#1A1A2E", bold: true);
        p.Box(40, 150, 520, 360, "#2E5EAA");
        var date = p.Text("Thứ Bảy 20/06 - 19:00 - Công viên Gia Định", 40, 560, 20, "#C4C4C4");
        p.Text("Vào cửa tự do cho sinh viên", 40, 620, 22, "#333333");
        var cta = p.Text("đăng ký tại fuse.example", 40, 750, 11, "#555555");
        return p.Done("poster-event", "poster", "Poster này cần sửa gì?",
            Flaw("faint-date", "Date and place are light grey on white and nearly invisible.", "critical", date, "contrast"),
            Flaw("weak-cta", "The call to action is tiny and reads as a footnote.", "major", cta));
    }

    private static (Sample, byte[]) Form()
    {
        var p = new Pen2(800, 600, "#F5F6F8");
        p.Text("Tạo tài khoản", 80, 40, 32, "#111827", bold: true);
        p.Text("Họ và tên", 80, 120, 16, "#111827");
        p.Box(80, 150, 440, 44, "#FFFFFF", "#6B7280");
        p.Text("Email của bạn", 80, 220, 16, "#111827");
        var shifted = p.Box(91, 250, 440, 44, "#FFFFFF", "#6B7280");
        var hint = p.Text("Mật khẩu tối thiểu 8 ký tự", 80, 312, 14, "#B9BDC6");
        var error = p.Text("Lỗi 0x80070057: tham số không hợp lệ.", 80, 350, 15, "#B91C1C");
        var first = p.Box(80, 410, 180, 48, "#2563EB");
        p.Text("Tạo tài khoản", 116, 423, 16, "#FFFFFF");
        var second = p.Box(280, 410, 180, 48, "#2563EB");
        p.Text("Hủy bỏ", 345, 423, 16, "#FFFFFF");
        return p.Done("ui-form", "ui", "Màn hình đăng ký này có lỗi usability nào?",
            Flaw("misaligned-field", "The email field starts 11 px to the right of everything else.", "minor", shifted, "alignment"),
            Flaw("faint-hint", "The password hint is too light to read.", "major", hint, "contrast"),
            Flaw("cryptic-error", "The error shows a code and does not say which field or how to fix it.", "major", error),
            Flaw("two-primaries", "Cancel looks exactly as important as the main button.", "major", Union(first, second)));
    }

    private static (Sample, byte[]) DenseSlide()
    {
        var p = new Pen2(1280, 720, "#FFFFFF");
        p.Text("Kết quả quý 3", 60, 30, 40, "#111111", bold: true);
        string[] lines =
        [
            "Trong quý 3, đội ngũ của chúng tôi đã triển khai rất nhiều hoạt động khác nhau nhằm cải thiện trải nghiệm",
            "người dùng, bao gồm việc thiết kế lại trang chủ, tối ưu quy trình thanh toán và bổ sung thêm tính năng tìm kiếm.",
            "Doanh thu quý 1 đạt 1,2 tỷ đồng, quý 2 đạt 1,5 tỷ đồng và quý 3 đạt 2,1 tỷ đồng, tăng 40% so với quý trước.",
            "Tỷ lệ bỏ giỏ hàng giảm từ 68% xuống còn 54%, thời gian tải trang giảm từ 4,2 giây xuống còn 1,9 giây.",
            "Bên cạnh đó, số lượng phản hồi tích cực từ khách hàng cũng tăng lên đáng kể so với cùng kỳ năm ngoái.",
            "Trong quý tới, chúng tôi dự kiến sẽ tiếp tục mở rộng sang thị trường miền Trung và tuyển thêm nhân sự.",
            "Ngoài ra, chúng tôi cũng sẽ nghiên cứu thêm về ứng dụng di động và chương trình khách hàng thân thiết.",
        ];
        var first = p.Text(lines[0], 60, 120, 19, "#222222");
        var last = first;
        for (var i = 1; i < 21; i++) last = p.Text(lines[i % lines.Length], 60, 120 + i * 27, 19, "#222222");
        var body = Union(first, last) with { Width = 1160 };
        return p.Done("slide-dense", "slide", "Rút gọn slide này ít chữ hơn.",
            Flaw("wall-of-text", "One solid block of repeated sentences; no hierarchy and too much to read.", "critical", body),
            Flaw("numbers-in-prose", "Revenue over three quarters is buried in text instead of a chart.", "major", new Rect(60, 174, 1000, 27)));
    }

    private static (Sample, byte[]) Dialog()
    {
        var p = new Pen2(640, 320, "#FFFFFF");
        var title = p.Text("Thao tác thất bại", 32, 28, 24, "#111111", bold: true);
        var message = p.Text("Đã xảy ra lỗi không xác định (ERR_UPLOAD_42).", 32, 90, 17, "#222222");
        var a = p.Box(360, 240, 110, 44, "#E5E7EB");
        p.Text("OK", 402, 251, 17, "#111111");
        var b = p.Box(490, 240, 110, 44, "#E5E7EB");
        p.Text("Không", 521, 251, 17, "#111111");
        return p.Done("microcopy-dialog", "microcopy", "Viết lại nội dung hộp thoại này cho dễ hiểu.",
            Flaw("vague-message", "Says neither what failed nor what to do, and shows an internal code.", "critical", Union(title, message)),
            Flaw("unclear-buttons", "\"OK\" and \"Không\" do not say what either button does.", "major", Union(a, b)));
    }

    private static (Sample, byte[]) Photo()
    {
        var p = new Pen2(1200, 800, "#9CC7F0");
        p.Polygon("#3E7C4F", new(0, 330), new(1200, 450), new(1200, 800), new(0, 800));
        p.Circle(220, 170, 60, "#FFE27A");
        p.Circle(1185, 430, 55, "#C98F6B");
        p.Box(1130, 480, 70, 320, "#B23A48");
        p.Box(380, 610, 90, 60, "#E7E2D8");
        return p.Done("photo-landscape", "photo", "Nhận xét bố cục ảnh này, nên sửa gì trước?",
            Flaw("tilted-horizon", "The horizon drops about 6 degrees to the right.", "major", new Rect(0, 330, 1200, 120)),
            Flaw("cut-subject", "The person is cut off by the right edge of the frame.", "critical", new Rect(1130, 375, 70, 425)));
    }

    private static (Sample, byte[]) Illustration()
    {
        var p = new Pen2(800, 800, "#4F6D8F");
        p.Circle(400, 280, 110, "#5B7699");
        p.Box(300, 390, 200, 260, "#58708F");
        p.Circle(365, 260, 12, "#4A6486");
        p.Circle(435, 260, 12, "#4A6486");
        p.Circle(120, 120, 70, "#FFD23F");
        p.Circle(680, 690, 60, "#FF5A5F");
        return p.Done("illustration-character", "illustration", "Minh họa này nên chỉnh gì để nhân vật nổi bật?",
            Flaw("lost-silhouette", "The character is almost the same color and value as the background.", "critical", new Rect(290, 170, 220, 480)),
            Flaw("competing-accents", "Two bright dots in the corners pull the eye away from the character.", "major", new Rect(50, 50, 140, 140)));
    }

    private static (Sample, byte[]) CrowdedPoster()
    {
        var p = new Pen2(600, 800, "#FFF200");
        var a = p.Text("SIÊU SALE CUỐI NĂM", 2, 0, 52, "#E60000", bold: true);
        var b = p.Text("GIẢM SỐC 50% HÔM NAY", 1, 66, 46, "#0033CC", bold: true);
        p.Text("MUA NGAY KẺO LỠ!!!", 3, 126, 52, "#008000", bold: true);
        p.Box(0, 200, 300, 300, "#FF00AA");
        p.Box(300, 200, 300, 300, "#00B7FF");
        p.Text("FREESHIP TOÀN QUỐC", 4, 505, 50, "#7A00CC", bold: true);
        p.Text("QUÀ TẶNG KHỦNG - SỐ LƯỢNG CÓ HẠN", 2, 575, 31, "#FF6600", bold: true);
        var shop = p.Text("Shop Mây, 12 Lê Lợi, hotline 0900 000 000", 2, 786, 12, "#111111");
        return p.Done("poster-crowded", "poster", "Vì sao poster này rối và sắp lại thế nào?",
            Flaw("no-focal-point", "Several headlines of the same size and different colors compete.", "critical", Union(a, b) with { Height = 190 }),
            Flaw("no-margins", "Text and blocks run into the edges.", "major", new Rect(0, 0, 600, 800)),
            Flaw("tiny-contact", "The shop address is squeezed against the bottom edge and hard to read.", "major", shop));
    }

    private static (Sample, byte[]) Logo()
    {
        var p = new Pen2(600, 400, "#FFFFFF");
        for (var i = 0; i < 14; i++) p.Ring(300, 140, 20 + i * 5, "#C9A227", 0.6);
        var name = p.Text("tiệm bánh nhà gạo", 225, 260, 18, "#D9C77E");
        return p.Done("logo-thin", "logo", "Logo này dùng được chưa?",
            Flaw("hairline-mark", "The hairline rings disappear or turn to mush when the logo is small.", "major", new Rect(215, 55, 170, 170)),
            Flaw("faint-name", "The shop name is pale gold on white.", "critical", name, "contrast"));
    }

    private static (Sample, byte[]) Clean()
    {
        var p = new Pen2(800, 500, "#FFFFFF");
        p.Text("Gói Cơ bản", 80, 64, 36, "#111827", bold: true);
        p.Text("Dành cho một người mới bắt đầu.", 80, 140, 18, "#374151");
        p.Text("Lưu tối đa 20 dự án.", 80, 190, 18, "#374151");
        p.Text("Xuất PNG và PDF không giới hạn.", 80, 240, 18, "#374151");
        p.Box(80, 340, 240, 56, "#1D4ED8");
        p.Text("Dùng thử miễn phí", 122, 356, 18, "#FFFFFF");
        return p.Done("ui-clean", "ui", "Đánh giá thẻ giá này.");
    }

    private static KnownFlaw Flaw(string id, string description, string severity, Rect r, string? measurable = null) =>
        new(id, description, severity, [(int)r.X, (int)r.Y, (int)Math.Ceiling(r.Width), (int)Math.Ceiling(r.Height)], measurable);

    private static Rect Union(Rect a, Rect b) => Rect.Union(a, b);

    /// <summary>Draws at 96 DPI, so one unit is one pixel.</summary>
    private sealed class Pen2
    {
        private readonly int _width, _height;
        private readonly DrawingVisual _visual = new();
        private readonly DrawingContext _draw;

        public Pen2(int width, int height, string background)
        {
            (_width, _height) = (width, height);
            _draw = _visual.RenderOpen();
            Box(0, 0, width, height, background);
        }

        private static SolidColorBrush Brush(string hex) => new((Color)ColorConverter.ConvertFromString(hex));

        public Rect Box(double x, double y, double w, double h, string fill, string? stroke = null)
        {
            var box = new Rect(x, y, w, h);
            _draw.DrawRectangle(Brush(fill), stroke is null ? null : new Pen(Brush(stroke), 1), box);
            return box;
        }

        public void Circle(double x, double y, double r, string fill) => _draw.DrawEllipse(Brush(fill), null, new Point(x, y), r, r);

        public void Ring(double x, double y, double r, string stroke, double thickness) =>
            _draw.DrawEllipse(null, new Pen(Brush(stroke), thickness), new Point(x, y), r, r);

        public void Polygon(string fill, params Point[] points)
        {
            var figure = new PathFigure(points[0], points.Skip(1).Select(p => new LineSegment(p, true)), true);
            _draw.DrawGeometry(Brush(fill), null, new PathGeometry([figure]));
        }

        public Rect Text(string value, double x, double y, double size, string color, bool bold = false)
        {
            var text = new FormattedText(value, CultureInfo.InvariantCulture, FlowDirection.LeftToRight,
                new Typeface(new FontFamily("Segoe UI"), FontStyles.Normal, bold ? FontWeights.Bold : FontWeights.Normal, FontStretches.Normal),
                size, Brush(color), 1.0);
            _draw.DrawText(text, new Point(x, y));
            return new Rect(x, y, Math.Min(text.Width, _width - x), Math.Min(text.Height, _height - y));
        }

        public (Sample, byte[]) Done(string name, string kind, string request, params KnownFlaw[] flaws)
        {
            _draw.Close();
            var bitmap = new RenderTargetBitmap(_width, _height, 96, 96, PixelFormats.Pbgra32);
            bitmap.Render(_visual);
            var encoder = new PngBitmapEncoder();
            encoder.Frames.Add(BitmapFrame.Create(bitmap));
            using var png = new MemoryStream();
            encoder.Save(png);
            return (new Sample(name + ".png", kind, request, [.. flaws]), png.ToArray());
        }
    }
}
