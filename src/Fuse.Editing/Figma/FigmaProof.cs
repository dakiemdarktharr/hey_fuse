using System.Security.Cryptography;
using System.Text;

namespace Fuse.Editing.Figma;

/// <summary>
/// How Fuse and the plugin show each other that they know the connection code without ever sending it.
/// The same steps are in plugins/figma/ui.html; change both together.
/// </summary>
/// <remarks>
/// Both sides pick a random nonce, then prove the code with an HMAC over both nonces. Every proof and key has its own label,
/// so nothing one side sends is an answer the other side accepts. Later messages carry an HMAC over a number that only goes up.
/// A recorded exchange lets somebody test guesses, so a code has 60 random bits and each guess costs 600,000 rounds of PBKDF2.
/// </remarks>
internal sealed class FigmaProof(byte[] secret)
{
    public const int CodeLength = 12;
    private const int Rounds = 600_000;

    public static FigmaProof FromCode(string code) =>
        new(Rfc2898DeriveBytes.Pbkdf2(Encoding.UTF8.GetBytes(code), "fuse figma v1"u8, Rounds, HashAlgorithmName.SHA256, 32));

    public static string Nonce() => RandomNumberGenerator.GetHexString(64, lowercase: true);
    public static bool IsNonce(string? text) => text is { Length: 64 } && text.All(char.IsAsciiHexDigitLower);

    public string OfFuse(string pluginNonce, string fuseNonce) => Hex(Make("fuse proof", pluginNonce, fuseNonce));
    public string OfPlugin(string pluginNonce, string fuseNonce, string window) => Hex(Make("plugin proof", pluginNonce, fuseNonce, window));
    public byte[] FuseKey(string pluginNonce, string fuseNonce) => Make("fuse key", pluginNonce, fuseNonce);
    public byte[] PluginKey(string pluginNonce, string fuseNonce) => Make("plugin key", pluginNonce, fuseNonce);

    private byte[] Make(params string[] parts) => HMACSHA256.HashData(secret, Encoding.UTF8.GetBytes(string.Join('\n', parts)));

    public static string Seal(byte[] key, string kind, long number, ReadOnlySpan<byte> body)
    {
        using var mac = IncrementalHash.CreateHMAC(HashAlgorithmName.SHA256, key);
        mac.AppendData(Encoding.UTF8.GetBytes($"{kind}\n{number}\n"));
        mac.AppendData(body);
        return Hex(mac.GetHashAndReset());
    }

    public static bool Same(string expected, string given) => CryptographicOperations.FixedTimeEquals(Encoding.UTF8.GetBytes(expected), Encoding.UTF8.GetBytes(given));
    private static string Hex(byte[] bytes) => Convert.ToHexStringLower(bytes);
}
