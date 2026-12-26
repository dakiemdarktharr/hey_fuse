using System.Windows;
using System.Windows.Input;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Island;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Tests;

// The launch edition's overlay: the island offers one thing.
public partial class OverlayTests
{
    private static Task OnAdjustOnly(Func<Desk, Task> test) => Ui.RunAsync(async () =>
    {
        using var desk = new Desk(adjustOnly: true);
        await test(desk);
    });

    [Fact]
    public Task With_adjust_only_a_click_on_the_island_adjusts_at_once() => OnAdjustOnly(async desk =>
    {
        await Ui.Settle();
        desk.ClickTia();
        await Ui.Settle();
        Assert.Equal(["menu Adjust"], desk.Log);
        Assert.Equal(IslandState.Idle, desk.Overlay.Layer.Island.State);
    });

    [Fact]
    public Task With_adjust_only_the_peek_says_adjust() => OnAdjustOnly(async desk =>
    {
        await Ui.Settle();
        desk.Overlay.Layer.Island.Hover(true);
        await Ui.Settle();
        Assert.Contains("Adjust", Texts(desk.Overlay.Layer.Island));
        Assert.DoesNotContain("Ask Fuse", Texts(desk.Overlay.Layer.Island));
    });

    [Fact]
    public Task With_adjust_only_a_click_on_the_hello_adjusts() => OnAdjustOnly(async desk =>
    {
        desk.Overlay.ShowHello("Open a page, then click here.", TimeSpan.FromSeconds(30));
        await Ui.Settle();
        desk.Panel!.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice, 0, MouseButton.Left) { RoutedEvent = UIElement.MouseLeftButtonUpEvent });
        await Ui.Settle();
        Assert.Equal(["menu Adjust"], desk.Log);
        Assert.Null(desk.Panel);
    });

    [Fact]
    public Task An_opened_page_takes_away_the_error_of_an_earlier_try() => OnAdjustOnly(async desk =>
    {
        desk.Overlay.ShowError("No window is open to adjust.");
        await Ui.Settle();
        Assert.NotNull(desk.Panel);
        Assert.False(desk.Overlay.IsEditing);
        desk.Overlay.ShowMockup(Samples.Pricing());
        await Ui.Settle();
        Assert.Null(desk.Panel);
        Assert.True(desk.Overlay.IsEditing);
    });

    [Fact]
    public void With_adjust_only_settings_leave_out_what_does_not_exist() => Ui.Run(() =>
    {
        var window = new SettingsWindow(new Samples.Settings(new()), adjustOnly: true);
        var content = (UIElement)window.Content;
        content.Measure(new(500, 900));
        content.Arrange(new(content.DesiredSize));
        var checks = All<PaperCheck>(content).Select(System.Windows.Automation.AutomationProperties.GetAutomationId);
        Assert.Equal(["MenuKeyEnabled", "StartWithWindows", "SaveScreenshots", "SoundEnabled", "ShareUsage"], checks);
        window.Close();
    });
}
