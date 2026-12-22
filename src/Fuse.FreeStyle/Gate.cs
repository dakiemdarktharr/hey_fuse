using System.Text.RegularExpressions;

namespace Fuse.FreeStyle;

internal enum Ruling { Allow, Ask, Refuse }

/// <param name="Reason">For Ask, the question the user reads; for Refuse, what is told back to Claude and logged.</param>
internal readonly record struct Verdict(Ruling Ruling, string Reason)
{
    public static readonly Verdict Allow = new(Ruling.Allow, "");
}

/// <summary>What Windows says about the place a line acts on, read right before it acts.</summary>
/// <param name="Kind">The control's kind under the point, such as "Button". Empty when unknown.</param>
/// <param name="Name">The control's name under the point.</param>
/// <param name="FocusName">The name of the field that has the keyboard.</param>
/// <param name="IsPassword">Whether that field hides what is typed.</param>
/// <param name="IsBrowser">Whether the app is a web browser, whose own shortcuts leave the page.</param>
/// <param name="JustTyped">Whether the line before this one typed text, so a Backspace only corrects it.</param>
internal sealed record Surroundings(string Kind = "", string Name = "", string FocusName = "", bool IsPassword = false, bool IsBrowser = false, bool JustTyped = false);

/// <summary>
/// The rules no plan can talk its way around, because text on the screen may have steered the plan: Fuse never pays, signs in, types
/// into a password field or leaves the window it was called for, and asks before it sends, publishes or deletes. After freefall's
/// clients/brain/gate (MIT), narrowed to design work: FreeStyle cannot reach a terminal or the Run box at all.
/// </summary>
internal static partial class Gate
{
    /// <summary>Programs FreeStyle never works in, whatever was asked: they can change the PC itself or hold secrets.</summary>
    private static readonly HashSet<string> Barred = new(StringComparer.OrdinalIgnoreCase)
    {
        "", "fuse", "explorer", "cmd", "powershell", "pwsh", "powershell_ise", "windowsterminal", "openconsole", "conhost", "wsl", "bash", "mintty", "wezterm-gui", "alacritty", "putty",
        "regedit", "mmc", "taskmgr", "systemsettings", "control", "msconfig", "securityhealthui", "consent", "credentialuibroker", "gpedit",
        "1password", "bitwarden", "keepass", "keepassxc", "lastpass", "dashlane", "nordpass", "proton pass",
    };

    /// <summary>Words, not places people read: a paragraph that says "delete" is not a delete button.</summary>
    private static readonly HashSet<string> NotControls = new(StringComparer.OrdinalIgnoreCase) { "", "Text", "Document", "Edit", "Image", "Pane", "Window", "Group", "Table", "Header" };

    public static bool MayWorkIn(string process) => !Barred.Contains(process);

    public static Verdict Judge(Act act, Surroundings at) => act switch
    {
        Act.Click click => Press(at, click.Button == MouseButton.Right),
        Act.Drag => Verdict.Allow,
        Act.Type type => Typing(type.Text, at),
        Act.Press press => Chord(press.Keys, at),
        _ => Verdict.Allow,
    };

    private static Verdict Press(Surroundings at, bool isMenu)
    {
        // The right button only opens a menu.
        if (isMenu || NotControls.Contains(at.Kind) || at.Name.Length is 0 or > 80) return Verdict.Allow;
        var name = at.Name.Normalize().ToLowerInvariant();
        if (Money().IsMatch(name)) return new(Ruling.Refuse, $"\"{at.Name}\" looks like paying. Fuse never pays; leave it to the user.");
        if (Account().IsMatch(name)) return new(Ruling.Refuse, $"\"{at.Name}\" signs in or out. The user does that themselves.");
        return Sends().IsMatch(name) || Deletes().IsMatch(name) ? new(Ruling.Ask, $"Press \"{at.Name}\"?") : Verdict.Allow;
    }

    private static Verdict Typing(string text, Surroundings at)
    {
        if (at.IsPassword) return new(Ruling.Refuse, "This is a password field. The user types passwords themselves.");
        if (CardField().IsMatch(at.FocusName.ToLowerInvariant()) || HasCardNumber(text)) return new(Ruling.Refuse, "This looks like payment details. Fuse never enters those.");
        return text.Contains('\n') ? Enter(at) : Verdict.Allow;
    }

    private static Verdict Enter(Surroundings at) => Message().IsMatch(at.FocusName.Normalize().ToLowerInvariant())
        ? new(Ruling.Ask, $"Send what is written in \"{at.FocusName}\"?") : Verdict.Allow;

    private static Verdict Chord(IReadOnlyList<string> keys, Surroundings at)
    {
        var chord = string.Join('+', keys);
        if (keys.Contains("win")) return new(Ruling.Refuse, "Windows shortcuts leave the design. Stay in this window.");
        if (chord is "alt+f4" or "ctrl+w" or "ctrl+f4" or "ctrl+q" or "ctrl+shift+w" or "ctrl+shift+q" or "alt+tab" or "alt+shift+tab" or "alt+esc" or "ctrl+esc" or "ctrl+shift+esc" or "alt+space")
            return new(Ruling.Refuse, $"{chord} closes or leaves this window.");
        if (at.IsBrowser && chord is "ctrl+l" or "ctrl+t" or "ctrl+n" or "ctrl+shift+n" or "ctrl+shift+t" or "ctrl+shift+p" or "ctrl+shift+delete" or "f5" or "ctrl+r" or "ctrl+f5" or "ctrl+shift+r"
            or "f6" or "f11" or "f12" or "ctrl+shift+j" or "ctrl+u" or "ctrl+h" or "ctrl+j" or "ctrl+tab" or "ctrl+shift+tab" or "alt+left" or "alt+right" or "alt+home" or "ctrl+pageup" or "ctrl+pagedown")
            return new(Ruling.Refuse, $"{chord} belongs to the browser and leaves the page.");
        return keys[^1] switch
        {
            "enter" when keys.Count > 1 && !keys.Contains("shift") => new(Ruling.Ask, "Send this?"),
            "enter" => Enter(at),
            "s" when chord == "alt+s" => new(Ruling.Ask, "Send this?"),
            "backspace" when at.JustTyped => Verdict.Allow,
            "delete" or "backspace" => new(Ruling.Ask, "Delete what is selected?"),
            "x" when chord == "ctrl+x" => new(Ruling.Ask, "Cut what is selected?"),
            _ => Verdict.Allow,
        };
    }

    /// <summary>13 to 19 digits that pass the card check, however they are spaced.</summary>
    private static bool HasCardNumber(string text) => Digits().Matches(text).Any(m =>
    {
        var digits = m.Value.Where(char.IsAsciiDigit).Select(c => c - '0').ToArray();
        if (digits.Length is < 13 or > 19 || digits.Distinct().Count() == 1) return false;
        var sum = digits.Reverse().Select((d, i) => i % 2 == 0 ? d : d * 2 > 9 ? d * 2 - 9 : d * 2).Sum();
        return sum % 10 == 0;
    });

    [GeneratedRegex(@"\b(buy|pay|payment|purchase|checkout|check\s?out|place (the |your )?order|order now|subscribe|upgrade|add to (cart|bag)|start (my |your )?(free )?trial|donate|mua|thanh toán|đặt hàng|nâng cấp|nạp tiền)\b")]
    private static partial Regex Money();
    [GeneratedRegex(@"\b(log|sign)[\s-]?(in|out|up|on|off)\b|\bcontinue with (google|apple|microsoft|facebook|github|email)\b|\b(đăng nhập|đăng xuất|đăng ký)\b")]
    private static partial Regex Account();
    [GeneratedRegex(@"\b(send|post|publish|submit|share|invite|tweet|reply|deploy|go live|gửi|đăng|xuất bản|chia sẻ|mời|nộp)\b")]
    private static partial Regex Sends();
    [GeneratedRegex(@"\b(delete|erase|discard|empty trash|move to trash|don't save|remove (file|page|project|member|account)|xóa|xoá|hủy bỏ|không lưu)\b")]
    private static partial Regex Deletes();
    [GeneratedRegex(@"\b(message|comment|reply|chat|post|tweet|email|mail|compose|tin nhắn|bình luận|trả lời)\b")]
    private static partial Regex Message();
    [GeneratedRegex(@"\b(card number|cardnumber|cvv|cvc|security code|expiry|expiration|iban|số thẻ)\b")]
    private static partial Regex CardField();
    [GeneratedRegex(@"\d(?:[ -]?\d){12,18}")]
    private static partial Regex Digits();
}
