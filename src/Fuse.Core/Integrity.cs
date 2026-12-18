using System.Runtime.InteropServices;

namespace Fuse.Core;

/// <summary>Tells when Windows keeps a window's input from Fuse because its app has more rights, such as one run as administrator.</summary>
internal static class Integrity
{
    private const int AccessDenied = 5, TokenIntegrityLevel = 25;
    private const uint QueryLimitedInformation = 0x1000, TokenQuery = 8;
    private static readonly int? Ours = Level(Environment.ProcessId, out _);

    public static bool FrontWindowIsAboveUs()
    {
        var front = Native.GetForegroundWindow();
        if (front == 0) return false;
        Native.GetWindowThreadProcessId(front, out var process);
        return process != 0 && IsAboveUs(process);
    }

    /// <summary>A process that refuses to be looked at has more rights too. One that is gone, or can't be judged, does not count.</summary>
    internal static bool IsAboveUs(int process) =>
        Level(process, out var error) is { } level ? Ours is { } ours && level > ours : error == AccessDenied;

    /// <summary>The process's integrity level (medium is 0x2000, administrator 0x3000), or null with the Windows error.</summary>
    internal static int? Level(int process, out int error)
    {
        nint handle = 0, token = 0, info = 0;
        try
        {
            handle = Native.OpenProcess(QueryLimitedInformation, false, process);
            if (handle == 0 || !Native.OpenProcessToken(handle, TokenQuery, out token)) return Failed(out error);
            Native.GetTokenInformation(token, TokenIntegrityLevel, 0, 0, out var size);
            if (size == 0) return Failed(out error);
            info = Marshal.AllocHGlobal(size);
            if (!Native.GetTokenInformation(token, TokenIntegrityLevel, info, size, out _)) return Failed(out error);
            var sid = Marshal.ReadIntPtr(info);
            error = 0;
            return Marshal.ReadInt32(Native.GetSidSubAuthority(sid, (uint)Marshal.ReadByte(Native.GetSidSubAuthorityCount(sid)) - 1));
        }
        finally
        {
            if (info != 0) Marshal.FreeHGlobal(info);
            if (token != 0) Native.CloseHandle(token);
            if (handle != 0) Native.CloseHandle(handle);
        }

        static int? Failed(out int error)
        {
            error = Marshal.GetLastPInvokeError();
            return null;
        }
    }
}
