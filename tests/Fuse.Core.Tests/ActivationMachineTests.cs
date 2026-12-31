using Fuse.Contracts;
using static Fuse.Core.Tests.FakeWindows;

namespace Fuse.Core.Tests;

public class ActivationMachineTests
{
    private readonly FakeWindows _windows = new();

    /// <summary>However a sequence went, nothing may be left behind once the user lets go.</summary>
    private void AssertClean()
    {
        Assert.Empty(_windows.KeysAppsThinkAreDown);
        Assert.False(_windows.StartMenuOpened, "The Start menu opened");
        Assert.False(_windows.Machine.IsActive);
    }

    public static TheoryData<int[]> ReleaseOrders => new()
    {
        new[] { Alt, Win, Ctrl }, new[] { Alt, Ctrl, Win }, new[] { Win, Alt, Ctrl },
        new[] { Win, Ctrl, Alt }, new[] { Ctrl, Win, Alt }, new[] { Ctrl, Alt, Win },
    };

    [Theory, MemberData(nameof(ReleaseOrders))]
    public void Hold_in_order_then_release_any_way(int[] release)
    {
        _windows.Press(Ctrl, Win, Alt);
        Assert.Equal(["Started"], _windows.Events);
        _windows.Release(release[0]);
        Assert.Equal(["Started", "ReleasedWithoutDrawing"], _windows.Events);
        _windows.Release(release[1..]);

        Assert.Equal(2, _windows.Events.Count);
        Assert.DoesNotContain("+Alt", _windows.AppKeys);
        Assert.DoesNotContain("-Alt", _windows.AppKeys);
        AssertClean();
    }

    [Fact]
    public void Key_repeat_while_holding_changes_nothing()
    {
        _windows.Press(Ctrl, Ctrl, Win, Win, Alt, Alt, Alt);
        _windows.Release(Alt, Win, Ctrl);
        Assert.Equal(["Started", "ReleasedWithoutDrawing"], _windows.Events);
        AssertClean();
    }

    [Fact]
    public void Can_be_used_again_and_again()
    {
        for (var i = 0; i < 3; i++)
        {
            _windows.Press(Ctrl, Win, Alt);
            _windows.Release(Alt, Win, Ctrl);
        }
        Assert.Equal(6, _windows.Events.Count);
        AssertClean();
    }

    public static TheoryData<int[]> OtherSequences => new()
    {
        new[] { Ctrl, Alt, Win }, new[] { Win, Ctrl, Alt }, new[] { Win, Alt, Ctrl }, new[] { Alt, Ctrl, Win }, new[] { Alt, Win, Ctrl },
        new[] { Ctrl, Alt, K }, new[] { Ctrl, K }, new[] { Ctrl, Win, K }, new[] { Ctrl, Win, K, Alt }, new[] { Win, K },
        new[] { Ctrl, Vk.RightAlt, K }, new[] { Ctrl, Win, Vk.RightAlt }, new[] { Vk.LeftShift, Ctrl, Win, Alt }, new[] { Ctrl, Vk.LeftShift, Win, Alt },
        new[] { Ctrl, Win, Vk.LeftShift, Alt }, new[] { Ctrl, Vk.RightCtrl, Win, Alt }, new[] { Ctrl, Esc },
    };

    [Theory, MemberData(nameof(OtherSequences))]
    public void Any_other_sequence_reaches_apps_untouched(int[] keys)
    {
        _windows.Press(keys);
        _windows.Release([.. keys.Reverse()]);
        Assert.Empty(_windows.Events);
        Assert.Equal(keys.Length * 2, _windows.AppKeys.Count);
        Assert.Empty(_windows.KeysAppsThinkAreDown);
    }

    [Fact]
    public void Tapping_Win_again_while_Ctrl_is_held_still_counts_as_in_order()
    {
        _windows.Press(Ctrl, Win);
        _windows.Release(Win);
        _windows.Press(Win, Alt);
        Assert.Equal(["Started"], _windows.Events);
    }

    [Fact]
    public void A_letter_released_after_Ctrl_goes_down_does_not_spoil_the_order()
    {
        _windows.Press(K, Ctrl);
        _windows.Release(K);
        _windows.Press(Win, Alt);
        Assert.Equal(["Started"], _windows.Events);
    }

    [Fact]
    public void Another_key_during_the_hold_becomes_the_shortcut_the_user_meant()
    {
        _windows.Press(Ctrl, Win, Alt, K);
        Assert.Equal(["Started", "Cancelled"], _windows.Events);
        _windows.Release(K, Alt, Win, Ctrl);
        Assert.Equal(["+Ctrl", "+Win", "+Alt", "+K", "-K", "-Alt", "-Win", "-Ctrl"], _windows.AppKeys);
        AssertClean();
    }

    [Fact]
    public void Escape_cancels_and_stays_hidden()
    {
        _windows.Press(Ctrl, Win, Alt, Esc);
        Assert.Equal(["Started", "Cancelled"], _windows.Events);
        _windows.Release(Esc, Alt, Win, Ctrl);
        Assert.Equal(["Started", "Cancelled"], _windows.Events);
        Assert.Equal(["+Ctrl", "+Win", "-Win", "-Ctrl"], _windows.AppKeys);
        AssertClean();
    }

    [Fact]
    public void Escape_while_drawing_hides_the_rest_of_the_drag()
    {
        _windows.Press(Ctrl, Win, Alt);
        _windows.Draw(Shapes.Circle(), release: false);
        _windows.Press(Esc);
        _windows.MouseUp(new(500, 500));
        _windows.Release(Esc, Alt, Win, Ctrl);
        Assert.Equal(["Started", "Cancelled"], _windows.Events);
        Assert.Empty(_windows.AppMouse);
        AssertClean();
    }

    [Fact]
    public void Closed_loop_is_reported_at_once_and_the_hold_goes_on_until_release()
    {
        _windows.Press(Ctrl, Win, Alt);
        _windows.Draw(Shapes.Circle());
        Assert.Equal(["Started", "Lasso"], _windows.Events);
        Assert.NotEmpty(_windows.Trail);

        var trail = _windows.Trail.Count;
        _windows.Draw(Shapes.Circle());
        Assert.Equal(trail, _windows.Trail.Count);

        _windows.Release(Alt, Win, Ctrl);
        Assert.Equal(["Started", "Lasso", "LassoCompleted"], _windows.Events);
        Assert.Empty(_windows.AppMouse);
        AssertClean();
    }

    [Fact]
    public void Open_stroke_ends_as_a_missed_loop_at_mouse_up()
    {
        _windows.Press(Ctrl, Win, Alt);
        _windows.Draw([new(100, 100), new(300, 120), new(500, 100)]);
        Assert.Equal(["Started", "MissedLoop"], _windows.Events);
        _windows.Release(Alt, Win, Ctrl);
        Assert.Equal(2, _windows.Events.Count);
        Assert.Empty(_windows.AppMouse);
        AssertClean();
    }

    [Theory, InlineData("escape"), InlineData("another key"), InlineData("lost input")]
    public void An_open_stroke_cut_short_is_cancelled_not_missed(string cut)
    {
        _windows.Press(Ctrl, Win, Alt);
        _windows.Draw(Shapes.Arc(180), release: false);
        if (cut == "escape") _windows.Press(Esc);
        else if (cut == "another key") _windows.Press(K);
        else _windows.Machine.Reset();
        _windows.MouseUp(new(500, 500));
        Assert.Equal(["Started", "Cancelled"], _windows.Events);
    }

    [Theory, InlineData(true), InlineData(false)]
    public void Releasing_the_keys_before_the_mouse_judges_what_was_drawn(bool closed)
    {
        _windows.Press(Ctrl, Win, Alt);
        _windows.Draw(closed ? Shapes.Circle() : Shapes.Arc(180), release: false);
        _windows.Release(Alt, Win, Ctrl);
        _windows.MouseUp(new(500, 500));
        Assert.Equal(closed ? ["Started", "Lasso", "LassoCompleted"] : ["Started", "MissedLoop"], _windows.Events);
        Assert.Empty(_windows.AppMouse);
        AssertClean();
    }

    [Fact]
    public void Mouse_works_normally_outside_a_hold()
    {
        _windows.Draw(Shapes.Circle());
        Assert.Equal(["down", "up"], _windows.AppMouse);
        Assert.Empty(_windows.Events);
    }

    [Fact]
    public void A_drag_started_before_the_hold_still_gets_its_mouse_up()
    {
        _windows.Draw([new(10, 10)], release: false);
        _windows.Press(Ctrl, Win, Alt);
        _windows.MouseUp(new(50, 50));
        Assert.Equal(["down", "up"], _windows.AppMouse);
        Assert.Equal(["Started"], _windows.Events);
    }

    [Fact]
    public void Drawing_stays_on_the_monitor_it_started_on()
    {
        _windows.Monitor = new(-2560, -200, 2560, 1440);
        _windows.Press(Ctrl, Win, Alt);
        _windows.Draw(Shapes.Ellipse(new(-100, 300), 300, 300));
        Assert.Equal(_windows.Monitor, _windows.Loops.Single().Monitor);
        Assert.Equal(-1, _windows.Loops.Single().Points.Max(p => p.X));
    }

    [Fact]
    public void Menu_tap_still_opens_the_context_menu_once()
    {
        _windows.Press(Vk.Menu, Vk.Menu);
        Assert.Empty(_windows.AppKeys);
        _windows.Release(Vk.Menu);
        Assert.Equal(["+Menu", "-Menu"], _windows.AppKeys);
        Assert.Equal(1, _windows.ContextMenusOpened);
        Assert.Empty(_windows.Events);
    }

    [Fact]
    public void Menu_hold_activates_and_opens_no_context_menu()
    {
        _windows.Press(Vk.Menu);
        Assert.True(_windows.Machine.IsPending);
        _windows.Machine.OnHoldElapsed();
        _windows.Draw(Shapes.Circle());
        _windows.Release(Vk.Menu);
        Assert.Equal(["Started", "Lasso", "LassoCompleted"], _windows.Events);
        Assert.Empty(_windows.AppKeys);
        Assert.Empty(_windows.AppMouse);
    }

    [Fact]
    public void Key_after_Menu_hold_cancels_without_a_context_menu()
    {
        _windows.Press(Vk.Menu);
        _windows.Machine.OnHoldElapsed();
        _windows.Press(K);
        _windows.Release(K, Vk.Menu);
        Assert.Equal(["Started", "Cancelled"], _windows.Events);
        Assert.Equal(["+K", "-K"], _windows.AppKeys);
        Assert.Equal(0, _windows.ContextMenusOpened);
    }

    [Fact]
    public void Key_right_after_Menu_is_delivered_in_order()
    {
        _windows.Press(Vk.Menu, K);
        _windows.Release(K, Vk.Menu);
        Assert.Equal(["+Menu", "+K", "-K", "-Menu"], _windows.AppKeys);
        Assert.Empty(_windows.Events);
    }

    [Fact]
    public void Menu_is_left_alone_when_turned_off_or_combined()
    {
        _windows.Press(Vk.LeftShift, Vk.Menu);
        Assert.False(_windows.Machine.IsPending);
        _windows.Release(Vk.Menu, Vk.LeftShift);
        _windows.MenuKeyEnabled = false;
        _windows.Press(Vk.Menu);
        Assert.False(_windows.Machine.IsPending);
        Assert.Equal("+Menu", _windows.AppKeys[^1]);
    }

    [Fact]
    public void Lock_screen_during_a_hold_cancels_and_the_next_hold_works()
    {
        _windows.Press(Ctrl, Win, Alt);
        _windows.Machine.Reset();
        _windows.ReleaseUnseen(Ctrl, Win, Alt);
        Assert.Equal(["Started", "Cancelled"], _windows.Events);
        _windows.Press(Ctrl, Win, Alt);
        _windows.Release(Alt, Win, Ctrl);
        Assert.Equal(["Started", "Cancelled", "Started", "ReleasedWithoutDrawing"], _windows.Events);
        AssertClean();
    }

    [Fact]
    public void Missed_release_ends_the_hold()
    {
        _windows.Press(Ctrl, Win, Alt);
        _windows.Machine.CheckStillHeld();
        Assert.True(_windows.Machine.IsActive);
        _windows.ReleaseUnseen(Win);
        _windows.Machine.CheckStillHeld();
        Assert.Equal(["Started", "Cancelled"], _windows.Events);
    }

    [Fact]
    public void Missed_release_before_the_hold_does_not_block_the_next_one()
    {
        _windows.Press(Win);
        _windows.ReleaseUnseen(Win);
        _windows.Press(Ctrl, Win, Alt);
        Assert.Equal(["Started"], _windows.Events);
    }

    [Theory, InlineData(true), InlineData(false)]
    public void Drawing_without_keys_ends_after_one_stroke(bool closed)
    {
        _windows.Machine.StartDrawing();
        _windows.Draw(closed ? Shapes.Circle() : Shapes.Arc(180));
        Assert.Equal(closed ? ["Started", "Lasso", "LassoCompleted"] : ["Started", "MissedLoop"], _windows.Events);
        Assert.Empty(_windows.AppMouse);
        _windows.Draw(Shapes.Circle());
        Assert.Equal(["down", "up"], _windows.AppMouse);
        AssertClean();
    }

    [Fact]
    public void Drawing_without_keys_leaves_typing_alone_until_Escape()
    {
        _windows.Press(Ctrl);
        _windows.Machine.StartDrawing();
        _windows.Press(K, Ctrl);
        _windows.Release(K, Ctrl);
        _windows.Machine.CheckStillHeld();
        Assert.True(_windows.Machine.IsActive);
        Assert.Equal(["+Ctrl", "+K", "+Ctrl", "-K", "-Ctrl"], _windows.AppKeys);
        _windows.Press(Esc);
        _windows.Release(Esc);
        Assert.Equal(["Started", "Cancelled"], _windows.Events);
        Assert.DoesNotContain("+Esc", _windows.AppKeys);
        AssertClean();
    }

    [Fact]
    public void Drawing_without_keys_does_nothing_during_a_hold()
    {
        _windows.Press(Ctrl, Win, Alt);
        _windows.Machine.StartDrawing();
        _windows.Release(Alt, Win, Ctrl);
        Assert.Equal(["Started", "ReleasedWithoutDrawing"], _windows.Events);
        AssertClean();
    }

    [Theory]
    [InlineData(Native.WmLButtonDown, false, Native.MouseEventLeftDown)]
    [InlineData(Native.WmRButtonDown, false, Native.MouseEventRightDown)]
    [InlineData(Native.WmLButtonDown, true, Native.MouseEventRightDown)]
    [InlineData(Native.WmRButtonDown, true, Native.MouseEventLeftDown)]
    [InlineData(Native.WmMButtonDown, true, Native.MouseEventMiddleDown)]
    public void A_replayed_press_is_the_button_the_user_pressed(int message, bool isSwapped, uint flags) =>
        Assert.Equal((flags, 0), ActivationSource.ReplayOf(message, 0, isSwapped));

    /// <summary>Random typing, with everything released at the end, must never strand a key or open Start because of Fuse.</summary>
    [Fact]
    public void Random_input_never_leaves_a_key_stuck()
    {
        var random = new Random(20261214);
        int[] keys = [Ctrl, Win, Alt, Vk.RightAlt, Vk.LeftShift, Vk.Menu, Esc, K];
        for (var round = 0; round < 5000; round++)
        {
            var windows = new FakeWindows();
            var down = new HashSet<int>();
            for (var step = 0; step < 20; step++)
            {
                var key = keys[random.Next(keys.Length)];
                if (random.Next(6) == 0) windows.Machine.OnHoldElapsed();
                if (random.Next(20) == 0) windows.Machine.StartDrawing();
                if (down.Add(key)) windows.Press(key);
                else if (down.Remove(key)) windows.Release(key);
            }
            windows.Release([.. down]);
            if (windows.Machine.IsActive) { windows.Press(Esc); windows.Release(Esc); }
            Assert.Empty(windows.KeysAppsThinkAreDown);
            Assert.False(windows.Machine.IsActive);
            Assert.Equal(windows.Events.Count(e => e == "Started"), windows.Events.Count(e => e != "Started"));
        }
    }
}
