using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>
/// Connecting Fuse to Claude Code, one stage at a time: one sentence, the fuse cord while something runs,
/// one main action and, where leaving makes sense, a quiet "Later". Never more than two actions, never a title.
/// </summary>
internal static class SetupPanel
{
    /// <summary>The action the stage offers, if any, and whether it may be put off.</summary>
    public static (ClaudeSetupAction? Main, bool Later) Actions(ClaudeSetupStage stage) => stage switch
    {
        ClaudeSetupStage.NotInstalled => (ClaudeSetupAction.Install, true),
        ClaudeSetupStage.NotSignedIn => (ClaudeSetupAction.SignIn, true),
        ClaudeSetupStage.Failed => (ClaudeSetupAction.Retry, true),
        // The browser is open; someone who gives up there can still say so here.
        ClaudeSetupStage.SigningIn => (null, true),
        ClaudeSetupStage.Checking or ClaudeSetupStage.Installing or ClaudeSetupStage.Ready => (null, false),
        _ => throw new ArgumentOutOfRangeException(nameof(stage), stage, "Unknown setup stage."),
    };

    /// <summary>Something runs while the stage is shown, so the cord burns.</summary>
    public static bool Waits(ClaudeSetupStage stage) => stage is ClaudeSetupStage.Checking or ClaudeSetupStage.Installing or ClaudeSetupStage.SigningIn;

    public static string Sentence(ClaudeSetup setup) => setup.Stage switch
    {
        ClaudeSetupStage.Ready => setup.Version is { Length: > 0 } version ? Words.Get("SetupReadyVersion", version.Trim()) : Words.Get("SetupReady"),
        // Every failure says what went wrong; one without words is a bug in the caller, shown as plainly as possible.
        ClaudeSetupStage.Failed => setup.Problem is { Length: > 0 } problem ? problem.Trim() : Words.Get("SetupFailed"),
        _ => Words.Get("Setup" + setup.Stage),
    };

    /// <param name="cord">Burning along the island's bottom edge while the stage waits; null otherwise.</param>
    /// <param name="choose">Called with the action of the button pressed, Later included.</param>
    /// <param name="dismiss">Puts the panel away without a word to the App.</param>
    /// <param name="notice">A quiet line under the sentence once connected, such as that usage stats are on; null for none.</param>
    public static PanelView Build(ClaudeSetup setup, FuseCord? cord, Action<ClaudeSetupAction> choose, Action dismiss, string? notice = null)
    {
        var text = Sentence(setup);
        var sentence = new TextBlock { Text = text, FontSize = 14, FontWeight = FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap, MaxWidth = 320 }.Id("SetupText");
        AutomationProperties.SetLiveSetting(sentence, AutomationLiveSetting.Polite);
        var (main, later) = Actions(setup.Stage);
        var buttons = new WrapPanel { Margin = new(0, 12, 0, 0) };
        PaperButton? first = null;
        if (main is { } action)
            buttons.Children.Add(first = new PaperButton(ButtonLook.Main, Words.Get("Setup" + action), () => choose(action)) { Margin = new(0, 0, 14, 0) }.Id("Setup" + action));
        if (later)
            buttons.Children.Add(new PaperButton(ButtonLook.Quiet, Words.Get("SetupLater"), () => choose(ClaudeSetupAction.Later)) { VerticalAlignment = VerticalAlignment.Center }.Id("SetupLater"));
        var quiet = setup.Stage == ClaudeSetupStage.Ready && notice is not null
            ? new TextBlock { Text = notice, FontSize = 12, Foreground = Ink.Soft, TextWrapping = TextWrapping.Wrap, MaxWidth = 320, Margin = new(0, 6, 0, 0) }.Id("UsageNotice")
            : null;
        var content = Paper.Column(0, sentence, quiet, buttons.Children.Count > 0 ? buttons : null);
        // The fuse burns under the words, not through them.
        if (cord is not null) content.Margin = new(0, 0, 0, 14);
        // Esc is "Later" only where Later is offered. While Fuse checks or installs it does nothing, so a stray key cannot stop the work; once connected it puts the panel away.
        Action escape = later ? () => choose(ClaudeSetupAction.Later) : setup.Stage == ClaudeSetupStage.Ready ? dismiss : () => { };
        var panel = new PanelView(PanelKind.Island, text, content, escape, showClose: false) { Cord = cord, FirstFocus = first, MinWidth = 300, LeastHeight = 46 };
        if (cord is not null) panel.Children.Add(new EdgeFuse(cord, cord.Moves));
        return panel;
    }
}
