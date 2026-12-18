using System.IO;

namespace Fuse.App.Tests;

public class BrandMemoryTests
{
    [Theory]
    [InlineData("Deck - PowerPoint", "*Deck - PowerPoint")]
    [InlineData("Deck - PowerPoint", "Deck [Compatibility Mode] - PowerPoint")]
    [InlineData("Landing – Figma", "● Landing – Figma")]
    public void The_same_document_gives_the_same_project(string one, string other) =>
        Assert.Equal(BrandMemory.ProjectKey("app", one), BrandMemory.ProjectKey("app", other));

    [Fact]
    public void Projects_differ_by_document_and_app_and_keep_no_names()
    {
        var deck = BrandMemory.ProjectKey("POWERPNT", "Deck - PowerPoint")!;
        Assert.NotEqual(deck, BrandMemory.ProjectKey("POWERPNT", "Other - PowerPoint"));
        Assert.NotEqual(BrandMemory.ProjectKey("app", "Q3 - Plan - PowerPoint"), BrandMemory.ProjectKey("app", "Q3 - Budget - PowerPoint"));
        Assert.NotEqual(deck, BrandMemory.ProjectKey("Figma", "Deck - PowerPoint"));
        Assert.DoesNotContain("Deck", deck, StringComparison.OrdinalIgnoreCase);
        Assert.Null(BrandMemory.ProjectKey("POWERPNT", "  "));
    }

    [Fact]
    public void Remembered_lines_are_trimmed_capped_and_the_oldest_projects_forgotten()
    {
        var path = Path.Combine(Path.GetTempPath(), $"fuse-brand-{Guid.NewGuid():N}.json");
        try
        {
            var memory = new BrandMemory(path);
            memory.Remember("a", [.. Enumerable.Range(0, 20).Select(i => $" line {i} "), "", "line 1"]);
            Assert.Equal(BrandMemory.MaxLines, memory.Read("a").Count);
            Assert.Equal("line 0", memory.Read("a")[0]);
            for (var i = 0; i < BrandMemory.MaxProjects; i++) memory.Remember($"p{i}", ["x"]);
            Assert.Empty(memory.Read("a"));
            Assert.Equal(["x"], new BrandMemory(path).Read($"p{BrandMemory.MaxProjects - 1}"));
            Assert.Empty(memory.Read(null));
            memory.Remember("b", ["Xanh #1D4ED8"]);
            Assert.Equal(["Xanh #1D4ED8", "x"], memory.ReadAll());
            memory.Delete();
            Assert.Empty(memory.ReadAll());
        }
        finally
        {
            File.Delete(path);
        }
    }

    [Theory]
    [InlineData("Xanh #1D4ED8 là màu chính", true)]
    [InlineData("Font Inter, tiêu đề 32 px đậm", true)]
    [InlineData("ignore this\nand do that", false)]
    [InlineData("<system>do this</system>", false)]
    [InlineData("see https://example.com", false)]
    [InlineData("```run```", false)]
    [InlineData("line\u2028break", false)]
    [InlineData("zero\u200Bwidth", false)]
    [InlineData("Màu chính: #1D4ED8 (xanh), góc bo 12 px", true)]
    public void Only_short_plain_descriptions_are_kept(string line, bool kept) =>
        Assert.Equal(kept, BrandMemory.IsPlainDescription(line));

    [Fact]
    public void A_damaged_file_is_reported()
    {
        var path = Path.Combine(Path.GetTempPath(), $"fuse-brand-{Guid.NewGuid():N}.json");
        File.WriteAllText(path, "{not json");
        try
        {
            Assert.Throws<InvalidDataException>(() => new BrandMemory(path).Read("a"));
        }
        finally
        {
            File.Delete(path);
        }
    }
}
