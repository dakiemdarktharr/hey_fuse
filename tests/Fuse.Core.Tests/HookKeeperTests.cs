using static Fuse.Core.Tests.FakeWindows;

namespace Fuse.Core.Tests;

public class HookKeeperTests
{
    private readonly FakeWindows _windows = new();
    private int _now = 10_000, _installs, _removes;
    private int? _lastInput;
    private Exception? _refuse;

    private HookKeeper Create() => new(
        () => { _installs++; if (_refuse is not null) throw _refuse; },
        () => _removes++,
        _windows.Machine.Reset,
        () => _lastInput,
        () => _now);

    [Fact]
    public void Installed_hooks_report_when_they_last_heard_something()
    {
        var keeper = Create();
        Assert.False(keeper.Health.HooksInstalled);
        keeper.Install();
        Assert.Equal((true, null, 0, null), (keeper.Health.HooksInstalled, keeper.Health.LastEvent, keeper.Health.Reinstalls, keeper.Health.Problem));

        keeper.Seen();
        _now += 3000;
        var ago = DateTimeOffset.Now - keeper.Health.LastEvent!.Value;
        Assert.InRange(ago.TotalMilliseconds, 2900, 3500);
    }

    [Fact]
    public void A_hook_dropped_while_the_user_kept_typing_is_put_back_and_counted()
    {
        var keeper = Create();
        keeper.Install();
        _windows.Press(Ctrl, Win, Alt);
        Assert.True(_windows.Machine.IsActive);

        // The hooks heard the user until now; then 5 s of input reached Windows but not them.
        keeper.Seen();
        _lastInput = _now + 5000;
        _now += 5000;
        keeper.CheckDropped();

        Assert.Equal((2, 1), (_installs, _removes));
        Assert.Equal(1, keeper.Health.Reinstalls);
        Assert.True(keeper.Health.HooksInstalled);
        // The hold whose release may have been missed is over.
        Assert.False(_windows.Machine.IsActive);
        Assert.Equal(["Started", "Cancelled"], _windows.Events);
    }

    [Fact]
    public void Quiet_hooks_with_a_quiet_user_are_left_alone()
    {
        var keeper = Create();
        keeper.Install();
        keeper.Seen();
        _lastInput = _now + 500; // within the margin: the same input on its way
        _now += 60_000;
        keeper.CheckDropped();
        _lastInput = null; // Windows did not say
        keeper.CheckDropped();
        Assert.Equal((1, 0, 0), (_installs, _removes, keeper.Health.Reinstalls));
    }

    [Fact]
    public void Restart_puts_the_hooks_back_and_leaves_the_machine_idle()
    {
        var keeper = Create();
        keeper.Install();
        _windows.Press(Ctrl, Win, Alt);
        keeper.Restart();
        Assert.False(_windows.Machine.IsActive);
        Assert.True(keeper.Health.HooksInstalled);
        Assert.Equal(0, keeper.Health.Reinstalls); // asked for, not dropped

        // The keys still down are a fresh start once released.
        _windows.Release(Alt, Win, Ctrl);
        _windows.Press(Ctrl, Win, Alt);
        Assert.True(_windows.Machine.IsActive);
    }

    [Fact]
    public void A_refusal_is_reported_and_tried_again_by_the_watchdog()
    {
        var keeper = Create();
        keeper.Install();
        _refuse = new InvalidOperationException("Access is denied.");
        Assert.Throws<InvalidOperationException>(keeper.Restart);
        Assert.False(keeper.Health.HooksInstalled);
        Assert.Equal("Access is denied.", keeper.Health.Problem);

        keeper.CheckDropped(); // still refused: no throw out of the message loop
        Assert.False(keeper.Health.HooksInstalled);

        _refuse = null;
        keeper.CheckDropped();
        Assert.True(keeper.Health.HooksInstalled);
        Assert.Null(keeper.Health.Problem);
    }
}
