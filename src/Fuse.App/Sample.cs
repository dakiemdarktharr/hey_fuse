using System.IO;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;

namespace Fuse.App;

/// <summary>A small drawn poster with known problems, so the review can be shown without a screenshot or a call to Claude.</summary>
internal static class Sample
{
    public const int Width = 480, Height = 320;

    private static readonly (int X, int Y, int W, int H, uint Color)[] Blocks =
    [
        (40, 40, 260, 36, 0x373D36),  // title
        (300, 96, 140, 150, 0xA6B66C), // picture
        (40, 100, 200, 14, 0x55584F),  // body line
        (47, 124, 200, 14, 0x55584F),  // body line, 7 px out of line
        (40, 148, 160, 14, 0x55584F),  // body line
        (40, 280, 200, 12, 0xDDD8CC),  // footer, nearly the background
    ];

    /// <param name="place">Where on the desktop the picture is shown, in screen pixels.</param>
    public static Screenshot Picture(PixelRect place)
    {
        var pixels = new byte[Width * Height * 4];
        Fill(0, 0, Width, Height, 0xEFEEE5);
        foreach (var (x, y, w, h, color) in Blocks) Fill(x, y, w, h, color);

        var bitmap = BitmapSource.Create(Width, Height, 96, 96, PixelFormats.Bgr32, null, pixels, Width * 4);
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(bitmap));
        using var png = new MemoryStream();
        encoder.Save(png);
        return new Screenshot(png.ToArray(), Width, Height, place with { Width = Width, Height = Height });

        void Fill(int left, int top, int w, int h, uint rgb)
        {
            for (var y = top; y < top + h; y++)
                for (var x = left; x < left + w; x++)
                {
                    var i = (y * Width + x) * 4;
                    (pixels[i], pixels[i + 1], pixels[i + 2]) = ((byte)rgb, (byte)(rgb >> 8), (byte)(rgb >> 16));
                }
        }
    }

    public static DesignReview Review(UiLanguage language)
    {
        var vi = language == UiLanguage.Vietnamese;
        string T(string v, string e) => vi ? v : e;
        DesignFlaw[] flaws =
        [
            new(T("Chữ chân trang gần như cùng màu nền", "Footer text is almost the background colour"), T("Đổi sang #55584F", "Change it to #55584F"),
                FlawSeverity.Major, new(36, 274, 208, 24), T("Tương phản: người đọc trên màn hình sáng không thấy chữ.", "Contrast: on a bright screen nobody can read it."), "contrast"),
            new(T("Dòng thứ hai lệch phải 7 px", "The second line sits 7 px to the right"), T("Căn trái cùng các dòng khác", "Align it left with the other lines"),
                FlawSeverity.Minor, new(36, 120, 216, 22), T("Căn lề: mắt đọc theo một cạnh thẳng, chỗ lệch trông như lỗi.", "Alignment: eyes follow one straight edge, a step looks like a mistake."), "alignment"),
        ];
        Palette[] palettes =
        [
            new(T("Rêu", "Moss"), [new("#EFEEE5", T("nền", "background")), new("#373D36", T("chữ", "text")), new("#A6B66C", T("điểm nhấn", "accent")), new("#C7D27B", T("phụ", "secondary"))],
                T("Giữ màu ảnh, tăng tương phản chữ.", "Keeps the picture's colour, raises text contrast.")),
        ];
        LayoutIdea[] ideas =
        [
            new(T("Ảnh trên, chữ dưới", "Picture on top, text below"), T("Ảnh dẫn mắt trước, chữ đọc một lượt.", "The picture leads, the text reads in one pass."),
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 120 80\"><rect width=\"120\" height=\"80\" fill=\"#EFEEE5\"/><rect x=\"10\" y=\"8\" width=\"100\" height=\"38\" fill=\"#A6B66C\"/><rect x=\"10\" y=\"52\" width=\"70\" height=\"8\" fill=\"#373D36\"/><rect x=\"10\" y=\"64\" width=\"50\" height=\"4\" fill=\"#55584F\"/></svg>"),
        ];
        return new(ideas, palettes, flaws);
    }
}
