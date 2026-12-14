using System.IO;
using System.Text;
using System.Text.Json;
using Fuse.Contracts;

namespace Fuse.Brain.Tests;

public class RequestRouterTests
{
    private static readonly string[] Reviews = ["UI07", "UI08", "UI09", "PO03", "PH09", "CU01", "CU02", "US04", "US06"];
    private static readonly string[] Edits = ["PO07", "PR03", "PR04", "US01", "US02"];

    [Fact]
    public void Every_listed_question_gets_its_kind()
    {
        using var json = JsonDocument.Parse(File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "questions.json")));
        var questions = json.RootElement.EnumerateArray().Select(q => (Id: q.GetProperty("id").GetString()!, Text: q.GetProperty("vi").GetString()!)).ToList();
        Assert.Equal(76, questions.Count);
        var wrong = questions
            .Select(q => (q.Id, Got: RequestRouter.Route(q.Text, hasRegion: false),
                Want: Reviews.Contains(q.Id) ? RequestKind.RegionSuggestions : Edits.Contains(q.Id) ? RequestKind.EditPlan : RequestKind.Question))
            .Where(q => q.Got != q.Want).ToList();
        Assert.True(wrong.Count == 0, string.Join(", ", wrong));
    }

    [Theory] // not in the list the rules were written from
    [InlineData("Đổi chữ trong nút này thành Mua ngay", RequestKind.EditPlan)]
    [InlineData("Di chuyển logo sang trái một chút", RequestKind.EditPlan)]
    [InlineData("Make this title bigger", RequestKind.EditPlan)]
    [InlineData("Hướng dẫn tôi cách thêm đổ bóng", RequestKind.LiveGuidance)]
    [InlineData("Muốn bo góc thì bấm vào đâu?", RequestKind.LiveGuidance)]
    [InlineData("Show me how to bevel an edge", RequestKind.LiveGuidance)]
    [InlineData("Nhận xét giúp mình banner này", RequestKind.RegionSuggestions)]
    [InlineData("What's wrong with this layout?", RequestKind.RegionSuggestions)]
    [InlineData("Font này tên gì?", RequestKind.Question)]
    [InlineData("What font is this?", RequestKind.Question)]
    public void Other_wordings_are_routed_too(string text, RequestKind expected)
    {
        Assert.Equal(expected, RequestRouter.Route(text, hasRegion: true));
        Assert.Equal(expected, RequestRouter.Route(text.Normalize(NormalizationForm.FormD), hasRegion: true));
    }

    [Fact]
    public void A_loop_without_words_asks_for_suggestions()
    {
        Assert.Equal(RequestKind.RegionSuggestions, RequestRouter.Route(" ", hasRegion: true));
        Assert.Equal(RequestKind.Question, RequestRouter.Route("", hasRegion: false));
    }
}
