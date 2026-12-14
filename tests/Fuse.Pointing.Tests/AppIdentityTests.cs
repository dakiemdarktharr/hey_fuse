using Fuse.Contracts;

namespace Fuse.Pointing.Tests;

public class AppIdentityTests
{
    [Theory]
    [InlineData("POWERPNT", "Presentation1 - PowerPoint", null, DesignApp.PowerPoint)]
    [InlineData("wpp", "Presentation1 - WPS Presentation", null, DesignApp.Unknown)]
    [InlineData("blender", "* (Unsaved) - Blender 5.2", null, DesignApp.Blender)]
    [InlineData("Figma", "Poster", null, DesignApp.FigmaWeb)]
    [InlineData("Canva", "Poster", null, DesignApp.Canva)]
    [InlineData("chrome", "Poster – Figma - Google Chrome", null, DesignApp.FigmaWeb)]
    [InlineData("msedge", "Poster - Canva and 3 more pages - Personal - Microsoft Edge", null, DesignApp.Canva)]
    [InlineData("chrome", "How to use Figma - YouTube - Google Chrome", null, DesignApp.Unknown)]
    [InlineData("notepad", "Poster – Figma", null, DesignApp.Unknown)]
    [InlineData("chrome", "Poster", "https://www.figma.com/design/abc/Poster", DesignApp.FigmaWeb)]
    [InlineData("msedge", "Poster", "https://www.canva.com/design/abc/edit", DesignApp.Canva)]
    [InlineData("chrome", "x – Figma - Google Chrome", "https://notfigma.com/", DesignApp.Unknown)]
    [InlineData("chrome", "x – Figma - Google Chrome", "https://figma.com.evil.example/", DesignApp.Unknown)]
    public void Recognizes_design_apps(string process, string title, string? url, DesignApp expected) =>
        Assert.Equal(expected, AppIdentity.Identify(process, title, url));

    [Fact]
    public void Reports_the_tool_only_where_it_is_known()
    {
        (string, string)[] on = [("Button", "Bold"), ("RadioButton", "Frame"), ("Tab", "Insert")];
        Assert.Equal("Insert (ribbon tab)", AppIdentity.ActiveTool(DesignApp.PowerPoint, on));
        Assert.Equal("Frame", AppIdentity.ActiveTool(DesignApp.FigmaWeb, on));
        Assert.Null(AppIdentity.ActiveTool(DesignApp.FigmaWeb, [("Button", "Bold")]));
        Assert.Null(AppIdentity.ActiveTool(DesignApp.Blender, on));
        Assert.Null(AppIdentity.ActiveTool(DesignApp.PowerPoint, []));
    }
}
