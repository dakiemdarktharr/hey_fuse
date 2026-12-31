using System.Net;
using System.Net.Http.Headers;
using System.Security.Cryptography;
using Fuse.Contracts;

namespace Fuse.Voice;

/// <summary>Progress of the whole model download, in bytes.</summary>
public sealed record VoiceDownload(string File, long BytesDone, long TotalBytes)
{
    /// <summary>It ended before everything was here: turned off, or failed.</summary>
    public bool HasStopped { get; init; }
}

internal sealed record ModelFile(string Path, string Url, long Size, string Sha256);

internal static class Models
{
    private const string WhisperRoot = "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/";
    private const string SupertonicRoot = "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/";

    private static ModelFile Whisper(string name, long size, string hash) => new("whisper/" + name, WhisperRoot + name, size, hash);
    private static ModelFile Tts(string name, long size, string hash) => new("supertonic/" + name, SupertonicRoot + name, size, hash);

    /// <summary>Whisper: MIT. Supertonic 3 weights: OpenRAIL-M (the licence is downloaded with them).</summary>
    public static readonly IReadOnlyList<ModelFile> All =
    [
        Whisper("ggml-small.bin", 487601967, "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b"),
        Whisper("ggml-tiny.bin", 77691713, "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21"),
        Tts("LICENSE", 15007, "0d944a9110fed9a9602d60e0423a272903e7bd21ab060490774efc77c2275e9f"),
        Tts("onnx/duration_predictor.onnx", 3700147, "c3eb91414d5ff8a7a239b7fe9e34e7e2bf8a8140d8375ffb14718b1c639325db"),
        Tts("onnx/text_encoder.onnx", 36416150, "c7befd5ea8c3119769e8a6c1486c4edc6a3bc8365c67621c881bbb774b9902ff"),
        Tts("onnx/tts.json", 8253, "42078d3aef1cd43ab43021f3c54f47d2d75ceb4e75f627f118890128b06a0d09"),
        Tts("onnx/unicode_indexer.json", 277676, "9bf7346e43883a81f8645c81224f786d43c5b57f3641f6e7671a7d6c493cb24f"),
        Tts("onnx/vector_estimator.onnx", 256534781, "883ac868ea0275ef0e991524dc64f16b3c0376efd7c320af6b53f5b780d7c61c"),
        Tts("onnx/vocoder.onnx", 101424195, "085de76dd8e8d5836d6ca66826601f615939218f90e519f70ee8a36ed2a4c4ba"),
        Tts("voice_styles/F1.json", 292046, "bbdec6ee00231c2c742ad05483df5334cab3b52fda3ba38e6a07059c4563dbc2"),
    ];
}

/// <summary>Downloads missing model files and refuses any file whose SHA-256 is not the pinned one.</summary>
internal sealed class ModelStore(string folder, IReadOnlyList<ModelFile> files, HttpMessageHandler? handler = null, TimeSpan? silence = null)
{
    // A connection that sends nothing for this long is given up on; what was downloaded is kept for the next try.
    private readonly TimeSpan _silence = silence ?? TimeSpan.FromSeconds(30);

    public string PathOf(string relative) => System.IO.Path.Combine(folder, relative);

    public async Task EnsureAsync(IProgress<VoiceDownload>? progress, CancellationToken ct)
    {
        var total = files.Sum(f => f.Size);
        long done = 0;
        var current = "";
        var isUnderWay = false;
        try
        {
            var missing = new List<ModelFile>();
            foreach (var file in files)
            {
                current = file.Path;
                if (await MatchesAsync(PathOf(file.Path), file, ct)) done += file.Size;
                else missing.Add(file);
            }
            if (missing.Count == 0) return;

            isUnderWay = true;
            using var http = handler is null ? new HttpClient() : new HttpClient(handler, disposeHandler: false);
            // Large files take longer than the default 100 s; the caller's token cancels.
            http.Timeout = Timeout.InfiniteTimeSpan;
            foreach (var file in missing)
            {
                current = file.Path;
                await DownloadAsync(http, file, done, total, progress, ct);
                done += file.Size;
            }
            isUnderWay = false;
        }
        catch (Exception e) when (e is HttpRequestException or IOException or UnauthorizedAccessException)
        {
            throw new VoiceException($"Could not download a voice model ({current}). Check the network and disk space, then turn voice on again.", e);
        }
        finally
        {
            if (isUnderWay) progress?.Report(new(current, done, total) { HasStopped = true });
        }
    }

    private async Task DownloadAsync(HttpClient http, ModelFile file, long before, long total,
        IProgress<VoiceDownload>? progress, CancellationToken ct)
    {
        var target = PathOf(file.Path);
        var part = target + ".part";
        Directory.CreateDirectory(System.IO.Path.GetDirectoryName(target)!);

        var have = File.Exists(part) ? new FileInfo(part).Length : 0;
        if (have >= file.Size)
        {
            // Finished, but never given its name, for example because a virus scanner was holding it.
            if (await MatchesAsync(part, file, ct))
            {
                File.Move(part, target, overwrite: true);
                progress?.Report(new(file.Path, before + file.Size, total));
                return;
            }
            have = 0;
        }
        // Cancelled when the network says nothing for too long; re-armed after every piece that arrives.
        using var quiet = CancellationTokenSource.CreateLinkedTokenSource(ct);
        try
        {
            quiet.CancelAfter(_silence);
            using var request = new HttpRequestMessage(HttpMethod.Get, file.Url);
            if (have > 0) request.Headers.Range = new RangeHeaderValue(have, null);
            using var response = await http.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, quiet.Token);
            response.EnsureSuccessStatusCode();
            if (response.StatusCode != HttpStatusCode.PartialContent) have = 0;

            await using var source = await response.Content.ReadAsStreamAsync(quiet.Token);
            await using var sink = new FileStream(part, have > 0 ? FileMode.Append : FileMode.Create);
            var buffer = new byte[1 << 16];
            var written = have;
            var reported = written;
            int read;
            while ((read = await source.ReadAsync(buffer, quiet.Token)) > 0)
            {
                quiet.CancelAfter(_silence);
                await sink.WriteAsync(buffer.AsMemory(0, read), quiet.Token);
                written += read;
                if (written - reported < 1 << 20 && written != file.Size) continue;
                reported = written;
                progress?.Report(new(file.Path, before + written, total));
            }
        }
        catch (OperationCanceledException) when (quiet.IsCancellationRequested && !ct.IsCancellationRequested)
        {
            throw new VoiceException($"The network stopped sending, so the voice model download ({file.Path}) was stopped. What was downloaded is kept; check the network and turn voice on again to continue.");
        }

        if (!await MatchesAsync(part, file, ct))
        {
            File.Delete(part);
            throw new VoiceException($"A voice model file is damaged or not the expected one ({file.Path}). Turn voice on again to download it again.");
        }
        File.Move(part, target, overwrite: true);
    }

    private static async Task<bool> MatchesAsync(string path, ModelFile file, CancellationToken ct)
    {
        var info = new FileInfo(path);
        if (!info.Exists || info.Length != file.Size) return false;
        await using var stream = info.OpenRead();
        var hash = await SHA256.HashDataAsync(stream, ct);
        return Convert.ToHexStringLower(hash) == file.Sha256;
    }
}
