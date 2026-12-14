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
        PaperButton Option(string name, UiLanguage language) => new(ButtonLook.Main, name, () => Choose(language)) { MinWidth = 120 };
        SettingsWindow.Dress(this, "Fuse", Paper.Column(14, Paper.Row(16, Option("Tiếng Việt", UiLanguage.Vietnamese), Option("English", UiLanguage.English)), error));
    }
}

/// <summary>Every setting in <see cref="FuseSettings"/>, saved as soon as it is changed.</summary>
public sealed class SettingsWindow : Window
{
    private readonly ISettingsStore _settings;
    private readonly TextBlock _error = NewError();

    public SettingsWindow(ISettingsStore settings)
    {
        _settings = settings;
        Words.Use(settings.Current.Language);
        Build();
    }

    private void Build()
    {
        var now = _settings.Current;
        PaperButton Language(string name, UiLanguage language) => new(ButtonLook.Tab, name, () => Save(s => s with { Language = language }, rebuild: true)) { IsSelected = (now.Language ?? UiLanguage.Vietnamese) == language };
        var label = new TextBlock { Text = Words.Get("Language"), FontSize = 13.5, VerticalAlignment = VerticalAlignment.Center, Margin = new(0, 0, 8, 0) };
        PaperCheck Check(string key, bool on, Func<FuseSettings, bool, FuseSettings> change, bool rebuild = false) => new(Words.Get(key), on, value => Save(s => change(s, value), rebuild));

        UIElement? folder = null;
        if (now.SaveScreenshots)
        {
            var path = new TextBlock { Text = now.ScreenshotFolder ?? Words.Get("NoFolder"), ToolTip = now.ScreenshotFolder, FontSize = 12, MaxWidth = 270, TextTrimming = TextTrimming.CharacterEllipsis, HorizontalAlignment = HorizontalAlignment.Left };
            folder = Paper.Column(2, path, new PaperButton(ButtonLook.Quiet, Words.Get("ChooseFolder"), ChooseFolder));
            ((FrameworkElement)folder).Margin = new(34, -6, 0, 0);
        }
        Dress(this, Words.Get("Settings"), Paper.Column(10,
            Paper.Row(4, label, Language("Tiếng Việt", UiLanguage.Vietnamese), Language("English", UiLanguage.English)),
            Check("VoiceEnabled", now.VoiceEnabled, (s, on) => s with { VoiceEnabled = on }),
            Check("MenuKeyEnabled", now.MenuKeyEnabled, (s, on) => s with { MenuKeyEnabled = on }),
            Check("StartWithWindows", now.StartWithWindows, (s, on) => s with { StartWithWindows = on }),
            Check("SaveScreenshots", now.SaveScreenshots, (s, on) => s with { SaveScreenshots = on }, rebuild: true),
            folder, _error));
    }

    private void ChooseFolder()
    {
        var dialog = new OpenFolderDialog { Title = Words.Get("ChooseFolder"), InitialDirectory = _settings.Current.ScreenshotFolder ?? "" };
        if (dialog.ShowDialog(this) == true) Save(s => s with { ScreenshotFolder = dialog.FolderName }, rebuild: true);
    }

    private async void Save(Func<FuseSettings, FuseSettings> change, bool rebuild)
    {
        var saved = await SaveAsync(_settings, change(_settings.Current), _error);
        // After a failure the controls go back to what is really stored.
        if (!rebuild && saved) return;
        (_error.Parent as Panel)?.Children.Remove(_error);
        Build();
    }

    internal static TextBlock NewError() => new() { FontSize = 13, FontWeight = FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap, MaxWidth = 320, HorizontalAlignment = HorizontalAlignment.Left, Visibility = Visibility.Collapsed };

    internal static async Task<bool> SaveAsync(ISettingsStore settings, FuseSettings changed, TextBlock error)
    {
        try
        {
            await settings.SaveAsync(changed);
            Words.Use(changed.Language);
            error.Visibility = Visibility.Collapsed;
            return true;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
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
