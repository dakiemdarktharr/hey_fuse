using System.ComponentModel;

namespace Fuse.Core;

/// <summary>
/// Asks the hook thread to restart its hooks and waits for the answer. Requests made meanwhile share one answer. A request that
/// was never delivered or answered is forgotten, so the next one starts afresh.
/// </summary>
/// <param name="post">Sends the request to the hook thread; throws when Windows refuses.</param>
internal sealed class RestartRequest(Action post, TimeSpan patience)
{
    private TaskCompletionSource? _waiting;

    /// <exception cref="Win32Exception">Windows did not deliver the request, or refused the hooks.</exception>
    /// <exception cref="TimeoutException">The hook thread did not answer.</exception>
    public void Ask()
    {
        var mine = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var waiting = Interlocked.CompareExchange(ref _waiting, mine, null) ?? mine;
        if (waiting == mine)
        {
            try
            {
                post();
            }
            catch (Exception e)
            {
                Forget(mine);
                mine.TrySetException(e); // for anyone who joined meanwhile
            }
        }
        if (!((IAsyncResult)waiting.Task).AsyncWaitHandle.WaitOne(patience))
        {
            Forget(waiting);
            throw new TimeoutException("The hook thread did not answer.");
        }
        waiting.Task.GetAwaiter().GetResult();
    }

    /// <summary>On the hook thread, when the request arrives.</summary>
    public void Answer(Action restart)
    {
        var waiting = Interlocked.Exchange(ref _waiting, null);
        try
        {
            restart();
            waiting?.TrySetResult();
        }
        catch (Exception e)
        {
            waiting?.TrySetException(e);
        }
    }

    private void Forget(TaskCompletionSource request) => Interlocked.CompareExchange(ref _waiting, null, request);
}
