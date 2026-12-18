using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Threading;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>
/// The notebook with flaws, colors and layouts. It grows part by part for many seconds while the user is already working in it,
/// so an update only adds: every piece that is still true stays the same element in the same place, with its focus, hover and press.
/// </summary>
internal sealed class ReviewPanel
{
    private readonly Action<IReadOnlyList<ShownFlaw>> _flawsShown;
    private readonly Func<string, string> _copy;
    private readonly StackPanel _bar = new() { Orientation = Orientation.Horizontal };
    private readonly FreshEyesButton _eyes = new FreshEyesButton { HorizontalAlignment = HorizontalAlignment.Right }.Id("FreshEyes");
    private readonly ContentControl _body = new() { Focusable = false };
    private readonly Tab _flaws, _colors, _layouts;
    private Tab? _selected;

    private readonly TextBlock _noFlaws = Paper.Text(Words.Get("NoFlaws"));
    private readonly StackPanel _noFlawsBox;
    private readonly StackPanel _flawRows = new();
    private readonly UIElement _flawList;
    private readonly PaperButton _fix;
    private readonly StackPanel _strips = new();
    // Three columns from the first card on, or it would shrink under the pointer when the second arrives.
    private readonly UniformGrid _cards = new() { Columns = 3, HorizontalAlignment = HorizontalAlignment.Left };
    private readonly TextBlock _why = Paper.Text("", size: 12.5);
    private readonly PaperButton _useLayout;
    private LayoutCard? _chosen;

    private readonly ObjectionBox _objections;
    private readonly Border _error;
    private readonly TextBlock _errorText = Paper.Text("", SlipKind.None);
    private DesignReview _review = new([], [], []);

    private sealed record Tab(PaperButton Button, UIElement Content);

    /// <param name="look">Shows the reviewed area another way; returns what went wrong, or null.</param>
    /// <param name="fix">Called with the flaws the user left ticked.</param>
    /// <param name="flawsShown">Called with the flaws whose places should be marked on the screen: the one pointed at, else all that will be fixed, and none when another tab is open.</param>
    /// <param name="rebuild">Opens the reviewed area as an editable rebuild with the flaws pinned on it. Null when Fuse cannot rebuild.</param>
    /// <param name="objected">The user sent this from the objection box under the flaws.</param>
    public ReviewPanel(DesignReview review, Action<IReadOnlyList<DesignFlaw>> fix, Action<LayoutIdea> use, Func<string, string> copy, Action<IReadOnlyList<ShownFlaw>> flawsShown, Func<FreshView, string?> look, Action close, Action? rebuild = null, Action<string>? objected = null)
    {
        (_flawsShown, _copy) = (flawsShown, copy);
        // Always the list on the paper, never the one that was there when the button was made.
        _fix = new PaperButton(ButtonLook.Main, "", () => fix([.. Included.Select(r => r.Flaw)])) { Margin = new(0, 0, 14, 0) }.Id("Fix");
        // Beside Fix, quieter: Fuse fixing it is the first offer, the user fixing it by hand the second. Never more than these two.
        var rebuildButton = rebuild is null ? null : new PaperButton(ButtonLook.Quiet, Words.Get("ReviewRebuild"), rebuild) { VerticalAlignment = VerticalAlignment.Center }.Id("Rebuild");
        var actions = new WrapPanel { Margin = new(0, 12, 0, 0), Children = { _fix } };
        if (rebuildButton is not null) actions.Children.Add(rebuildButton);
        _objections = new ObjectionBox(text => objected?.Invoke(text), Keep);
        if (objected is null) _objections.Visibility = Visibility.Collapsed;
        _flawList = Paper.Column(0, PanelFactory.WithFooter(_flawRows, actions), _objections);
        _useLayout = new PaperButton(ButtonLook.Main, Words.Get("UseLayout"), () => use(_chosen!.Idea)).Id("UseLayout");
        _why.Margin = new(0, 6, 0, 10);
        var hint = Paper.Text(Words.Get("CopyHint"));
        hint.Margin = new(0, 0, 0, 4);
        // With nothing to fix, the rebuild is still there to try things by hand.
        var rebuildAlone = rebuild is null ? null : new PaperButton(ButtonLook.Quiet, Words.Get("ReviewRebuild"), rebuild) { Margin = new(0, 12, 0, 0), HorizontalAlignment = HorizontalAlignment.Left }.Id("Rebuild");
        _noFlawsBox = Paper.Column(0, _noFlaws, rebuildAlone);
        _flaws = NewTab("TabFlaws", Paper.Column(0, _noFlawsBox, _flawList));
        _colors = NewTab("TabColors", Paper.Column(0, hint, _strips));
        // A fourth layout is reached by scrolling. A second row would push the button from under the pointer.
        var row = new ScrollViewer { Content = new Border { Child = _cards, Padding = new(8, 8, 4, 0) }, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Focusable = false, Margin = new(-8, -8, -14, 0) };
        // Room for the bar is kept from the start, so the cards stay as wide when it appears. Any wider than what is left, WPF would cut off the chosen frame.
        row.SizeChanged += (_, _) => _cards.Width = Math.Max(0, row.ActualWidth - 22);
        _cards.SizeChanged += (_, _) => row.MaxHeight = _cards.ActualHeight / Math.Max(1, Math.Ceiling(_cards.Children.Count / 3.0)) + 8;
        _layouts = NewTab("TabLayouts", Paper.Column(0, row, _why, _useLayout));
        _bar.PreviewKeyDown += (_, e) =>
        {
            var (at, count) = (_bar.Children.IndexOf(_selected!.Button), _bar.Children.Count);
            int? to = e.Key switch { Key.Right => (at + 1) % count, Key.Left => (at + count - 1) % count, Key.Home => 0, Key.End => count - 1, _ => null };
            if (to is not { } index) return;
            e.Handled = true;
            var next = new[] { _flaws, _colors, _layouts }.Single(t => t.Button == _bar.Children[index]);
            Select(next);
            next.Button.Focus();
        };
        _error = new() { Background = Ink.Cap, CornerRadius = new(10), Padding = new(14, 10, 14, 10), Margin = new(0, 14, 0, 0), Child = _errorText, Visibility = Visibility.Collapsed };
        _errorText.Foreground = Ink.Paper;
        AutomationProperties.SetLiveSetting(_errorText, AutomationLiveSetting.Assertive);
        _eyes.Changed += view =>
        {
            if (look(view) is { } error)
            {
                Tell(error);
                _eyes.View = FreshView.Normal;
                return;
            }
            // Boxes would point at the wrong places on a picture that is mirrored or small.
            ShowBoxes();
        };
        // Tia sits on the island at the left of this row; the tabs start beside her, the close button is at the right.
        _bar.Margin = new(42, 0, 0, 0);
        _bar.VerticalAlignment = VerticalAlignment.Center;
        var top = new Grid { Height = 30, Margin = new(0, 0, 30, 10), Children = { _bar, _eyes } };
        var body = new Border { Margin = new(10, 0, 6, 0), Child = Paper.Column(0, _body, _error) };
        Panel = new(PanelKind.Island, Words.Get("Review"), Paper.Column(0, top, body), close, islandPadding: new Thickness(12, 9, 16, 16))
        {
            Width = 450, ExpectedHeight = 340, KeepsTop = true, // the layouts, which come last
            Opening = Fuse.Overlay.Sounds.UiMoment.ReviewOpened,
        };
        Fill(review);
        // Nothing to fix: start with what there is.
        Select(review.Flaws.Count > 0 ? _flaws : IsThere(_layouts) ? _layouts : IsThere(_colors) ? _colors : _flaws);

        Tab NewTab(string name, UIElement content)
        {
            Tab tab = null!;
            return tab = new(new PaperButton(ButtonLook.Tab, Words.Get(name), () => Select(tab)).Id(name), content);
        }
    }

    public PanelView Panel { get; }

    public void Update(DesignReview review)
    {
        Panel.KeepSlips();
        // A flaw that only gains its why, a moment later, is the same flaw: nothing to read again before Fix.
        var (hasNewFlaws, chosen) = (!_review.Flaws.Select(FlawRow.Bare).SequenceEqual(review.Flaws.Select(FlawRow.Bare)), _chosen);
        Fill(review);
        // Fix and Use are the user's only word on what they act on.
        if (hasNewFlaws) _fix.Pause();
        if (chosen is not null && chosen != _chosen) _useLayout.Pause();
        if (!IsThere(_selected!)) Select(_flaws);
        else if (hasNewFlaws) ShowBoxes();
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

    private bool IsThere(Tab tab) => _bar.Children.Contains(tab.Button);

    private void Select(Tab tab)
    {
        if (tab == _selected) return;
        _selected = tab;
        foreach (var t in new[] { _flaws, _colors, _layouts }) t.Button.IsSelected = t.Button.IsTabStop = t == tab;
        Panel.NewSlips();
        _body.Content = tab.Content;
        ShowBoxes();
    }

    private IEnumerable<FlawRow> Rows => _flawRows.Children.OfType<FlawRow>();
    private IEnumerable<FlawRow> Included => Rows.Where(r => r.IsIncluded);

    public ObjectionBox Objections => _objections;

    /// <summary>Fuse started or stopped working while the review is open: the objection box says so only while an answer may still come.</summary>
    public void Working(bool on)
    {
        Panel.KeepSlips();
        _objections.Working(on);
    }

    /// <summary>What was asked for failed: said in the review, and nothing waits for it any more.</summary>
    public void Fail(string error)
    {
        _objections.GiveUp();
        Tell(error);
    }

    /// <summary>Fuse's answer to an objection: the flaws it agrees may stay are kept, out of Fix from now on.</summary>
    public void Answer(ObjectionReply reply)
    {
        Panel.KeepSlips();
        foreach (var number in reply.Kept) Keep(number);
        _objections.Answer(reply);
    }

    /// <summary>Numbered from 1 in the review's order; a number with no flaw is left alone.</summary>
    private void Keep(int number)
    {
        if (Rows.FirstOrDefault(r => r.Number == number) is { } row) row.IsKept = true;
    }

    private void ShowBoxes()
    {
        if (_selected != _flaws || _eyes.View != FreshView.Normal)
        {
            _flawsShown([]);
            return;
        }
        var rows = Rows.FirstOrDefault(r => r.IsActive) is { } active ? [active] : Included;
        _flawsShown([.. rows.Select(r => new ShownFlaw(r.Number, r.Flaw))]);
    }

    /// <summary>Counts only the flaws still ticked, and goes away when none is.</summary>
    private void CountFix()
    {
        var count = Included.Count();
        if (count == 0) LeaveIfFocused(_fix);
        _fix.Visibility = count == 0 ? Visibility.Collapsed : Visibility.Visible;
        var text = count == 1 ? Words.Get("FixOne") : Words.Get("FixMany", count);
        if (_fix.Text == text) return;
        _fix.Text = text;
        AutomationProperties.SetName(_fix, text);
    }

    private void Choose(LayoutCard card)
    {
        _chosen = card;
        foreach (LayoutCard other in _cards.Children) other.IsChosen = other == card;
        Paper.SetText(_why, card.Idea.Why);
    }

    private void Fill(DesignReview review)
    {
        var old = _review;
        _review = review;

        // A row is its number and its flaw.
        Sync(_flawRows.Children, old.Flaws.Index().ToArray(), review.Flaws.Index().ToArray(), (a, b) => a.Index == b.Index && FlawRow.Bare(a.Item) == FlawRow.Bare(b.Item), f =>
        {
            var row = new FlawRow(f.Index + 1, f.Item);
            row.SkipChanged += () =>
            {
                Panel.KeepSlips();
                CountFix();
                ShowBoxes();
            };
            row.ActiveChanged += ShowBoxes;
            row.Pinned += () =>
            {
                foreach (var other in Rows.Where(r => r != row)) other.Unpin();
            };
            return row;
        });
        foreach (var (row, flaw) in Rows.Zip(review.Flaws)) row.Explain(flaw);
        var hasFlaws = review.Flaws.Count > 0;
        _noFlawsBox.Visibility = hasFlaws ? Visibility.Collapsed : Visibility.Visible;
        _flawList.Visibility = hasFlaws ? Visibility.Visible : Visibility.Collapsed;
        CountFix();

        Sync(_strips.Children, Painted(old), Painted(review), IsSame, p => new PaintStrip(p, _copy) { Margin = new(0, 10, 0, 0) }.Id("Palette" + (Array.IndexOf(Painted(review), p) + 1)));

        var place = _chosen is null ? 0 : _cards.Children.IndexOf(_chosen);
        Sync(_cards.Children, old.Ideas, review.Ideas, (a, b) => a == b, idea =>
        {
            var card = new LayoutCard(idea, review.Ideas.ToList().IndexOf(idea) + 1) { Margin = new(5, 5, 5, 8) };
            card.Click += (_, _) => Choose(card);
            return card;
        });
        if (_cards.Children.Count == 0) _chosen = null;
        else if (_chosen is null || !_cards.Children.Contains(_chosen)) Choose((LayoutCard)_cards.Children[Math.Min(place, _cards.Children.Count - 1)]);

        Offer(_flaws, true);
        Offer(_colors, _strips.Children.Count > 0);
        Offer(_layouts, _cards.Children.Count > 0);

        static Palette[] Painted(DesignReview r) => [.. r.Palettes.Where(p => p.Colors.Count > 0)];
        static bool IsSame(Palette a, Palette b) => (a.Name, a.Why) == (b.Name, b.Why) && a.Colors.SequenceEqual(b.Colors);
    }

    /// <summary>A new tab goes after the ones already there, so none of them slides from under the pointer.</summary>
    private void Offer(Tab tab, bool isThere)
    {
        if (isThere == IsThere(tab)) return;
        if (isThere)
        {
            tab.Button.Margin = new(_bar.Children.Count == 0 ? 0 : 2, 0, 0, 0);
            _bar.Children.Add(tab.Button);
            return;
        }
        LeaveIfFocused(tab.Button);
        _bar.Children.Remove(tab.Button);
    }

    /// <summary>Makes the elements show the new items, touching only those whose item is gone or new.</summary>
    private void Sync<T>(UIElementCollection elements, IReadOnlyList<T> old, IReadOnlyList<T> now, Func<T, T, bool> isSame, Func<T, UIElement> make)
    {
        var shown = old.ToList();
        for (var i = 0; i < now.Count; i++)
        {
            while (i < shown.Count && !now.Skip(i).Any(item => isSame(shown[i], item))) Remove(i);
            if (i < shown.Count && isSame(shown[i], now[i])) continue;
            shown.Insert(i, now[i]);
            elements.Insert(i, make(now[i]));
        }
        while (shown.Count > now.Count) Remove(now.Count);

        void Remove(int at)
        {
            LeaveIfFocused(elements[at]);
            elements.RemoveAt(at);
            shown.RemoveAt(at);
        }
    }

    /// <summary>An element that disappears with the keyboard would leave it nowhere.</summary>
    private void LeaveIfFocused(UIElement element)
    {
        if (element.IsKeyboardFocusWithin) Panel.Focus();
    }
}

/// <summary>A flaw with the number it has in the list.</summary>
internal sealed record ShownFlaw(int Number, DesignFlaw Flaw);
