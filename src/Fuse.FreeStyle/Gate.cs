using System.Text;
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
/// <param name="JustTyped">Whether what a Backspace takes back was typed by FreeStyle just now, into this same control, so it only corrects.</param>
/// <param name="TypedBefore">What FreeStyle typed before, from <see cref="Typed.Before"/>: a number can be typed in parts.</param>
/// <param name="HasOwnCopy">Whether what is on the clipboard was put there by FreeStyle's own copying or cutting in this job.</param>
/// <param name="IsDesignApp">Whether the program is one made for design, whose own shortcuts are known.</param>
/// <param name="Pasted">All that the line pastes, in one line: the text on the clipboard as often as <see cref="Gate.Pastes"/> says.</param>
/// <param name="PastedSomewhere">What menus and buttons pasted before, from <see cref="Typed.Loose"/>. It may be in any control.</param>
/// <param name="HereWithPastes">What is in the control if all of that went into it, each where it came, from <see cref="Typed.IfPastedHere"/>.</param>
/// <param name="XDeletes">Blender deletes with X alone, except while it moves, turns, resizes or extrudes something; then X is the axis.</param>
internal sealed record Surroundings(IReadOnlyList<Control> Places, Control Focus = default, string? Site = null, bool JustTyped = false, bool IsEditor = false,
    string TypedBefore = "", bool HasOwnCopy = false, bool IsDesignApp = false, string Pasted = "", string PastedSomewhere = "", string HereWithPastes = "", bool XDeletes = false);

/// <summary>
/// The rules no plan can talk its way around, because text on the screen may have steered the plan: Fuse never pays, signs in, types
/// into a password field or leaves the window it was called for, and asks before it sends, publishes or deletes. After freefall's
/// clients/brain/gate (MIT), narrowed to design work: FreeStyle cannot reach a terminal or the Run box at all.
/// </summary>
internal static partial class Gate
{
    /// <summary>The program that draws the window around Store apps.</summary>
    public const string FrameHost = "applicationframehost";

    /// <summary>Programs FreeStyle never works in, whatever was asked: they can change the PC itself or hold secrets.</summary>
    private static readonly HashSet<string> Barred = new(StringComparer.OrdinalIgnoreCase)
    {
        "", "fuse", "explorer", "cmd", "powershell", "pwsh", "powershell_ise", "windowsterminal", "openconsole", "conhost", "wsl", "bash", "mintty", "wezterm-gui", "alacritty", "putty",
        "regedit", "mmc", "taskmgr", "systemsettings", "control", "msconfig", "securityhealthui", "consent", "credentialuibroker", "gpedit",
        "1password", "bitwarden", "keepass", "keepassxc", "lastpass", "dashlane", "nordpass", "proton pass",
        // The frame around every Store app, Windows Settings too. It counts as the app in it, and is only met here when that is not known.
        FrameHost,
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

    /// <summary>
    /// What may be pressed in an app made for design, besides what may be in a page. A list here too, because other shortcuts open macro
    /// editors and script consoles, or leave the design: other files, printing, settings. Function keys are never among them. Left out on
    /// purpose, although design apps have them: ctrl+shift+c, i and j and ctrl+alt+i, which open the developer tools of apps made as pages,
    /// and ctrl+pageup and pagedown, which in Blender lead to the workspace with its console.
    /// </summary>
    private static readonly HashSet<string> DesignChords =
    [
        "ctrl+d", "ctrl+e", "ctrl+f", "ctrl+j", "ctrl+l", "ctrl+m", "ctrl+r", "ctrl+s", "ctrl+t", "ctrl+u", "ctrl+1", "ctrl+2", "ctrl+3", "ctrl+4",
        "ctrl+5", "ctrl+6", "ctrl+7", "ctrl+8", "ctrl+9", "ctrl+;", "ctrl+space", "ctrl+delete", "ctrl+insert", "ctrl+shift+a", "ctrl+shift+b", "ctrl+shift+d", "ctrl+shift+e", "ctrl+shift+l",
        "ctrl+shift+n", "ctrl+shift+r", "ctrl+shift+t", "ctrl+shift+u", "ctrl+shift+,", "ctrl+shift+.", "ctrl+shift+=", "ctrl+shift+-", "ctrl+shift+;", "ctrl+shift+up", "ctrl+shift+down", "ctrl+shift+home", "ctrl+shift+end", "ctrl+alt+0",
        "ctrl+alt+z", "ctrl+alt+shift+e", "alt+backspace", "alt+delete", "alt+left", "alt+right", "alt+up", "alt+down", "alt+shift+left", "alt+shift+right", "alt+shift+up", "alt+shift+down", "alt+shift+=", "alt+shift+-",
    ];

    private const string PaymentDetails = "This looks like payment details. Fuse never enters those.";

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
    public static int Undoes(Act act, Surroundings at) =>
        act is Act.Press { Keys: ["alt", "backspace"] } || act is Act.Press { Keys: [.., "z"] } press && press.Keys.Contains("ctrl") && !press.Keys.Contains("shift") ? 1 : Presses(act, at, Undo());

    /// <summary>Whether it copies or cuts, by the shortcut or by a button or menu that says so.</summary>
    public static bool Copies(Act act, Surroundings at) => act is Act.Press { Keys: ["ctrl", "c" or "x" or "insert"] or ["shift", "delete"] } || Presses(act, at, CopyWord()) > 0;

    /// <summary>How often it puts in what is on the clipboard, by the shortcut or by a button or menu that says so. The line "paste" does
    /// not: that is Fuse's own design.</summary>
    public static int Pastes(Act act, Surroundings at) =>
        act is Act.Press press && (press.Keys[^1] == "v" && press.Keys.Contains("ctrl") || press.Keys[^1] == "insert" && press.Keys.Contains("shift")) ? 1 : Presses(act, at, PasteWord());

    /// <summary>Whether Enter and Space press it rather than get into it.</summary>
    public static bool IsPressed(Control on) => on.Kind is not null && !Content.Contains(on.Kind) && !Typed.IsField(on) && on.Kind != Controls.Surface;

    /// <summary>How often it presses a button or menu whose name holds one of the words.</summary>
    private static int Presses(Act act, Surroundings at, Regex words)
    {
        return act switch
        {
            Act.Press { Keys: [.., "enter" or "space"] } => IsNamed(at.Focus) ? 1 : 0,
            // Each space presses the button once more.
            Act.Type type => IsNamed(at.Focus) ? type.Text.Count(c => c == ' ') : 0,
            Act.Click click => IsNamed(at.Places[0]) ? click.Count : 0,
            Act.Drag => at.Places.Any(IsNamed) ? 1 : 0,
            _ => 0,
        };
        bool IsNamed(Control on) => !Content.Contains(on.Kind) && words.IsMatch(Plain(on.Name));
    }

    /// <summary>How many Backspaces surely take back only this text. When in doubt fewer, and then the user is asked.</summary>
    public static int TakenBackBy(string text) => TakenBackOneByOne().Count(text);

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
            if (CardField().IsMatch(Plain(at.Focus.Name))) return new(Ruling.Refuse, PaymentDetails);
        }
        if (!at.HasOwnCopy && Pastes(act, at) > 0)
            return new(Ruling.Refuse, "The clipboard holds what the user copied, not you. Copy it yourself first, duplicate it in the app, or type it.");
        var enters = Entered(act, at);
        if (CompletesCardNumber(enters, at)) return new(Ruling.Refuse, PaymentDetails);
        var verdict = act switch
        {
            // The right button only opens a menu.
            Act.Click click => click.Button == MouseButton.Right ? Verdict.Allow : Press(at.Places[0], at.IsEditor),
            // Pressing and letting go on a button presses it, however the line calls it.
            Act.Drag => at.Places.Select(p => Press(p, at.IsEditor)).MaxBy(v => v.Ruling),
            // A space presses the button that has the keyboard.
            Act.Type type => type.Text.Contains(' ') ? Press(at.Focus, at.IsEditor) : Verdict.Allow,
            Act.Press press => Chord(press.Keys, at),
            _ => Verdict.Allow,
        };
        return verdict.Ruling == Ruling.Allow && MayBeCardNumber(enters, act, at) ? new(Ruling.Ask, "Put a long number in here?") : verdict;
    }

    /// <summary>What gets into the control that has the keyboard. Typed text has no line breaks and tabs: those are pressed, and judged, on
    /// their own.</summary>
    private static string Entered(Act act, Surroundings at) => Pastes(act, at) > 0 ? at.Pasted : act switch
    {
        Act.Type type => type.Text,
        Act.Press { Keys: [{ Length: 1 } key] } => key,
        _ => "",
    };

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
        var name = Plain(on.Name);
        var shown = Shown(on.Name);
        if (Money().IsMatch(name)) return new(Ruling.Refuse, $"\"{shown}\" looks like paying. Fuse never pays; leave it to the user.");
        if (Account().IsMatch(name)) return new(Ruling.Refuse, $"\"{shown}\" signs in or out. The user does that themselves.");
        if (name.Trim().Length == 0) return on.Kind is "Button" or "Hyperlink" or "MenuItem" or "SplitButton" ? new(Ruling.Ask, "Press a button that doesn't say what it does?") : Verdict.Allow;
        return Sends().IsMatch(name) || Deletes().IsMatch(name) ? new(Ruling.Ask, $"Press \"{shown}\"?") : Verdict.Allow;
    }

    private static Verdict Enter(Control on, bool isEditor) => Content.Contains(on.Kind) && Message().IsMatch(Plain(on.Name))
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
        var isKnown = PageChords.Contains(chord) || at.Site is null && at.IsDesignApp && DesignChords.Contains(chord);
        if (key is ['f', >= '0' and <= '9', ..] || (keys.Contains("ctrl") || keys.Contains("alt")) && !isKnown)
            return new(Ruling.Refuse, at.Site is not null ? $"{chord} may belong to the browser. Use the page's own buttons." : $"{chord} may open something outside the design. Use the app's own buttons.");
        return key switch
        {
            "enter" when keys.Count > 1 && !keys.Contains("shift") => new(Ruling.Ask, "Send this?"),
            "enter" => Enter(at.Focus, at.IsEditor),
            "space" => Press(at.Focus, at.IsEditor),
            // With Ctrl it takes a whole word, which may have begun before.
            "backspace" when keys.Count == 1 && at.JustTyped => Verdict.Allow,
            "delete" or "backspace" => new(Ruling.Ask, "Delete what is selected?"),
            "x" when keys.Count == 1 && at.XDeletes => new(Ruling.Ask, "Delete what is selected?"),
            "x" when chord == "ctrl+x" => new(Ruling.Ask, "Cut what is selected?"),
            _ => Verdict.Allow,
        };
    }

    /// <summary>For looking up words. Half an emoji, which an app leaves when it cuts a name, cannot be normalized and becomes a mark.</summary>
    private static string Plain(string name) => Encoding.UTF8.GetString(Encoding.UTF8.GetBytes(name)).Normalize().ToLowerInvariant();

    private static string Shown(string name) => name.Length <= 80 ? name : name[..80] + "…";

    /// <summary>Whether the text is a card number, or makes one of what was typed before it.</summary>
    private static bool CompletesCardNumber(string text, Surroundings at)
    {
        var (before, somewhere) = (at.TypedBefore, at.PastedSomewhere);
        // What was pasted somewhere is never only read as part of it: when it is not, it must not hide the number.
        var here = before.Split('\t', '\n')[^1];
        string[] readings = [before + text, before + somewhere + text, somewhere + here + text, at.HereWithPastes + text];
        return HasCardNumber(text) || DigitsIn(text) > 0 && readings.Any(HasCardNumber);
    }

    private static int DigitsIn(string text) => text.Count(char.IsAsciiDigit);

    /// <summary>13 to 19 digits that pass the card check, however they are spaced, or in groups over fields of their own.</summary>
    private static bool HasCardNumber(string text)
    {
        text = text.Replace($"{Typed.Moved}", "");
        return Digits().Matches(text).Any(m => HoldsOne(DigitsOf(m))) || CardInFields().Matches(text).Any(m => PassesCheck(DigitsOf(m)));

        static int[] DigitsOf(Match m) => [.. m.Value.Where(char.IsAsciiDigit).Select(c => c - '0')];
        // Other digits around it, which may be deleted later, do not hide one.
        static bool HoldsOne(int[] digits)
        {
            if (PassesCheck(digits)) return true;
            for (var start = 0; start < digits.Length; start++)
                for (var length = 13; length <= Math.Min(19, digits.Length - start); length++)
                    if (IsIssued(digits[start], length) && PassesCheck(digits.AsSpan(start, length))) return true;
            return false;
        }
    }

    private static bool PassesCheck(ReadOnlySpan<int> digits)
    {
        if (digits.Length is < 13 or > 19 || !digits.ContainsAnyExcept(digits[0])) return false;
        var sum = 0;
        for (var i = 0; i < digits.Length; i++)
        {
            var d = digits[^(i + 1)];
            sum += i % 2 == 0 ? d : d * 2 > 9 ? d * 2 - 9 : d * 2;
        }
        return sum % 10 == 0;
    }

    /// <summary>Whether cards that begin with this digit have this many.</summary>
    private static bool IsIssued(int first, int length) => first switch
    {
        2 or 5 => length == 16,
        3 => length is >= 14 and <= 16,
        4 => length is 13 or 16 or 19,
        6 => length >= 16,
        _ => false,
    };

    /// <summary>Once the cursor was moved, nobody can say where digits went between those before, only that there are enough of them for a
    /// card number.</summary>
    private static bool MayBeCardNumber(string text, Act act, Surroundings at)
    {
        var somewhere = DigitsIn(at.PastedSomewhere);
        if (DigitsIn(text) > 0 && (somewhere > 0 || Typed.GoesSomewhere(act, at.Focus))) return DigitsIn(at.TypedBefore) + somewhere + DigitsIn(text) >= 13;
        var line = (at.TypedBefore + text).Split('\n')[^1];
        if (!line.Contains(Typed.Moved) || DigitsIn(text) == 0) return false;
        int[] counts = [.. line.Split('\t').Select(DigitsIn).Where(count => count > 0)];
        // One group in each field, with whatever else was filled in between.
        return counts is [.., var here] && (here >= 13 || here == 4 && counts.Count(count => count == 4) >= 4
            || here is 4 or 5 or 6 && counts.Contains(4) && counts.Contains(5) && counts.Contains(6));
    }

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
    [GeneratedRegex(@"\d(?:[ -]*\d){12,}")]
    private static partial Regex Digits();
    [GeneratedRegex(@"\b(?:[2-6][0-9]{3}\t[0-9]{4}\t[0-9]{4}\t[0-9]{4}|3[0-9]{3}\t[0-9]{6}\t[0-9]{5})\b")]
    private static partial Regex CardInFields();
    [GeneratedRegex(@"\b(copy|cut|sao chép|cắt)\b")]
    private static partial Regex CopyWord();
    [GeneratedRegex(@"\b(paste|dán)\b")]
    private static partial Regex PasteWord();
    /// <summary>One Backspace takes away one of these. Accents, emoji and other signs of several parts are left out: how many it takes
    /// differs by app.</summary>
    [GeneratedRegex(@"[^\p{M}\p{C}\p{So}]")]
    private static partial Regex TakenBackOneByOne();
}

/// <summary>What FreeStyle typed so far in this job, kept as long as it could be the start of a card number. Never logged.</summary>
internal sealed class Typed
{
    /// <summary>Stands where the cursor may have been moved.</summary>
    public const char Moved = '\u0001';
    /// <summary>What is in the fields left since the last Enter, the latest last. Going back to one goes on with what is in it.</summary>
    private readonly List<Left> _left = [];
    /// <summary>A field the keyboard left, with <see cref="_nowWithPastes"/> as it was and how much of <see cref="_loose"/> is in it.</summary>
    private sealed record Left(Control Into, string Text, string WithPastes, int Pasted);

    /// <summary>Where the text goes now, and what is there.</summary>
    private (Control Into, string Text)? _now;
    /// <summary>What is there if all that was pasted since went there too.</summary>
    private string _nowWithPastes = "";
    /// <summary>What menus and buttons pasted since, into nobody knows which control. Kept apart from what is known to be in one.</summary>
    private string _loose = "";
    /// <summary>The field a Tab just left. When the next one is called the same, it is another field all the same.</summary>
    private Control? _tabbed;
    /// <summary>The keyboard went on since the last text, so after a Tab it may be in any field, also one it was in before.</summary>
    private bool _isLost;
    /// <summary>How many Backspaces take back only what was typed just now.</summary>
    private int _takenBack;

    /// <summary>What the rules need to know when the keyboard is in <paramref name="focus"/>: a tab between two fields, a line break where a
    /// new number starts, and all that is in it at the end.</summary>
    public string Before(Control focus)
    {
        if (Gate.IsPressed(focus)) return SoFar;
        var others = _left.Where(f => _tabbed == focus || f.Into != focus).Select(f => f.Text).ToList();
        if (_now is { } now && now.Into != focus && IsField(now.Into)) others.Add(now.Text);
        return string.Join('\t', others) + (others.Count == 0 ? "" : IsField(focus) ? "\t" : "\n") + (IsIn(focus) ? _now!.Value.Text : BegunIn(focus));
    }

    /// <summary>The same when nobody knows which control it will go into.</summary>
    public string SoFar => _now is { } now ? Before(now.Into) : string.Concat(_left.Select(f => f.Text + "\t"));

    public string Loose => _loose;

    /// <summary>What <paramref name="focus"/> holds if all pastes went into it; without one, the control the text goes into now.</summary>
    public string IfPastedHere(Control? focus) =>
        focus is { } other && !Gate.IsPressed(other) && !IsIn(other) ? BegunWithPastes(other) : _now is null ? _loose : _nowWithPastes;

    private bool IsIn(Control focus) => _now is { } now && now.Into == focus;

    /// <summary>What is already in a control the keyboard comes to.</summary>
    private string BegunIn(Control focus) => string.Concat(BackIn(focus).Select(f => f.Text + Moved));

    /// <summary>The same if all pastes went there: each where it came, and those since it was left at the end.</summary>
    private string BegunWithPastes(Control focus) =>
        string.Concat(BackIn(focus).Select(f => f.WithPastes)) + _loose[BackIn(focus).Select(f => f.Pasted).DefaultIfEmpty().Max()..];

    private IEnumerable<Left> BackIn(Control focus) => _left.Where(f => f.Into == focus && _tabbed != focus);

    public bool IsTakenBackIn(Control focus) => _takenBack > 0 && IsIn(focus);

    /// <summary>Notes what was done with the keyboard in <paramref name="focus"/>, or with the mouse at <paramref name="places"/>.</summary>
    public void Note(Act act, Control focus, IReadOnlyList<Control> places)
    {
        var takenBack = _takenBack;
        _takenBack = 0;
        var isSame = IsIn(focus);
        switch (act)
        {
            case Act.Type type:
                Put(focus, type.Text);
                // What a button took cannot be taken back from the control before it.
                _takenBack = IsIn(focus) ? Gate.TakenBackBy(type.Text) + (isSame ? takenBack : 0) : 0;
                break;
            case Act.Press { Keys: ["backspace"] } when isSame:
                _takenBack = Math.Max(0, takenBack - 1);
                var text = _now!.Value.Text;
                if (text is not [.., not Moved]) break;
                var last = text[^1];
                text = text[..^1];
                // Taking back what lies between two halves of a number joins them.
                if (!char.IsAscii(last)) while (text is [.., > '\x7f']) text = text[..^1];
                // Both end with what was typed last.
                _nowWithPastes = _nowWithPastes[..^(_now.Value.Text.Length - text.Length)];
                _now = (focus, text);
                break;
            case Act.Press { Keys: ["tab"] }:
                Leave();
                // After a second one the keyboard may be back where it was, however many follow.
                (_tabbed, _isLost) = (_isLost ? null : focus, true);
                break;
            case Act.Press { Keys: ["shift", "tab"] }:
                MoveCursor();
                Leave();
                break;
            // On a menu or a button these press it, and nothing gets into it.
            case Act.Press { Keys: ["enter" or "space"] } when Gate.IsPressed(focus): MoveCursor(); break;
            case Act.Press { Keys: ["enter"] }:
                _left.Clear();
                (_now, _loose, _tabbed, _isLost) = (null, "", null, false);
                break;
            case Act.Press { Keys: ["space"] }: Put(focus, " "); break;
            case Act.Press { Keys: [{ Length: 1 } key] }: Put(focus, key); break;
            // Whatever sign that makes, it is no digit.
            case Act.Press { Keys: ["shift", { Length: 1 }] }: Put(focus, "!"); break;
            // Another place on a canvas is another text. A field stays the same field wherever it is clicked, and a menu or a button leaves
            // the cursor where it was.
            case Act.Click { Button: MouseButton.Left } or Act.Drag when _now is { } now && !IsField(now.Into) && !places.Any(Gate.IsPressed): _now = null; break;
            case Act.Click or Act.Drag: MoveCursor(); break;
            // These leave the cursor where it is, or make the next text take the place of all before it.
            case Act.Press { Keys: ["ctrl", "a" or "b" or "c" or "i"] }: break;
            case Act.Press: MoveCursor(); break;
        }
    }

    /// <summary>Notes what a line pasted, after <see cref="Note"/>. A menu or a button that pastes puts it where the keyboard was before,
    /// which may be a control nothing was typed in yet.</summary>
    public void NotePasted(string text, Act act, Control focus)
    {
        if (text.Length == 0) return;
        if (!GoesSomewhere(act, focus))
        {
            Put(focus, text);
            return;
        }
        Lose(text);
    }

    /// <summary>Notes what went into nobody knows which control.</summary>
    private void Lose(string text)
    {
        MoveCursor();
        _loose += text;
        _nowWithPastes += text;
    }

    /// <summary>Whether what it pastes or types goes to nobody knows which control: a menu or a button puts it where the keyboard was
    /// before.</summary>
    public static bool GoesSomewhere(Act act, Control focus) => act is not (Act.Type or Act.Press) || Gate.IsPressed(focus);

    private void Put(Control focus, string text)
    {
        // A button takes no text. It presses it, or the program does something with it elsewhere.
        if (Gate.IsPressed(focus))
        {
            Lose(text);
            return;
        }
        if (!IsIn(focus))
        {
            var (begun, withPastes) = (BegunIn(focus), BegunWithPastes(focus));
            Leave();
            if (_tabbed != focus) _left.RemoveAll(f => f.Into == focus);
            _now = (focus, begun);
            _nowWithPastes = withPastes;
        }
        (_now, _tabbed, _isLost) = ((focus, _now!.Value.Text + text), null, false);
        _nowWithPastes += text;
    }

    private void Leave()
    {
        if (_now is { } now && IsField(now.Into)) _left.Add(new(now.Into, now.Text, _nowWithPastes, _loose.Length));
        _now = null;
    }

    /// <summary>The cursor may be somewhere else now, back in the field a Tab left too.</summary>
    private void MoveCursor()
    {
        (_tabbed, _isLost) = (null, true);
        if (_now is { } now) _now = (now.Into, Marked(now.Text));
        else if (_left.Count > 0) _left[^1] = _left[^1] with { Text = Marked(_left[^1].Text) };
        static string Marked(string text) => text is [.., not Moved] ? text + Moved : text;
    }

    internal static bool IsField(Control on) => on.Kind is "Edit" or "ComboBox" or "Spinner";
}
