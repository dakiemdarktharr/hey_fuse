using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Panels;
using Microsoft.Win32;

namespace Fuse.Overlay;

/// <summary>Shown once, on first launch. Two buttons, each in its own language. Closing it without choosing leaves the language unset.</summary>
public sealed class LanguageWindow : Window
{
    public LanguageWindow(ISettingsStore settings)
    {
        var error = SettingsWindow.NewError();
        async void Choose(UiLanguage language)
        {
            if (await SettingsWindow.SaveAsync(settings, settings.Current with { Language = language }, error)) Close();
        }
        PaperButton Option(string name, UiLanguage language) => new PaperButton(ButtonLook.Main, name, () => Choose(language)) { MinWidth = 120 }.Id(language.ToString());
        SettingsWindow.Dress(this, "Fuse", Paper.Column(14, Paper.Row(16, Option("Tiếng Việt", UiLanguage.Vietnamese), Option("English", UiLanguage.English)), error));
        // One choice to make, nothing to shrink or grow.
        ResizeMode = ResizeMode.NoResize;
    }
}

/// <summary>Every setting in <see cref="FuseSettings"/>, saved as soon as it is changed.</summary>
public sealed class SettingsWindow : Window
{
    private readonly ISettingsStore _settings;
    private readonly TextBlock _error = NewError();
    private readonly Func<Task>? _deleteSkillLog;
    private bool _isLogDeleted;

    public SettingsWindow(ISettingsStore settings)
    {
        _settings = settings;
        Words.Use(settings.Current.Language);
        Build();
    }

    /// <summary>Deletes the skill log from this PC. Null hides the button. IO and access errors are shown; anything else is thrown.</summary>
    public Func<Task>? DeleteSkillLog
    {
        get => _deleteSkillLog;
        init
        {
            _deleteSkillLog = value;
            Rebuild();
        }
    }

    private void Build()
    {
        var now = _settings.Current;
        PaperButton Language(string name, UiLanguage language) => new PaperButton(ButtonLook.Tab, name, () => Save(s => s with { Language = language }, rebuild: true)) { IsSelected = (now.Language ?? UiLanguage.Vietnamese) == language }.Id("Language" + language);
        var label = new TextBlock { Text = Words.Get("Language"), FontSize = 13.5, VerticalAlignment = VerticalAlignment.Center, Margin = new(0, 0, 8, 0) };
        PaperCheck Check(string key, bool on, Func<FuseSettings, bool, FuseSettings> change, bool rebuild = false) => new PaperCheck(Words.Get(key), on, value => Save(s => change(s, value), rebuild)).Id(key);

        UIElement? folder = null;
        if (now.SaveScreenshots)
        {
            var path = new TextBlock { Text = now.ScreenshotFolder ?? Words.Get("NoFolder"), ToolTip = now.ScreenshotFolder, FontSize = 12, MaxWidth = 270, TextTrimming = TextTrimming.CharacterEllipsis, HorizontalAlignment = HorizontalAlignment.Left };
            folder = Paper.Column(2, path, new PaperButton(ButtonLook.Quiet, Words.Get("ChooseFolder"), ChooseFolder).Id("ChooseFolder"));
            ((FrameworkElement)folder).Margin = new(34, -6, 0, 0);
        }
        Dress(this, Words.Get("Settings"), Paper.Column(10,
            Paper.Row(4, label, Language("Tiếng Việt", UiLanguage.Vietnamese), Language("English", UiLanguage.English)),
            Check("VoiceEnabled", now.VoiceEnabled, (s, on) => s with { VoiceEnabled = on }),
            Check("MenuKeyEnabled", now.MenuKeyEnabled, (s, on) => s with { MenuKeyEnabled = on }),
            SummonKeys(now.SummonKey),
            Check("StartWithWindows", now.StartWithWindows, (s, on) => s with { StartWithWindows = on }),
            Check("SaveScreenshots", now.SaveScreenshots, (s, on) => s with { SaveScreenshots = on }, rebuild: true),
            folder,
            Check("SoundEnabled", now.SoundEnabled, (s, on) => s with { SoundEnabled = on }, rebuild: true),
            now.SoundEnabled ? Loudness(now.SoundVolume) : null,
            Check("KeepBrand", now.KeepBrand, (s, on) => s with { KeepBrand = on }),
            Check("KeepSkillLog", now.KeepSkillLog, (s, on) => s with { KeepSkillLog = on }),
            SkillLogRow(),
            Check("ShareUsage", now.ShareUsage, (s, on) => s with { ShareUsage = on }),
            Quiet("ShareUsageNever"),
            _error));
    }

    /// <summary>One key held alone instead of Ctrl+Win+Alt. Picking one is saved at once, like the rest.</summary>
    private UIElement SummonKeys(SummonKey now)
    {
        var label = new TextBlock { Text = Words.Get("SummonKey"), FontSize = 12, TextWrapping = TextWrapping.Wrap, MaxWidth = 330, Margin = new(0, 0, 0, 2) };
        var keys = new WrapPanel { MaxWidth = 340 };
        foreach (var key in Enum.GetValues<SummonKey>())
            keys.Children.Add(new PaperButton(ButtonLook.Tab, Words.Get("SummonKey_" + key), () => Save(s => s with { SummonKey = key }, rebuild: true)) { IsSelected = key == now, Margin = new(-10, 0, 12, 2) }.Id("SummonKey" + key));
        var row = Paper.Column(0, label, keys);
        // Under "call Fuse with the Menu key", lined up with its words: another way to call Fuse.
        ((FrameworkElement)row).Margin = new(34, -4, 0, 0);
        ((FrameworkElement)row).HorizontalAlignment = HorizontalAlignment.Left;
        return row;
    }

    /// <summary>Three loudnesses rather than a slider: quiet, normal, loud. The nearest one to what is saved is chosen.</summary>
    private UIElement Loudness(double now)
    {
        (string Key, double Volume)[] levels = [("SoundQuiet", .4), ("SoundNormal", .8), ("SoundLoud", 1)];
        var nearest = levels.MinBy(l => Math.Abs(l.Volume - now)).Key;
        var row = new WrapPanel { Margin = new(34, -6, 0, 0), HorizontalAlignment = HorizontalAlignment.Left };
        foreach (var (key, volume) in levels)
            row.Children.Add(new PaperButton(ButtonLook.Tab, Words.Get(key), () => Save(s => s with { SoundVolume = volume }, rebuild: true)) { IsSelected = key == nearest, Margin = new(-10, 0, 12, 0) }.Id(key));
        return row;
    }

    /// <summary>A small line under the setting above it, lined up with its words.</summary>
    private static UIElement Quiet(string key) => new TextBlock { Text = Words.Get(key), FontSize = 12, Foreground = Ink.Muted, TextWrapping = TextWrapping.Wrap, MaxWidth = 330, Margin = new(34, -8, 0, 0), HorizontalAlignment = HorizontalAlignment.Left }.Id(key);

    private UIElement? SkillLogRow()
    {
        if (_deleteSkillLog is null) return null;
        UIElement action = _isLogDeleted
            ? new TextBlock { Text = Words.Get("SkillLogDeleted"), FontSize = 12, FontWeight = FontWeights.SemiBold }
            : new PaperButton(ButtonLook.Quiet, Words.Get("DeleteSkillLog"), DeleteLog).Id("DeleteSkillLog");
        return new Border { Margin = new(34, -6, 0, 0), HorizontalAlignment = HorizontalAlignment.Left, Child = action };
    }

    private async void DeleteLog()
    {
        try
        {
            await _deleteSkillLog!();
            _isLogDeleted = true;
            _error.Visibility = Visibility.Collapsed;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            _error.Text = Words.Get("SkillLogNotDeleted", e.Message);
            _error.Visibility = Visibility.Visible;
        }
        Rebuild();
    }

    private void Rebuild()
    {
        (_error.Parent as Panel)?.Children.Remove(_error);
        Build();
    }

    private void ChooseFolder()
    {
        var dialog = new OpenFolderDialog { Title = Words.Get("ChooseFolder"), InitialDirectory = _settings.Current.ScreenshotFolder ?? "" };
        if (dialog.ShowDialog(this) == true) Save(s => s with { ScreenshotFolder = dialog.FolderName }, rebuild: true);
    }

    /// <summary>Ends when the newest change asked for is saved or has failed. Never faults.</summary>
    private Task _saving = Task.CompletedTask;
    private int _waiting;
    private bool _isStale;

    /// <summary>One change at a time, each made to what the one before it left, so a quick second change never writes back the first.</summary>
    private async void Save(Func<FuseSettings, FuseSettings> change, bool rebuild)
    {
        var before = _saving;
        var done = new TaskCompletionSource();
        _saving = done.Task;
        // What went wrong stays to be read until the user changes something again, not until the change behind it is saved.
        if (_waiting++ == 0) _error.Visibility = Visibility.Collapsed;
        try
        {
            await before;
            // After a failure the controls go back to what is really stored.
            if (!await SaveAsync(_settings, change(_settings.Current), _error) || rebuild) _isStale = true;
        }
        finally
        {
            _waiting--;
            done.SetResult();
        }
        // Built anew while another change waits, its control would show the old value.
        if (_waiting > 0 || !_isStale) return;
        _isStale = false;
        Rebuild();
    }

    internal static TextBlock NewError() => new() { FontSize = 13, FontWeight = FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap, MaxWidth = 320, HorizontalAlignment = HorizontalAlignment.Left, Visibility = Visibility.Collapsed };

    internal static async Task<bool> SaveAsync(ISettingsStore settings, FuseSettings changed, TextBlock error)
    {
        try
        {
            await settings.SaveAsync(changed);
            Words.Use(changed.Language);
            return true;
        }
        // The store refuses with InvalidOperationException, and says why, when it could not read the file it would replace.
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or InvalidOperationException)
        {
            error.Text = Words.Get("SettingsNotSaved", e.Message);
            error.Visibility = Visibility.Visible;
            return false;
        }
    }

    internal static void Dress(Window window, string title, UIElement content)
    {
        window.Title = title;
        window.SizeToContent = SizeToContent.WidthAndHeight;
        window.ResizeMode = ResizeMode.CanMinimize;
        window.WindowStartupLocation = WindowStartupLocation.CenterScreen;
        window.Background = Ink.Paper;
        TextElement.SetForeground(window, Ink.Iron);
        TextElement.SetFontFamily(window, Ink.Body);
        TextOptions.SetTextFormattingMode(window, TextFormattingMode.Ideal);
        window.Content = new Border { Padding = new(26, 24, 30, 26), Child = content };
    }
}
