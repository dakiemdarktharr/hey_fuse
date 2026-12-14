using System.Runtime.InteropServices;

namespace Fuse.Editing;

internal static class InstalledFonts
{
    /// <summary>PowerPoint silently substitutes a missing font, so the caller must ask first.</summary>
    public static bool Has(string family)
    {
        if (family.Length is 0 or > 31) return false;
        var found = false;
        var query = new LogFont { CharSet = 1, FaceName = family };
        var screen = GetDC(0);
        try { _ = EnumFontFamiliesEx(screen, ref query, (_, _, _, _) => { found = true; return 0; }, 0, 0); }
        finally { _ = ReleaseDC(0, screen); }
        return found;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
    private struct LogFont
    {
        public int Height, Width, Escapement, Orientation, Weight;
        public byte Italic, Underline, StrikeOut, CharSet, OutPrecision, ClipPrecision, Quality, PitchAndFamily;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string FaceName;
    }

    private delegate int Found(nint font, nint metrics, uint type, nint data);
    [DllImport("gdi32.dll", CharSet = CharSet.Unicode, EntryPoint = "EnumFontFamiliesExW")]
    private static extern int EnumFontFamiliesEx(nint dc, ref LogFont query, Found found, nint data, uint flags);
    [DllImport("user32.dll")] private static extern nint GetDC(nint window);
    [DllImport("user32.dll")] private static extern int ReleaseDC(nint window, nint dc);
}
