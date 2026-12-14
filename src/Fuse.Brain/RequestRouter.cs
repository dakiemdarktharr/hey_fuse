using System.Text.RegularExpressions;
using Fuse.Contracts;

namespace Fuse.Brain;

/// <summary>
/// Picks the request kind from what the user said, without a model call. Anything unclear is a <see cref="RequestKind.Question"/>,
/// where Claude may still answer with a review, a plan or a picture, but a missed edit is planned without the open document.
/// </summary>
public static partial class RequestRouter
{
    public static RequestKind Route(string text, bool hasRegion)
    {
        if (string.IsNullOrWhiteSpace(text)) return hasRegion ? RequestKind.RegionSuggestions : RequestKind.Question;
        // Vietnamese can arrive with separate combining marks, which would not match.
        var said = text.Normalize().ToLowerInvariant();
        // An English request may quote Vietnamese copy, or use a borrowed word.
        if (!Vietnamese().IsMatch(EnglishRequests.WithoutQuotes(said).Replace("café", "cafe").Replace("décor", "decor").Replace("cliché", "cliche"))) return EnglishRequests.Route(said);
        if (Guidance().IsMatch(said)) return RequestKind.LiveGuidance;
        if (Edit().IsMatch(said)) return RequestKind.EditPlan;
        if (Review().IsMatch(said)) return RequestKind.RegionSuggestions;
        return RequestKind.Question;
    }

    [GeneratedRegex("[àáảãạăằắẳẵặâầấẩẫậđèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵ]")]
    private static partial Regex Vietnamese();

    [GeneratedRegex("""
        từng\ bước | (chỉ|hướng\ dẫn)\ (cho\ )?(tôi|mình|em)\ (cách|làm) | (bấm|nhấn|click|nhấp)\ (vào\ )?(đâu|chỗ\ nào|nút\ nào)
        | step\ by\ step | (walk|guide)\ me | show\ me\ how | where\ (do|should)\ i\ click
        """, RegexOptions.IgnorePatternWhitespace)]
    private static partial Regex Guidance();

    [GeneratedRegex("""
        ^(chưa\ đúng|không\ đúng|sai\ rồi|not\ (quite\ )?right)
        | \b(chỉ\ đổi|đổi|kéo\ dài|kéo|di\ chuyển|dời|phóng\ to|thu\ nhỏ|căn\ giữa|căn|xếp\ lại|(?<!chỉnh\ )sửa|xóa|rút\ gọn|tô)\b .{0,60} \b(nút|chữ|dòng|slide|tiêu\ đề|khung|cột|hộp|khối|logo)\b (?!.*\b(trong\ ảnh|ảnh\ này)\b)
        | redesign | thiết\ kế\ lại
        | \b(make|move|resize|align|delete|remove|shorten|rewrite|change|extend|stretch|center)\b .{0,40} \b(button|text|title|slide|heading|box|column|line|shape|logo)\b
        """, RegexOptions.IgnorePatternWhitespace)]
    private static partial Regex Edit();

    [GeneratedRegex("""
        usability | accessibility | đánh\ giá | nhận\ xét | poorly\ designed | chưa\ đẹp | \brối\b
        | phương\ án\ bố\ cục | ý\ tưởng\ (design|layout|thiết\ kế|bố\ cục) | phối\ những\ màu | bảng\ màu\ và\ mã\ hex
        | critique | review\ (this|my) | layout\ (ideas|options) | what('s|\ is)\ wrong\ with | color\ palette
        """, RegexOptions.IgnorePatternWhitespace)]
    private static partial Regex Review();
}
