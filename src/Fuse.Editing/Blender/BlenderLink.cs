using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace Fuse.Editing.Blender;

/// <summary>Where one running Blender listens. The add-on writes this file when it starts.</summary>
internal sealed record BlenderLink(int Port, string Token, int Pid) : IBridge
{
    public string Id => $"blender {Pid}";

    private const int MaxReply = 1024 * 1024;
    /// <summary>
    /// The add-on gives up after 20 seconds on a request Blender has not started, and says so. Anything later has started and
    /// will change the scene, so wait for it. A Blender that dies closes the connection, which ends the wait at once.
    /// </summary>
    private static readonly TimeSpan Timeout = TimeSpan.FromMinutes(2);
    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web);

    public const string ProcessName = "blender";

    public static string DefaultFolder => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fuse", "blender");

    /// <summary>A crashed Blender leaves its file behind, so only count files of a process that is still Blender.</summary>
    public static IReadOnlyList<BlenderLink> Running(string folder, string processName = ProcessName)
    {
        if (!Directory.Exists(folder)) return [];
        var blenders = Process.GetProcessesByName(processName);
        var ids = blenders.Select(p => p.Id).ToHashSet();
        foreach (var p in blenders) p.Dispose();
        return [.. Directory.EnumerateFiles(folder, "*.json").Select(Read).OfType<BlenderLink>().Where(l => ids.Contains(l.Pid))];
    }

    private static BlenderLink? Read(string file)
    {
        try { return JsonSerializer.Deserialize<BlenderLink>(File.ReadAllText(file), Json); }
        catch (Exception e) when (e is IOException or JsonException) { return null; } // Blender is just writing or removing it
    }

    public async Task<JsonObject> SendAsync(string command, JsonObject? values, CancellationToken ct, CancellationToken giveUp)
    {
        // Hanging up also withdraws a request that Blender has not started. Whether it has is not known here, so only giveUp counts.
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(giveUp);
        limit.CancelAfter(Timeout);
        try
        {
            using var client = new TcpClient();
            await client.ConnectAsync(IPAddress.Loopback, Port, limit.Token).ConfigureAwait(false);
            var stream = client.GetStream();
            // The add-on reads the token before it parses anything, so it has to come first.
            var request = new JsonObject { ["token"] = Token, ["command"] = command };
            foreach (var (name, value) in values ?? []) request[name] = value?.DeepClone();
            await stream.WriteAsync(Encoding.UTF8.GetBytes(request.ToJsonString() + "\n"), limit.Token).ConfigureAwait(false);
            var reply = new MemoryStream();
            var buffer = new byte[16384];
            for (int read; (read = await stream.ReadAsync(buffer, limit.Token).ConfigureAwait(false)) > 0;)
            {
                reply.Write(buffer, 0, read);
                if (reply.Length > MaxReply) throw new IOException("The reply is too long.");
            }
            return JsonNode.Parse(reply.ToArray()) as JsonObject ?? throw new IOException("The reply is not an object.");
        }
        catch (OperationCanceledException e) when (!giveUp.IsCancellationRequested) { throw new IOException("Blender did not answer in time.", e); }
        catch (Exception e) when (e is SocketException or JsonException) { throw new IOException(e.Message, e); }
    }
}
