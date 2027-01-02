using System.Diagnostics;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;

namespace Fuse.Editing.PowerPoint;

/// <summary>
/// One open presentation window. Everything here must run on an <see cref="OfficeThread"/>.
/// Uses late binding, so no Office interop package has to ship with Fuse.
/// </summary>
internal sealed class PowerPointSession
{
    private const int True = -1, False = 0, GroupShape = 6, UndoControl = 128;
    private const int ServerUnavailable = unchecked((int)0x800706BA), Disconnected = unchecked((int)0x80010108), CallFailed = unchecked((int)0x800706BE);
    private const int MaxShapes = 150, MaxText = 600;
    private readonly dynamic _app;
    private readonly dynamic _window;
    private readonly dynamic _presentation;
    private readonly PictureShelf _pictures;
    private dynamic _slide;
    /// <summary>What the plan added and named, by slide. Another shape there may have had that name before.</summary>
    private readonly Dictionary<(int Slide, string Name), int> _named = [];

    internal PowerPointSession(object app, object window, PictureShelf pictures, int? slideId)
    {
        (_app, _window, _pictures) = (app, window, pictures);
        _presentation = _window.Presentation;
        File = (string)_presentation.FullName;
        if ((bool)_presentation.Final)
            throw Say.Fail("This presentation is marked as final. Choose Edit Anyway in PowerPoint, then try again.", "Presentation.Final is set.");
        if ((int)_presentation.Slides.Count == 0)
            throw Say.Fail("This presentation has no slides. Add one, then try again.", "No slides.");
        _slide = slideId is { } id ? FindSlide(id) : CurrentSlide();
    }

    /// <summary>The full path, or a name like "Presentation1" before the first save. Changes when the user saves elsewhere.</summary>
    public string File { get; }
    public int SlideId => (int)_slide.SlideID;

    public const string ProcessName = "POWERPNT";

    public static bool IsOpen() => Connect() is { } app && (int)((dynamic)app).Windows.Count > 0;

    public static PowerPointSession OpenActive(PictureShelf pictures)
    {
        dynamic app = Connect() ?? throw NotOpen();
        if ((int)app.Windows.Count == 0) throw NotOpen();
        return new PowerPointSession((object)app, (object)app.ActiveWindow, pictures, null);
    }

    public static PowerPointSession? Find(string file, int? slideId, PictureShelf pictures)
    {
        dynamic? app = Connect();
        if (app is null) return null;
        for (var i = 1; i <= (int)app.Windows.Count; i++)
            if ((string)app.Windows.Item(i).Presentation.FullName == file)
                return new PowerPointSession((object)app, (object)app.Windows.Item(i), pictures, slideId);
        return null;
    }

    private static EditException NotOpen() => Say.Fail(
        "No presentation is open for editing. If yours is in Protected View, choose Enable Editing.", "PowerPoint has no document window.");

    /// <summary>Joins the running PowerPoint. Never starts one, and never accepts WPS, which can answer to PowerPoint's name.</summary>
    private static object? Connect()
    {
        var open = Processes();
        if (open.Count == 0 || CLSIDFromProgID("PowerPoint.Application", out var id) < 0) return null;
        // PowerPoint only announces itself to GetActiveObject after losing focus once. It is single-instance, so creating joins it.
        var isJoined = GetActiveObject(ref id, 0, out var running) >= 0;
        dynamic? app = isJoined ? running : Activator.CreateInstance(Type.GetTypeFromCLSID(id)!);
        if (app is null || (string)app.Name != "Microsoft PowerPoint") return null;
        // If the user closed PowerPoint just now, creating started a new one without a window. Nobody else can be using that one yet.
        if (!isJoined && !Processes().Overlaps(open) && (int)app.Presentations.Count == 0)
        {
            app.Quit();
            return null;
        }
        return app;
    }

    private static HashSet<int> Processes()
    {
        var found = Process.GetProcessesByName(ProcessName);
        var ids = found.Select(p => p.Id).ToHashSet();
        foreach (var p in found) p.Dispose();
        return ids;
    }

    /// <summary>The user closed this presentation, or PowerPoint is gone. Never starts PowerPoint.</summary>
    public bool IsClosed()
    {
        if (Processes().Count == 0) return true;
        try
        {
            for (var i = 1; i <= (int)_app.Windows.Count; i++)
                if ((string)_app.Windows.Item(i).Presentation.FullName == File) return false;
            return true;
        }
        catch (Exception e) { return e.HResult is ServerUnavailable or Disconnected or CallFailed; } // else busy, such as with a dialog
    }

    // Undo

    /// <summary>Starts a new entry in PowerPoint's undo list. Everything until the next call becomes one Ctrl+Z.</summary>
    public void CutUndoEntry() => _app.StartNewUndoEntry();

    /// <summary>Makes this presentation the active one inside PowerPoint, because the undo list shown belongs to that one.</summary>
    public void Activate()
    {
        if ((string)_app.ActiveWindow.Presentation.FullName != File) _window.Activate();
    }

    public List<string> UndoList()
    {
        if (!(bool)_app.CommandBars.GetEnabledMso("Undo")) return [];
        dynamic control = _app.CommandBars.FindControl(Type.Missing, UndoControl) ?? throw new InvalidOperationException("PowerPoint has no Undo control.");
        var entries = new List<string>();
        for (var i = 1; i <= (int)control.ListCount; i++) entries.Add((string)control.List(i));
        return entries;
    }

    public void PressUndo() => _app.CommandBars.ExecuteMso("Undo");

    public List<int> SlideIds()
    {
        var ids = new List<int>();
        for (var i = 1; i <= (int)_presentation.Slides.Count; i++) ids.Add((int)_presentation.Slides.Item(i).SlideID);
        return ids;
    }

    /// <summary>Everything Fuse can change on a slide, to notice later changes and to prove that an undo worked.</summary>
    public string Fingerprint(int slideId)
    {
        dynamic slide = FindSlide(slideId);
        var text = new StringBuilder();
        text.AppendLine(Inv($"{slide.CustomLayout.Name}|{slide.FollowMasterBackground}|{slide.Background.Fill.ForeColor.RGB}"));
        foreach (dynamic shape in Shapes(slide))
        {
            text.Append(Inv($"{shape.Id}|{shape.Name}|{shape.Left:F2}|{shape.Top:F2}|{shape.Width:F2}|{shape.Height:F2}|{shape.Rotation:F1}|{shape.ZOrderPosition}"));
            if (HasFill(shape)) text.Append(Inv($"|{shape.Fill.Visible}|{shape.Fill.ForeColor.RGB}|{shape.Line.Visible}|{shape.Line.ForeColor.RGB}|{shape.Line.Weight:F2}"));
            foreach (dynamic range in TextRanges(shape))
            {
                int runs = (int)range.Runs().Count;
                for (var r = 1; r <= runs; r++)
                {
                    dynamic run = range.Runs(r, 1);
                    text.Append(Inv($"|{run.Text}|{run.Font.Name}|{run.Font.Size}|{run.Font.Bold}|{run.Font.Italic}|{run.Font.Underline}|{run.Font.Color.RGB}|{run.ParagraphFormat.Alignment}"));
                }
            }
            text.AppendLine();
        }
        return text.ToString();
    }

    // Reading

    public string Describe()
    {
        var text = new StringBuilder();
        dynamic page = _presentation.PageSetup;
        text.AppendLine(Inv($"Slide {_slide.SlideIndex} of {_presentation.Slides.Count}, {page.SlideWidth:0.#} x {page.SlideHeight:0.#} points, layout \"{_slide.CustomLayout.Name}\", background {Hex((int)_slide.Background.Fill.ForeColor.RGB)}"));
        text.AppendLine("Layouts: " + string.Join(", ", Layouts().Select(l => Quote((string)((dynamic)l).Name, 80))));
        text.AppendLine("Pictures: " + (_pictures.Names.Count == 0 ? "none" : string.Join(", ", _pictures.Names.Select(n => $"\"{n}\""))));
        var selected = SelectedIds();
        text.AppendLine("Shapes from back to front (#id name x,y,width,height):");
        List<object> shapes = Shapes(_slide);
        foreach (dynamic shape in shapes.Take(MaxShapes))
        {
            text.Append(Inv($"#{shape.Id} {Quote((string)shape.Name, 80)} {shape.Left:0.#},{shape.Top:0.#},{shape.Width:0.#},{shape.Height:0.#}"));
            if (selected.Contains((int)shape.Id)) text.Append(" selected");
            if ((int)shape.Visible == False) text.Append(" hidden");
            if ((int)shape.Type is 13 or 11) text.Append(" picture");
            if ((int)shape.Type == GroupShape) text.Append(" group of the shapes that follow");
            if (HasFill(shape) && (int)shape.Fill.Visible == True) text.Append($" fill {Hex((int)shape.Fill.ForeColor.RGB)}");
            if ((int)shape.HasTable == True) DescribeTable(text, shape.Table);
            else
            {
                List<object> ranges = TextRanges(shape);
                if (ranges.Count > 0 && (int)((dynamic)ranges[0]).Length > 0)
                {
                    dynamic range = ranges[0];
                    float size = (float)range.Font.Size;
                    text.Append($" text {Quote((string)range.Text, MaxText)} font {(string)range.Font.Name}");
                    text.Append(size > 0 ? Inv($" {size:0.#}") : " in mixed sizes");
                    text.Append((int)range.Font.Bold == True ? " bold " : " ").Append(Hex((int)range.Font.Color.RGB));
                }
            }
            text.AppendLine();
        }
        if (shapes.Count > MaxShapes) text.AppendLine($"{shapes.Count - MaxShapes} more shapes are not listed.");
        return text.ToString().TrimEnd();
    }

    private static void DescribeTable(StringBuilder text, dynamic table)
    {
        const int most = 20;
        int rows = (int)table.Rows.Count, columns = (int)table.Columns.Count;
        text.Append($" table of {rows} rows and {columns} columns");
        for (var r = 1; r <= Math.Min(most, rows); r++)
        {
            text.Append($"\n  row {r}:");
            for (var c = 1; c <= Math.Min(most, columns); c++)
                text.Append(c == 1 ? " " : " | ").Append(Quote((string)table.Cell(r, c).Shape.TextFrame.TextRange.Text, 80));
        }
    }

    private HashSet<int> SelectedIds()
    {
        var ids = new HashSet<int>();
        dynamic selection = _window.Selection;
        if ((int)selection.Type is not (2 or 3)) return ids;
        for (var i = 1; i <= (int)selection.ShapeRange.Count; i++) ids.Add((int)selection.ShapeRange.Item(i).Id);
        return ids;
    }

    private static string Quote(string text, int max)
    {
        var line = text.Replace("\r", "\\n").Replace("\v", "\\n").Replace("\n", "\\n").Replace('"', '\'');
        return line.Length <= max ? $"\"{line}\"" : $"\"{line[..max]}\" (cut, {line.Length} characters)";
    }

    // Changing

    /// <summary>Throws when a plan cannot work on this presentation, before anything changes.</summary>
    public void CheckTargets(IReadOnlyList<CheckedStep> steps)
    {
        // A plan name shadows the slide even after deletion, until the name is given to a new shape.
        var added = new Dictionary<string, bool>(StringComparer.OrdinalIgnoreCase);
        var deleted = new HashSet<int>();
        var sameSlide = true;
        foreach (var step in steps)
        {
            if (step.TextOrNull("font") is { } font) CheckFont(font);
            if (step.TextOrNull("picture") is { } picture) FindPicture(picture);
            if (step.TextOrNull("layout") is { } layout) FindLayout(layout);
            if (step.Action is "go_to_slide" or "add_slide" or "set_layout") sameSlide = false;
            if (sameSlide && step.TextOrNull("shape") is { } shape)
            {
                EditException Gone() => Say.Fail("The plan uses a shape after deleting it. Ask again.", $"Already deleted: {shape}.");
                if (added.TryGetValue(shape, out var exists))
                {
                    if (!exists) throw Gone();
                    // No creation action in this plan can produce a table.
                    CheckNonTable(step);
                    if (step.Action == "delete") added[shape] = false;
                    continue;
                }
                dynamic found = FindShape(shape);
                int id = found.Id;
                // The plan may replace this text or give it to a neighbour. Keep the id we validated.
                _named[(SlideId, shape.ToUpperInvariant())] = id;
                if (deleted.Contains(id)) throw Gone();
                if (step.Action == "delete")
                {
                    deleted.Add(id);
                    if ((int)found.Type == GroupShape)
                        for (var i = 1; i <= (int)found.GroupItems.Count; i++) deleted.Add((int)found.GroupItems.Item(i).Id);
                }
                if (step.Action is "set_fill" or "set_line" && !HasFill(found)) throw NoFill(found);
                if (step.Action == "set_text") TextTarget(found, step);
                if (step.Action == "set_font" && TextRanges(found).Count == 0) throw NoText(found);
            }
            if (step.TextOrNull("name") is { } name) added[name] = true;
        }
    }

    public void Show()
    {
        if ((int)_window.View.Slide.SlideID != SlideId) _window.View.GotoSlide((int)_slide.SlideIndex);
    }

    public void Apply(CheckedStep step)
    {
        dynamic? target = step.TextOrNull("shape") is { } wanted ? FindShape(wanted) : null;
        switch (step.Action)
        {
            case "set_text": SetText(target!, step); break;
            case "set_font":
                List<object> ranges = TextRanges(target!);
                if (ranges.Count == 0) throw NoText(target!);
                foreach (var range in ranges) Style(range, step);
                break;
            case "set_fill" or "set_line" when !HasFill(target!): throw NoFill(target!);
            case "set_fill": Paint(target!.Fill, step.Text("color")); break;
            case "set_line":
                Paint(target!.Line, step.Text("color"));
                if (step.NumberOrNull("width") is { } weight) target!.Line.Weight = (float)weight;
                break;
            case "place": Place(target!, step); break;
            case "set_order": target!.ZOrder(step.Text("to") == "front" ? 0 : 1); break;
            case "delete": target!.Delete(); break;
            case "add_text":
                dynamic box = _slide.Shapes.AddTextbox(1, (float)step.Number("x"), (float)step.Number("y"), (float)step.Number("width"), 30f);
                box.TextFrame.WordWrap = True;
                box.TextFrame.TextRange.Text = Paragraphs(step.Text("text"));
                Style(box.TextFrame.TextRange, step);
                SetName(box, step);
                break;
            case "add_shape":
                var kind = step.Text("kind") switch { "rectangle" => 1, "rounded_rectangle" => 5, "ellipse" => 9, "triangle" => 7, _ => 33 };
                dynamic shape = _slide.Shapes.AddShape(kind, (float)step.Number("x"), (float)step.Number("y"), (float)step.Number("width"), (float)step.Number("height"));
                if (step.TextOrNull("color") is { } color)
                {
                    Paint(shape.Fill, color);
                    if (color != ActionSet.None) shape.Line.Visible = False;
                }
                SetName(shape, step);
                break;
            case "add_image":
                dynamic picture = _slide.Shapes.AddPicture(FindPicture(step.Text("picture")), False, True, (float)step.Number("x"), (float)step.Number("y"), -1f, -1f);
                Place(picture, step);
                SetName(picture, step);
                break;
            case "set_background":
                _slide.FollowMasterBackground = False;
                _slide.Background.Fill.Solid();
                _slide.Background.Fill.ForeColor.RGB = Bgr(step.Text("color"));
                break;
            case "set_layout": _slide.CustomLayout = (dynamic)FindLayout(step.Text("layout")); break;
            case "add_slide": _slide = _presentation.Slides.AddSlide((int)_slide.SlideIndex + 1, (dynamic)FindLayout(step.Text("layout"))); break;
            case "go_to_slide":
                var number = (int)step.Number("number");
                int count = (int)_presentation.Slides.Count;
                if (number > count)
                    throw Say.Fail($"There is no slide {number}, so Fuse stopped there. Ask again.", $"Slide {number} of {count}.");
                _slide = _presentation.Slides.Item(number);
                break;
            default: throw new InvalidOperationException($"Unhandled action {step.Action}");
        }
        Show();
    }

    private static EditException NoCell() =>
        Say.Fail("The plan doesn't name an existing table cell. Say which cell to change and try again.", "No such table cell.");

    private static void CheckNonTable(CheckedStep step)
    {
        if (step.Action == "set_text" && (step.NumberOrNull("row") is not null || step.NumberOrNull("column") is not null))
            throw NoCell();
    }

    private object TextTarget(dynamic shape, CheckedStep step)
    {
        if ((int)shape.HasTable == True)
        {
            if (step.NumberOrNull("row") is not { } row || step.NumberOrNull("column") is not { } column
                || row > (int)shape.Table.Rows.Count || column > (int)shape.Table.Columns.Count)
                throw NoCell();
            return shape.Table.Cell((int)row, (int)column).Shape.TextFrame.TextRange;
        }
        CheckNonTable(step);
        List<object> ranges = TextRanges(shape);
        return ranges.Count > 0 ? ranges[0] : throw NoText(shape);
    }

    private void SetText(dynamic shape, CheckedStep step)
    {
        dynamic range = TextTarget(shape, step);
        var lines = Paragraphs(step.Text("text")).Split('\r');
        var old = ((string)range.Text).Split('\r');
        // Assigning the whole text gives everything the first letter's look. Line by line keeps a bold first line bold.
        if (lines.Length > 1 && lines.Length == old.Length && lines.All(l => l.Length > 0) && old.All(l => l.Length > 0))
            for (var i = 0; i < lines.Length; i++)
                range.Paragraphs(i + 1, 1).Characters(1, old[i].Length).Text = lines[i];
        else range.Text = string.Join('\r', lines);
    }

    private static void Style(dynamic range, CheckedStep step)
    {
        if (step.TextOrNull("font") is { } font) range.Font.Name = font;
        if (step.NumberOrNull("size") is { } size) range.Font.Size = (float)size;
        if (step.FlagOrNull("bold") is { } bold) range.Font.Bold = bold ? True : False;
        if (step.FlagOrNull("italic") is { } italic) range.Font.Italic = italic ? True : False;
        if (step.FlagOrNull("underline") is { } underline) range.Font.Underline = underline ? True : False;
        if (step.TextOrNull("color") is { } color) range.Font.Color.RGB = Bgr(color);
        if (step.TextOrNull("align") is { } align)
            range.ParagraphFormat.Alignment = align switch { "left" => 1, "center" => 2, "right" => 3, _ => 4 };
    }

    private static void Paint(dynamic fillOrLine, string color)
    {
        fillOrLine.Visible = color == ActionSet.None ? False : True;
        if (color != ActionSet.None) fillOrLine.ForeColor.RGB = Bgr(color);
    }

    private static void Place(dynamic shape, CheckedStep step)
    {
        var (width, height) = (step.NumberOrNull("width"), step.NumberOrNull("height"));
        int locked = (int)shape.LockAspectRatio;
        var both = width is not null && height is not null && locked == True;
        if (both) shape.LockAspectRatio = False;
        if (width is { } w) shape.Width = (float)w;
        if (height is { } h) shape.Height = (float)h;
        if (both) shape.LockAspectRatio = locked;
        if (step.NumberOrNull("x") is { } x) shape.Left = (float)x;
        if (step.NumberOrNull("y") is { } y) shape.Top = (float)y;
    }

    private void SetName(dynamic shape, CheckedStep step)
    {
        if (step.TextOrNull("name") is not { } name) return;
        _named[(SlideId, name.ToUpperInvariant())] = (int)shape.Id;
        List<object> shapes = Shapes(_slide);
        // Two of one name could not be told apart in a later request.
        if (!shapes.Any(s => string.Equals((string)((dynamic)s).Name, name, StringComparison.OrdinalIgnoreCase))) shape.Name = name;
    }

    // Finding

    /// <summary>A group is followed by the shapes inside it.</summary>
    private static List<object> Shapes(dynamic slide)
    {
        var all = new List<object>();
        for (var i = 1; i <= (int)slide.Shapes.Count; i++)
        {
            dynamic shape = slide.Shapes.Item(i);
            all.Add(shape);
            if ((int)shape.Type != GroupShape) continue;
            for (var g = 1; g <= (int)shape.GroupItems.Count; g++) all.Add(shape.GroupItems.Item(g));
        }
        return all;
    }

    /// <summary>The shape's own text, or every cell of a table. Empty for pictures, charts and groups.</summary>
    private static List<object> TextRanges(dynamic shape)
    {
        var ranges = new List<object>();
        if ((int)shape.Type == GroupShape) return ranges;
        if ((int)shape.HasTable == True)
        {
            for (var r = 1; r <= (int)shape.Table.Rows.Count; r++)
                for (var c = 1; c <= (int)shape.Table.Columns.Count; c++) ranges.Add(shape.Table.Cell(r, c).Shape.TextFrame.TextRange);
        }
        else if ((int)shape.HasTextFrame == True) ranges.Add(shape.TextFrame.TextRange);
        return ranges;
    }

    /// <summary>PowerPoint raises an error when asked for the fill or outline of a table or group.</summary>
    private static bool HasFill(dynamic shape) => (int)shape.Type != GroupShape && (int)shape.HasTable != True;

    private object FindShape(string wanted)
    {
        List<object> shapes = Shapes(_slide);
        List<object> found;
        if (_named.TryGetValue((SlideId, wanted.ToUpperInvariant()), out var id) || wanted.StartsWith('#') && int.TryParse(wanted.AsSpan(1), NumberStyles.None, CultureInfo.InvariantCulture, out id))
            found = shapes.Where(s => (int)((dynamic)s).Id == id).ToList();
        else
        {
            found = shapes.Where(s => string.Equals((string)((dynamic)s).Name, wanted, StringComparison.OrdinalIgnoreCase)).ToList();
            if (found.Count == 0) found = shapes.Where(s => HasText(s, wanted)).ToList();
        }
        return found.Count switch
        {
            1 => found[0],
            0 => throw Say.Fail($"\"{wanted}\" isn't on this slide, so Fuse stopped. Open the right slide and ask again.", $"No shape matches {wanted}."),
            _ => throw Say.Fail($"{found.Count} shapes on this slide match \"{wanted}\". Select the one you mean and ask again.", $"{found.Count} shapes match {wanted}."),
        };
    }

    private static bool HasText(dynamic shape, string wanted)
    {
        static string Plain(string s) => string.Join(' ', s.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries));
        List<object> ranges = TextRanges(shape);
        return (int)shape.HasTable != True && ranges.Count == 1
            && string.Equals(Plain((string)((dynamic)ranges[0]).Text), Plain(wanted), StringComparison.OrdinalIgnoreCase);
    }

    private object CurrentSlide()
    {
        try { return _window.View.Slide; }
        catch (COMException e)
        {
            throw Say.Fail("Fuse can't tell which slide to change. Open it in Normal view, then try again.", e.Message, e);
        }
    }

    private object FindSlide(int id)
    {
        for (var i = 1; i <= (int)_presentation.Slides.Count; i++)
            if ((int)_presentation.Slides.Item(i).SlideID == id) return _presentation.Slides.Item(i);
        throw Say.Fail("The slide to change is gone. Ask again on the slide you have open.", $"No slide with id {id}.");
    }

    private List<object> Layouts()
    {
        dynamic layouts = _slide.Master.CustomLayouts;
        var all = new List<object>();
        for (var i = 1; i <= (int)layouts.Count; i++) all.Add(layouts.Item(i));
        return all;
    }

    private object FindLayout(string name) =>
        Layouts().FirstOrDefault(l => string.Equals((string)((dynamic)l).Name, name, StringComparison.OrdinalIgnoreCase))
        ?? throw Say.Fail($"This presentation has no layout \"{name}\". Ask again with another layout.", $"No layout {name}.");

    private string FindPicture(string name) => _pictures.Find(name) is { } path && System.IO.File.Exists(path) ? path
        : throw Say.Fail($"Fuse has no picture \"{name}\" to insert. Drop it into Fuse and try again.", $"No picture {name}.");

    private void CheckFont(string name)
    {
        for (var i = 1; i <= (int)_presentation.Fonts.Count; i++)
            if (string.Equals((string)_presentation.Fonts.Item(i).Name, name, StringComparison.OrdinalIgnoreCase)) return;
        if (!InstalledFonts.Has(name))
            throw Say.Fail($"The font \"{name}\" isn't installed, so Fuse changed nothing. Install it or pick another font.", $"Font {name} is missing.");
    }

    private EditException NoText(dynamic shape)
    {
        var name = (string)shape.Name;
        return Say.Fail($"\"{name}\" has no text to change. Fuse can't edit text inside charts, SmartArt or pictures yet.", "The shape has no text.");
    }

    private EditException NoFill(dynamic shape)
    {
        var name = (string)shape.Name;
        return Say.Fail($"Fuse can't recolor \"{name}\" because it is a table or a group. For a group, select a part inside it and ask again.", "Tables and groups have no fill.");
    }

    private static string Paragraphs(string text) => text.ReplaceLineEndings("\r");
    private static string Inv(FormattableString text) => text.ToString(CultureInfo.InvariantCulture);

    /// <summary>Office stores colors as blue, green, red.</summary>
    internal static int Bgr(string hex)
    {
        var rgb = int.Parse(hex.AsSpan(1), NumberStyles.HexNumber, CultureInfo.InvariantCulture);
        return (rgb & 0xFF) << 16 | rgb & 0xFF00 | rgb >> 16 & 0xFF;
    }

    internal static string Hex(int bgr) => $"#{bgr & 0xFF:X2}{bgr >> 8 & 0xFF:X2}{bgr >> 16 & 0xFF:X2}";

    [DllImport("ole32.dll", CharSet = CharSet.Unicode)] private static extern int CLSIDFromProgID(string progId, out Guid id);
    [DllImport("oleaut32.dll")] private static extern int GetActiveObject(ref Guid id, nint reserved, [MarshalAs(UnmanagedType.IUnknown)] out object? running);
}
