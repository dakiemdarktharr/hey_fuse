using static Fuse.Core.Tests.FakeWindows;

namespace Fuse.Core.Tests;

public class HookKeeperTests
{
    private readonly FakeWindows _windows = new();
    private int _now = 10_000, _installs, _removes;
    private int? _lastInput;
    private Exception? _refuse;
    private bool _adminInFront;

    private HookKeeper Create() => new(
        () => { _installs++; if (_refuse is not null) throw _refuse; },
        () => _removes++,
        _windows.Machine.Reset,
        () => _lastInput,
        () => _now,
        () => _adminInFront);

    [Fact]
    public void An_administrators_window_in_front_is_reported_and_the_hooks_are_left_alone()
    {
        var keeper = Create();
        keeper.Install();
        _windows.Press(Ctrl, Win, Alt);
        keeper.Seen();
        _adminInFront = true;
        for (var i = 0; i < 3; i++)
        {
            _now += 5000;
            _lastInput = _now - 100;
            keeper.CheckDropped();
        }
        Assert.Equal((1, 0, 0), (_installs, _removes, keeper.Health.Reinstalls));
        Assert.True(keeper.Health.HooksInstalled);
        Assert.True(keeper.Health.AdminWindowInFront);
        Assert.Equal(["Started", "Cancelled"], _windows.Events); // its releases may never reach us

        // Back to a normal window without any new input: what was typed before still says nothing about the hooks.
        _adminInFront = false;
        _now += 5000;
        keeper.CheckDropped();
        Assert.False(keeper.Health.AdminWindowInFront);
        Assert.Equal(1, _installs);

        // New input the hooks do not hear there does.
        _now += 5000;
        _lastInput = _now - 100;
        keeper.CheckDropped();
        Assert.Equal((2, 1), (_installs, keeper.Health.Reinstalls));
    }

    [Fact]
    public void Processes_with_more_rights_are_recognised()
    {
        Assert.False(Integrity.IsAboveUs(Environment.ProcessId));
        Assert.True(Integrity.Level(Environment.ProcessId, out _) >= 0x1000);
        Assert.True(Integrity.IsAboveUs(4)); // the System process
        Assert.False(Integrity.IsAboveUs(int.MaxValue - 3)); // no such process
    }

    [Fact]
    public void A_restart_that_could_not_be_sent_does_not_block_the_next_one()
    {
        var refuse = true;
        RestartRequest request = null!;
        request = new(() =>
        {
            if (refuse) throw new System.ComponentModel.Win32Exception(1444);
            Task.Run(() => request.Answer(() => _installs++));
        }, TimeSpan.FromSeconds(5));
        Assert.Throws<System.ComponentModel.Win32Exception>(request.Ask);
        refuse = false;
        request.Ask();
        Assert.Equal(1, _installs);
    }

    [Fact]
    public void A_restart_nobody_answered_or_that_failed_does_not_block_the_next_one()
    {
        var mode = "silent";
        RestartRequest request = null!;
        request = new(() =>
        {
            if (mode == "silent") return;
            // Answered at once: how soon a busy PC runs another thread is not what this is about.
            request.Answer(() => { if (mode == "refused") throw new InvalidOperationException("Access is denied."); });
        }, TimeSpan.FromMilliseconds(300));
        Assert.Throws<TimeoutException>(request.Ask);
        mode = "refused";
        Assert.Equal("Access is denied.", Assert.Throws<InvalidOperationException>(request.Ask).Message);
        mode = "fine";
        request.Ask();
    }

    /// <summary>Fails before any hook is installed, so nothing listens on the user's desktop.</summary>
    [Fact]
    public void Any_failed_start_gives_a_plain_message_and_can_be_tried_again()
    {
        var tries = 0;
        using var source = new ActivationSource(new Settings()) { Prepare = () => throw new InvalidOperationException($"No luck {++tries}.") };
        foreach (var start in new Action[] { source.Start, source.Start, source.RestartHooks })
        {
            var e = Assert.Throws<InvalidOperationException>(start);
            Assert.Contains("could not listen", e.Message);
            Assert.Equal($"No luck {tries}.", e.InnerException!.Message);
            Assert.Equal((false, $"No luck {tries}."), (source.Health.HooksInstalled, source.Health.Problem));
        }
        Assert.Equal(3, tries);
    }

    private sealed class Settings : Contracts.ISettingsStore
    {
        public Contracts.FuseSettings Current { get; } = new(Contracts.UiLanguage.English);
        public event Action<Contracts.FuseSettings>? Changed { add { } remove { } }
        public Task SaveAsync(Contracts.FuseSettings settings, CancellationToken ct = default) => Task.CompletedTask;
    }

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
