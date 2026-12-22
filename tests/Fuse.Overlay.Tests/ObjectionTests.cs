using System.Windows;
using System.Windows.Input;
using Fuse.Contracts;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Sounds;

namespace Fuse.Overlay.Tests;

public partial class OverlayTests
{
    private static ObjectionBox Objections(Desk desk) => All<ObjectionBox>(desk.Panel!).Single();

    /// <summary>Stands in for Brain until it answers objections: agrees to keep what is named, but asks about the low contrast one.</summary>
    private static ObjectionReply FakeAnswer(string objection) => objection.Contains('3')
        ? new("Chữ này chỉ đạt 2,1:1, in ra khó đọc. Vẫn giữ?", [], 3)
        : new("Được, giữ lỗi 2. Fuse sẽ không nhắc lại.", [2]);

    [Fact]
    public Task An_objection_that_fails_or_is_cancelled_stops_saying_it_is_being_analyzed() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Arrive(desk, Three);
        var box = Objections(desk);
        async Task Send(string text)
        {
            box.Input.Text = text;
            desk.Press("Send");
            desk.Overlay.SetMood(MascotMood.Thinking);
            await Ui.Settle();
            Assert.True(box.IsWaiting);
        }

        // The network is gone: the review says so, and nothing waits.
        await Send("Lỗi 2 là cố ý");
        desk.Overlay.ShowError("Mất mạng.");
        desk.Overlay.SetMood(MascotMood.Confused);
        await Ui.Settle();
        Assert.False(box.IsWaiting);
        Assert.Equal(["me: Lỗi 2 là cố ý"], box.Said);
        Assert.Contains("Mất mạng.", Texts(desk.Panel!));

        // A second message cancels the first: the line goes as the first ends and is back for the second, below both.
        await Send("Một");
        box.Input.Text = "Hai";
        desk.Press("Send");
        desk.Overlay.SetMood(MascotMood.Idle);
        desk.Overlay.SetMood(MascotMood.Thinking);
        await Ui.Settle();
        Assert.Equal("fuse: Analyzing…", box.Said.Last());
        Assert.Single(box.Said, s => s == "fuse: Analyzing…");

        // Another job cancels it with no word: Fuse comes to rest, and so does the box.
        desk.Overlay.SetMood(MascotMood.Idle);
        await Ui.Settle();
        Assert.False(box.IsWaiting);

        // Once answered or failed, later work does not bring the line back.
        await Send("Ba");
        desk.Overlay.ShowObjectionReply(FakeAnswer("2"));
        desk.Overlay.SetMood(MascotMood.Idle);
        desk.Overlay.SetMood(MascotMood.Thinking);
        await Ui.Settle();
        Assert.False(box.IsWaiting);
    });

    [Fact]
    public Task An_objection_keeps_a_flaw_out_of_Fix_and_asks_Keep_or_Fix_for_one_it_still_wants_changed() => OnUi(async desk =>
    {
        var sent = new List<string>();
        desk.Overlay.ObjectionSent += o => sent.Add(o.Text);
        desk.Overlay.BeginReply();
        await Arrive(desk, Three);
        var box = Objections(desk);
        Assert.Empty(box.Said);
        Assert.Contains(All<PaperButton>(desk.Panel!), b => b.Text == "Fix 3 issues");

        // Sent with the button: the thread shows it, Fuse thinks, the box stays usable.
        desk.Sound.Played.Clear();
        box.Input.Text = "  Lỗi 2 là cố ý  ";
        desk.Press("Send");
        await Ui.Settle();
        Assert.Equal(["Lỗi 2 là cố ý"], sent);
        Assert.Equal([SoundId.ChatSend], desk.Sound.Ids);
        Assert.True(box.IsWaiting);
        Assert.Equal("", box.Input.Text);
        Assert.True(box.Input.IsEnabled);
        Assert.Equal(["me: Lỗi 2 là cố ý", "fuse: Analyzing…"], box.Said);
        // Nothing is sent for an empty box.
        desk.Press("Send");
        Assert.Single(sent);

        desk.Overlay.ShowObjectionReply(FakeAnswer(sent[^1]));
        await Ui.Settle();
        Assert.False(box.IsWaiting);
        Assert.Equal(["me: Lỗi 2 là cố ý", "fuse: Được, giữ lỗi 2. Fuse sẽ không nhắc lại."], box.Said);
        Assert.Equal(SoundId.ChatReply, desk.Sound.Ids.Last());
        var rows = Rows(desk);
        Assert.Equal([false, true, false], rows.Select(r => r.IsKept));
        Assert.Equal("Kept", System.Windows.Automation.AutomationProperties.GetItemStatus(rows[1]));
        Assert.Equal(Visibility.Visible, All<FrameworkElement>(rows[1]).Single(e => System.Windows.Automation.AutomationProperties.GetAutomationId(e) == "Flaw2Kept").Visibility);
        Assert.Contains(All<PaperButton>(desk.Panel!), b => b.Text == "Fix 2 issues");
        // A kept flaw is not marked on the screen as one to fix.
        Assert.Equal(["1", "3"], Boxes(desk));

        // Sent with Enter, about the third: Fuse asks, and Keep keeps it, here, without telling anyone.
        box.Input.Text = "Giữ lỗi 3";
        box.Input.RaiseEvent(new KeyEventArgs(Keyboard.PrimaryDevice, new NoSource(), 0, Key.Enter) { RoutedEvent = Keyboard.PreviewKeyDownEvent });
        await Ui.Settle();
        Assert.Equal(["Lỗi 2 là cố ý", "Giữ lỗi 3"], sent);
        desk.Overlay.ShowObjectionReply(FakeAnswer(sent[^1]));
        await Ui.Settle();
        Assert.False(Rows(desk)[2].IsKept);
        desk.Press("Keep");
        await Ui.Settle();
        Assert.True(Rows(desk)[2].IsKept);
        Assert.Equal(2, sent.Count);
        Assert.Equal("fuse: Kept flaw 3.", box.Said.Last());
        Assert.DoesNotContain(All<PaperButton>(desk.Panel!), b => b.Text is "Keep" or "Fix");
        Assert.Contains(All<PaperButton>(desk.Panel!), b => b.Text == "Fix this issue");
        desk.Press("Fix this issue");
        await Ui.Settle();
        Assert.Equal("fix 1", desk.Log.Last());
    });

    [Fact]
    public Task Fix_on_a_flaw_Fuse_asks_about_leaves_it_in_and_a_new_review_starts_a_new_thread() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Arrive(desk, Three);
        Objections(desk).Input.Text = "Giữ lỗi 3";
        desk.Press("Send");
        desk.Overlay.ShowObjectionReply(FakeAnswer("3"));
        await Ui.Settle();
        desk.Press("Fix");
        await Ui.Settle();
        Assert.False(Rows(desk)[2].IsKept);
        Assert.Equal("fuse: OK, flaw 3 stays in the fix.", Objections(desk).Said.Last());
        Assert.Contains(All<PaperButton>(desk.Panel!), b => b.Text == "Fix 3 issues");

        // A number the review does not have is left alone.
        desk.Overlay.ShowObjectionReply(new("Lỗi 9 không có.", [9]));
        await Ui.Settle();
        Assert.All(Rows(desk), r => Assert.False(r.IsKept));

        desk.Press("Close");
        await Ui.Settle();
        var notes = new List<string>();
        desk.Overlay.Noted += notes.Add;
        // An answer with no review open has nowhere to go: logged, not shown.
        desk.Overlay.ShowObjectionReply(new("Muộn.", [1]));
        await Ui.Settle();
        Assert.Contains(notes, n => n.Contains("no review open"));
        desk.Overlay.BeginReply();
        await Arrive(desk, Three);
        Assert.Empty(Objections(desk).Said);
        Assert.All(Rows(desk), r => Assert.False(r.IsKept));
    });

    [Fact]
    public Task The_review_is_the_island_four_hundred_and_fifty_wide_with_its_tabs_beside_Tia() => OnUi(async desk =>
    {
        desk.Sound.Played.Clear();
        desk.Overlay.BeginReply();
        await Arrive(desk, Three);
        var panel = desk.Panel!;
        Assert.Equal(PanelKind.Island, panel.Kind);
        Assert.Equal(450, panel.ActualWidth);
        var island = desk.Overlay.Layer.Island;
        Assert.Equal(Island.IslandState.Panel, island.State);
        Assert.Equal(panel.RenderSize.Width, island.Shape.Width, 3);
        Assert.Equal(panel.RenderSize.Height, island.Shape.Height, 3);
        Assert.Equal([SoundId.AnalyzeDone, SoundId.IslandExpand], desk.Sound.Ids);
        // The tabs start right of Tia, who sits at the island's left edge.
        var tabs = All<PaperButton>(panel).First(b => b.Text == "Issues");
        Assert.InRange(tabs.TranslatePoint(default, panel).X, 50, 60);
    });
}
