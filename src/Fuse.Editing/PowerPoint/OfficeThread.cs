using System.Runtime.InteropServices;

namespace Fuse.Editing.PowerPoint;

/// <summary>
/// A thread for one batch of Office calls. Ending it releases every Office object the batch touched;
/// a leftover reference would keep PowerPoint running after the user closes it.
/// </summary>
internal sealed class OfficeThread : IAsyncDisposable
{
    private readonly System.Collections.Concurrent.BlockingCollection<Action> _work = [];
    private readonly TaskCompletionSource _ended = new(TaskCreationOptions.RunContinuationsAsynchronously);

    public OfficeThread()
    {
        var thread = new Thread(Run) { IsBackground = true, Name = "Fuse PowerPoint" };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
    }

    public Task<T> Run<T>(Func<T> work)
    {
        var done = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
        _work.Add(() =>
        {
            try { done.SetResult(work()); }
            catch (Exception e) { done.SetException(e); }
        });
        return done.Task;
    }

    public static async Task<T> Once<T>(Func<T> work)
    {
        await using var thread = new OfficeThread();
        return await thread.Run(work).ConfigureAwait(false);
    }

    public async ValueTask DisposeAsync()
    {
        _work.CompleteAdding();
        await _ended.Task.ConfigureAwait(false);
        _work.Dispose();
    }

    private void Run()
    {
        _ = CoRegisterMessageFilter(new BusyFilter(), out _);
        foreach (var work in _work.GetConsumingEnumerable()) work();
        _ = CoRegisterMessageFilter(null, out _);
        GC.Collect();
        GC.WaitForPendingFinalizers();
        _ended.SetResult();
    }

    /// <summary>PowerPoint refuses calls while it is busy for a moment, such as during typing. Wait a little instead of failing.</summary>
    private sealed class BusyFilter : IOleMessageFilter
    {
        private const int GiveUpAfterMs = 5000;
        public int HandleInComingCall(int callType, nint caller, int ticks, nint info) => 0;
        public int RetryRejectedCall(nint callee, int ticks, int rejectType) => ticks < GiveUpAfterMs ? 150 : -1;
        public int MessagePending(nint callee, int ticks, int pendingType) => 2;
    }

    [ComImport, Guid("00000016-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IOleMessageFilter
    {
        [PreserveSig] int HandleInComingCall(int callType, nint caller, int ticks, nint info);
        [PreserveSig] int RetryRejectedCall(nint callee, int ticks, int rejectType);
        [PreserveSig] int MessagePending(nint callee, int ticks, int pendingType);
    }

    [DllImport("ole32.dll")] private static extern int CoRegisterMessageFilter(IOleMessageFilter? filter, out IOleMessageFilter? old);
}
