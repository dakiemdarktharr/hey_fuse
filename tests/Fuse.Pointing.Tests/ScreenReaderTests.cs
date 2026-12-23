using System.Diagnostics;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Threading;
using Fuse.Contracts;

namespace Fuse.Pointing.Tests;

/// <summary>Reads a real window of this process through UI Automation. It stays outside every monitor and is never activated, so the user does not see it.</summary>
public sealed class ScreenReaderTests : IDisposable
{
    private static readonly PixelRect Anywhere = new(-40000, -40000, 80000, 80000);
    private readonly Dispatcher _ui;
    private readonly TopWindow _window;
    private readonly Thread _thread;

    public ScreenReaderTests()
    {
        var ready = new TaskCompletionSource<(Dispatcher, nint)>();
        _thread = new Thread(() =>
        {
            var save = new Button { Content = "Save", Width = 80, Height = 30 };
            var secret = new TextBox { Text = "typed secret", Width = 200 };
            AutomationProperties.SetName(secret, "Notes");
            var tab = new TabControl { Items = { new TabItem { Header = "Insert", IsSelected = true }, new TabItem { Header = "Design" } } };
            var hidden = new Button { Content = "Hidden", Visibility = Visibility.Collapsed };
            var window = new Window
            {
                Content = new StackPanel { Children = { save, secret, tab, hidden, new Button { Width = 20, Height = 20 } } }, Width = 400, Height = 300,
                Left = -20000, Top = -20000, ShowActivated = false, ShowInTaskbar = false, WindowStartupLocation = WindowStartupLocation.Manual,
            };
            window.ContentRendered += (_, _) => ready.TrySetResult((window.Dispatcher, new WindowInteropHelper(window).Handle));
            window.Show();
            Dispatcher.Run();
        });
        _thread.SetApartmentState(ApartmentState.STA);
        _thread.IsBackground = true;
        _thread.Start();
        (_ui, var handle) = ready.Task.WaitAsync(TimeSpan.FromSeconds(30)).GetAwaiter().GetResult();
        _window = Native.Describe(handle)!;
    }

    public void Dispose()
    {
        _ui.InvokeShutdown();
        _thread.Join();
    }

    private Task<(ForegroundApp App, IReadOnlyList<UiElement> Elements)> Read(int budgetMs, CancellationToken ct = default, Action<string>? diagnostic = null)
    {
        var reader = new ScreenReader(0);
        if (diagnostic is not null) reader.Diagnostic += diagnostic;
        return reader.ReadAsync(new WindowStack([_window], _ => 0), _window, Anywhere, _window.Bounds.Center, TimeSpan.FromMilliseconds(budgetMs), ct);
    }

    [Fact]
    public async Task Lists_named_controls_once_without_what_was_typed()
    {
        var (app, elements) = await Read(10_000);
        Assert.Equal(_window.Handle, app.WindowHandle);
        Assert.Single(elements, e => e is { Kind: "Button", Name: "Save" });
        Assert.DoesNotContain(elements, e => e is { Kind: "Text", Name: "Save" });
        Assert.Single(elements, e => e is { Kind: "Edit", Name: "Notes" });
        Assert.Single(elements, e => e is { Kind: "Tab", Name: "Insert" });
        Assert.DoesNotContain(elements, e => e.Name is "Hidden" or "" || e.Name.Contains("secret"));
        Assert.All(elements, e => Assert.Equal(e.Bounds, Geometry.Intersect(e.Bounds, _window.Bounds)));
    }

    [Fact]
    public async Task An_app_that_hangs_does_not_stall_the_answer()
    {
        using var release = new ManualResetEventSlim();
        var blocked = new TaskCompletionSource();
        _ = _ui.BeginInvoke(() => { blocked.SetResult(); release.Wait(); });
        try
        {
            await blocked.Task;
            var said = new List<string>();
            var clock = Stopwatch.StartNew();
            var (app, _) = await Read(300, diagnostic: said.Add);
            Assert.True(clock.ElapsedMilliseconds < 1500, $"{clock.ElapsedMilliseconds} ms");
            Assert.Equal(_window.Handle, app.WindowHandle);
            Assert.True(said.Any(s => s.Contains("stopped after ")), string.Join(" | ", said));
        }
        finally
        {
            // Left blocked, the window's thread never ends and a failure here hangs the whole run.
            release.Set();
        }
    }

    [Fact]
    public async Task Cancelling_throws() =>
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => new ScreenReader().ReadAsync(new(0, 0), TimeSpan.FromSeconds(1), new CancellationToken(true)));
}
