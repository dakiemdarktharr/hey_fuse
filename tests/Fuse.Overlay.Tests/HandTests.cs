using System.IO;
using System.Text.Json;
using System.Windows;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Tests;

/// <summary>golden.json holds what the approved prototype's own code returns in a browser.</summary>
public class HandTests
{
    private static readonly JsonElement Golden = JsonDocument.Parse(File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "golden.json"))).RootElement;

    [Fact]
    public void Hash_and_random_match_the_prototype()
    {
        foreach (var pair in Golden.GetProperty("hash").EnumerateArray())
            Assert.Equal(pair[1].GetUInt32(), Hand.Hash(pair[0].GetString()!));
        var random = Hand.Random("seed");
        foreach (var expected in Golden.GetProperty("random").EnumerateArray()) Assert.Equal(expected.GetDouble(), random(), 15);
    }

    [Fact]
    public void Every_shape_matches_the_prototype()
    {
        var count = 0;
        foreach (var path in Golden.GetProperty("paths").EnumerateArray())
        {
            string Text(string name) => path.GetProperty(name).GetString()!;
            Tail? tail = path.GetProperty("side").ValueKind == JsonValueKind.Null ? null : new Tail(Text("side") == "up", path.GetProperty("left").GetBoolean());
            var shape = Enum.Parse<PaperShape>(Text("shape"), ignoreCase: true);
            Assert.Equal(Text("d"), Hand.CutPath(shape, path.GetProperty("w").GetDouble(), path.GetProperty("h").GetDouble(), Text("seed"), Text("bow"), tail));
            count++;
        }
        Assert.Equal(Enum.GetValues<PaperShape>().Length * 3, count);
    }

    [Theory]
    [InlineData(1)]
    [InlineData(3)]
    [InlineData(9)]
    public void Slips_average_five_percent_and_never_pass_eight(int count)
    {
        var items = Enumerable.Range(0, count).Select(i => ((SlipKind)(1 + i % 3), new Size(40 + i * 35, 20 + i * 4))).ToArray();
        for (var seed = 0; seed < 200; seed++)
        {
            var slips = Hand.Slips("panel" + seed, items);
            Assert.Equal(.05, slips.Average(s => s.Percent), 10);
            Assert.All(slips, s => Assert.InRange(s.Percent, .02, .08));
            Assert.Equal(slips, Hand.Slips("panel" + seed, items));
            for (var i = 0; i < count; i++)
            {
                var (_, size) = items[i];
                Assert.InRange(Math.Abs(Math.Tan(slips[i].Angle * Math.PI / 180)), 0, .0801);
                Assert.InRange(Math.Abs(slips[i].X), 0, .08 * size.Width + .001);
                Assert.InRange(Math.Abs(slips[i].Y), 0, .08 * size.Height + .001);
                Assert.InRange(slips[i].Scale, .92, 1.08);
            }
        }
    }

    [Fact]
    public void Text_colors_are_readable()
    {
        Assert.True(Ink.Contrast(Ink.IronColor, Ink.PaperColor) >= 4.5);
        Assert.True(Ink.Contrast(Ink.IronColor, Ink.OrangeColor) >= 4.5);
        Assert.True(Ink.Contrast(((System.Windows.Media.SolidColorBrush)Ink.Muted).Color, Ink.PaperColor) >= 4.5);
        Assert.True(Ink.Contrast(Ink.IronColor, ((System.Windows.Media.SolidColorBrush)Ink.Tray).Color) >= 4.5);
    }
}
