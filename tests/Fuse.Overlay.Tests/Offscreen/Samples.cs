using System.IO;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;

namespace Fuse.Overlay.Offscreen;

/// <summary>Made-up answers, so every state can be seen without an AI.</summary>
internal static class Samples
{
    public const string Reply = "Chữ chân trang **quá nhạt** và hai dòng bị lệch nhau. Nên sửa hai chỗ này trước khi đổi bố cục.";

    /// <summary>A capture of a 400 x 300 area in the upper left of the screen, at its real size.</summary>
    public static readonly Screenshot Region = new([], 400, 300, new(40, 40, 400, 300));

    private static string Svg(string body) => $"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 160 100\"><rect width=\"160\" height=\"100\" fill=\"#dde2cd\"/>{body}</svg>";

    public static readonly DesignReview Review = new(
        [
            new("Hai cột", "Chữ và hình cạnh nhau, đọc một lượt từ trái sang phải.", Svg("<rect x=\"18\" y=\"18\" width=\"52\" height=\"62\" fill=\"#414b3c\"/><circle cx=\"112\" cy=\"49\" r=\"28\" fill=\"#a6b66c\"/>")),
            new("Canh giữa", "Tiêu đề là điểm nhìn đầu tiên.", Svg("<g transform=\"translate(32 14)\"><rect width=\"96\" height=\"20\" fill=\"#414b3c\"/><circle cx=\"48\" cy=\"52\" r=\"20\" fill=\"#a6b66c\"/></g>")),
            new("Chữ lớn", "Hợp khi xem từ xa.", "<svg viewBox='0 0 10 10'><path d='M1 q'/></svg>"),
        ],
        [new("Xanh lá", [new("#EFEEE5", "Nền"), new("#373D36", "Text"), new("#C7D27B", "Nhấn"), new("#A6B66C", "Phụ")], "Dịu, đủ tương phản.")],
        [new("Chữ chân trang quá nhạt", "Tăng độ tương phản", FlawSeverity.Major, new(30, 240, 140, 24)), new("Hai dòng chân trang bị lệch", "Căn cùng một hàng", FlawSeverity.Minor, new(230, 236, 130, 24))]);

    /// <summary>One flaw of each severity, two with a reason.</summary>
    public static readonly DesignReview Critique = new([], [],
    [
        new("Tiêu đề chìm vào ảnh nền", "Đặt chữ lên một mảng tối", FlawSeverity.Critical, new(30, 120, 200, 40), "Người xem không đọc được thông điệp chính."),
        new("Chữ chân trang quá nhạt", "Tăng độ tương phản", FlawSeverity.Major, new(30, 240, 140, 24)),
        new("Hai dòng chân trang bị lệch", "Căn cùng một hàng", FlawSeverity.Minor, new(230, 236, 130, 24), "Mắt thấy hai khối thay vì một."),
    ]);

    /// <summary>The same review as the Brain sends it: flaws, palettes, then one layout at a time, each time with all that came before.</summary>
    public static IReadOnlyList<DesignReview> Parts { get; } =
    [
        Review with { Palettes = [], Ideas = [] },
        .. Enumerable.Range(0, 5).Select(count => Review with { Ideas = [.. Review.Ideas.Append(new("Một ảnh lớn phủ kín nền", "Hợp khi ảnh đủ đẹp để tự kể chuyện.", Svg("<rect x=\"12\" y=\"64\" width=\"70\" height=\"22\" fill=\"#414b3c\"/>"))).Take(count)] }),
    ];

    public static readonly CommandEntry[] Commands =
    [
        new("review", "Nhận xét cửa sổ này", ["review", "review"], 1),
        new("undo", "Undo", ["undo", "undo"], 2),
        new("settings", "Settings", ["settings", "settings"]),
        new("diagnose", "Diagnostics", ["diagnose", "diagnose", "debug"]),
    ];

    public static readonly DiagnosticRow[] Checks =
    [
        new("version", "Fuse 0.3.0", false),
        new("keys", "Phím tắt đang nghe", false),
        new("claude", "Claude Code chưa đăng nhập. Bấm để mở trang đăng nhập.", true, "openClaude"),
        new("voice", "Giọng nói: đang tải 41%", false),
        new("mic", "Microphone: say something", false, "testMic"),
        new("screen", "1 màn hình, 100%", false),
    ];

    public static readonly EditPlan Plan = new("Sửa chân trang", DesignApp.PowerPoint,
        [new("Tăng tương phản chữ chân trang", "set_font", new Dictionary<string, string> { ["shape"] = "#7", ["color"] = "#252421" }), new("Căn thẳng hai dòng chân trang", "place", new Dictionary<string, string> { ["shape"] = "#8", ["x"] = "48", ["y"] = "496" })]);

    /// <summary>A slide whose title is faint on the photo, or readable on a dark band once fixed.</summary>
    public static Screenshot Slide(bool isFixed)
    {
        const int width = 360, height = 220;
        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen())
        {
            dc.DrawRectangle(new LinearGradientBrush(Colors.LightSteelBlue, Colors.Khaki, 30), null, new Rect(0, 0, width, height));
            dc.DrawEllipse(Brushes.OrangeRed, null, new Point(260, 140), 50, 50);
            if (isFixed) dc.DrawRectangle(new SolidColorBrush(Color.FromRgb(0x2B, 0x2A, 0x27)), null, new Rect(20, 30, 230, 50));
            var title = new FormattedText("Ra mắt mùa thu", System.Globalization.CultureInfo.InvariantCulture, FlowDirection.LeftToRight, new Typeface("Segoe UI"), 28, isFixed ? Brushes.White : new SolidColorBrush(Color.FromRgb(0xE4, 0xE8, 0xEC)), 1);
            dc.DrawText(title, new Point(32, 36));
        }
        var image = new RenderTargetBitmap(width, height, 96, 96, PixelFormats.Pbgra32);
        image.Render(visual);
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(image));
        using var stream = new MemoryStream();
        encoder.Save(stream);
        return new(stream.ToArray(), width, height, new(80, 80, width, height));
    }

    /// <summary>A pricing page rebuilt from an 800 x 500 capture: a card with words and a button, and a photo kept from the capture.</summary>
    public static Mockup Pricing(int width = 800, int height = 500) => new(new(Picture(width, height), width, height, new(100, 100, width, height)), "#F4F0E6",
    [
        new("bg", MockupKind.Box, new(0, 0, width, height), null, "#F4F0E6"),
        new("line", MockupKind.Line, new(40, 90, 720, 2), null, "#252421"),
        new("title", MockupKind.Title, new(40, 30, 400, 48), "Bảng giá", null, "#252421", 36, Bold: true),
        new("card", MockupKind.Box, new(40, 110, 340, 300), null, "#FFFFFF", CornerRadius: 16),
        new("text", MockupKind.Text, new(64, 140, 300, 60), "Gói cơ bản cho nhóm nhỏ, đủ cho năm người.", null, "#252421", 18),
        new("button", MockupKind.Button, new(64, 330, 160, 48), "Mua ngay", "#FF5C00", "#FFFFFF", 18, 10),
        new("photo", MockupKind.Image, new(420, 110, 340, 300), "Ảnh đội ngũ", CornerRadius: 16, UsesSourcePixels: true),
    ], ["#FF5C00", "#252421", "#F4F0E6"]);

    /// <summary>What a review found on <see cref="Pricing"/>, in its image pixels.</summary>
    public static readonly DesignFlaw[] PricingFlaws =
    [
        new("Nút mua quá nhỏ", "Tăng nút lên cao 56 px và rộng hơn chữ", FlawSeverity.Critical, new(64, 330, 160, 48), "Khó bấm trên màn cảm ứng."),
        new("Tiêu đề sát đường kẻ", "Chừa 24 px dưới tiêu đề", FlawSeverity.Major, new(40, 30, 400, 48)),
        new("Chữ mô tả hơi nhạt", "Dùng màu than đậm hơn", FlawSeverity.Minor, new(64, 140, 300, 60), "Độ tương phản 3.9:1."),
    ];

    public static byte[] Picture(int width = 320, int height = 200)
    {
        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen())
        {
            dc.DrawRectangle(new LinearGradientBrush(Colors.SteelBlue, Colors.Khaki, 60), null, new Rect(0, 0, width, height));
            dc.DrawEllipse(Brushes.OrangeRed, null, new Point(width * .6, height * .5), height * .25, height * .25);
        }
        var image = new RenderTargetBitmap(width, height, 96, 96, PixelFormats.Pbgra32);
        image.Render(visual);
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(image));
        using var stream = new MemoryStream();
        encoder.Save(stream);
        return stream.ToArray();
    }

    internal sealed class Settings(FuseSettings current) : ISettingsStore
    {
        public FuseSettings Current { get; private set; } = current;
        public Exception? Failure { get; set; }
        public event Action<FuseSettings>? Changed;

        public Task SaveAsync(FuseSettings settings, CancellationToken ct = default)
        {
            if (Failure is not null) return Task.FromException(Failure);
            Current = settings;
            Changed?.Invoke(settings);
            return Task.CompletedTask;
        }
    }
}
