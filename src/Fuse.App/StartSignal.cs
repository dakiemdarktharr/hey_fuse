using System.Security.AccessControl;
using System.Security.Principal;

namespace Fuse.App;

/// <summary>The one Fuse that runs listens to this event; every later start signals it instead of starting a second one.</summary>
internal static class StartSignal
{
    /// <summary>
    /// The event, and whether this is the first Fuse. Null when it belongs to something this Fuse may not talk to.
    /// The user may always open it: without saying so, an event made by a Fuse that runs as administrator refuses a normal one.
    /// </summary>
    public static EventWaitHandle? Open(string name, out bool isFirst)
    {
        isFirst = false;
        var security = new EventWaitHandleSecurity();
        using var me = WindowsIdentity.GetCurrent();
        security.AddAccessRule(new(me.User!, EventWaitHandleRights.FullControl, AccessControlType.Allow));
        try
        {
            return EventWaitHandleAcl.Create(false, EventResetMode.AutoReset, name, out isFirst, security);
        }
        catch (Exception e) when (e is UnauthorizedAccessException or WaitHandleCannotBeOpenedException)
        {
            return null;
        }
    }

    /// <summary>Hears every later start until disposed. Without that the wait itself would keep the name taken, also after the event is disposed.</summary>
    public static IDisposable Listen(EventWaitHandle signal, Action heard) => new Listening(signal, heard);

    private sealed class Listening : IDisposable
    {
        private readonly ManualResetEvent _stop = new(false);
        private readonly Thread _thread;
        private int _disposed;

        public Listening(EventWaitHandle signal, Action heard)
        {
            // Join the waiter itself, as in Rust. A thread-pool wait can still hold the named event
            // when its last callback has finished and the main thread is ready to restart.
            _thread = new Thread(() =>
            {
                WaitHandle[] wake = [_stop, signal];
                while (WaitHandle.WaitAny(wake) == 1) heard();
            }) { IsBackground = true, Name = "Fuse opened again" };
            _thread.Start();
        }

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _disposed, 1) != 0) return;
            _stop.Set();
            _thread.Join();
            _stop.Dispose();
        }
    }
}
