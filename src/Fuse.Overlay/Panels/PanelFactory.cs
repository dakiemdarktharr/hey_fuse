using System.Globalization;
using System.IO;
using System.Text;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using Fuse.Contracts;
using Fuse.Overlay.Board;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Panels;

/// <summary>Builds every panel. Nothing here keeps state or knows about windows.</summary>
internal static class PanelFactory
{
    /// <summary>How to call Fuse, once: the keys to hold and what to do then, and what is not ready yet.</summary>
    /// <summary>The widest a panel on the island may be: the island's room less its shoulders.</summary>
    private const double IslandMost = Island.IslandView.SurfaceWidth - 2 * Island.Notch.Shoulder - 8;

    public static PanelView Welcome(IReadOnlyList<string> problems, Action close)
    {
        TextBlock Word(string key) => new() { Text = Words.Get(key), FontSize = 13.5, FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center };
        TextBlock Then() => new() { Text = "→", FontSize = 13, Foreground = Ink.Soft, VerticalAlignment = VerticalAlignment.Center };
        var keys = new WrapPanel();
        foreach (var piece in new UIElement[] { Word("WelcomeHold"), new KeyLabel("Ctrl"), Then(), new KeyLabel("Win"), Then(), new KeyLabel("Alt"), Word("WelcomeOr"), new KeyLabel("Menu") })
        {
            ((FrameworkElement)piece).Margin = new(0, 0, 6, 6);
            keys.Children.Add(piece);
        }
        var then = Paper.Text(Words.Get("WelcomeThen"), SlipKind.None);
        var column = Paper.Column(4, keys, then);
        foreach (var problem in problems.Where(p => !string.IsNullOrWhiteSpace(p)))
        {
            var text = Paper.Text(problem.Trim(), SlipKind.None, 12.5);
            text.Foreground = Ink.Paper;
            column.Children.Add(new Border { Background = Ink.Field, CornerRadius = new(8), Padding = new(12, 7, 12, 8), Margin = new(0, 6, 0, 0), Child = text });
        }
        Paper.SetSlip(keys, SlipKind.None);
        var panel = new PanelView(PanelKind.Island, Words.Get("WelcomeHold"), column, close) { ClosesOnOutsideClick = true, Width = 360 };
        // Read once, then gone: a click anywhere on it is enough.
        panel.MouseLeftButtonUp += (_, _) => close();
        return panel;
    }

    /// <param name="second">A quieter action before the first, such as Compare before Undo.</param>
    /// <param name="action">Its text, and its id for UI Automation.</param>
    /// <param name="cord">Shown while Fuse works on it.</param>
    public static PanelView Bubble(string text, FuseCord? cord, (string Text, string Id) action, Action act, Action close, bool showClose, (string Text, string Id, Action Act)? second = null)
    {
        var sentence = new TextBlock { Text = text, FontSize = 13, FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center, TextWrapping = TextWrapping.Wrap, MaxWidth = 260 };
        // A wait says it can be stopped with Esc too.
        var esc = cord is null ? null : new TextBlock { Text = "Esc", FontSize = 10, FontWeight = FontWeights.Bold, FontFamily = new("Consolas"), Opacity = .6, VerticalAlignment = VerticalAlignment.Center };
        var row = Paper.Row(14, sentence, second is { } s ? new PaperButton(ButtonLook.Quiet, s.Text, s.Act).Id(s.Id) : null, new PaperButton(ButtonLook.Quiet, action.Text, act).Id(action.Id), esc, showClose ? new PaperButton(ButtonLook.Close, Words.Get("Close"), close) { VerticalAlignment = VerticalAlignment.Center }.Id("Close") : null);
        var panel = new PanelView(PanelKind.Island, text, row, close, showClose: false) { Cord = cord, StopsOnEscape = cord is not null, MinWidth = cord is null ? 250 : 330, LeastHeight = cord is null ? 44 : 46 };
        // The wait burns along the bottom edge.
        if (cord is not null) panel.Children.Add(new EdgeFuse(cord, cord.Moves));
        return panel;
    }

    /// <param name="draft">What was written and dropped last time, kept until it is sent or let go with Esc on an empty box.</param>
    /// <param name="commands">What the box can run, read as the user types.</param>
    /// <param name="run">A command was chosen, by its id. The typed text is let go.</param>
    /// <param name="hint">The faint line in the empty box.</param>
    /// <param name="pasting">Ctrl+V of a picture or of files adds them like a drop.</param>
    /// <param name="notice">Something that just went wrong, said over the box.</param>
    /// <param name="struck">A key in the box chose the command; a button clicked has made its own sound.</param>
    /// <summary>Space above the fan, under it, and how far its flat top tucks under the island, in WPF units.</summary>
    private const double FanGap = 6, FanFoot = 8, FanTuck = 3;
    /// <summary>The Ask island's padding: Tia's room on the left, the close button's on the right.</summary>
    private static readonly Thickness AskPadding = new(12, 10, 44, FanFoot);

    public static PanelView Ask(AskDraft draft, Action<TypedRequest> send, Action close, Func<IReadOnlyList<CommandEntry>> commands, Action<string> run, string hint, Pasting pasting, string? notice = null, Action? struck = null, ScreenEdge edge = ScreenEdge.Top)
    {
        // On the bottom edge there is no room under the island: the list stands on it.
        var up = edge == ScreenEdge.Bottom;
        var files = draft.Files;
        var box = new TextBox { MaxLength = 4000, MaxHeight = 110, Text = draft.Text }.Id("AskText");
        box.CaretIndex = box.Text.Length;
        var list = new StackPanel();
        var problem = new TextBlock { TextWrapping = TextWrapping.Wrap, FontSize = 12, Margin = new(0, 6, 0, 0), Visibility = Visibility.Collapsed };
        PaperButton button = null!;
        bool Ready() => !string.IsNullOrWhiteSpace(box.Text) || files.Count > 0;
        // The line said that there is no such command; it goes once the text is another.
        var isUnknown = false;
        // Enter and Send ask, so a question that happens to start like a command is never taken for one. A command's whole name, as the
        // hint says to type it, runs the command, unless files came with it. A slash runs the one its words find, and is never a question.
        void Submit(Action<CommandEntry> choose)
        {
            var isCommand = Commands.IsCommand(box.Text);
            var named = isCommand || files.Count == 0 ? Commands.Named(box.Text, commands()) : null;
            if (isCommand) named ??= Commands.Match(box.Text, commands());
            if (named is not null) choose(named);
            else if (isCommand)
            {
                Tell(Words.Get("NoSuchCommand", box.Text.Trim()));
                isUnknown = true;
            }
            else Send();
        }
        void Send()
        {
            if (!Ready()) return;
            TypedRequest request = new(box.Text.Trim(), [.. files]);
            draft.Clear();
            send(request);
        }
        button = new PaperButton(ButtonLook.Send, Words.Get("Send"), () => Submit(Run)) { VerticalAlignment = VerticalAlignment.Bottom, Margin = new(10, 0, 0, 0), IsEnabled = false }.Id("Send");

        // An empty box hangs the fan of every command under the island; typing folds it away and offers Send and at most the one command the words name.
        var chips = new WrapPanel { Margin = new(0, 10, 0, 0) };
        var chipArea = new ScrollViewer { Content = chips, MaxHeight = 128, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Focusable = false };
        CommandEntry? typed = null;
        void Run(CommandEntry command)
        {
            draft.Text = "";
            run(command.Id);
        }
        void Strike(CommandEntry command)
        {
            struck?.Invoke();
            Run(command);
        }
        // Centred on the island rather than on its padded content, so it hangs equally clear of both round ends.
        var shift = (AskPadding.Right - AskPadding.Left) / 2;
        var fan = new AskFan(Commands.ForEmptyBox(commands(), all: true), Run) { HorizontalAlignment = HorizontalAlignment.Center, Margin = up ? new(shift, 0, -shift, FanGap) : new(shift, FanGap, -shift, 0), Seam = FanTuck, Up = up };
        var motion = false;
        bool Fanned() => fan.Visibility == Visibility.Visible;
        void Offer()
        {
            var isEmpty = string.IsNullOrWhiteSpace(box.Text);
            typed = isEmpty ? null : Commands.Named(box.Text, commands()) ?? Commands.Match(box.Text, commands());
            IReadOnlyList<CommandEntry> shown = typed is null ? [] : [typed];
            chips.Children.Clear();
            foreach (var command in shown)
                chips.Children.Add(new PaperButton(ButtonLook.Chip, command.Label, () => Run(command)) { Margin = new(0, 0, 10, 8) }.Id(Commands.AutomationId(command.Id)));
            chips.Visibility = shown.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
            var fanned = isEmpty && files.Count == 0 && fan.Current is not null;
            if (fanned && !Fanned())
            {
                fan.MotionEnabled = motion;
                fan.Open();
            }
            fan.Visibility = fanned ? Visibility.Visible : Visibility.Collapsed;
            button.IsEnabled = Ready();
            button.Visibility = Ready() ? Visibility.Visible : Visibility.Collapsed;
        }
        box.TextChanged += (_, _) =>
        {
            draft.Text = box.Text;
            if (isUnknown) Tell(null);
            isUnknown = false;
            Offer();
        };
        box.PreviewKeyDown += (_, e) =>
        {
            var shift = HeldKeys.Shift;
            switch (e.Key)
            {
                // Over the fan the arrows turn it, and Enter runs what is at its bottom.
                case Key.Left or Key.Down when Fanned():
                    e.Handled = true;
                    fan.Rotate(1);
                    break;
                case Key.Right or Key.Up when Fanned():
                    e.Handled = true;
                    fan.Rotate(-1);
                    break;
                case Key.Enter when !shift && Fanned() && fan.Current is { } current:
                    e.Handled = true;
                    Strike(current);
                    break;
                case Key.Enter when !shift:
                    e.Handled = true;
                    Submit(Strike);
                    break;
                // Tab takes the command the words name; with none, Tab moves on as everywhere else.
                case Key.Tab when !shift && typed is not null:
                    e.Handled = true;
                    Strike(typed);
                    break;
                // Down from the last line reaches the commands and Send without leaving the keyboard's usual path.
                case Key.Down when box.GetLineIndexFromCharacterIndex(box.CaretIndex) >= box.LineCount - 1:
                    var reachable = chips.Visibility == Visibility.Visible ? chips.Children.OfType<UIElement>() : [];
                    if (reachable.Append(button).FirstOrDefault(b => b.Visibility == Visibility.Visible) is { } next)
                    {
                        e.Handled = true;
                        next.Focus();
                    }
                    break;
            }
        };
        // Shift+Enter writes a new line.
        box.AcceptsReturn = true;

        void ListFiles()
        {
            // The line saying a paste failed stays at the end.
            foreach (var row in list.Children.OfType<DockPanel>().ToArray()) list.Children.Remove(row);
            if (Pasting.DropDamaged(files) is { } damaged) Tell(damaged);
            foreach (var (index, file) in files.ToArray().Index())
            {
                var name = System.IO.Path.GetFileName(file);
                var row = new DockPanel { Margin = new(0, 4, 0, 0) };
                var remove = new PaperButton(ButtonLook.Close, Words.Get("RemoveFile", name), () =>
                {
                    files.Remove(file);
                    ListFiles();
                }).Id("RemoveFile" + (index + 1));
                DockPanel.SetDock(remove, Dock.Right);
                row.Children.Add(remove);
                if (Pasting.Thumbnail(file) is { } thumbnail) row.Children.Add(thumbnail);
                row.Children.Add(new TextBlock { Text = name, ToolTip = file, FontSize = 12, FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis });
                list.Children.Insert(index, row);
            }
            Offer();
        }

        var input = Paper.IronInput(box, hint);
        input.VerticalAlignment = VerticalAlignment.Bottom;
        Grid.SetColumn(button, 1);
        // Tia sits at the island's left end, beside the box.
        var line = new Grid { Margin = new(34, 0, 0, 0), Children = { input, button }, ColumnDefinitions = { new(), new() { Width = GridLength.Auto } } };
        TextBlock? told = null;
        if (notice is not null)
        {
            told = new TextBlock { Text = notice, TextWrapping = TextWrapping.Wrap, FontSize = 12.5, LineHeight = 18, Margin = new(34, 4, 0, 8) }.Id("AskNotice");
            AutomationProperties.SetLiveSetting(told, AutomationLiveSetting.Assertive);
        }
        PanelView? asking = null;
        var panel = new PanelView(PanelKind.Island, Words.Get("AskHint"), up ? Paper.Column(0, fan, told, list, chipArea, line) : Paper.Column(0, told, line, list, chipArea, fan), close,
            islandPadding: up ? new(AskPadding.Left, AskPadding.Bottom, AskPadding.Right, AskPadding.Top) : AskPadding)
        {
            Width = 450,
            // The island is the box; the fan hangs below it and draws itself.
            Held = size => Fanned() ? size with { Height = Math.Max(Island.IslandView.IdleSize.Height, (up ? size.Height - FanEnd() : FanTop(size)) + FanTuck) } : size,
            Opened = withMotion =>
            {
                motion = withMotion;
                fan.MotionEnabled = withMotion;
                if (Fanned()) fan.Open();
            },
            FirstFocus = box,
            AllowDrop = true,
            ClosesOnOutsideClick = true,
            // Esc on an empty box means the user is done with it, dropped files included.
            BeforeEscape = () =>
            {
                if (string.IsNullOrWhiteSpace(box.Text)) draft.Clear();
            },
        };
        asking = panel;
        // The close button stays beside the box, which is then the last line.
        if (up)
            foreach (var x in panel.Children.OfType<PaperButton>()) (x.VerticalAlignment, x.Margin) = (VerticalAlignment.Bottom, new(0, 0, 10, 9));
        double FanEnd() => asking is { } held && fan.IsArrangeValid && fan.ActualHeight > 0 && fan.IsDescendantOf(held)
            ? fan.TranslatePoint(new Point(0, fan.ActualHeight), held).Y
            : FanFoot + fan.Height;
        // Where the fan's flat top is in the panel: laid out, from where it is; before that, from the sizes.
        double FanTop(Size size) => asking is { } held && fan.IsArrangeValid && fan.ActualHeight > 0 && fan.IsDescendantOf(held)
            ? fan.TranslatePoint(new Point(0, 0), held).Y
            : size.Height - FanFoot - fan.Height;
        ListFiles();
        // The wheel turns the fan wherever the pointer is on the Ask island.
        panel.PreviewMouseWheel += (_, e) =>
        {
            if (!Fanned()) return;
            e.Handled = true;
            fan.Wheel(e.Delta);
        };
        void Over(object sender, DragEventArgs e)
        {
            e.Effects = e.Data.GetDataPresent(DataFormats.FileDrop) ? DragDropEffects.Copy : DragDropEffects.None;
            e.Handled = true;
        }
        // Preview, because the text box would otherwise take the drop as text.
        panel.PreviewDragEnter += Over;
        panel.PreviewDragOver += Over;
        panel.PreviewDrop += (_, e) =>
        {
            if (e.Data.GetData(DataFormats.FileDrop) is not string[] dropped) return;
            e.Handled = true;
            Tell(null);
            files.AddRange(dropped.Where(f => !files.Contains(f, StringComparer.OrdinalIgnoreCase)));
            ListFiles();
        };
        list.Children.Add(problem);
        pasting.Attach(box, file =>
        {
            if (!files.Contains(file, StringComparer.OrdinalIgnoreCase)) files.Add(file);
            ListFiles();
        }, Tell);
        return panel;

        void Tell(string? message)
        {
            problem.Text = message ?? "";
            problem.Visibility = message is null ? Visibility.Collapsed : Visibility.Visible;
        }
    }

    /// <returns>The panel, a way to show more text, and the button that only makes sense while Fuse points at something.</returns>
    /// <returns><c>Step</c> turns it into one step of a guide: its number beside the line, and nothing else to choose but the next one. Null turns it back.</returns>
    public static (PanelView Panel, Action<string> SetText, PaperButton Next, Action<int?> Step) Reply(Action next, Action newConversation, Action close)
    {
        var text = Paper.Text("");
        text.Margin = new(0, 0, 10, 0);
        text.VerticalAlignment = VerticalAlignment.Center;
        var number = new Border { Visibility = Visibility.Collapsed, VerticalAlignment = VerticalAlignment.Center };
        // A guide step is one row: its number, the line, and Next.
        var nextButton = new PaperButton(ButtonLook.Main, Words.Get("NextStep"), next) { Visibility = Visibility.Collapsed, VerticalAlignment = VerticalAlignment.Center }.Id("NextStep");
        var line = new Grid { ColumnDefinitions = { new() { Width = GridLength.Auto }, new(), new() { Width = GridLength.Auto } }, Children = { number, text, nextButton } };
        Grid.SetColumn(text, 1);
        Grid.SetColumn(nextButton, 2);
        var fresh = new PaperButton(ButtonLook.Quiet, Words.Get("NewConversation"), newConversation).Id("NewConversation");
        var buttons = new WrapPanel { Margin = new(0, 8, 0, 0), Children = { fresh } };
        var panel = new PanelView(PanelKind.Island, Words.Get("Reply"), Paper.Column(0, line, buttons), close) { ExpectedHeight = 220, LeastHeight = 52, MinWidth = 300 };
        AutomationProperties.SetLiveSetting(text, AutomationLiveSetting.Polite);
        return (panel, value =>
        {
            Paper.SetText(text, value);
            panel.ScrollToEnd();
        }, nextButton, step =>
        {
            number.Child = step is { } n ? new Dab(n).Id("GuideStep") : null;
            number.Visibility = step is null ? Visibility.Collapsed : Visibility.Visible;
            fresh.Visibility = buttons.Visibility = step is null ? Visibility.Visible : Visibility.Collapsed;
            // A step is meant to be one short line. A longer one takes a second, rather than end in the middle of a word.
            text.Margin = new(step is null ? 0 : 12, 0, 10, 0);
        });
    }

    /// <param name="finished">Null while asking for approval, otherwise how many steps are done.</param>
    /// <param name="cord">While it runs: how far it has got, measured in steps.</param>
    public static PanelView Plan(EditPlan plan, int? finished, Action act, Action close, FuseCord? cord = null)
    {
        var steps = Paper.Column(5, [.. plan.Steps.Select((step, i) =>
        {
            var done = i < finished;
            var text = Paper.Text(step.Description, size: 13);
            if (done) text.Foreground = Ink.Soft;
            if (i == finished) text.FontWeight = FontWeights.Bold;
            // What the user approves is what will run, not only how the model describes it.
            return (UIElement)Paper.Numbered(new Dab(i + 1, painted: done, ticked: done), finished is null ? Paper.Column(1, text, Operation(step)) : text);
        })]);
        var button = finished is null
            ? new PaperButton(ButtonLook.Main, plan.Steps.Count == 1 ? Words.Get("RunOne") : Words.Get("RunMany", plan.Steps.Count), act).Id("RunPlan")
            : new PaperButton(ButtonLook.Quiet, Words.Get("Stop"), act).Id("StopPlan");
        button.Margin = new(0, 10, 0, 0);
        UIElement footer = button;
        if (cord is not null && finished is { } done)
        {
            cord.Measure((double)done / plan.Steps.Count, 1.0 / plan.Steps.Count);
            cord.Margin = new(0, 10, 14, 0);
            cord.VerticalAlignment = VerticalAlignment.Center;
            footer = Paper.Row(0, cord, button);
        }
        return new(PanelKind.Island, plan.Summary is { Length: > 0 } summary ? summary : Words.Get("PlanSteps"), WithFooter(steps, footer, finished is null ? 18 : 0), close, showClose: finished is null) { Cord = cord };
    }

    /// <summary>The change itself, read from the step and never from the model's sentence. Every value is shown in full, as plain text.</summary>
    private static TextBlock Operation(EditStep step)
    {
        var line = new TextBlock { TextWrapping = TextWrapping.Wrap, FontSize = 11.5, LineHeight = 17, Foreground = Ink.Soft };
        var verb = Words.Find("Do_" + step.Action) ?? Plain(step.Action);
        if (step.Action.Contains("delete", StringComparison.OrdinalIgnoreCase) || step.Action.Contains("remove", StringComparison.OrdinalIgnoreCase))
            line.Inlines.Add(new Run($" {verb} ") { FontWeight = FontWeights.Bold, Foreground = Ink.Iron, Background = Ink.Paper });
        else line.Inlines.Add(new Run(verb) { FontWeight = FontWeights.Bold });
        foreach (var (name, value) in step.Arguments.OrderBy(a => IsTarget(a.Key) ? 0 : 1))
        {
            line.Inlines.Add(new Run(IsTarget(name) ? " " : $"  {Words.Find("Arg_" + name) ?? Plain(name)} "));
            // Values have their own ink and letters, so no value can pass for another argument.
            line.Inlines.Add(new Run(Plain(value)) { Foreground = Ink.Paper, FontFamily = Ink.Code });
        }
        return line;

        static bool IsTarget(string name) => name is "shape" or "object" or "node";
    }

    /// <summary>Makes everything a reader could miss visible: line breaks, characters that draw nothing or reorder the text, and spaces beyond the single ordinary ones between words.</summary>
    private static string Plain(string text)
    {
        var runes = text.ReplaceLineEndings("\n").EnumerateRunes().ToArray();
        var plain = new StringBuilder();
        for (var i = 0; i < runes.Length; i++)
        {
            var isBetweenWords = i > 0 && i < runes.Length - 1 && !Rune.IsWhiteSpace(runes[i - 1]);
            plain.Append(runes[i] switch
            {
                { Value: '\n' } => "\u21B5",
                { Value: ' ' } when isBetweenWords => " ",
                var r when Rune.GetUnicodeCategory(r) == UnicodeCategory.SpaceSeparator => "\u2423",
                var r when DrawsNothing(r) => "\uFFFD",
                var r => r.ToString(),
            });
        }
        return plain.ToString();
    }

    /// <summary>Besides controls and formats, Unicode has letters, marks and symbols without a shape: joiners, Hangul fillers, variation selectors and the empty Braille cell.</summary>
    internal static bool DrawsNothing(Rune r) => Rune.GetUnicodeCategory(r) is UnicodeCategory.Control or UnicodeCategory.Format or UnicodeCategory.LineSeparator or UnicodeCategory.ParagraphSeparator
        || r.Value is 0x034F or 0x115F or 0x1160 or 0x17B4 or 0x17B5 or (>= 0x180B and <= 0x180F) or 0x2065 or 0x2800 or 0x3164 or (>= 0xFE00 and <= 0xFE0F) or 0xFFA0 or (>= 0xFFF0 and <= 0xFFF8) or (>= 0xE0000 and <= 0xE0FFF);

    public static PanelView Search(string query, Action<SearchPermission> answer)
    {
        var exact = Paper.Text("");
        // The query word for word: nothing in it is read as formatting, and nothing in it can hide.
        exact.Inlines.Add(new Run(Plain(query)) { FontWeight = FontWeights.Bold });
        exact.Margin = new(0, 2, 0, 12);
        var question = Paper.Text(Words.Get("SearchAsk"));
        question.Margin = new(0, 0, 22, 0);
        return new(PanelKind.Island, Words.Get("SearchAsk"), Paper.Column(0, question, exact,
            YesOrNo(Words.Get("SearchOnce"), "SearchOnce", () => answer(SearchPermission.Once), () => answer(SearchPermission.Deny))), () => answer(SearchPermission.Deny));
    }

    /// <param name="question">May quote a name from the screen, so it is shown word for word.</param>
    public static PanelView Confirm(string question, Action<bool> answer)
    {
        var words = Paper.Text("");
        words.Inlines.Add(new Run(Plain(question)));
        words.Margin = new(0, 0, 22, 12);
        return new(PanelKind.Island, Plain(question), Paper.Column(0, words, YesOrNo(Words.Get("Yes"), "Yes", () => answer(true), () => answer(false))), () => answer(false));
    }

    private static UIElement YesOrNo(string yes, string id, Action agree, Action refuse) => Paper.Row(16,
        new PaperButton(ButtonLook.Main, yes, agree).Id(id),
        new PaperButton(ButtonLook.Quiet, Words.Get("No"), refuse) { VerticalAlignment = VerticalAlignment.Center }.Id("No"));

    /// <summary>
    /// Before a picture of the screen goes to another company: that very picture, and every word sent with it. A picture that cannot be
    /// shown cannot be agreed to either.
    /// </summary>
    public static PanelView SendPicture(Screenshot picture, string prompt, Action<bool> answer)
    {
        UIElement shown;
        var isBroken = false;
        try
        {
            shown = new Image { Source = ReadImage(picture.Png), MaxHeight = 220, HorizontalAlignment = HorizontalAlignment.Left, Margin = new(0, 0, 0, 10) }.Id("PictureToSend");
        }
        catch (Exception e) when (e is NotSupportedException or FileFormatException or ArgumentException or OverflowException or System.Runtime.InteropServices.COMException)
        {
            isBroken = true;
            shown = Paper.Text(Words.Get("PictureNotShown"));
        }
        var question = Paper.Text(Words.Get("PictureAsk"));
        question.Margin = new(0, 0, 22, 8);
        var words = Paper.Text("", SlipKind.None, 13);
        words.Inlines.Add(new Run(Plain(prompt)));
        words.Id("PromptToSend");
        Action no = () => answer(false);
        if (isBroken) return new(PanelKind.Island, Words.Get("PictureNotShown"), shown, no);
        var buttons = Paper.Column(0, new Border { Height = 8 }, YesOrNo(Words.Get("Send"), "SendPicture", () => answer(true), no));
        return new(PanelKind.Island, Words.Get("PictureAsk"), Paper.Column(0, question, WithFooter(Paper.Column(0, shown, words), buttons)), no);
    }

    /// <summary>The changed area as it is now. Holding the picture, with the pointer or Space, shows it as it was.</summary>
    public static PanelView Compare(Screenshot before, Screenshot after, Action undo, Action close)
    {
        UIElement picture;
        try
        {
            picture = new FlipPicture(ReadImage(before.Png), ReadImage(after.Png)) { Margin = new(0, 18, 0, 10) }.Id("ComparePicture");
        }
        catch (Exception e) when (e is NotSupportedException or FileFormatException or ArgumentException or OverflowException or System.Runtime.InteropServices.COMException)
        {
            var message = Paper.Text(Words.Get("CompareBroken"));
            message.Margin = new(0, 0, 22, 12);
            picture = message;
        }
        var hint = Paper.Text(Words.Get("CompareHint"), size: 12.5);
        hint.Margin = new(0, 0, 0, 12);
        if (picture is not FlipPicture) hint.Visibility = Visibility.Collapsed;
        var panel = new PanelView(PanelKind.Island, Words.Get("Compare"), Paper.Column(0, picture, hint, new PaperButton(ButtonLook.Main, Words.Get("Undo"), undo).Id("Undo")), close);
        // As wide as the picture needs, so a small change stays big enough to see.
        // No wider than the island can grow.
        if (picture is FlipPicture flip) (panel.Width, panel.MaxWidth) = (Math.Min(Math.Max(panel.Width, flip.Size.Width + Island.IslandView.TiaRoom + 44), IslandMost), IslandMost);
        return panel;
    }

    public static PanelView Image(GeneratedImage image, Action<ImageChoice> answer)
    {
        UIElement picture;
        var isBroken = false;
        try
        {
            picture = new Image { Source = ReadImage(image.Png), MaxHeight = 300, HorizontalAlignment = HorizontalAlignment.Left, Margin = new(0, 18, 0, 12) };
        }
        catch (Exception e) when (e is NotSupportedException or FileFormatException or ArgumentException or OverflowException or System.Runtime.InteropServices.COMException)
        {
            isBroken = true;
            var message = Paper.Text(Words.Get("ImageBroken"));
            message.Margin = new(0, 0, 22, 12);
            picture = message;
        }
        var row = new WrapPanel
        {
            Children =
            {
                new PaperButton(ButtonLook.Main, Words.Get("UseImage"), () => answer(ImageChoice.Use)) { Margin = new(0, 0, 12, 0), Visibility = isBroken ? Visibility.Collapsed : Visibility.Visible }.Id("UseImage"),
                new PaperButton(isBroken ? ButtonLook.Main : ButtonLook.Quiet, Words.Get("TryAgain"), () => answer(ImageChoice.TryAgain)).Id("TryAgain"),
            },
        };
        if (image.CostUsd is { } cost) row.Children.Add(new TextBlock { Text = "$" + cost.ToString("0.00#", CultureInfo.InvariantCulture), FontSize = 12, Foreground = Ink.Soft, VerticalAlignment = VerticalAlignment.Center, Margin = new(14, 0, 0, 0) });
        return new(PanelKind.Island, Words.Get("ImageResult"), Paper.Column(0, picture, row), () => answer(ImageChoice.Discard));
    }

    /// <returns>The panel, the undo button that shows only when there is something to undo, and a place for a message.</returns>
    /// <param name="eyes">Shown at the end of the row below the tools, when given: beside them, its words would take the keys' room.</param>
    public static (PanelView Panel, PaperButton Use, PaperButton Undo, Action<string?> Tell) Board(Action<BoardTool> choose, Action use, Action undo, Action escape, Action close, FreshEyesButton? eyes = null)
    {
        var hint = Paper.Text(Words.Get("BoardHint"));
        hint.Margin = new(0, 0, 22, 0);
        Keycap Key(BoardTool tool) => new Keycap(Words.Get("Board" + tool), tool == BoardTool.Select, () => choose(tool)).Id("Tool" + tool);
        var tools = new KeyTray(Words.Get("BoardTools"), 4, Key(BoardTool.Select), Key(BoardTool.Pen), Key(BoardTool.Arrow), Key(BoardTool.Text)) { Margin = new(0, 12, 0, 0) };
        var message = Paper.Text("", SlipKind.None, 12.5);
        message.Margin = new(0, 10, 0, 0);
        message.Visibility = Visibility.Collapsed;
        AutomationProperties.SetLiveSetting(message, AutomationLiveSetting.Polite);
        var useButton = new PaperButton(ButtonLook.Main, Words.Get("BoardUse"), use) { Margin = new(0, 0, 12, 0) }.Id("BoardUse");
        var undoButton = new PaperButton(ButtonLook.Quiet, Words.Get("Undo"), undo) { Visibility = Visibility.Hidden }.Id("BoardUndo");
        var actions = new Grid { Margin = new(0, 14, 0, 0), ColumnDefinitions = { new(), new() { Width = GridLength.Auto } }, Children = { new WrapPanel { Children = { useButton, undoButton } } } };
        if (eyes is not null)
        {
            Grid.SetColumn(eyes, 1);
            actions.Children.Add(eyes);
        }
        var panel = new PanelView(PanelKind.Island, Words.Get("BoardTools"), Paper.Column(0, hint, tools, message, actions), close) { Escaped = escape, Width = 430 };
        return (panel, useButton, undoButton, text =>
        {
            message.Inlines.Clear();
            if (text is not null) message.Inlines.Add(new Run(text));
            message.Visibility = text is null ? Visibility.Collapsed : Visibility.Visible;
        });
    }

    /// <summary>How Fuse stands, one line per check, with no title. Lines that can be fixed act when clicked; two buttons below.</summary>
    public static PanelView Diagnostics(IReadOnlyList<DiagnosticRow> rows, Action<string> act, Action copyReport, Action openLog, Action close)
    {
        var lines = Paper.Column(6, [.. rows.Select(row => (UIElement)new DiagnosticLine(row, row.ActionId is { } id ? () => act(id) : null).Id("Diagnostic" + Upper(row.Id)))]);
        var copy = new PaperButton(ButtonLook.Main, Words.Get("CopyReport"), copyReport).Id("CopyReport");
        var log = new PaperButton(ButtonLook.Quiet, Words.Get("OpenLog"), openLog) { VerticalAlignment = VerticalAlignment.Center }.Id("OpenLog");
        var buttons = Paper.Row(16, copy, log);
        buttons.Margin = new(0, 14, 0, 0);
        return new(PanelKind.Island, Words.Get("Diagnostics"), WithFooter(lines, buttons, right: 24), close) { FirstFocus = copy };

        static string Upper(string id) => id.Length == 0 ? id : char.ToUpperInvariant(id[0]) + id[1..];
    }

    public static PanelView Error(string message, Action? undo, Action close)
    {
        var text = Paper.Text(message);
        text.Margin = new(0, 0, 18, 0);
        var panel = new PanelView(PanelKind.Island, Words.Get("Error"), Paper.Column(8, text, undo is null ? null : new PaperButton(ButtonLook.Main, Words.Get("Undo"), undo).Id("Undo")), close);
        // Read, then gone: a click on it puts it away. Undo takes its own click first.
        panel.MouseLeftButtonUp += (_, _) => close();
        return panel;
    }

    /// <summary>The action stays in view while a long list above it scrolls.</summary>
    public static UIElement WithFooter(UIElement list, UIElement button, double right = 0)
    {
        var scroll = new ScrollViewer { Content = new Border { Child = list, Padding = new(8, 4, 8 + right, 8) }, MaxHeight = 360, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Focusable = false, Margin = new(-8, -4, -8, -8) };
        return Paper.Column(0, scroll, button);
    }

    public static BitmapSource ReadImage(byte[] png)
    {
        using var stream = new MemoryStream(png);
        var frame = BitmapFrame.Create(stream, BitmapCreateOptions.PreservePixelFormat, BitmapCacheOption.OnLoad);
        frame.Freeze();
        return frame;
    }
}

/// <summary>A layout drawn small from the model's SVG. A drawing that cannot be read says so and can still be chosen by name.</summary>
internal sealed class LayoutCard : Button
{
    private readonly ImageSource? _preview;
    private readonly string _title;
    private bool _isChosen;

    public LayoutCard(LayoutIdea idea, int number)
    {
        this.Id("Layout" + number);
        Idea = idea;
        _title = idea.Title;
        OverridesDefaultStyle = true;
        FocusVisualStyle = null;
        Cursor = Cursors.Hand;
        AutomationProperties.SetName(this, idea.Title);
        // Only crooked: moved or grown, the frame around the chosen one would leave the list.
        Paper.SetSlip(this, SlipKind.Tilt);
        try
        {
            var (drawing, box) = SvgDrawing.Parse(idea.PreviewSvg);
            var framed = new DrawingGroup { ClipGeometry = new RectangleGeometry(box), Children = { new GeometryDrawing(Brushes.White, null, new RectangleGeometry(box)), drawing } };
            _preview = new DrawingImage(framed);
            _preview.Freeze();
        }
        catch (FormatException)
        {
            AutomationProperties.SetHelpText(this, Words.Get("PreviewFailed"));
        }
    }

    public LayoutIdea Idea { get; }
    public bool HasPreview => _preview is not null;

    public bool IsChosen
    {
        get => _isChosen;
        set
        {
            _isChosen = value;
            AutomationProperties.SetItemStatus(this, value ? Words.Get("BoardSelect") : "");
            InvalidateVisual();
        }
    }

    private FormattedText Caption(string text, double size, double width, int lines, Brush ink)
    {
        var caption = Paper.Format(this, text, size, ink, FontWeights.Bold);
        caption.MaxTextWidth = Math.Max(20, width);
        caption.MaxLineCount = lines;
        caption.Trimming = TextTrimming.CharacterEllipsis;
        caption.TextAlignment = TextAlignment.Center;
        return caption;
    }

    protected override Size MeasureOverride(Size constraint)
    {
        var width = double.IsInfinity(constraint.Width) ? 80 : constraint.Width;
        // Always room for two lines, so a card with a longer name that arrives later moves nothing below it.
        return new(width, Math.Min(width * .72, 90) + 8 + Caption("1\n2", 11.5, width, 2, Ink.Paper).Height);
    }

    protected override void OnRender(DrawingContext dc)
    {
        double w = ActualWidth, h = Math.Min(w * .72, 90);
        dc.DrawRectangle(Brushes.Transparent, null, new Rect(RenderSize));
        var frame = new Rect(0, 0, w, h);
        dc.DrawRectangle(IsMouseOver ? Ink.Soft : Ink.Solid(Ink.Mix(Ink.PaperColor, Ink.IronColor, .88)), null, frame);
        if (_preview is not null)
        {
            var scale = Math.Min((w - 6) / _preview.Width, (h - 6) / _preview.Height);
            double iw = _preview.Width * scale, ih = _preview.Height * scale;
            dc.DrawImage(_preview, new Rect((w - iw) / 2, (h - ih) / 2, iw, ih));
        }
        else
        {
            var failed = Caption(Words.Get("PreviewFailed"), 10, w - 8, 4, Ink.Iron);
            dc.DrawText(failed, new Point(4, (h - failed.Height) / 2));
        }
        if (IsChosen || IsKeyboardFocused) dc.DrawGeometry(null, Ink.Pen(IsChosen ? Ink.Paper : Ink.Orange, 2.5), Chosen(w, h));
        // Under its picture, on the island's black.
        dc.DrawText(Caption(_title, 11.5, w, 2, Ink.Paper), new Point(0, h + 8));
    }

    private static Geometry Chosen(double w, double h)
    {
        var shape = Hand.CutGeometry(PaperShape.Round, w + 10, h + 10, "chosen").Clone();
        shape.Transform = new TranslateTransform(-5, -5);
        return shape;
    }

    protected override void OnPropertyChanged(DependencyPropertyChangedEventArgs e)
    {
        base.OnPropertyChanged(e);
        if (e.Property == IsMouseOverProperty || e.Property == IsKeyboardFocusedProperty) InvalidateVisual();
    }
}

/// <summary>Dabs of wet paint that run into each other, with a code under each to copy.</summary>
internal sealed class PaintStrip : Grid
{
    private const int MostPerRow = 5;
    private readonly (string Hex, Color Color)[] _colors;

    /// <param name="copy">Copies the code and gives what its swatch says for a moment.</param>
    public PaintStrip(Palette palette, Func<string, string> copy)
    {
        _colors = [.. palette.Colors.Select(c => (c.Hex.ToUpperInvariant(), (Color)ColorConverter.ConvertFromString(c.Hex)))];
        AutomationProperties.SetName(this, palette.Name);
        ToolTip = palette.Why;
        var buttons = new System.Windows.Controls.Primitives.UniformGrid { Columns = Math.Min(MostPerRow, _colors.Length) };
        for (var i = 0; i < _colors.Length; i++)
        {
            var hex = _colors[i].Hex;
            PaperButton button = null!;
            var (role, color) = (palette.Colors[i].Role.Trim(), _colors[i].Color);
            button = new PaperButton(ButtonLook.Swatch, hex, () => button.Say(copy(hex))) { ToolTip = Card(role, color), HorizontalAlignment = HorizontalAlignment.Stretch }.Id("Color" + (i + 1));
            AutomationProperties.SetName(button, Words.Get("CopyColor", hex));
            AutomationProperties.SetHelpText(button, string.Join(". ", new[] { role, Words.Get("ContrastWhite", Contrast.Ratio(color, Colors.White)), Words.Get("ContrastBlack", Contrast.Ratio(color, Colors.Black)) }.Where(t => t.Length > 0)));
            buttons.Children.Add(button);
        }
        Children.Add(buttons);
        Paper.SetSlip(this, SlipKind.Wide);
    }

    /// <summary>What the colour is for, and white and black text on it with their contrast. Too little for body text is struck through.</summary>
    internal static ToolTip Card(string role, Color color)
    {
        Border Sample(Color text)
        {
            var ratio = Contrast.Ratio(color, text);
            var line = new TextBlock { Foreground = Ink.Solid(text), FontSize = 13, VerticalAlignment = VerticalAlignment.Center };
            line.Inlines.Add(new Run("Aa ") { FontWeight = FontWeights.Bold, FontSize = 15 });
            line.Inlines.Add(new Run(ratio.ToString("0.0", Words.Culture) + ":1") { TextDecorations = ratio < Contrast.ForText ? TextDecorations.Strikethrough : null });
            return new Border { Background = Ink.Solid(color), BorderBrush = Ink.Iron, BorderThickness = new(1.2), CornerRadius = new(6), Padding = new(10, 5, 10, 6), Margin = new(0, 0, 6, 0), Child = line };
        }
        var column = new StackPanel();
        if (role.Length > 0) column.Children.Add(new TextBlock { Text = role, FontSize = 13, FontWeight = FontWeights.SemiBold, Margin = new(0, 0, 0, 6), MaxWidth = 240, TextWrapping = TextWrapping.Wrap });
        column.Children.Add(new StackPanel { Orientation = Orientation.Horizontal, Children = { Sample(Colors.White), Sample(Colors.Black) } });
        return new ToolTip
        {
            Content = column,
            Background = Ink.Paper,
            Foreground = Ink.Iron,
            BorderBrush = Ink.Iron,
            BorderThickness = new(1.5),
            Padding = new(10, 8, 10, 10),
            FontFamily = Ink.Body,
        };
    }

    protected override void OnRender(DrawingContext dc)
    {
        var columns = Math.Min(MostPerRow, _colors.Length);
        var width = ActualWidth / columns;
        for (var i = 0; i < _colors.Length; i++)
        {
            // Each dab overlaps its neighbor a little, like strokes laid side by side.
            var dab = new Rect(i % columns * width - (i % columns == 0 ? 0 : 2), i / columns * 60 + i % 2 * 2, width + 2, 42);
            Smudge.Large.Draw(dc, $"paint {_colors[i].Color} {i} {width:0.#}", dab, VisualTreeHelper.GetDpi(this).DpiScaleX, d => d.DrawRectangle(Ink.Solid(_colors[i].Color), null, dab));
        }
    }
}

/// <summary>The text box's unsent words and files. It outlives the box: closing it by a click elsewhere keeps them.</summary>
internal sealed class AskDraft
{
    public string Text { get; set; } = "";
    public List<string> Files { get; } = [];
    public bool IsEmpty => Text.Length == 0 && Files.Count == 0;

    public void Clear()
    {
        Text = "";
        Files.Clear();
    }
}
