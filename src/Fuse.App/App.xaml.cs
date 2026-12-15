using System.Diagnostics;
using System.IO;
using System.Windows;
using Fuse.Brain;
using Fuse.Contracts;
using Fuse.Core;
using Fuse.Design;
using Fuse.Editing;
using Fuse.Editing.Blender;
using Fuse.Editing.Figma;
using Fuse.Editing.PowerPoint;
using Fuse.Overlay;
using Fuse.Pointing;
using Fuse.Voice;
using Microsoft.Win32;

namespace Fuse.App;

/// <summary>Composition root. Modules are wired together here and nowhere else.</summary>
public partial class App : Application
{
    private const string InstanceName = "Fuse.Designer.Open", RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";

    private readonly List<IDisposable> _owned = [];
    internal static readonly Log SharedLog = new(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fuse", "log.txt"));
    private readonly Log _log = SharedLog;
    private SettingsStore _settings = null!;
    private ClaudeBrain? _brain;
    private LocalVoice? _voice;
    private FuseOverlay? _overlay;
    private AppSetup _setup = null!;
    private SettingsWindow? _settingsWindow;
    private readonly List<long> _crashes = [];
    private bool _isReportingCrash;
    /// <summary>Messages from starting up, shown together once everything is ready so none hides another.</summary>
    private readonly List<string> _startMessages = [];
    private Updater? _updater;

    private UiLanguage Language => _settings.Current.Language ?? UiLanguage.Vietnamese;
    private string T(string vi, string en) => Language == UiLanguage.Vietnamese ? vi : en;

    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        // Opening Fuse while it runs shows its settings, because a tray icon is easy to miss.
        var open = new EventWaitHandle(false, EventResetMode.AutoReset, InstanceName, out var isFirst);
        _owned.Add(open);
        if (!isFirst)
        {
            open.Set();
            Shutdown();
            return;
        }

        _settings = new SettingsStore();
        DispatcherUnhandledException += (_, x) =>
        {
            if (_overlay is null)
            {
                _log.Write(x.Exception.ToString());
                return; // startup failed: let Windows report it
            }
            x.Handled = true;
            // Showing the message can fail the same way as what it reports; then it must not feed itself.
            var now = Environment.TickCount64;
            _crashes.RemoveAll(t => now - t > 10_000);
            _crashes.Add(now);
            if (_crashes.Count > 3 || _isReportingCrash)
            {
                if (_crashes.Count == 4) _log.Write("Repeated errors; no longer showing them for 10 s.");
                return;
            }
            _log.Write(x.Exception.ToString());
            _isReportingCrash = true;
            try
            {
                _overlay.ShowError(T("Fuse gặp lỗi. Hãy thử lại.", "Something went wrong. Try again."));
            }
            catch (Exception again)
            {
                _log.Write($"Could not show the error: {again.Message}");
            }
            finally
            {
                _isReportingCrash = false;
            }
        };
        var isFirstLaunch = _settings.Current.Language is null;
        if (isFirstLaunch) new LanguageWindow(_settings).ShowDialog();
        if (_settings.Current.Language is null)
        {
            Shutdown();
            return;
        }
        Compose();
        if (isFirstLaunch) _overlay!.ShowWelcome([.. StartProblems(), .. _startMessages]);
        else if (_startMessages.Count > 0) _overlay!.ShowError(string.Join("\n\n", _startMessages));
        ThreadPool.RegisterWaitForSingleObject(open, (_, _) => Dispatcher.BeginInvoke(ShowSettings), null, Timeout.Infinite, executeOnlyOnce: false);
    }

    /// <summary>What would stop Fuse from answering, told once on first launch instead of at the first question.</summary>
    private List<string> StartProblems()
    {
        List<string> problems = [];
        var folders = new List<string> { Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".local", "bin") };
        folders.AddRange((Environment.GetEnvironmentVariable("PATH") ?? "").Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries));
        if (!folders.Any(f => File.Exists(Path.Combine(f, "claude.exe"))))
            problems.Add(T("Chưa có Claude Code nên Fuse chưa trả lời được. Cài Claude Code và đăng nhập, rồi mở lại Fuse.", "Claude Code isn't installed, so Fuse can't answer yet. Install Claude Code, sign in, then reopen Fuse."));
        return problems;
    }

    private void Compose()
    {
        _setup = new AppSetup(() => Language);
        var pictures = new PictureShelf();
        var figma = new FigmaEditor(() => Language, pictures);
        _owned.Add(figma);
        IAppEditor[] editors = [new PowerPointEditor(() => Language, pictures), new BlenderEditor(() => Language), figma];

        var advisor = new DesignAdvisor();
        advisor.Diagnostic += _log.Write;
        var brain = _brain = new ClaudeBrain(advisor, DesignAdvisor.Guide, editors.ToDictionary(x => x.App, x => x.ActionGuide));
        brain.Diagnostic += _log.Write;
        var images = new CodexImageGenerator(() => Language);
        images.Diagnostic += _log.Write;
        var reader = new ScreenReader();
        reader.Diagnostic += _log.Write;
        var overlay = _overlay = new FuseOverlay(_settings, images);
        overlay.Noted += _log.Write;
        _owned.Add(overlay);
        var activation = new ActivationSource(_settings);
        _owned.Add(activation);

        Tray? tray = null;
        var saidDownloading = false;
        var feed = VelopackFeed.Create();
        var chosenModels = Environment.GetEnvironmentVariable(VoiceModels.FolderVariable);
        var models = VoiceModels.Folder(chosenModels, AppContext.BaseDirectory, feed.InstallFolder);
        if (string.IsNullOrEmpty(chosenModels)) models = VoiceModels.MoveOld(AppContext.BaseDirectory, models, _log.Write);
        var voice = _voice = new LocalVoice(models, new Progress<VoiceDownload>(d =>
        {
            var percent = d.TotalBytes == 0 ? 0 : d.BytesDone * 100 / d.TotalBytes;
            tray?.Describe(percent >= 100 ? "Fuse" : T($"Fuse · đang tải giọng nói {percent}%", $"Fuse · downloading voice {percent}%"));
            if (saidDownloading || percent >= 100) return;
            saidDownloading = true;
            overlay.BeginReply();
            overlay.AppendReply(T($"Đang tải giọng nói, khoảng {d.TotalBytes / 1_000_000} MB. Bạn vẫn gõ chữ được. Rê chuột lên biểu tượng Fuse cạnh đồng hồ để xem tiến độ.", $"Downloading voice, about {d.TotalBytes / 1_000_000} MB. You can keep typing. Point at the Fuse icon by the clock to see the progress."));
        }));
        var capture = new ScreenCapture(_settings);
        capture.SaveFailed += (message, cause) =>
        {
            _log.Write($"Saving a screenshot copy failed: {cause}");
            Dispatcher.BeginInvoke(() => tray?.Notify(message));
        };
        var conductor = new Conductor(new(
            _settings, activation, capture, reader, new PointResolver(), brain, images, overlay, voice, editors, pictures,
            ct => brain.WarmUpAsync(Language, ct), () => brain.ResetAsync(), Desktop.ActiveWindow, Desktop.Cursor, SavePicture,
            page => Process.Start(new ProcessStartInfo(page.AbsoluteUri) { UseShellExecute = true })?.Dispose(), _log.Write) { Skills = new SkillLog(SkillLog.DefaultPath) });
        _owned.Add(conductor);
        voice.Failed += conductor.OnVoiceFailed;

        _settings.Changed += s => ApplyStartWithWindows(s.StartWithWindows);
        var updater = _updater = new Updater(feed, () => conductor.Job, T, _log.Write, m => Dispatcher.BeginInvoke(() => tray?.Notify(m)), () => Dispatcher.BeginInvoke(() => Shutdown()));
        _owned.Add(updater);
        _owned.Add(tray = new Tray(T, ShowSettings, ConnectFigma, () => figma.ConnectionCode, ConnectBlender, Shutdown, () => updater.MenuItem, () => _ = updater.RestartIntoUpdateAsync()));
        updater.Ready += version => Dispatcher.BeginInvoke(() => tray?.Notify(T(
            $"Fuse {version} đã sẵn sàng — bấm chuột phải vào biểu tượng để cập nhật.",
            $"Fuse {version} is ready — right-click the icon to update."), problem: false));
        updater.Start();
        overlay.SetMood(MascotMood.Idle);

        if (_settings.UnreadableFile is { } damaged)
            _startMessages.Add(T($"File cài đặt bị hỏng nên Fuse dùng cài đặt mặc định. Bản cũ được giữ ở {damaged}.", $"Your settings file was damaged, so Fuse is using the defaults. The old file was kept at {damaged}."));
        try
        {
            figma.Start();
        }
        catch (EditException x)
        {
            _log.Write(x.ToString());
            _startMessages.Add(x.UserMessage);
        }
        // Without the keys only the menu works.
        try
        {
            activation.Start();
        }
        catch (InvalidOperationException x)
        {
            _log.Write(x.ToString());
            _startMessages.Add(x.Message); // written for the user, see ActivationSource.Start
        }
    }

    private void ConnectFigma()
    {
        try
        {
            var guide = _setup.WriteFigmaPlugin();
            ShowSteps(guide);
            AppSetup.ShowInFolder(guide);
        }
        catch (EditException x)
        {
            _log.Write(x.ToString());
            _overlay!.ShowError(x.UserMessage);
        }
    }

    private async void ConnectBlender()
    {
        _overlay!.ShowProgress(T("Đang cài add-on vào Blender…", "Adding the add-on to Blender…"));
        try
        {
            var done = await _setup.InstallBlenderAddOnAsync();
            _overlay.ShowProgress(null);
            ShowSteps(done);
        }
        catch (EditException x)
        {
            _log.Write(x.ToString());
            _overlay.ShowProgress(null);
            try
            {
                ShowSteps(_setup.WriteBlenderAddOn(), x.UserMessage);
            }
            catch (EditException writing)
            {
                _log.Write(writing.ToString());
                _overlay.ShowError(writing.UserMessage);
            }
        }
    }

    private void ShowSteps(SetupGuide guide, string? first = null)
    {
        _overlay!.BeginReply();
        var steps = guide.Steps.Count == 1 ? guide.Steps : guide.Steps.Select((s, i) => $"{i + 1}. {s}");
        _overlay.AppendReply(string.Join("\n", first is null ? steps : steps.Prepend(first)));
    }

    private void ShowSettings()
    {
        if (_settingsWindow is null)
        {
            _settingsWindow = new SettingsWindow(_settings) { DeleteSkillLog = () => Task.Run(() => new SkillLog(SkillLog.DefaultPath).Delete()) };
            _settingsWindow.Closed += (_, _) => _settingsWindow = null;
            _settingsWindow.Show();
        }
        _settingsWindow.Activate();
    }

    private string SavePicture(byte[] png)
    {
        var folder = Path.Combine(_settings.Current.ScreenshotFolder ?? ScreenCapture.DefaultFolder, "Generated");
        Directory.CreateDirectory(folder);
        var path = Path.Combine(folder, $"fuse-{DateTime.Now:yyyyMMdd-HHmmss}.png");
        File.WriteAllBytes(path, png);
        return path;
    }

    private static void ApplyStartWithWindows(bool on)
    {
        using var run = Registry.CurrentUser.CreateSubKey(RunKey);
        if (on) run.SetValue("Fuse", $"\"{Environment.ProcessPath}\"");
        else run.DeleteValue("Fuse", throwOnMissingValue: false);
    }

    protected override void OnExit(ExitEventArgs e)
    {
        _updater?.ApplyOnExit();
        foreach (var part in Enumerable.Reverse(_owned)) part.Dispose();
        // Windows frees whatever does not close in time.
        Task.Run(() => Task.WhenAll(_brain?.DisposeAsync().AsTask() ?? Task.CompletedTask, _voice?.DisposeAsync().AsTask() ?? Task.CompletedTask)).Wait(TimeSpan.FromSeconds(5));
        base.OnExit(e);
    }
}
