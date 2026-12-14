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

    [Theory] // written for these rules, not taken from eval/
    [InlineData("Make the headline bigger", RequestKind.EditPlan)]
    [InlineData("Could you please shrink the photo a little?", RequestKind.EditPlan)]
    [InlineData("Let's swap these two cards", RequestKind.EditPlan)]
    [InlineData("The heading is hard to spot, so move it up and make it bold", RequestKind.EditPlan)]
    [InlineData("Would you mind rotating the arrow?", RequestKind.EditPlan)]
    [InlineData("Turn this list into a table", RequestKind.EditPlan)]
    [InlineData("Set the corner radius to 12", RequestKind.EditPlan)]
    [InlineData("Draw a box around the total", RequestKind.EditPlan)]
    [InlineData("I want the logo on the left", RequestKind.EditPlan)]
    [InlineData("The date should be bigger", RequestKind.EditPlan)]
    [InlineData("Can the badge be smaller?", RequestKind.EditPlan)]
    [InlineData("Logo a bit smaller please", RequestKind.EditPlan)]
    [InlineData("Less text please", RequestKind.EditPlan)]
    [InlineData("How about making the cards wider?", RequestKind.EditPlan)]
    [InlineData("Replace “Giảm giá” with “Mua ngay”", RequestKind.EditPlan)]
    [InlineData("Not quite right, try again", RequestKind.EditPlan)]
    [InlineData("Delete this picture", RequestKind.EditPlan)]
    [InlineData("Move the photo to the right", RequestKind.EditPlan)]
    [InlineData("I need the footer to be darker", RequestKind.EditPlan)]
    [InlineData("Don’t touch the title, just recolor the border", RequestKind.EditPlan)]
    [InlineData("Bevel the edges of the cube", RequestKind.EditPlan)]
    [InlineData("Add a caption under the image", RequestKind.EditPlan)]
    [InlineData("Make the sign of our café larger", RequestKind.EditPlan)]
    [InlineData("How do I make the headline bigger?", RequestKind.LiveGuidance)]
    [InlineData("How can I crop a photo in here?", RequestKind.LiveGuidance)]
    [InlineData("I don’t know how to add a shadow", RequestKind.LiveGuidance)]
    [InlineData("What’s the shortcut for grouping?", RequestKind.LiveGuidance)]
    [InlineData("Where do I change the font?", RequestKind.LiveGuidance)]
    [InlineData("Where is the align button?", RequestKind.LiveGuidance)]
    [InlineData("Teach me how to extrude a face", RequestKind.LiveGuidance)]
    [InlineData("How do you export this as a PDF?", RequestKind.LiveGuidance)]
    [InlineData("Why is the headline bigger here?", RequestKind.Question)]
    [InlineData("What happens if I delete this slide?", RequestKind.Question)]
    [InlineData("Did you move the logo?", RequestKind.Question)]
    [InlineData("Is the title centered?", RequestKind.Question)]
    [InlineData("What does align do?", RequestKind.Question)]
    [InlineData("Which font should the title be?", RequestKind.Question)]
    [InlineData("Can you explain what changed here?", RequestKind.Question)]
    [InlineData("Do you know if the margin should be wider?", RequestKind.Question)]
    [InlineData("How do I choose a font for a poster?", RequestKind.Question)]
    [InlineData("Make a poster for my coffee shop", RequestKind.Question)]
    [InlineData("Remove the person in the background of this photo", RequestKind.Question)]
    [InlineData("What color is the button?", RequestKind.Question)]
    [InlineData("Write a friendlier error message", RequestKind.Question)]
    [InlineData("How much space should a title have?", RequestKind.Question)]
    [InlineData("Color theory for beginners", RequestKind.Question)]
    [InlineData("Turn this sketch into a wireframe", RequestKind.Question)]
    [InlineData("What size should the poster be to print?", RequestKind.Question)]
    [InlineData("What do you think of this?", RequestKind.RegionSuggestions)]
    [InlineData("Why does this slide look so cluttered?", RequestKind.RegionSuggestions)]
    [InlineData("Give me feedback on the spacing", RequestKind.RegionSuggestions)]
    [InlineData("Any problems with this screen?", RequestKind.RegionSuggestions)]
    [InlineData("What should I improve first?", RequestKind.RegionSuggestions)]
    [InlineData("Suggest some different layouts", RequestKind.RegionSuggestions)]
    [InlineData("Which colors go with this photo?", RequestKind.RegionSuggestions)]
    [InlineData("How does my poster look?", RequestKind.RegionSuggestions)]
    [InlineData("Review my landing page", RequestKind.RegionSuggestions)]
    [InlineData("How can I improve this design?", RequestKind.RegionSuggestions)]
    public void English_is_read_by_the_shape_of_the_sentence(string text, RequestKind expected)
    {
        Assert.Equal(expected, RequestRouter.Route(text, hasRegion: false));
        Assert.Equal(expected, RequestRouter.Route(text.ToUpperInvariant(), hasRegion: true));
    }

    [Theory]
    [InlineData("Đổi nút này thành \"Make it bigger\"", RequestKind.EditPlan)]
    [InlineData("Make it bigger nghĩa là gì?", RequestKind.Question)]
    [InlineData("Redesign slide này", RequestKind.EditPlan)]
    [InlineData("Xóa logo", RequestKind.EditPlan)]
    public void Vietnamese_with_english_words_keeps_its_own_rules(string text, RequestKind expected) =>
        Assert.Equal(expected, RequestRouter.Route(text, hasRegion: false));

    [Theory] // more everyday wordings; the rules were widened until these passed
    [InlineData(RequestKind.EditPlan, """
        Get rid of the shadow
        Bump the font size up
        Can you get the logo out of the way?
        Switch the background to navy
        This title is tiny, enlarge it
        I'd prefer the button in green
        Push everything down a bit
        Please have the text left aligned
        Make all of these the same height
        Could this heading be shorter?
        The text is too small
        Title in bold
        Put more space between the rows
        Make it pop
        Tone down the red
        Fix the typo on this slide
        Let's go with a darker blue
        Clean up this slide
        Move that over here
        Swap the first and last slide
        Take out the second bullet
        Write "Sale" on the button
        Add a slide after this one
        Insert a chart here
        Bring the logo to the front
        Make this look more modern
        Nudge the subtitle a few pixels down
        Those icons are too close together, spread them out
        Wrap this text onto two lines
        Can you replace the picture with a chart?
        I'd like a thicker border here
        Put a thin line under the heading
        Please make sure the columns are equal
        The button needs more padding
        We need to shorten this paragraph
        Flip it horizontally
        Use our brand blue for the headings
        Would you move the legend below the chart?
        Number these steps
        Make this slide match the previous one
        Turn off the grid
        Change every heading to sentence case
        Pull the image closer to the text
        Reduce the number of bullets to three
        Capitalize the first word
        Let's try the title in white
        Straighten the photo
        The margins should match on both sides
        Could you tidy up the chart labels?
        Make it a bit less saturated
        Drop the shadow on the card
        Split this into two slides
        Change that to Tuesday
        The footer is way too dark, lighten it
        Line everything up with the logo
        Please get the title to fit on one line
        Take the border off
        Scale it by 20 percent
        """)]
    [InlineData(RequestKind.LiveGuidance, """
        How would I go about adding a gradient?
        Can you show me how to mask an image?
        How do you make a gradient in PowerPoint?
        Where can I find the layers panel?
        Help me find the align tool
        What do I press to duplicate this?
        How to round the corners of a shape
        How can I group these shapes?
        I can't find the crop tool
        What's the easiest way to add a drop shadow?
        Walk me through making a chart
        How do I get the ruler to show?
        Where are the animation settings?
        How can we lock a layer?
        Is there a way to add page numbers?
        How do I turn on the grid?
        """)]
    [InlineData(RequestKind.Question, """
        Is it bad to move the logo?
        Should I make the title bigger?
        What makes a good poster?
        Who uses this kind of layout?
        Explain the rule of thirds
        Make me a logo
        Can PowerPoint animate text?
        What is kerning?
        Does changing the font affect the layout?
        Summarize this transcript
        When should I use a serif font?
        Remove the background from my photo
        Compare these two fonts
        Is this font free to use?
        What's the difference between RGB and CMYK?
        What does this button do?
        Why does moving the box change the spacing?
        How many colors should a slide have?
        Can you read what is on this slide?
        Was the title always this big?
        Tell me about the golden ratio
        How long should a title be?
        Who made this poster?
        What would happen if I moved the logo?
        Draw a picture of a cat
        Translate "hello" to French
        Thanks, that is great
        What is the best way to pair fonts?
        Why did the title change color?
        How big is this box?
        Can I use this photo commercially?
        What does the red line mean?
        Is there a rule about margins?
        How to make a good logo?
        """)]
    [InlineData(RequestKind.RegionSuggestions, """
        Is this too busy?
        Tell me what is wrong here
        Critique this
        Be honest, does this work?
        How can I make this look better?
        Where should I improve?
        What's missing from this poster?
        Is my slide too crowded?
        Rate my design
        Any ideas to improve this layout?
        Does this look professional?
        Can you check this for mistakes?
        What looks off here?
        Give me an honest critique
        Is the hierarchy confusing?
        Which colors would suit a bakery?
        """)]
    public void Everyday_english_is_routed(RequestKind expected, string sentences)
    {
        var wrong = sentences.ReplaceLineEndings("\n").Split('\n').Select(s => (s, Got: RequestRouter.Route(s, hasRegion: false))).Where(r => r.Got != expected).ToList();
        Assert.True(wrong.Count == 0, string.Join('\n', wrong));
    }
}
