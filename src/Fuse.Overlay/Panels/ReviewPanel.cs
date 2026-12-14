using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Threading;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>
/// The notebook with flaws, layouts and colors. The flaws arrive many seconds before the rest, while the user is already reading,
/// so an update leaves everything that did not change exactly as it was: the paper, the open tab, the keyboard and the scrolling.
/// </summary>
internal sealed class ReviewPanel
{
    /// <summary>Pressing Fix is the user's only approval, so it must not land on a list that changed under their finger.</summary>
    public static readonly TimeSpan FixPause = TimeSpan.FromSeconds(1.5);

    private readonly DispatcherTimer _pause = new() { Interval = FixPause };
    private readonly Action<LayoutIdea> _use;
    private readonly Action<string> _copy;
    private readonly Action<IReadOnlyList<DesignFlaw>> _flawsShown;
    private readonly Tab[] _tabs;
    private readonly ContentControl _body = new() { Focusable = false };
    private readonly Border _error;
    private readonly TextBlock _errorText = Paper.Text("", SlipKind.None);
    private readonly StackPanel _flawRows = new();
    private readonly TextBlock _noFlaws = Paper.Text(Words.Get("NoFlaws"));
    private readonly PaperButton _fix;
    private readonly UIElement _flawList;
    private DesignReview _review = new([], [], []);
    private int _selected = -1;

    private sealed record Tab(PaperButton Button)
    {
        public UIElement? Content { get; set; }
    }

    /// <param name="flawsShown">Called with the flaws whose places should be marked on the screen, and with none when another tab is open.</param>
    public ReviewPanel(DesignReview review, Action<IReadOnlyList<DesignFlaw>> fix, Action<LayoutIdea> use, Action<string> copy, Action<IReadOnlyList<DesignFlaw>> flawsShown, Action close)
    {
        (_use, _copy, _flawsShown) = (use, copy, flawsShown);
        // Always the list on the paper, never the one that was there when the button was made.
        _fix = new(ButtonLook.Main, "", () =>
        {
            if (!_pause.IsEnabled) fix(_review.Flaws);
        }) { Margin = new(0, 14, 0, 0) };
        _pause.Tick += (_, _) =>
        {
            _pause.Stop();
            _fix.Opacity = 1;
        };
        _flawList = Paper.Column(0, _noFlaws, PanelFactory.WithFooter(_flawRows, _fix));
        _tabs = [.. new[] { "TabFlaws", "TabLayouts", "TabColors" }.Select((name, i) => new Tab(new(ButtonLook.Tab, Words.Get(name), () => Select(i)) { Margin = new(i == 0 ? 0 : 2, 0, 0, 0) }))];
        _tabs[0].Content = _flawList;
        var bar = Paper.Row(0, [.. _tabs.Select(t => t.Button)]);
        bar.Margin = new(-6, 0, 20, 10);
        bar.PreviewKeyDown += (_, e) =>
        {
            var open = Enumerable.Range(0, _tabs.Length).Where(IsThere).ToList();
            var at = open.IndexOf(_selected);
            int? to = e.Key switch { Key.Right => (at + 1) % open.Count, Key.Left => (at + open.Count - 1) % open.Count, Key.Home => 0, Key.End => open.Count - 1, _ => null };
            if (to is not { } index) return;
            e.Handled = true;
            Select(open[index]);
            _tabs[open[index]].Button.Focus();
        };
        _error = new() { Background = Ink.Iron, CornerRadius = new(10), Padding = new(14, 10, 14, 10), Margin = new(0, 14, 0, 0), Child = _errorText, Visibility = Visibility.Collapsed };
        _errorText.Foreground = Ink.Paper;
        AutomationProperties.SetLiveSetting(_errorText, AutomationLiveSetting.Assertive);
        Panel = new(PanelKind.Notebook, Words.Get("Review"), Paper.Column(0, bar, _body, _error), close);
        Fill(review);
        // Nothing to fix: start with what there is.
        Select(review.Flaws.Count > 0 ? 0 : IsThere(1) ? 1 : IsThere(2) ? 2 : 0);
    }

    public PanelView Panel { get; }

    public void Update(DesignReview review)
    {
        Panel.KeepSlips();
        var hasNewFlaws = !_review.Flaws.SequenceEqual(review.Flaws);
        Fill(review);
        if (hasNewFlaws) PauseFix();
        if (!IsThere(_selected)) Select(0);
        else if (_body.Content != _tabs[_selected].Content) _body.Content = Content(_selected);
        if (hasNewFlaws && _selected == 0) _flawsShown(review.Flaws);
    }

    /// <summary>Pale and deaf for a moment. Not disabled, which would take the keyboard away from it.</summary>
    private void PauseFix()
    {
        // A press already under way is for the old list.
        _fix.ReleaseMouseCapture();
        _fix.Opacity = .4;
        _pause.Stop();
        _pause.Start();
    }

    /// <summary>What went wrong after the review was shown, on the same paper so that the review stays usable.</summary>
    public void Tell(string error)
    {
        Panel.KeepSlips();
        Paper.SetText(_errorText, error);
        _error.Visibility = Visibility.Visible;
        _error.Dispatcher.BeginInvoke(() => _error.BringIntoView(), DispatcherPriority.Loaded);
        UIElementAutomationPeer.CreatePeerForElement(_errorText)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
    }

    private bool IsThere(int tab) => _tabs[tab].Button.Visibility == Visibility.Visible;

    private void Select(int index)
    {
        if (index == _selected) return;
        _selected = index;
        foreach (var (i, tab) in _tabs.Index()) tab.Button.IsSelected = tab.Button.IsTabStop = i == index;
        Panel.NewSlips();
        _body.Content = Content(index);
        _flawsShown(index == 0 ? _review.Flaws : []);
    }

    private UIElement Content(int tab) => _tabs[tab].Content ??= tab == 1 ? PanelFactory.Layouts(_review.Ideas, _use) : PanelFactory.Colors(_review.Palettes, _copy);

    private void Fill(DesignReview review)
    {
        var old = _review;
        _review = review;
        if (!old.Ideas.SequenceEqual(review.Ideas)) _tabs[1].Content = null;
        if (!old.Palettes.Select(Plain).SequenceEqual(review.Palettes.Select(Plain))) _tabs[2].Content = null;
        _tabs[1].Button.Visibility = review.Ideas.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        _tabs[2].Button.Visibility = review.Palettes.Count > 0 ? Visibility.Visible : Visibility.Collapsed;

        for (var i = 0; i < review.Flaws.Count; i++)
        {
            if (i < old.Flaws.Count && old.Flaws[i] == review.Flaws[i]) continue;
            var flaw = review.Flaws[i];
            var row = Paper.Numbered(new Dab(i + 1), Paper.Text(Sentence(flaw.Title) + " " + Sentence(flaw.Fix)));
            row.Margin = new(0, i == 0 ? 0 : 8, 0, 0);
            if (i < _flawRows.Children.Count) _flawRows.Children.RemoveAt(i);
            _flawRows.Children.Insert(i, row);
        }
        if (_flawRows.Children.Count > review.Flaws.Count) _flawRows.Children.RemoveRange(review.Flaws.Count, _flawRows.Children.Count - review.Flaws.Count);
        // A focused button that disappears would leave the keyboard nowhere.
        if (review.Flaws.Count == 0 && _fix.IsKeyboardFocused) Panel.Focus();
        _noFlaws.Visibility = review.Flaws.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        ((StackPanel)_flawList).Children[1].Visibility = review.Flaws.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        var text = review.Flaws.Count == 1 ? Words.Get("FixOne") : Words.Get("FixMany", review.Flaws.Count);
        if (_fix.Text != text)
        {
            _fix.Text = text;
            AutomationProperties.SetName(_fix, text);
        }

        static (string, string, string) Plain(Palette p) => (p.Name, p.Why, string.Join('\n', p.Colors.Select(c => c.Hex + ' ' + c.Role)));
        static string Sentence(string text) => text.Trim() is var t && t.Length > 0 && !".!?…".Contains(t[^1]) ? t + "." : t;
    }
}
