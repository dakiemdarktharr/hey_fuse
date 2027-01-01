using System.Globalization;
using System.Text;
using System.Text.RegularExpressions;
using Fuse.Contracts;

namespace Fuse.Editing;

internal enum ArgKind { Text, Number, Color, ColorOrNone, Flag, Choice }

/// <summary>One argument of an action. Numbers are checked against Min and Max, texts against MaxLength.</summary>
internal sealed record Arg(string Name, ArgKind Kind, bool Required = false, double Min = 0, double Max = 0,
    int MaxLength = 200, bool Whole = false, params string[] Choices);

/// <param name="NeedsOptional">At least one optional argument must be given, because without any the step changes nothing.</param>
internal sealed record ActionSpec(string Name, string Purpose, Arg[] Args, bool NeedsOptional = false);

/// <summary>Checked argument values. Holds only names the action declares.</summary>
internal sealed class CheckedStep(EditStep source, ActionSpec spec, IReadOnlyDictionary<string, object> values)
{
    public EditStep Source { get; } = source;
    public string Action => spec.Name;
    public IReadOnlyDictionary<string, object> Values { get; } = values;
    public bool Has(string name) => Values.ContainsKey(name);
    public string Text(string name) => (string)Values[name];
    public string? TextOrNull(string name) => Values.GetValueOrDefault(name) as string;
    public double Number(string name) => (double)Values[name];
    public double? NumberOrNull(string name) => Values.GetValueOrDefault(name) as double?;
    public bool? FlagOrNull(string name) => Values.GetValueOrDefault(name) as bool?;
}

/// <summary>
/// The only actions an editor runs. Writes the guide for the model and checks what the model sends back,
/// so a plan is rejected before its first step instead of failing halfway.
/// </summary>
internal sealed partial class ActionSet(DesignApp app, string introduction, params ActionSpec[] actions)
{
    public const int MaxSteps = 60;
    public const string None = "none";

    public string Guide { get; } = WriteGuide(introduction, actions);

    public IReadOnlyList<CheckedStep> Check(EditPlan plan)
    {
        EditException Reject(string detail) => Say.Fail(
            "The edit plan has a step Fuse can't run, so nothing was changed. Ask again.", detail);

        if (plan.App != app) throw Reject($"The plan is for {plan.App}, this editor is for {app}.");
        if (plan.Steps.Count is 0 or > MaxSteps) throw Reject($"The plan has {plan.Steps.Count} steps; 1 to {MaxSteps} are allowed.");
        var steps = new List<CheckedStep>();
        foreach (var step in plan.Steps)
        {
            try { steps.Add(Check(step)); }
            catch (FormatException e) { throw Reject($"Step {steps.Count + 1} ({step.Action}): {e.Message}"); }
        }
        return steps;
    }

    private CheckedStep Check(EditStep step)
    {
        var spec = actions.FirstOrDefault(a => a.Name == step.Action) ?? throw new FormatException("unknown action.");
        var unknown = step.Arguments.Keys.Where(k => spec.Args.All(a => a.Name != k)).ToList();
        if (unknown.Count > 0) throw new FormatException($"unknown argument {string.Join(", ", unknown)}.");
        var values = new Dictionary<string, object>();
        foreach (var arg in spec.Args)
        {
            if (step.Arguments.TryGetValue(arg.Name, out var raw)) values[arg.Name] = Read(arg, raw);
            else if (arg.Required) throw new FormatException($"{arg.Name} is missing.");
        }
        if (spec.NeedsOptional && !spec.Args.Any(a => !a.Required && values.ContainsKey(a.Name)))
            throw new FormatException("no change was given.");
        if (app == DesignApp.Blender && spec.Name == "resize" && values.ContainsKey("factor")
            && (values.ContainsKey("width") || values.ContainsKey("depth") || values.ContainsKey("height")))
            throw new FormatException("give factor or sizes, not both.");
        return new CheckedStep(step, spec, values);
    }

    private object Read(Arg arg, string raw)
    {
        FormatException Bad(string expected) => new($"{arg.Name} must be {expected}.");
        switch (arg.Kind)
        {
            case ArgKind.Text:
                if (raw.Length > arg.MaxLength) throw Bad($"at most {arg.MaxLength} characters");
                // The plugins accept an omitted optional field, but reject blank text once supplied.
                if ((arg.Required || app is DesignApp.FigmaWeb or DesignApp.Blender) && string.IsNullOrWhiteSpace(raw)) throw Bad("filled in");
                if (raw.Any(c => char.IsControl(c) && c is not ('\n' or '\r' or '\t'))) throw Bad("free of control characters");
                return raw;
            case ArgKind.Number:
                return double.TryParse(raw, NumberStyles.AllowLeadingSign | NumberStyles.AllowDecimalPoint, CultureInfo.InvariantCulture, out var number)
                    && number >= arg.Min && number <= arg.Max && (!arg.Whole || number == Math.Floor(number))
                    ? number : throw Bad(string.Create(CultureInfo.InvariantCulture, $"a {(arg.Whole ? "whole " : "")}number from {arg.Min} to {arg.Max}"));
            case ArgKind.ColorOrNone when raw == None:
                return None;
            case ArgKind.Color or ArgKind.ColorOrNone:
                return Hex().IsMatch(raw) ? raw.ToUpperInvariant() : throw Bad("a #RRGGBB color");
            case ArgKind.Flag:
                return raw switch { "true" => true, "false" => false, _ => throw Bad("true or false") };
            case ArgKind.Choice:
                return arg.Choices.Contains(raw) ? raw : throw Bad($"one of {string.Join(", ", arg.Choices)}");
            default: throw new InvalidOperationException($"Unhandled {arg.Kind}");
        }
    }

    private static string WriteGuide(string introduction, ActionSpec[] actions)
    {
        var text = new StringBuilder(introduction.Trim()).AppendLine().AppendLine("Arguments marked ? are optional. Colors are #RRGGBB.");
        foreach (var action in actions)
        {
            var args = action.Args.Select(a => a.Name + (a.Required ? "" : "?") + a.Kind switch
            {
                ArgKind.Choice => $"={string.Join("|", a.Choices)}",
                ArgKind.Flag => "=true|false",
                ArgKind.ColorOrNone => "=color|none",
                _ => "",
            });
            text.AppendLine($"- {action.Name}({string.Join(", ", args)}): {action.Purpose}");
        }
        return text.ToString().TrimEnd();
    }

    [GeneratedRegex(@"\A#[0-9A-Fa-f]{6}\z")] private static partial Regex Hex();
}
