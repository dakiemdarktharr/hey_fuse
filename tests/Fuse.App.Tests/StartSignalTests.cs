using System.Security.AccessControl;
using System.Security.Principal;

namespace Fuse.App.Tests;

public class StartSignalTests
{
    private readonly string _name = $"Fuse.Tests.{Guid.NewGuid():N}";

    [Fact]
    public void A_later_start_reaches_the_first()
    {
        using var first = StartSignal.Open(_name, out var isFirst);
        Assert.True(isFirst);
        using var second = StartSignal.Open(_name, out isFirst);
        Assert.False(isFirst);
        second!.Set();
        Assert.True(first!.WaitOne(0));
    }

    [Fact]
    public void A_Fuse_that_stopped_listening_no_longer_holds_the_name()
    {
        var first = StartSignal.Open(_name, out _)!;
        using var heard = new ManualResetEventSlim();
        var listening = ThreadPool.RegisterWaitForSingleObject(first, (_, _) => heard.Set(), null, Timeout.Infinite, executeOnlyOnce: false);
        using (var second = StartSignal.Open(_name, out _)) second!.Set();
        Assert.True(heard.Wait(TimeSpan.FromSeconds(10)));
        GC.KeepAlive(listening); // The old app never unregistered its wait.
        first.Dispose();
        using var next = StartSignal.Open(_name, out var isFirst);
        Assert.True(isFirst);
    }

    [Fact]
    public void The_user_may_open_it_whoever_made_it()
    {
        // What an administrator makes is only for administrators unless it says otherwise, and the same user's normal Fuse is none.
        using var first = StartSignal.Open(_name, out _)!;
        using var me = WindowsIdentity.GetCurrent();
        var rules = first.GetAccessControl().GetAccessRules(true, true, typeof(SecurityIdentifier)).Cast<EventWaitHandleAccessRule>();
        Assert.Contains(rules, r => r.IdentityReference.Equals(me.User) && r.EventWaitHandleRights == EventWaitHandleRights.FullControl && r.AccessControlType == AccessControlType.Allow);
    }

    [Fact]
    public void A_name_that_is_taken_and_closed_to_us_is_told_and_does_not_crash()
    {
        var nobody = new EventWaitHandleSecurity();
        nobody.AddAccessRule(new(new SecurityIdentifier(WellKnownSidType.WorldSid, null), EventWaitHandleRights.FullControl, AccessControlType.Deny));
        using var theirs = EventWaitHandleAcl.Create(false, EventResetMode.AutoReset, _name, out _, nobody);
        Assert.Throws<UnauthorizedAccessException>(() => new EventWaitHandle(false, EventResetMode.AutoReset, _name, out _));
        Assert.Null(StartSignal.Open(_name, out var isFirst));
        Assert.False(isFirst);

        using var other = new Mutex(false, _name + ".mutex");
        Assert.Null(StartSignal.Open(_name + ".mutex", out isFirst));
        Assert.False(isFirst);
    }
}
