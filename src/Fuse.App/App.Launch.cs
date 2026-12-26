using Fuse.Contracts;
using Fuse.Core;
using Fuse.Overlay;
using Fuse.Pointing;

namespace Fuse.App;

/// <summary>The launch edition: the island and Adjust page. Nothing here asks an AI, listens to the microphone or opens a port.</summary>
public partial class App
{
    /// <summary>Long enough to be read by someone who was not looking: it is the only guide there is.</summary>
    private static readonly TimeSpan HelloTime = TimeSpan.FromSeconds(30);

    private void ComposeLaunch()
    {
        var reader = new ScreenReader();
        reader.Diagnostic += _log.Write;
        var overlay = _overlay = new FuseOverlay(_settings, adjustOnly: true);
        overlay.Noted += _log.Write;
        _owned.Add(overlay);
        var activation = _activation = new ActivationSource(_settings);
        _owned.Add(activation);
        var capture = new ScreenCapture(_settings);
        capture.SaveFailed += (message, cause) =>
        {
            _log.Write($"Saving a screenshot copy failed: {cause}");
            Dispatcher.BeginInvoke(() => _tray?.Notify(message));
        };
        var adjuster = new PageAdjuster(overlay, reader, Desktop.ActiveHandle, Desktop.ActiveWindow, (window, _, ct) => capture.CaptureWindowAsync(window, ct), _log.Write, Track)
        {
            NoParts = LaunchConductor.NoParts,
        };
        var conductor = new LaunchConductor(activation, overlay, reader, adjuster, () => overlay.IsEditing, e => e is WindowCaptureException w ? w.Message : null, _log.Write, Track);
        _owned.Add(conductor);
        overlay.DiagnosticAction += OnDiagnosticAction;
        overlay.CopyReportRequested += CopyReport;
        overlay.OpenLogRequested += OpenLog;

        var updater = StayUpToDate(VelopackFeed.Create(), () => conductor.Job);
        _commands = new CommandBoard(overlay, _log.Write) { Track = Track };
        // What the diagnostics' rows run.
        _commands.Add(new("update", "Update", [], () => _ = UpdateNowAsync(updater)));
        updater.Start();
        TellSettingsProblems();
        ListenForKeys(activation);
    }

    /// <summary>There is no setup and no practice: one line on the island says what to do, longer the first time.</summary>
    private void SayHowToStart(bool isFirstLaunch, bool hasProblems)
    {
        if (!isFirstLaunch) SayHelloAfterUpdate();
        // A problem at start has the island; the peek says "Adjust" anyway.
        else if (!hasProblems) _overlay!.ShowHello("Open a page, then click here.", HelloTime);
    }
}
