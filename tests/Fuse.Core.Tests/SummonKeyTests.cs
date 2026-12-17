using Fuse.Contracts;
using static Fuse.Core.Tests.FakeWindows;

namespace Fuse.Core.Tests;

/// <summary>A single key from Settings summons Fuse like Ctrl+Win+Alt, and does its own job whenever Fuse does not use it.</summary>
public class SummonKeyTests
{
    private readonly FakeWindows _windows = new();

    private void AssertClean()
    {
        Assert.Empty(_windows.KeysAppsThinkAreDown);
        Assert.False(_windows.StartMenuOpened, "The Start menu opened");
        Assert.False(_windows.Machine.IsActive);
        Assert.False(_windows.Machine.IsPending);
    }

    public static TheoryData<SummonKey, int> HeldKeys => new()
    {
        { SummonKey.CapsLock, Vk.CapsLock },
        { SummonKey.RightCtrl, Vk.RightCtrl },
        { SummonKey.RightAlt, Vk.RightAlt },
        { SummonKey.ScrollLock, Vk.ScrollLock },
    };

    [Theory, MemberData(nameof(HeldKeys))]
    public void Held_alone_it_summons_draws_and_hides_itself(SummonKey setting, int vk)
    {
        _windows.SummonKey = setting;
        _windows.Press(vk);
        Assert.True(_windows.Machine.IsPending);
        Assert.Empty(_windows.Events);
        _windows.Press(vk); // auto-repeat while held
        _windows.Machine.OnHoldElapsed();
        Assert.Equal(["Started"], _windows.Events);
        _windows.Press(vk);
        _windows.Draw(Shapes.Circle());
        _windows.Release(vk);

        Assert.Equal(["Started", "Lasso", "LassoCompleted"], _windows.Events);
        Assert.Empty(_windows.AppKeys);
        Assert.Empty(_windows.AppMouse);
        Assert.False(_windows.CapsLockOn);
        AssertClean();
    }

    [Theory, MemberData(nameof(HeldKeys))]
    public void Released_without_drawing_it_opens_the_text_box(SummonKey setting, int vk)
    {
        _windows.SummonKey = setting;
        _windows.Press(vk);
        _windows.Machine.OnHoldElapsed();
        _windows.Release(vk);
        Assert.Equal(["Started", "ReleasedWithoutDrawing"], _windows.Events);
        Assert.Empty(_windows.AppKeys);
        AssertClean();
    }

    [Theory, MemberData(nameof(HeldKeys))]
    public void A_tap_shorter_than_the_hold_is_the_normal_key(SummonKey setting, int vk)
    {
        _windows.SummonKey = setting;
        _windows.Press(vk);
        _windows.Press(vk);
        _windows.Release(vk);
        Assert.Empty(_windows.Events);
        Assert.Equal([$"+{Name(vk)}", $"-{Name(vk)}"], _windows.AppKeys);
        AssertClean();
    }

    private static string Name(int vk) => vk switch
    {
        Vk.CapsLock => "Caps", Vk.RightCtrl => "RCtrl", Vk.RightAlt => "AltGr", Vk.ScrollLock => "Scroll", _ => "?",
    };

    [Fact]
    public void Caps_Lock_toggles_on_a_tap_and_not_on_a_summon()
    {
        _windows.SummonKey = SummonKey.CapsLock;
        _windows.Press(Vk.CapsLock);
        _windows.Release(Vk.CapsLock);
        Assert.True(_windows.CapsLockOn);

        _windows.Press(Vk.CapsLock);
        _windows.Machine.OnHoldElapsed();
        _windows.Release(Vk.CapsLock);
        Assert.True(_windows.CapsLockOn);

        _windows.Press(Vk.CapsLock);
        _windows.Release(Vk.CapsLock);
        Assert.False(_windows.CapsLockOn);
        Assert.Equal(["Started", "ReleasedWithoutDrawing"], _windows.Events);
    }

    [Fact]
    public void The_hold_time_is_long_enough_for_a_tap_and_short_enough_to_feel_quick()
    {
        // A typed Caps Lock tap is about 100 ms; the Menu key has used 350 ms since 0.1 without complaints.
        Assert.InRange(ActivationSource.HoldMs, 250u, 500u);
    }

    [Fact]
    public void Right_Ctrl_with_another_key_is_a_shortcut()
    {
        _windows.SummonKey = SummonKey.RightCtrl;
        _windows.Press(Vk.RightCtrl, 'C');
        _windows.Release('C', Vk.RightCtrl);
        Assert.Equal(["+RCtrl", "+C", "-C", "-RCtrl"], _windows.AppKeys);
        Assert.Empty(_windows.Events);
        AssertClean();
    }

    [Fact]
    public void Right_Ctrl_held_long_then_a_key_still_makes_the_shortcut()
    {
        _windows.SummonKey = SummonKey.RightCtrl;
        _windows.Press(Vk.RightCtrl);
        _windows.Machine.OnHoldElapsed();
        _windows.Press('C');
        _windows.Release('C', Vk.RightCtrl);
        Assert.Equal(["Started", "Cancelled"], _windows.Events);
        Assert.Equal(["+RCtrl", "+C", "-C", "-RCtrl"], _windows.AppKeys);
        AssertClean();
    }

    [Fact]
    public void Right_Ctrl_still_starts_Ctrl_Win_Alt()
    {
        _windows.SummonKey = SummonKey.RightCtrl;
        _windows.Press(Vk.RightCtrl, Win, Alt);
        Assert.Equal(["Started"], _windows.Events);
        _windows.Release(Alt, Win, Vk.RightCtrl);
        Assert.Equal(["Started", "ReleasedWithoutDrawing"], _windows.Events);
        Assert.DoesNotContain("+Alt", _windows.AppKeys);
        AssertClean();
    }

    [Fact]
    public void AltGr_typing_reaches_apps_whole_and_in_order()
    {
        _windows.SummonKey = SummonKey.RightAlt;
        _windows.PressAltGr();
        Assert.True(_windows.Machine.IsPending);
        _windows.Press('E');
        _windows.Release('E');
        _windows.ReleaseAltGr();
        Assert.Equal(["+Ctrl", "+AltGr", "+E", "-E", "-Ctrl", "-AltGr"], _windows.AppKeys);
        Assert.Empty(_windows.Events);
        AssertClean();
    }

    [Fact]
    public void AltGr_held_alone_summons_and_hides_both_halves()
    {
        _windows.SummonKey = SummonKey.RightAlt;
        _windows.PressAltGr();
        _windows.Machine.OnHoldElapsed();
        _windows.Draw(Shapes.Circle());
        _windows.ReleaseAltGr();
        Assert.Equal(["Started", "Lasso", "LassoCompleted"], _windows.Events);
        Assert.Empty(_windows.AppKeys);
        AssertClean();
    }

    [Fact]
    public void AltGr_held_long_then_a_key_still_types_it()
    {
        _windows.SummonKey = SummonKey.RightAlt;
        _windows.PressAltGr();
        _windows.Machine.OnHoldElapsed();
        _windows.Press('E');
        _windows.Release('E');
        _windows.ReleaseAltGr();
        Assert.Equal(["Started", "Cancelled"], _windows.Events);
        Assert.Equal(["+Ctrl", "+AltGr", "+E", "-E", "-Ctrl", "-AltGr"], _windows.AppKeys);
        AssertClean();
    }

    [Fact]
    public void A_tapped_AltGr_leaves_no_Ctrl_down()
    {
        _windows.SummonKey = SummonKey.RightAlt;
        _windows.PressAltGr();
        _windows.ReleaseAltGr();
        Assert.Empty(_windows.Events);
        AssertClean();
    }

    [Fact]
    public void The_hold_does_not_fire_between_AltGrs_two_halves()
    {
        _windows.SummonKey = SummonKey.RightAlt;
        _windows.Press(Vk.LeftCtrl);
        // Not AltGr's Ctrl (ordinary scan code): passes at once.
        Assert.Equal(["+Ctrl"], _windows.AppKeys);
        _windows.Release(Vk.LeftCtrl);

        var windows = new FakeWindows { SummonKey = SummonKey.RightAlt };
        windows.Machine.OnKey(new(Vk.LeftCtrl, ActivationMachine.AltGrCtrlScan, false, false));
        windows.Machine.OnHoldElapsed();
        Assert.Empty(windows.Events);
    }

    [Fact]
    public void AltGr_is_left_alone_unless_right_Alt_is_the_summon_key()
    {
        _windows.SummonKey = SummonKey.RightCtrl;
        _windows.PressAltGr();
        Assert.False(_windows.Machine.IsPending);
        _windows.ReleaseAltGr();
        Assert.Equal(["+Ctrl", "+AltGr", "-Ctrl", "-AltGr"], _windows.AppKeys);
        AssertClean();
    }

    [Fact]
    public void A_summon_key_pressed_with_another_key_down_is_left_alone()
    {
        _windows.SummonKey = SummonKey.CapsLock;
        _windows.Press(Vk.LeftShift, Vk.CapsLock);
        Assert.False(_windows.Machine.IsPending);
        _windows.Release(Vk.CapsLock, Vk.LeftShift);
        Assert.Equal(["+Shift", "+Caps", "-Caps", "-Shift"], _windows.AppKeys);
        Assert.True(_windows.CapsLockOn);
        AssertClean();
    }

    [Theory, InlineData(true), InlineData(false)]
    public void A_click_or_wheel_during_the_wait_belongs_to_the_key(bool left)
    {
        _windows.SummonKey = SummonKey.RightCtrl;
        _windows.Press(Vk.RightCtrl);
        _windows.Click(left);
        _windows.Machine.OnHoldElapsed();
        _windows.Release(Vk.RightCtrl);

        Assert.Empty(_windows.Events);
        Assert.Equal(left ? ["+RCtrl", "mouse", "mouse", "-RCtrl"] : ["+RCtrl", "mouse", "-RCtrl"], _windows.AppInput);
        Assert.Equal(left ? ["replayed", "up"] : ["replayed"], _windows.AppMouse);
        AssertClean();
    }

    [Fact]
    public void Clicks_with_nothing_pending_pass_untouched()
    {
        _windows.SummonKey = SummonKey.RightCtrl;
        _windows.Click();
        _windows.Click(left: false);
        Assert.Equal(["down", "up", "other"], _windows.AppMouse);
    }

    [Fact]
    public void Pause_latches_because_it_cannot_be_held()
    {
        _windows.SummonKey = SummonKey.Pause;
        _windows.PressPause();
        Assert.Equal(["Started"], _windows.Events);
        _windows.Draw(Shapes.Circle());
        _windows.PressPause();
        Assert.Equal(["Started", "Lasso", "LassoCompleted"], _windows.Events);

        _windows.PressPause();
        _windows.PressPause();
        Assert.Equal(["Started", "Lasso", "LassoCompleted", "Started", "ReleasedWithoutDrawing"], _windows.Events);

        _windows.PressPause();
        _windows.Press(Esc);
        _windows.Release(Esc);
        Assert.Equal("Cancelled", _windows.Events[^1]);
        Assert.Empty(_windows.AppKeys);
        AssertClean();
    }

    [Fact]
    public void The_setting_applies_live()
    {
        _windows.Press(Vk.CapsLock);
        _windows.Release(Vk.CapsLock);
        Assert.Equal(["+Caps", "-Caps"], _windows.AppKeys);

        _windows.SummonKey = SummonKey.CapsLock;
        _windows.Press(Vk.CapsLock);
        _windows.Machine.OnHoldElapsed();
        Assert.Equal(["Started"], _windows.Events);
        // Changed while held: the hold still ends cleanly on release.
        _windows.SummonKey = SummonKey.ScrollLock;
        _windows.Release(Vk.CapsLock);
        Assert.Equal(["Started", "ReleasedWithoutDrawing"], _windows.Events);

        _windows.Press(Vk.CapsLock);
        _windows.Release(Vk.CapsLock);
        Assert.Equal(["+Caps", "-Caps", "+Caps", "-Caps"], _windows.AppKeys);
        _windows.Press(Vk.ScrollLock);
        Assert.True(_windows.Machine.IsPending);
        _windows.Release(Vk.ScrollLock);

        _windows.SummonKey = SummonKey.None;
        _windows.Press(Vk.ScrollLock);
        Assert.False(_windows.Machine.IsPending);
        _windows.Release(Vk.ScrollLock);
        AssertClean();
    }

    [Fact]
    public void The_Menu_key_keeps_working_beside_a_summon_key()
    {
        _windows.SummonKey = SummonKey.CapsLock;
        _windows.Press(Vk.Menu);
        _windows.Machine.OnHoldElapsed();
        _windows.Release(Vk.Menu);
        _windows.Press(Vk.CapsLock);
        _windows.Machine.OnHoldElapsed();
        _windows.Release(Vk.CapsLock);
        Assert.Equal(["Started", "ReleasedWithoutDrawing", "Started", "ReleasedWithoutDrawing"], _windows.Events);
        AssertClean();
    }

    /// <summary>Random typing with every setting, changed mid-way, must never strand a key or leave a hold open.</summary>
    [Fact]
    public void Random_input_with_any_summon_key_never_leaves_a_key_stuck()
    {
        var random = new Random(20261217);
        int[] keys = [Ctrl, Win, Alt, Vk.RightAlt, Vk.RightCtrl, Vk.LeftShift, Vk.Menu, Vk.CapsLock, Vk.ScrollLock, Esc, K];
        var settings = Enum.GetValues<SummonKey>();
        for (var round = 0; round < 5000; round++)
        {
            var windows = new FakeWindows { SummonKey = settings[random.Next(settings.Length)] };
            var down = new HashSet<int>();
            var altGr = false;
            for (var step = 0; step < 24; step++)
            {
                switch (random.Next(30))
                {
                    case 0: windows.SummonKey = settings[random.Next(settings.Length)]; break;
                    case 1: windows.PressPause(); break;
                    case 2: windows.Click(random.Next(2) == 0); break;
                    case 3 when !altGr && !down.Contains(Ctrl) && !down.Contains(Vk.RightAlt): windows.PressAltGr(); altGr = true; break;
                    case 4 when altGr: windows.ReleaseAltGr(); altGr = false; break;
                    case < 9: windows.Machine.OnHoldElapsed(); break;
                    default:
                        var key = keys[random.Next(keys.Length)];
                        if (altGr && key is Ctrl or Vk.RightAlt) break;
                        if (down.Add(key)) windows.Press(key);
                        else if (down.Remove(key)) windows.Release(key);
                        break;
                }
            }
            if (altGr) windows.ReleaseAltGr();
            windows.Release([.. down]);
            if (windows.Machine.IsActive) { windows.Press(Esc); windows.Release(Esc); }
            Assert.Empty(windows.KeysAppsThinkAreDown);
            Assert.False(windows.Machine.IsActive);
            Assert.False(windows.Machine.IsPending);
            Assert.Equal(windows.Events.Count(e => e == "Started"), windows.Events.Count(e => e != "Started" && e != "Lasso"));
        }
    }
}
