using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using Fuse.Contracts;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Demo;

/// <summary>A plain list of scenes. Choosing one plays it on the real screen. Ctrl+Alt+Q ends the demo from anywhere.</summary>
internal sealed class DemoWindow : Window
{
    private readonly Scenes _scenes;
    private readonly TextBox _log = new() { IsReadOnly = true, AcceptsReturn = true, Height = 130, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Margin = new(0, 8, 0, 0), TextWrapping = TextWrapping.Wrap };

    public DemoWindow()
    {
        Title = "Fuse demo · thoát ngay: Ctrl+Alt+Q";
        Width = 330;
        SizeToContent = SizeToContent.Height;
        MaxHeight = SystemParameters.WorkArea.Height;
        (Left, Top) = (SystemParameters.WorkArea.Left + 20, SystemParameters.WorkArea.Top + 20);
        _scenes = new(new WindowStage(), Log);

        var list = new StackPanel { Margin = new(12) };
        foreach (var (title, all) in _scenes.Groups)
        {
            list.Children.Add(new TextBlock { Text = title, FontWeight = FontWeights.Bold, Margin = new(0, 8, 0, 4) });
            var buttons = new WrapPanel();
            foreach (var (name, run) in all) buttons.Children.Add(NewButton(name, () => Play(run)));
            list.Children.Add(buttons);
        }
        list.Children.Add(new TextBlock { Text = "Khác", FontWeight = FontWeights.Bold, Margin = new(0, 8, 0, 4) });
        list.Children.Add(new WrapPanel
        {
            Children =
            {
                NewButton("Dọn màn hình", _scenes.Clear),
                NewButton("Đổi Việt / Anh", () => _ = _scenes.Settings.SaveAsync(_scenes.Settings.Current with { Language = _scenes.Settings.Current.Language == UiLanguage.English ? UiLanguage.Vietnamese : UiLanguage.English })),
                NewButton("Chọn ngôn ngữ", () => new LanguageWindow(_scenes.Settings).Show()),
                NewButton("Cài đặt", () => new SettingsWindow(_scenes.Settings).Show()),
            },
        });
        list.Children.Add(_log);
        Content = new ScrollViewer { Content = list, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
        Closed += (_, _) => _scenes.Dispose();
    }

    private static Button NewButton(string name, Action click)
    {
        var button = new Button { Content = name, Padding = new(8, 3, 8, 3), Margin = new(0, 0, 4, 4) };
        button.Click += (_, _) => click();
        return button;
    }

    private async void Play(Func<Task> run)
    {
        _scenes.Clear();
        try
        {
            await run();
        }
        catch (OperationCanceledException)
        {
            // Another scene was chosen.
        }
    }

    private void Log(string line) => Dispatcher.BeginInvoke(() =>
    {
        _log.AppendText(line + "\n");
        _log.ScrollToEnd();
    });

    protected override void OnSourceInitialized(EventArgs e)
    {
        base.OnSourceInitialized(e);
        const int hotKeyMessage = 0x0312, id = 1;
        const uint control = 2, alt = 1;
        var handle = new WindowInteropHelper(this).Handle;
        HwndSource.FromHwnd(handle).AddHook((nint _, int message, nint _, nint _, ref bool _) =>
        {
            // At once, even if something in the overlay hangs half-open.
            if (message == hotKeyMessage) Environment.Exit(0);
            return 0;
        });
        if (!Native.RegisterHotKey(handle, id, control | alt, 'Q'))
            throw new Win32Exception(Marshal.GetLastPInvokeError(), "Ctrl+Alt+Q is taken by another program, so the demo would have no way out.");
    }
}
