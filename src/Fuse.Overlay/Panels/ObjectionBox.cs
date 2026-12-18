using System.Globalization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>
/// Under the flaws: what the user and Fuse said about them, oldest first, and a one-line box to argue against one.
/// It lives as long as its review; while an answer is coming the box can still be used.
/// </summary>
internal sealed class ObjectionBox : StackPanel
{
    private readonly Action<string> _send;
    private readonly Action<int> _keep;
    private readonly StackPanel _thread = new();
    private readonly ScrollViewer _scroll;
    private readonly TextBox _input;
    private readonly TextBlock _hint;
    private StackPanel? _thinking;
    private bool _isUnanswered;

    /// <param name="send">The user sent this text.</param>
    /// <param name="keep">The user chose Keep for this flaw, numbered from 1.</param>
    public ObjectionBox(Action<string> send, Action<int> keep)
    {
        (_send, _keep) = (send, keep);
        _scroll = new ScrollViewer { Content = _thread, MaxHeight = 132, VerticalScrollBarVisibility = ScrollBarVisibility.Hidden, Focusable = false, Margin = new(0, 12, 0, 8), Visibility = Visibility.Collapsed };
        _input = new TextBox
        {
            Background = Brushes.Transparent, BorderThickness = new(0), Foreground = Ink.Paper, CaretBrush = Ink.Paper, FontSize = 12.5,
            VerticalContentAlignment = VerticalAlignment.Center, Padding = new(9, 0, 9, 0), MaxLength = 500,
        }.Id("ObjectionInput");
        AutomationProperties.SetName(_input, Words.Get("ObjectionHint"));
        _hint = new TextBlock { Text = Words.Get("ObjectionHint"), FontSize = 12.5, Foreground = Ink.Soft, Margin = new(12, 0, 0, 0), VerticalAlignment = VerticalAlignment.Center, IsHitTestVisible = false, TextTrimming = TextTrimming.CharacterEllipsis };
        var field = new Border { Height = 34, CornerRadius = new(9), BorderThickness = new(1.5), BorderBrush = Ink.Edge, Background = Ink.Field, Child = new Grid { Children = { _hint, _input } } };
        _input.TextChanged += (_, _) => _hint.Visibility = _input.Text.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
        _input.IsKeyboardFocusedChanged += (_, _) => field.BorderBrush = _input.IsKeyboardFocused ? Ink.Orange : Ink.Edge;
        _input.PreviewKeyDown += (_, e) =>
        {
            if (e.Key != Key.Enter) return;
            e.Handled = true;
            Send();
        };
        var sendButton = new PaperButton(ButtonLook.Send, Words.Get("Send"), Send) { Margin = new(8, -3, 0, 0), VerticalAlignment = VerticalAlignment.Center }.Id("ObjectionSend");
        var row = new Grid { Margin = new(0, 4, 0, 0) };
        row.ColumnDefinitions.Add(new());
        row.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        Grid.SetColumn(sendButton, 1);
        row.Children.Add(field);
        row.Children.Add(sendButton);
        Children.Add(_scroll);
        Children.Add(new Border { Height = 1, Background = Ink.Seam, Margin = new(0, 0, 0, 8) });
        Children.Add(row);
    }

    public TextBox Input => _input;

    /// <summary>Messages so far, oldest first, as they read.</summary>
    public IEnumerable<string> Said => _thread.Children.OfType<FrameworkElement>().Select(Line);

    /// <summary>An answer is on its way.</summary>
    public bool IsWaiting => _thinking is not null;

    private void Send()
    {
        var text = _input.Text.Trim();
        if (text.Length == 0) return;
        _input.Clear();
        Add(Mine(text));
        _isUnanswered = true;
        Think(true);
        _send(text);
    }

    /// <summary>One thinking line, however many messages are on their way.</summary>
    private void Think(bool on)
    {
        if (on) _thinking ??= Add(Fuses(Words.Get("Thinking") + "…", italic: true));
        else if (_thinking is not null)
        {
            _thread.Children.Remove(_thinking);
            _thinking = null;
        }
    }

    /// <summary>
    /// Fuse started or stopped working. Stopped without an answer, it was cancelled, and the thinking line goes. A second message cancels
    /// the first and starts again at once, which brings the line back.
    /// </summary>
    public void Working(bool on) => Think(on && _isUnanswered);

    /// <summary>No answer is coming: it failed.</summary>
    public void GiveUp()
    {
        _isUnanswered = false;
        Think(false);
    }

    /// <summary>Fuse's answer, below the user's message; with Keep and Fix for a flaw it still wants changed.</summary>
    public void Answer(ObjectionReply reply)
    {
        GiveUp();
        var line = Fuses(reply.Text, italic: false);
        if (reply.Confirm is not { } number)
        {
            Add(line);
            return;
        }
        StackPanel? chips = null;
        void Choose(bool keep)
        {
            line.Children.Remove(chips!);
            if (keep) _keep(number);
            Add(Fuses(keep ? Words.Get("ObjectionKeptLine", number) : Words.Get("ObjectionFixLine", number), italic: false));
        }
        chips = new StackPanel
        {
            Orientation = Orientation.Horizontal, Margin = new(0, 5, 0, 0),
            Children =
            {
                new PaperButton(ButtonLook.Chip, Words.Get("ChipKeep"), () => Choose(true)) { Margin = new(0, 0, 6, 0) }.Id("ObjectionKeep" + number.ToString(CultureInfo.InvariantCulture)),
                new PaperButton(ButtonLook.Chip, Words.Get("ChipFix"), () => Choose(false)).Id("ObjectionFix" + number.ToString(CultureInfo.InvariantCulture)),
            },
        };
        line.Children.Add(chips);
        Add(line);
    }

    private T Add<T>(T message) where T : FrameworkElement
    {
        message.Margin = new(0, _thread.Children.Count == 0 ? 0 : 6, 0, 0);
        _thread.Children.Add(message);
        _scroll.Visibility = Visibility.Visible;
        // The newest at the bottom, in view.
        Dispatcher.BeginInvoke(_scroll.ScrollToEnd, DispatcherPriority.Loaded);
        return message;
    }

    private static Border Mine(string text) => new Border
    {
        Background = Ink.Cap, CornerRadius = new(12, 12, 3, 12), Padding = new(10, 6, 10, 6), HorizontalAlignment = HorizontalAlignment.Right, MaxWidth = 320,
        Child = new TextBlock { Text = text, FontSize = 12.5, Foreground = Ink.Paper, TextWrapping = TextWrapping.Wrap },
    }.Id("ObjectionMine");

    private static StackPanel Fuses(string text, bool italic)
    {
        var words = new TextBlock { Text = text, FontSize = 12.5, Foreground = Ink.Said, TextWrapping = TextWrapping.Wrap, FontStyle = italic ? FontStyles.Italic : FontStyles.Normal };
        AutomationProperties.SetLiveSetting(words, AutomationLiveSetting.Polite);
        return new StackPanel { HorizontalAlignment = HorizontalAlignment.Left, MaxWidth = 340, Children = { words } }.Id(italic ? "ObjectionThinking" : "ObjectionFuse");
    }

    private static string Line(FrameworkElement message) => message switch
    {
        Border { Child: TextBlock t } => "me: " + t.Text,
        StackPanel { Children: [TextBlock t, ..] } => "fuse: " + t.Text,
        _ => "",
    };
}
