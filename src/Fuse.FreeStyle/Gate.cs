using System.Text.RegularExpressions;
using Fuse.Contracts;

namespace Fuse.FreeStyle;

/// <summary>From free to never; the larger one wins.</summary>
internal enum Ruling { Allow, Ask, Refuse }

/// <param name="Reason">For Ask, the question the user reads; for Refuse, what is told back to Claude and logged.</param>
internal readonly record struct Verdict(Ruling Ruling, string Reason)
{
    public static readonly Verdict Allow = new(Ruling.Allow, "");
}

/// <summary>One control as Windows describes it.</summary>
/// <param name="Kind">Such as "Button"; for a text or picture inside something clickable, what is clickable.</param>
/// <param name="IsPassword">Whether it hides what is typed.</param>
/// <param name="Site">For a web page, the site it is on, such as "https://www.figma.com"; null for the browser around the page.</param>
/// <param name="IsUnderLayer">Something nameless that can be pressed lies over it and takes the click, so its own name may not say what happens.</param>
internal readonly record struct Control(string Kind, string Name, bool IsPassword = false, string? Site = null, bool IsUnderLayer = false);

/// <summary>Where a line acts, read right before it does.</summary>
/// <param name="Places">The controls under the pointer: one, or both ends of a drag.</param>
/// <param name="Focus">The control that has the keyboard, for lines that use it.</param>
/// <param name="Site">In a browser, the one site the work is on; null in other apps.</param>
/// <param name="IsEditor">In an app or on a site known for its design canvas, where a nameless surface is that canvas.</param>
/// <param name="JustTyped">Whether the line before this one typed text, so a Backspace only corrects it.</param>
internal sealed record Surroundings(IReadOnlyList<Control> Places, Control Focus = default, string? Site = null, bool JustTyped = false, bool IsEditor = false);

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

    /// <summary>Apps made for design. Any other is worked in only after the user agreed to it by name.</summary>
    private static readonly HashSet<string> Design = new(StringComparer.OrdinalIgnoreCase)
    {
        "powerpnt", "blender", "figma", "canva", "mspaint", "photoshop", "illustrator", "indesign", "adobe xd", "xd", "affinity", "designer", "photo", "publisher",
        "inkscape", "gimp", "krita", "penpot", "sketchup", "framer", "lunacy", "winword",
    };

    /// <summary>Kinds that hold content rather than do something when pressed.</summary>
    private static readonly HashSet<string> Content = new(StringComparer.OrdinalIgnoreCase)
    { "", "Text", "Document", "Edit", "Image", "Pane", "Window", "Group", "Table", "Header", "Custom", "List", "Tree", "ToolBar", "ScrollBar", "Thumb", "Slider", "Spinner" };

    /// <summary>
    /// What may be pressed in a browser. A list of what is known to stay in the page, because browsers have more shortcuts of their own
    /// than anyone could name. Nothing here leaves the page, opens a tab or a tool, or saves something in any of them when the page does
    /// not take it; at worst it opens the find bar, and what comes after is then refused because the keyboard is no longer in the page.
    /// </summary>
    private static readonly HashSet<string> PageChords =
    [
        "ctrl+a", "ctrl+b", "ctrl+c", "ctrl+g", "ctrl+i", "ctrl+v", "ctrl+x", "ctrl+y", "ctrl+z", "ctrl+0", "ctrl+=", "ctrl+-", "ctrl+/", "ctrl+\\", "ctrl+'", "ctrl+[", "ctrl+]", "ctrl+enter",
        "ctrl+backspace", "ctrl+left", "ctrl+right", "ctrl+up", "ctrl+down", "ctrl+home", "ctrl+end", "ctrl+shift+g", "ctrl+shift+v", "ctrl+shift+z",
        "ctrl+shift+[", "ctrl+shift+]", "ctrl+shift+left", "ctrl+shift+right", "ctrl+alt+g",
    ];

    /// <summary>Refuse is final; Ask means the user agrees to this program first, once per job.</summary>
    public static Ruling WorkIn(string process, DesignApp app) =>
        Barred.Contains(process) ? Ruling.Refuse : app != DesignApp.Unknown || Design.Contains(process) ? Ruling.Allow : Ruling.Ask;

    /// <summary>The web app a site is, by its address. A page's title can say anything.</summary>
    public static DesignApp AppOn(string site)
    {
        var host = new Uri(site).Host;
        return Is("figma.com") ? DesignApp.FigmaWeb : Is("canva.com") ? DesignApp.Canva : DesignApp.Unknown;
        bool Is(string name) => host.Equals(name, StringComparison.OrdinalIgnoreCase) || host.EndsWith("." + name, StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>How many steps it takes back in the app, by the shortcut or by a button or menu that says so.</summary>
    public static int Undoes(Act act, Surroundings at) => act switch
    {
        Act.Press press when press.Keys[^1] is "enter" or "space" => Says(at.Focus) ? 1 : 0,
        Act.Press press => press.Keys[^1] == "z" && press.Keys.Contains("ctrl") && !press.Keys.Contains("shift") || press.Keys is ["alt", "backspace"] ? 1 : 0,
        // Each space presses the button once more.
        Act.Type type => Says(at.Focus) ? type.Text.Count(c => c == ' ') : 0,
        Act.Click click => Says(at.Places[0]) ? click.Count : 0,
        Act.Drag => at.Places.Any(Says) ? 1 : 0,
        _ => 0,
    };

    private static bool Says(Control on) => !Content.Contains(on.Kind) && Undo().IsMatch(on.Name.Normalize().ToLowerInvariant());

    public static Verdict Judge(Act act, Surroundings at)
    {
        var usesKeys = act is Act.Type or Act.Press or Act.Paste;
        if (at.Site is { } site && (at.Places.Any(p => !IsSame(p.Site, site)) || usesKeys && !IsSame(at.Focus.Site, site)))
            return new(Ruling.Refuse, "That belongs to the browser or to another site. Stay in the page.");
        // However the text would get in: typed, pasted, or one key at a time.
        if (usesKeys && act is not Act.Press { Keys: ["tab"] or ["shift", "tab"] })
        {
            if (at.Focus.IsPassword) return new(Ruling.Refuse, "This is a password field. The user types passwords themselves.");
            // In an open menu a letter runs the command it stands for, whatever the highlighted one is called.
            if (at.Focus.Kind is "MenuItem" or "Menu" or "MenuBar" && (act is Act.Type || act is Act.Press { Keys: [{ Length: 1 }] or ["shift", { Length: 1 }] }))
                return new(Ruling.Refuse, "A letter in an open menu runs a command unseen. Click the command instead.");
            if (CardField().IsMatch(at.Focus.Name.Normalize().ToLowerInvariant())) return new(Ruling.Refuse, "This looks like payment details. Fuse never enters those.");
        }
        return act switch
        {
            // The right button only opens a menu.
            Act.Click click => click.Button == MouseButton.Right ? Verdict.Allow : Press(at.Places[0], at.IsEditor),
            // Pressing and letting go on a button presses it, however the line calls it.
            Act.Drag => at.Places.Select(p => Press(p, at.IsEditor)).MaxBy(v => v.Ruling),
            Act.Type type => Typing(type.Text, at),
            Act.Press press => Chord(press.Keys, at),
            _ => Verdict.Allow,
        };
    }

    /// <summary>Browsers leave "www." out of the address they show.</summary>
    private static bool IsSame(string? one, string other) => one is not null && one.Replace("://www.", "://") == other.Replace("://www.", "://");

    private static Verdict Press(Control on, bool isEditor)
    {
        var named = PressNamed(on);
        return !isEditor && (on.IsUnderLayer || on.Kind == Controls.Surface) && named.Ruling == Ruling.Allow ? new(Ruling.Ask, "Press something that doesn't say what it does?") : named;
    }

    private static Verdict PressNamed(Control on)
    {
        if (on.Kind == Controls.Surface) return Verdict.Allow;
        if (Content.Contains(on.Kind)) return Verdict.Allow;
        var name = on.Name.Normalize().ToLowerInvariant();
        var shown = Shown(on.Name);
        if (Money().IsMatch(name)) return new(Ruling.Refuse, $"\"{shown}\" looks like paying. Fuse never pays; leave it to the user.");
        if (Account().IsMatch(name)) return new(Ruling.Refuse, $"\"{shown}\" signs in or out. The user does that themselves.");
        if (name.Trim().Length == 0) return on.Kind is "Button" or "Hyperlink" or "MenuItem" or "SplitButton" ? new(Ruling.Ask, "Press a button that doesn't say what it does?") : Verdict.Allow;
        return Sends().IsMatch(name) || Deletes().IsMatch(name) ? new(Ruling.Ask, $"Press \"{shown}\"?") : Verdict.Allow;
    }

    /// <param name="text">Without line breaks and tabs: those are pressed, and judged, on their own.</param>
    private static Verdict Typing(string text, Surroundings at)
    {
        if (HasCardNumber(text)) return new(Ruling.Refuse, "This looks like payment details. Fuse never enters those.");
        // A space presses the button that has the keyboard.
        return text.Contains(' ') ? Press(at.Focus, at.IsEditor) : Verdict.Allow;
    }

    private static Verdict Enter(Control on, bool isEditor) => Content.Contains(on.Kind) && Message().IsMatch(on.Name.Normalize().ToLowerInvariant())
        ? new(Ruling.Ask, $"Send what is written in \"{Shown(on.Name)}\"?") : Press(on, isEditor);

    private static Verdict Chord(IReadOnlyList<string> keys, Surroundings at)
    {
        var chord = string.Join('+', keys);
        if (keys.Contains("win")) return new(Ruling.Refuse, "Windows shortcuts leave the design. Stay in this window.");
        if (chord is "alt+f4" or "ctrl+w" or "ctrl+f4" or "ctrl+q" or "ctrl+shift+w" or "ctrl+shift+q" or "alt+tab" or "alt+shift+tab" or "alt+esc" or "ctrl+esc" or "ctrl+shift+esc" or "alt+space")
            return new(Ruling.Refuse, $"{chord} closes or leaves this window.");
        var key = keys[^1];
        // They open menus and the letters over a ribbon, where the next key runs a command unseen.
        if (key == "f10" || keys[0] == "alt" && key.Length == 1) return new(Ruling.Refuse, $"{chord} opens a menu by letter. Click the menu instead.");
        if (at.Site is not null && (key is ['f', >= '0' and <= '9', ..] || (keys.Contains("ctrl") || keys.Contains("alt")) && !PageChords.Contains(chord)))
            return new(Ruling.Refuse, $"{chord} may belong to the browser. Use the page's own buttons.");
        return key switch
        {
            "enter" when keys.Count > 1 && !keys.Contains("shift") => new(Ruling.Ask, "Send this?"),
            "enter" => Enter(at.Focus, at.IsEditor),
            "space" => Press(at.Focus, at.IsEditor),
            "backspace" when at.JustTyped => Verdict.Allow,
            "delete" or "backspace" => new(Ruling.Ask, "Delete what is selected?"),
            "x" when chord == "ctrl+x" => new(Ruling.Ask, "Cut what is selected?"),
            _ => Verdict.Allow,
        };
    }

    private static string Shown(string name) => name.Length <= 80 ? name : name[..80] + "…";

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
    [GeneratedRegex(@"\b(undo|step back(ward)?|revert|hoàn tác)\b")]
    private static partial Regex Undo();
    [GeneratedRegex(@"\b(message|comment|reply|chat|post|tweet|email|mail|compose|tin nhắn|bình luận|trả lời)\b")]
    private static partial Regex Message();
    [GeneratedRegex(@"\b(card number|cardnumber|cvv|cvc|security code|expiry|expiration|iban|số thẻ)\b")]
    private static partial Regex CardField();
    [GeneratedRegex(@"\d(?:[ -]?\d){12,18}")]
    private static partial Regex Digits();
}
