using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Mockups;

/// <summary>
/// The little paper that opens beside a loop: what to tell Fuse about that spot, and pictures to take ideas from.
/// Enter sends; while Fuse works it shows the fuse cord and keeps the words.
/// </summary>
internal sealed class NoteBox : Border
{
    public const double BoxWidth = 270;
    private readonly TextBox _box;
    private readonly StackPanel _files = new();
    private readonly TextBlock _problem;
    private readonly PaperButton _send;
    private readonly Border _cordHolder = new() { Margin = new(0, 8, 0, 0), Visibility = Visibility.Collapsed, HorizontalAlignment = HorizontalAlignment.Left };
    private readonly bool _moves;

    /// <param name="hint">What the empty box says.</param>
    public NoteBox(Pasting pasting, bool moves, string? hint = null)
    {
        hint ??= Words.Get("MockupNote");
        _moves = moves;
        Background = Ink.Paper;
        BorderBrush = Ink.Iron;
        BorderThickness = new(2);
        CornerRadius = new(4, 12, 6, 10);
        Padding = new(12, 4, 10, 10);
        Width = BoxWidth;
        Resources = Paper.NewTheme();
        System.Windows.Automation.AutomationProperties.SetName(this, hint);
        _box = new TextBox { MaxLength = 2000, MaxHeight = 120, AcceptsReturn = true }.Id("MockupNote");
        _send = new PaperButton(ButtonLook.Send, Words.Get("Send"), Send) { VerticalAlignment = VerticalAlignment.Bottom, Margin = new(8, 0, 0, 4), IsEnabled = false }.Id("Send");
        var input = Paper.Input(_box, hint);
        Grid.SetColumn(_send, 1);
        var line = new Grid { Children = { input, _send }, ColumnDefinitions = { new(), new() { Width = GridLength.Auto } } };
        _problem = new TextBlock { TextWrapping = TextWrapping.Wrap, FontSize = 12, FontWeight = FontWeights.SemiBold, Margin = new(0, 8, 0, 0), Visibility = Visibility.Collapsed }.Id("MockupProblem");
        Child = Paper.Column(0, _problem, line, _files, _cordHolder);
        _box.TextChanged += (_, _) => Refresh();
        _box.PreviewKeyDown += (_, e) =>
        {
            if (e.Key == Key.Enter && !HeldKeys.Shift)
            {
                e.Handled = true;
                Send();
            }
            else if (e.Key == Key.Escape)
            {
                e.Handled = true;
                Closed?.Invoke();
            }
        };
        pasting.Attach(_box, Add, Tell);
        AllowDrop = true;
        void Over(object sender, DragEventArgs e)
        {
            e.Effects = e.Data.GetDataPresent(DataFormats.FileDrop) ? DragDropEffects.Copy : DragDropEffects.None;
            e.Handled = true;
        }
        PreviewDragEnter += Over;
        PreviewDragOver += Over;
        PreviewDrop += (_, e) =>
        {
            if (e.Data.GetData(DataFormats.FileDrop) is not string[] dropped) return;
            e.Handled = true;
            Tell(null);
            foreach (var file in dropped) Add(file);
        };
        // A press here is not a press on the mockup.
        MouseLeftButtonDown += (_, e) => e.Handled = true;
    }

    public TextBox Box => _box;
    public string Note => _box.Text.Trim();
    public List<string> References { get; } = [];
    /// <summary>What it is about, which stays when the user clicks or circles something else meanwhile. Empty for the whole page.</summary>
    public IReadOnlyList<PixelPoint> Loop { get; private set; } = [];
    public PixelRect? Area { get; private set; }
    public void IsAbout(MockupEditor editor) => (Loop, Area) = ([.. editor.Loop ?? []], editor.Focus);
    public bool IsWaiting { get; private set; }
    public FuseCord? Cord { get; private set; }

    /// <summary>The user sent the note; the box now waits.</summary>
    public event Action? Sent;
    public event Action? Closed;

    /// <summary>There is something in it to send.</summary>
    public bool IsReady => !IsWaiting && (Note.Length > 0 || References.Count > 0);

    private void Send()
    {
        if (!IsReady) return;
        Sent?.Invoke();
    }

    /// <summary>Only pictures help here; anything else is said to be left out.</summary>
    private void Add(string file)
    {
        if (!Pasting.IsPicture(file))
        {
            Tell(Words.Get("MockupNotPicture", Path.GetFileName(file)));
            return;
        }
        if (!References.Contains(file, StringComparer.OrdinalIgnoreCase)) References.Add(file);
        ListFiles();
    }

    private void ListFiles()
    {
        _files.Children.Clear();
        if (Pasting.DropDamaged(References) is { } damaged) Tell(damaged);
        foreach (var (index, file) in References.ToArray().Index())
        {
            var row = new DockPanel { Margin = new(0, 6, 0, 0) };
            var remove = new PaperButton(ButtonLook.Close, Words.Get("RemoveFile", Path.GetFileName(file)), () =>
            {
                References.Remove(file);
                ListFiles();
            }).Id("RemoveFile" + (index + 1));
            DockPanel.SetDock(remove, Dock.Right);
            row.Children.Add(remove);
            if (Pasting.Thumbnail(file, 36) is { } thumbnail) row.Children.Add(thumbnail);
            row.Children.Add(new TextBlock { Text = Path.GetFileName(file), ToolTip = file, FontSize = 12, VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis });
            _files.Children.Add(row);
        }
        Refresh();
    }

    public void Tell(string? message)
    {
        _problem.Text = message ?? "";
        _problem.Visibility = message is null ? Visibility.Collapsed : Visibility.Visible;
    }

    private void Refresh() => _send.IsEnabled = IsReady;

    /// <summary>The cord burns under the words until Fuse answers; the words cannot change meanwhile.</summary>
    public void Wait()
    {
        IsWaiting = true;
        Tell(null);
        _box.IsReadOnly = true;
        Cord = new FuseCord(_moves) { HorizontalAlignment = HorizontalAlignment.Left };
        _cordHolder.Child = Cord;
        _cordHolder.Visibility = Visibility.Visible;
        Refresh();
    }

    /// <summary>Fuse could not do it: the words come back, with what went wrong above them.</summary>
    public void Fail(string message)
    {
        IsWaiting = false;
        _box.IsReadOnly = false;
        (_cordHolder.Child, _cordHolder.Visibility, Cord) = (null, Visibility.Collapsed, null);
        Tell(message);
        Refresh();
    }
}
