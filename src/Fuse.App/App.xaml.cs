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
    private ClaudeMockupBrain? _mockups;
    private FuseOverlay? _overlay;
    private AppSetup _setup = null!;
    private SettingsWindow? _settingsWindow;
    private readonly List<long> _crashes = [];
    private bool _isReportingCrash;
    /// <summary>Messages from starting up, shown together once everything is ready so none hides another.</summary>
    private readonly List<string> _startMessages = [];
    private Updater? _updater;
    private CommandBoard _commands = null!;
    private bool _keysFailed;
    private long _resetAskedAt = long.MinValue;
    private Func<string?> _figmaCode = () => null;
    private ActivationSource? _activation;
    private PowerPointEditor? _powerPoint;
    private FigmaEditor? _figma;
    private BlenderEditor? _blender;
    private ClaudeCodeStatus? _claude;
    private Conductor? _conductor;
    private ClaudeConnection? _connection;
    /// <summary>Openings of the text box in this run; a new user's first ones list every command.</summary>
    private int _boxOpenings;
    private float? _micLevel;
    private static string LogPath => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fuse", "log.txt");
    private static string Version => typeof(App).Assembly.GetName().Version is { } v ? $"{v.Major}.{v.Minor}.{v.Build}" : "?";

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
            // Another program can hold the same name. Then nobody hears the signal, and closing without a word looks like a broken Fuse.
            using var me = Process.GetCurrentProcess();
            if (!Process.GetProcessesByName(me.ProcessName).Any(p => p.Id != me.Id && p.SessionId == me.SessionId))
            {
                _log.Write("Fuse did not start: another program holds its start signal.");
                System.Windows.MessageBox.Show("Một chương trình khác đang chặn Fuse khởi động. Khởi động lại Windows rồi mở lại Fuse.\n\nAnother program is keeping Fuse from starting. Restart Windows, then open Fuse again.", "Fuse");
            }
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
                // One line each, so a different error among them is not lost.
                if (_crashes.Count <= 20) _log.Write($"{x.Exception.GetType().Name}: {x.Exception.Message} {x.Exception.StackTrace?.Split('\n').FirstOrDefault()?.Trim()}");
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
        // Errors outside the UI thread: the first kind ends Fuse, so the log is all that is left of it.
        AppDomain.CurrentDomain.UnhandledException += (_, x) => _log.Write($"Fuse stopped: {x.ExceptionObject}");
        TaskScheduler.UnobservedTaskException += (_, x) => _log.Write($"An error nobody waited for: {x.Exception}");
        var isFirstLaunch = _settings.Current.Language is null;
        if (isFirstLaunch) new LanguageWindow(_settings).ShowDialog();
        if (_settings.Current.Language is null)
        {
            Shutdown();
            return;
        }
        ForgetPastedPictures();
        Compose();
        TellFailedUpdate();
        // Without Claude Code its own panel opens and installs it; an error saying the same would still be there afterwards.
        var problems = (IReadOnlyList<string>)[.. _startMessages];
        Track("app_started", new Dictionary<string, object?>
        {
            ["first_launch"] = isFirstLaunch, ["voice"] = _settings.Current.VoiceEnabled, ["summon_key"] = _settings.Current.SummonKey,
            ["menu_key"] = _settings.Current.MenuKeyEnabled, ["start_with_windows"] = _settings.Current.StartWithWindows,
            ["keep_brand"] = _settings.Current.KeepBrand, ["tutorial_done"] = _settings.Current.TutorialDone, ["problems"] = problems.Count,
        });
        if (problems.Count > 0) _overlay!.ShowError(string.Join("\n\n", problems));
        if (isFirstLaunch)
        {
            // Connect Claude first, then the practice; the practice needs no Claude, so leaving the panel for later still starts it.
            _connection!.Finished += () => Dispatcher.BeginInvoke(StartTutorialOnce);
            _connection.Open();
        }
        else
        {
            _connection!.Open(quietIfReady: true);
            SayHelloAfterUpdate();
        }
        ThreadPool.RegisterWaitForSingleObject(open, (_, _) => Dispatcher.BeginInvoke(ShowSettings), null, Timeout.Infinite, executeOnlyOnce: false);
    }

    private bool _tutorialStarted;

    private void StartTutorialOnce()
    {
        if (_tutorialStarted || _settings.Current.TutorialDone) return;
        _tutorialStarted = true;
        _conductor!.StartTutorial();
    }

    private static string FailedUpdatePath => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fuse", "update-failed.txt");

    private void KeepFailedUpdate(string message)
    {
        try
        {
            File.WriteAllText(FailedUpdatePath, message);
        }
        catch (Exception x) when (x is IOException or UnauthorizedAccessException)
        {
            _log.Write($"Could not keep the failed update for the next start: {x.Message}");
        }
    }

    /// <summary>An update that could not be installed while quitting is said at the next start.</summary>
    private void TellFailedUpdate()
    {
        try
        {
            if (!File.Exists(FailedUpdatePath)) return;
            _startMessages.Add(File.ReadAllText(FailedUpdatePath));
            File.Delete(FailedUpdatePath);
        }
        catch (Exception x) when (x is IOException or UnauthorizedAccessException)
        {
            _log.Write($"Could not read the failed update from last time: {x.Message}");
        }
    }

    private static string SeenVersionPath => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fuse", "version.txt");

    /// <summary>Tia says hello once after each update, so the user knows Fuse is still there and what changed in how to call it.</summary>
    private void SayHelloAfterUpdate()
    {
        try
        {
            var seen = File.Exists(SeenVersionPath) ? File.ReadAllText(SeenVersionPath).Trim() : null;
            if (seen == Version) return;
            Directory.CreateDirectory(Path.GetDirectoryName(SeenVersionPath)!);
            File.WriteAllText(SeenVersionPath, Version);
            if (seen is null && _settings.Current.TutorialDone) return; // version tracking began with this build; nothing to announce
            _overlay!.ShowHello(T($"Fuse đã lên bản {Version}. Giữ Ctrl+Win+Alt để gọi; gõ chữ trong ô để xem mọi lệnh.",
                $"Fuse is now {Version}. Hold Ctrl+Win+Alt to call it; type in the box to see every command."));
        }
        catch (Exception x) when (x is IOException or UnauthorizedAccessException)
        {
            _log.Write($"Could not read or write the seen version: {x.Message}");
        }
    }

    /// <summary>Pasted pictures are only needed while their question or note is open, so none stay after Fuse closes.</summary>
    private void ForgetPastedPictures()
    {
        var folder = Path.Combine(Path.GetTempPath(), "Fuse", "pasted");
        try
        {
            if (Directory.Exists(folder)) Directory.Delete(folder, recursive: true);
        }
        catch (Exception x) when (x is IOException or UnauthorizedAccessException)
        {
            _log.Write($"Could not clear pasted pictures: {x.Message}");
        }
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

    private Usage? _usage;

    private void Track(string name, IReadOnlyDictionary<string, object?>? properties) => _usage?.Track(name, properties);

    private void Compose()
    {
        // First in, so it is disposed last and the exit event goes out with everything else.
        _usage = new Usage(Usage.DefaultFolder, () => _settings.Current.ShareUsage, Usage.KeyFromBuild(), new Dictionary<string, object>
        {
            ["app_version"] = Version,
            ["os_build"] = Environment.OSVersion.Version.Build,
            ["language"] = Language,
            ["screens"] = System.Windows.Forms.Screen.AllScreens.Length,
            ["scale_percent"] = (int)Math.Round(System.Windows.Forms.Screen.PrimaryScreen is { } screen ? 100.0 * screen.Bounds.Width / System.Windows.SystemParameters.PrimaryScreenWidth : 100),
        }, _log.Write);
        _owned.Add(_usage);
        _setup = new AppSetup(() => Language);
        var pictures = new PictureShelf();
        var figma = new FigmaEditor(() => Language, pictures);
        _owned.Add(figma);
        _figma = figma;
        _powerPoint = new PowerPointEditor(() => Language, pictures);
        _blender = new BlenderEditor(() => Language);
        IAppEditor[] editors = [_powerPoint, _blender, figma];

        var advisor = new DesignAdvisor();
        advisor.Diagnostic += _log.Write;
        var brain = _brain = new ClaudeBrain(advisor, DesignAdvisor.Guide, editors.ToDictionary(x => x.App, x => x.ActionGuide));
        brain.Diagnostic += _log.Write;
        var mockups = _mockups = new ClaudeMockupBrain();
        mockups.Diagnostic += _log.Write;
        var images = new CodexImageGenerator(() => Language);
        images.Diagnostic += _log.Write;
        var reader = new ScreenReader();
        reader.Diagnostic += _log.Write;
        var overlay = _overlay = new FuseOverlay(_settings, images);
        overlay.Noted += _log.Write;
        _owned.Add(overlay);
        var activation = _activation = new ActivationSource(_settings);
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
            tray?.Describe(percent >= 100 ? T("Fuse: giữ Ctrl+Win+Alt", "Fuse: hold Ctrl+Win+Alt") : T($"Fuse · đang tải giọng nói {percent}%", $"Fuse · downloading voice {percent}%"));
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
        var commands = _commands = new CommandBoard(overlay, () => Language, _log.Write)
        {
            ListAll = () => !_settings.Current.TutorialDone || ++_boxOpenings <= 20,
            Track = Track,
            OnUi = run => Dispatcher.BeginInvoke(run),
        };
        var claudeSetup = new ClaudeCodeSetup(() => Language);
        claudeSetup.Output += line => _log.Write($"claude setup: {line}");
        var connection = _connection = new ClaudeConnection(overlay, new OfficialClaudeSetup(claudeSetup), () => Language, _log.Write) { Track = Track };
        connection.Ready += status => _claude = status;
        _owned.Add(connection);
        overlay.DiagnosticAction += OnDiagnosticAction;
        overlay.CopyReportRequested += CopyReport;
        overlay.OpenLogRequested += OpenLog;
        _figmaCode = () => figma.ConnectionCode;
        var conductor = new Conductor(new(
            _settings, activation, capture, reader, new PointResolver(), brain, images, overlay, voice, editors, pictures,
            ct => brain.WarmUpAsync(Language, ct), () => brain.ResetAsync(), Desktop.ActiveWindow, Desktop.Cursor, SavePicture,
            page => Process.Start(new ProcessStartInfo(page.AbsoluteUri) { UseShellExecute = true })?.Dispose(), _log.Write) { Skills = new SkillLog(SkillLog.DefaultPath), Commands = commands, Mockups = mockups, Brand = new BrandMemory(BrandMemory.DefaultPath), ActiveTitle = Desktop.ActiveTitle, Track = Track,
                ActiveHandle = Desktop.ActiveHandle, CaptureWindow = capture.CaptureWindowAsync, UserMessage = e => e is WindowCaptureException w ? w.Message : null });
        _owned.Add(conductor);
        _conductor = conductor;
        voice.Failed += conductor.OnVoiceFailed;

        _installFolder = feed.InstallFolder;
        // Unread settings are guesses, and a guess must not switch on a start with Windows the user switched off.
        if (_settings.ReadProblem is null) ApplyStartWithWindows(_settings.Current.StartWithWindows);
        _settings.Changed += s => ApplyStartWithWindows(s.StartWithWindows);
        var updater = _updater = new Updater(feed, () => conductor.Job, T, _log.Write, m => Dispatcher.BeginInvoke(() => tray?.Notify(m)), () => Dispatcher.BeginInvoke(() => Shutdown()), tellNextStart: KeepFailedUpdate);
        _owned.Add(updater);
        _owned.Add(tray = new Tray(T, ShowSettings, Shutdown, () => updater.MenuItem, () => _ = updater.RestartIntoUpdateAsync(),
            () => NeedsAttention() ? T("Fuse cần chú ý", "Fuse needs attention") : null, ShowDiagnostics));
        AddCommands(commands, figma, updater);
        updater.Ready += version => Dispatcher.BeginInvoke(() => tray?.Notify(T(
            $"Fuse {version} đã sẵn sàng — bấm chuột phải vào biểu tượng để cập nhật.",
            $"Fuse {version} is ready — right-click the icon to update."), problem: false));
        updater.Start();
        overlay.SetMood(MascotMood.Idle);

        if (_settings.ReadProblem is { } unread)
        {
            _log.Write($"Settings were not read: {_settings.ReadFailure}");
            _startMessages.Add(unread);
        }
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
            _keysFailed = true;
            _startMessages.Add(x.Message); // written for the user, see ActivationSource.Start
        }
    }

    private void AddCommands(CommandBoard commands, FigmaEditor figma, Updater updater)
    {
        commands.Add(new("settings", "Cài đặt", "Settings", ["cài đặt", "settings", "cai dat"], ShowSettings));
        commands.Add(new("figma", "Nối với Figma", "Connect Figma", ["nối figma", "nối với figma", "connect figma", "figma"], ConnectFigma));
        commands.Add(new("figmaCode", "Sao chép mã nối Figma", "Copy the Figma code", ["mã figma", "figma code"],
            () => System.Windows.Clipboard.SetText(figma.ConnectionCode!), () => figma.ConnectionCode is { Length: > 0 }));
        commands.Add(new("blender", "Nối với Blender", "Connect Blender", ["nối blender", "nối với blender", "connect blender", "blender"], ConnectBlender));
        commands.Add(new("update", "Cập nhật", "Update", ["cập nhật", "update"], () => _ = UpdateNowAsync(updater)));
        commands.Add(new("connectClaude", "Kết nối Claude", "Connect Claude", ["kết nối claude", "nối claude", "cài claude", "đăng nhập claude", "connect claude", "claude"],
            () => _connection!.Open()));
        commands.Add(new("practice", "Tập dùng Fuse", "Practice", ["tập", "tập dùng", "luyện tập", "practice", "tutorial"], () =>
        {
            _tutorialStarted = true;
            _conductor!.StartTutorial();
        }));
        commands.Add(new("help", "Cách gọi Fuse", "How to call Fuse", ["trợ giúp", "hướng dẫn", "help"], () => _overlay!.ShowWelcome(StartProblems())));
        commands.Add(new("deleteSkillLog", "Xóa nhật ký kỹ năng", "Delete the skill log", ["xóa nhật ký", "delete skill log"], DeleteSkillLog));
        commands.Add(new("showBrand", "Xem thương hiệu đã nhớ", "Show remembered brands", ["thương hiệu", "thương hiệu đã nhớ", "brand", "remembered brands"], ShowBrand));
        commands.Add(new("deleteBrand", "Xóa thương hiệu đã nhớ", "Delete remembered brands", ["xóa thương hiệu", "delete brand", "delete remembered brands"], DeleteBrand));
        commands.Add(new("diagnose", "Chẩn đoán", "Diagnose", ["chẩn đoán", "diagnose", "debug", "/debug"], ShowDiagnostics));
        commands.Add(new("resetFirstLaunch", "Đặt lại lần đầu", "Reset first launch", ["đặt lại lần đầu", "reset first launch"], ResetFirstLaunch));
        commands.Add(new("quit", "Thoát Fuse", "Quit Fuse", ["thoát", "quit", "exit"], Shutdown));
    }

    private async Task UpdateNowAsync(Updater updater)
    {
        if (updater.ReadyVersion is not null)
        {
            await updater.RestartIntoUpdateAsync();
            return;
        }
        bool isChecked;
        _overlay!.ShowProgress(T("Đang kiểm tra bản mới…", "Checking for a new version…"));
        try
        {
            isChecked = await updater.CheckOnceAsync(CancellationToken.None);
        }
        finally
        {
            _overlay.ShowProgress(null);
        }
        if (!isChecked)
        {
            _overlay.ShowError(T("Không kiểm tra hoặc tải được bản cập nhật. Hãy kiểm tra mạng và chỗ trống trên ổ đĩa rồi gõ \"cập nhật\" lần nữa.",
                "Couldn't check for or download an update. Check the internet connection and free disk space, then type \"update\" again."));
            return;
        }
        _overlay.BeginReply();
        _overlay.AppendReply(updater.ReadyVersion is { } ready
            ? T($"Fuse {ready} đã sẵn sàng. Gõ \"cập nhật\" lần nữa để cài.", $"Fuse {ready} is ready. Type \"update\" again to install it.")
            : T($"Fuse {Version} là bản mới nhất.", $"Fuse {Version} is the newest version."));
    }

    private void ShowBrand()
    {
        try
        {
            var lines = new BrandMemory(BrandMemory.DefaultPath).ReadAll();
            _overlay!.BeginReply();
            _overlay.AppendReply(lines.Count == 0 ? T("Fuse chưa nhớ thương hiệu nào.", "Fuse remembers no brand yet.") : string.Join("\n", lines.Select(l => "• " + l)));
        }
        catch (Exception x) when (x is IOException or UnauthorizedAccessException or InvalidDataException)
        {
            _log.Write(x.ToString());
            _overlay!.ShowError(T("Không đọc được phần thương hiệu đã nhớ. Gõ \"xóa thương hiệu\" để bắt đầu lại.", "Couldn't read the remembered brands. Type \"delete brand\" to start again."));
        }
    }

    private void DeleteBrand()
    {
        try
        {
            new BrandMemory(BrandMemory.DefaultPath).Delete();
            _overlay!.BeginReply();
            _overlay.AppendReply(T("Đã xóa thương hiệu đã nhớ.", "The remembered brands are deleted."));
        }
        catch (Exception x) when (x is IOException or UnauthorizedAccessException)
        {
            _log.Write(x.ToString());
            _overlay!.ShowError(T($"Không xóa được thương hiệu đã nhớ: {x.Message}", $"Couldn't delete the remembered brands: {x.Message}"));
        }
    }

    private void DeleteSkillLog()
    {
        try
        {
            new SkillLog(SkillLog.DefaultPath).Delete();
            _overlay!.BeginReply();
            _overlay.AppendReply(T("Đã xóa nhật ký kỹ năng.", "The skill log is deleted."));
        }
        catch (Exception x) when (x is IOException or UnauthorizedAccessException)
        {
            _log.Write(x.ToString());
            _overlay!.ShowError(T($"Không xóa được nhật ký kỹ năng: {x.Message}", $"Couldn't delete the skill log: {x.Message}"));
        }
    }

    /// <summary>Asks once by saying what it does; the same command again within 30 seconds does it.</summary>
    private void ResetFirstLaunch()
    {
        var now = Environment.TickCount64;
        if (now - _resetAskedAt > 30_000)
        {
            _resetAskedAt = now;
            _overlay!.BeginReply();
            _overlay.AppendReply(T("Lần mở sau Fuse sẽ hỏi lại ngôn ngữ và chỉ lại cách gọi. Gõ \"đặt lại lần đầu\" lần nữa để làm.",
                "Next time Fuse starts it asks for the language and shows how to call it again. Type \"reset first launch\" again to do it."));
            return;
        }
        _resetAskedAt = long.MinValue;
        _ = ResetAsync();

        async Task ResetAsync()
        {
            await _settings.SaveAsync(_settings.Current with { Language = null, TutorialDone = false });
            _overlay!.BeginReply();
            _overlay.AppendReply("Đã đặt lại. Thoát rồi mở lại Fuse. / Reset done. Quit and open Fuse again.");
        }
    }

    /// <summary>Checks that answer "why isn't Fuse working?". Rows with a fix carry an action. Claude Code is asked separately because it takes a moment.</summary>
    internal IReadOnlyList<DiagnosticRow> HealthRows()
    {
        List<DiagnosticRow> rows = [];
        rows.Add(_updater?.ReadyVersion is { } ready
            ? new("version", T($"Fuse {Version}, có {ready} sẵn sàng: bấm để cập nhật", $"Fuse {Version}, {ready} is ready: click to update"), false, "update")
            : new("version", T($"Fuse {Version}: bấm để tìm bản mới", $"Fuse {Version}: click to look for a new version"), false, "update"));

        if (Environment.GetEnvironmentVariable(VelopackFeed.FeedVariable) is { Length: > 0 } updates)
            rows.Add(new("feed", VelopackFeed.IsOnThisPc(updates)
                ? T($"Bản cập nhật lấy từ một thư mục, không phải từ GitHub ({VelopackFeed.FeedVariable})", $"Updates come from a folder, not from GitHub ({VelopackFeed.FeedVariable})")
                : T($"Bỏ qua thư mục cập nhật không nằm trên máy này ({VelopackFeed.FeedVariable})", $"Ignoring an update folder that is not on this PC ({VelopackFeed.FeedVariable})"), true));
        if (IsInstallOpen())
            rows.Add(new("folder", T("Tài khoản khác trên máy này sửa được Fuse: bấm để khóa lại", "Other accounts on this PC can change Fuse: click to lock it"), true, "lockFolder"));

        var keys = _activation!.Health;
        rows.Add(keys.HooksInstalled && keys.Problem is null
            ? new("keys", T("Phím gọi Fuse đang nghe", "The keys that call Fuse are listening"), false)
            : new("keys", T("Phím gọi Fuse không hoạt động: bấm để bật lại", "The keys that call Fuse aren't working: click to restart them"), true, "restartKeys"));

        rows.Add(_claude switch
        {
            null => new("claude", T("Claude Code: đang kiểm tra…", "Claude Code: checking…"), false),
            { Found: false } => new("claude", T("Chưa có Claude Code: bấm để cài", "Claude Code isn't installed: click to install it"), true, "claudePage"),
            { SignedIn: false } => new("claude", T("Claude Code chưa đăng nhập: bấm để đăng nhập", "Claude Code isn't signed in: click to sign in"), true, "claudePage"),
            { SignedIn: null } => new("claude", T($"Claude Code {_claude.Version}, không rõ đã đăng nhập chưa", $"Claude Code {_claude.Version}, sign-in unknown"), false),
            _ => new("claude", T($"Claude Code {_claude.Version}, đã đăng nhập", $"Claude Code {_claude.Version}, signed in"), false),
        });

        var voice = _voice!.Status;
        rows.Add(voice.State switch
        {
            VoiceState.Off => new("voice", T("Giọng nói: tắt (bật trong Cài đặt)", "Voice: off (turn it on in Settings)"), false, "settings"),
            VoiceState.Downloading => new("voice", T($"Giọng nói: đang tải {voice.Percent ?? 0:0}%", $"Voice: downloading {voice.Percent ?? 0:0}%"), false),
            VoiceState.Loading => new("voice", T("Giọng nói: đang nạp", "Voice: loading"), false),
            VoiceState.Ready => new("voice", T("Giọng nói: sẵn sàng", "Voice: ready"), false),
            _ => new("voice", T($"Giọng nói lỗi: {voice.Problem}. Bấm để mở Cài đặt", $"Voice failed: {voice.Problem}. Click to open Settings"), true, "settings"),
        });
        rows.Add(new("mic", _micLevel switch
        {
            null => T("Micro: bấm rồi nói thử 2 giây", "Microphone: click, then speak for 2 seconds"),
            var level when level >= LocalVoice.SpeechLevel => T($"Micro: nghe rõ ({level:P0})", $"Microphone: heard you ({level:P0})"),
            var level => T($"Micro: gần như không nghe thấy ({level:P0}). Kiểm tra micro trong Windows", $"Microphone: almost nothing heard ({level:P0}). Check the microphone in Windows"),
        }, _micLevel < LocalVoice.SpeechLevel, "micTest"));

        rows.Add(new("powerpoint", _powerPoint!.IsRunning ? T("PowerPoint: đang mở", "PowerPoint: open") : T("PowerPoint: chưa mở", "PowerPoint: not open"), false));
        rows.Add(_figma!.IsConnected
            ? new("figma", T("Figma: đã nối", "Figma: connected"), false)
            : new("figma", T("Figma: chưa nối, bấm để nối", "Figma: not connected, click to connect"), false, "figma"));
        rows.Add(_blender!.IsConnected
            ? new("blender", T("Blender: đã nối", "Blender: connected"), false)
            : new("blender", T("Blender: chưa nối, bấm để nối", "Blender: not connected, click to connect"), false, "blender"));
        var screens = System.Windows.Forms.Screen.AllScreens.Length;
        rows.Add(new("screens", T($"{screens} màn hình", $"{screens} screen(s)"), false));
        return rows;
    }

    /// <summary>Only what is known without asking anything: the keys, the voice and Claude Code's last check.</summary>
    private bool NeedsAttention() =>
        _keysFailed || _activation?.Health is { HooksInstalled: false } || _voice?.Status.State == VoiceState.Failed
        || _claude is { Found: false } or { SignedIn: false } || StartProblems().Count > 0;

    private void ShowDiagnostics()
    {
        _overlay!.ShowDiagnostics(HealthRows());
        _ = ProbeClaudeAsync();
    }

    /// <summary>Asks Claude Code whether it is installed and signed in, without a prompt, then redraws the panel.</summary>
    private async Task ProbeClaudeAsync()
    {
        try
        {
            _claude = await _brain!.ProbeAsync();
            if (_claude.Problem is { } problem) _log.Write($"Claude Code check: {problem}");
        }
        catch (Exception x) when (x is not OutOfMemoryException)
        {
            _log.Write($"Claude Code check failed: {x}");
            _claude = new(false, null, null, x.Message);
        }
        await Dispatcher.InvokeAsync(() => _overlay!.ShowDiagnostics(HealthRows()));
    }

    private bool IsInstallOpen()
    {
        if (_installFolder is not { } folder) return false;
        try
        {
            return InstallFolder.IsOpenToOthers(folder);
        }
        catch (Exception x) when (x is IOException or UnauthorizedAccessException)
        {
            _log.Write($"Could not read who may change the install folder: {x.Message}");
            return false;
        }
    }

    private async void OnDiagnosticAction(string action)
    {
        try
        {
            switch (action)
            {
                case "claudePage":
                    _connection!.Open();
                    return;
                case "restartKeys":
                    _activation!.RestartHooks();
                    _keysFailed = false;
                    break;
                case "lockFolder":
                    try
                    {
                        InstallFolder.KeepToUser(_installFolder!);
                    }
                    catch (UnauthorizedAccessException x)
                    {
                        _log.Write(x.ToString());
                        _overlay!.ShowError(T("Windows không cho Fuse khóa thư mục này. Nhờ quản trị viên của máy khóa giúp.", "Windows won't let Fuse lock this folder. Ask this PC's administrator to do it."));
                        return;
                    }
                    break;
                case "micTest":
                    _micLevel = null;
                    _overlay!.ShowDiagnostics([.. HealthRows().Select(r => r.Id == "mic" ? r with { Text = T("Micro: đang nghe…", "Microphone: listening…"), ActionId = null } : r)]);
                    _micLevel = await _voice!.MicLevelAsync(TimeSpan.FromSeconds(2));
                    break;
                default:
                    if (!_commands.Run(action)) _log.Write($"Diagnostics action {action} has no command.");
                    return; // a command shows its own panel
            }
        }
        catch (Exception x) when (x is InvalidOperationException or IOException or VoiceException)
        {
            _log.Write(x.ToString());
            // The row said "listening"; it must not stay so behind the error.
            _overlay!.ShowDiagnostics(HealthRows());
            _overlay.ShowError(x.Message);
            return;
        }
        _overlay!.ShowDiagnostics(HealthRows());
    }

    private void CopyReport()
    {
        var report = Diagnostics.Report(Version, HealthRows(), Diagnostics.Tail(LogPath), _figmaCode() is { } code ? [code] : []);
        System.Windows.Clipboard.SetText(report);
    }

    private void OpenLog()
    {
        if (!File.Exists(LogPath))
        {
            _overlay!.ShowError(T("Chưa có nhật ký nào.", "There is no log yet."));
            return;
        }
        Process.Start(new ProcessStartInfo(LogPath) { UseShellExecute = true })?.Dispose();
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
        // The panel has a Stop, and it has to stop the install and not only hide it.
        using var stop = new CancellationTokenSource();
        void Stop() => stop.Cancel();
        _overlay!.CancelRequested += Stop;
        try
        {
            await ConnectBlenderAsync(stop.Token);
        }
        catch (OperationCanceledException)
        {
            _log.Write("Installing the Blender add-on was stopped.");
            _overlay.ShowProgress(null);
        }
        finally
        {
            _overlay.CancelRequested -= Stop;
        }
    }

    private async Task ConnectBlenderAsync(CancellationToken ct)
    {
        _overlay!.ShowProgress(T("Đang cài add-on vào Blender…", "Adding the add-on to Blender…"));
        try
        {
            var done = await _setup.InstallBlenderAddOnAsync(ct);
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

    private string? _installFolder;

    /// <summary>Starts Fuse when the user signs in to Windows. Points at the installer's own Fuse.exe, which survives updates.</summary>
    private void ApplyStartWithWindows(bool on)
    {
        try
        {
            using var run = Registry.CurrentUser.CreateSubKey(RunKey);
            var exe = _installFolder is { } root && File.Exists(Path.Combine(root, "Fuse.exe")) ? Path.Combine(root, "Fuse.exe") : Environment.ProcessPath!;
            if (on) run.SetValue("Fuse", $"\"{exe}\"");
            else run.DeleteValue("Fuse", throwOnMissingValue: false);
        }
        catch (Exception x) when (x is UnauthorizedAccessException or System.Security.SecurityException or IOException)
        {
            _log.Write(x.ToString());
            _startMessages.Add(T("Fuse không tự bật cùng Windows được vì Windows chặn ghi cài đặt khởi động. Mở lại Fuse bằng tay.", "Fuse couldn't set itself to start with Windows because Windows blocked it. Open Fuse yourself."));
        }
    }

    /// <summary>Removes the start-with-Windows entry; the uninstaller calls this.</summary>
    internal static void ForgetStartWithWindows()
    {
        using var run = Registry.CurrentUser.OpenSubKey(RunKey, writable: true);
        run?.DeleteValue("Fuse", throwOnMissingValue: false);
    }

    protected override void OnExit(ExitEventArgs e)
    {
        _updater?.ApplyOnExit();
        // A second start only hands over to the Fuse already open, whose pictures these are.
        if (_overlay is not null) ForgetPastedPictures();
        foreach (var part in Enumerable.Reverse(_owned)) part.Dispose();
        // Windows frees whatever does not close in time.
        Task.Run(() => Task.WhenAll(_brain?.DisposeAsync().AsTask() ?? Task.CompletedTask, _mockups?.DisposeAsync().AsTask() ?? Task.CompletedTask, _voice?.DisposeAsync().AsTask() ?? Task.CompletedTask)).Wait(TimeSpan.FromSeconds(5));
        base.OnExit(e);
    }
}
