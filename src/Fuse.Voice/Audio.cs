using NAudio.Wave;

namespace Fuse.Voice;

/// <summary>16 kHz mono samples in the range -1..1.</summary>
internal interface IMicrophone : IDisposable
{
    event Action<float[]>? Frame;
    event Action<Exception>? Failed;
    void Start();
}

internal interface ISpeaker
{
    /// <summary>Completes when the samples have played. Cancellation stops the sound at once.</summary>
    Task PlayAsync(float[] samples, int sampleRate, CancellationToken ct);
}

internal sealed class WinMicrophone : IMicrophone
{
    public const int Rate = 16000;
    private WaveInEvent? _device;

    public event Action<float[]>? Frame;
    public event Action<Exception>? Failed;

    public void Start()
    {
        var device = new WaveInEvent { WaveFormat = new WaveFormat(Rate, 16, 1), BufferMilliseconds = 30 };
        device.DataAvailable += (_, e) =>
        {
            var samples = new float[e.BytesRecorded / 2];
            for (var i = 0; i < samples.Length; i++) samples[i] = BitConverter.ToInt16(e.Buffer, i * 2) / 32768f;
            Frame?.Invoke(samples);
        };
        device.RecordingStopped += (_, e) =>
        {
            if (e.Exception is not null) Failed?.Invoke(e.Exception);
        };
        try
        {
            device.StartRecording();
        }
        catch
        {
            device.Dispose();
            throw;
        }
        _device = device;
    }

    public void Dispose()
    {
        var device = Interlocked.Exchange(ref _device, null);
        if (device is null) return;
        device.StopRecording();
        device.Dispose();
    }
}

internal sealed class WinSpeaker : ISpeaker
{
    public async Task PlayAsync(float[] samples, int sampleRate, CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        var bytes = new byte[samples.Length * 2];
        for (var i = 0; i < samples.Length; i++)
            BitConverter.TryWriteBytes(bytes.AsSpan(i * 2), (short)(Math.Clamp(samples[i], -1f, 1f) * short.MaxValue));

        using var stream = new RawSourceWaveStream(new MemoryStream(bytes), new WaveFormat(sampleRate, 16, 1));
        using var output = new WaveOutEvent { DesiredLatency = 100 };
        var done = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        output.PlaybackStopped += (_, e) =>
        {
            if (e.Exception is null) done.TrySetResult();
            else done.TrySetException(e.Exception);
        };
        output.Init(stream);
        output.Play();
        await using (ct.Register(output.Stop))
            await done.Task;
        ct.ThrowIfCancellationRequested();
    }
}
