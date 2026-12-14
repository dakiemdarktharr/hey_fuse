using System.Text.RegularExpressions;
using Fuse.Contracts;

namespace Fuse.Brain;

/// <summary>
/// Reads an English request by its shape: asking how to do something is guidance, an order to change something is an edit,
/// and a sentence that opens like a question is never an edit. Unclear orders lean towards an edit, because the user still approves the plan.
/// </summary>
internal static partial class EnglishRequests
{
    private static readonly HashSet<string> Changes = new(("make change move resize rename replace swap switch remove delete erase add insert put place position align center centre "
        + "rotate flip crop scale enlarge shrink increase decrease reduce shorten lengthen extend stretch widen narrow rewrite reword rephrase translate simplify "
        + "fix correct update edit adjust tweak set turn recolor recolour color colour paint fill bold italicize underline group ungroup duplicate copy merge split "
        + "combine hide unhide bring send raise lower drag push pull nudge shift space distribute round lighten darken brighten soften sharpen blur trim cut clean "
        + "tidy organize organise rearrange reorder sort apply use convert redesign restyle redo remake rework improve polish give match capitalize animate "
        + "straighten spread double halve tighten loosen separate connect link format fit lock unlock bevel extrude mirror smooth bump drop ditch relocate modify alter restore wrap number indent label justify").Split(' '));
    /// <summary>Orders that make something new. They change the document only when they name a part of one.</summary>
    private static readonly HashSet<string> Creates = new("create draw build generate start".Split(' '));
    /// <summary>Other things people do inside a design app, which someone can ask how to do.</summary>
    private static readonly HashSet<string> AppSteps = new("select open close save export import install find undo zoom print share record preview enable disable get".Split(' '));
    /// <summary>"How do I improve this?" wants an opinion, not the next button to press.</summary>
    private static readonly HashSet<string> Judgements = new("fix correct improve polish simplify redesign rework redo remake restyle".Split(' '));

    public static RequestKind Route(string said)
    {
        var text = WithoutQuotes(said);
        if (Guidance().IsMatch(text) || HowTo().Matches(text).Any(m => AsksForSteps(m.Groups["rest"].Value))) return RequestKind.LiveGuidance;
        if (Sentences().Split(text).Any(IsEdit)) return RequestKind.EditPlan;
        return Review().IsMatch(text) ? RequestKind.RegionSuggestions : RequestKind.Question;
    }

    /// <summary>Words in quotes are the user's copy, not part of the order.</summary>
    public static string WithoutQuotes(string said) => Quoted().Replace(said.Replace('’', '\''), "quoted");

    private static bool AsksForSteps(string rest)
    {
        var verb = Verb(GoAbout().Replace(rest, ""));
        return (Changes.Contains(verb) || Creates.Contains(verb) || AppSteps.Contains(verb)) && !Judgements.Contains(verb)
            && !NewPicture().IsMatch(rest) && !Vague().IsMatch(rest);
    }

    private static bool IsEdit(string sentence)
    {
        var said = Opening().Replace(sentence, "");
        if (Correction().IsMatch(said)) return true;
        if (Question().IsMatch(said)) return false;
        return Wish().IsMatch(said) || Clauses().Split(said).Any(clause => IsOrder(Opening().Replace(clause, "")));
    }

    private static bool IsOrder(string clause)
    {
        var verb = Verb(clause);
        if (Creates.Contains(verb)) return Part().IsMatch(clause) && !NewPicture().IsMatch(clause);
        if (Changes.Contains(verb)) return !NotAnOrder().IsMatch(clause) && !NewPicture().IsMatch(clause) && !InsidePhoto().IsMatch(clause);
        return Phrase().IsMatch(clause) || Shorthand().IsMatch(clause);
    }

    /// <summary>The first word, with "making" read as "make" and "cropping" as "crop".</summary>
    private static string Verb(string text)
    {
        var word = FirstWord().Match(text).Value;
        if (!word.EndsWith("ing", StringComparison.Ordinal) || word.Length < 6) return word;
        var stem = word[..^3];
        return Changes.Contains(stem) ? stem : stem[^1] == stem[^2] ? stem[..^1] : stem + "e";
    }

    private const RegexOptions Spaced = RegexOptions.IgnorePatternWhitespace;

    [GeneratedRegex("""
        "[^"]*" | “[^”]*” | (?<!\w)'[^']*'(?!\w)
        """, Spaced)]
    private static partial Regex Quoted();

    [GeneratedRegex(@"[.!?;\n]+(?=\s|$)")]
    private static partial Regex Sentences();

    [GeneratedRegex(@"\s*[,:]\s*|\s+-+\s+|\s+(?:and|then|but|so)\s+")]
    private static partial Regex Clauses();

    [GeneratedRegex(@"(?<=^\W*)[a-z]+")]
    private static partial Regex FirstWord();

    /// <summary>Politeness and lead-ins before the actual order.</summary>
    [GeneratedRegex("""
        ^(\W* (
            (hey|hi|hello|ok|okay|yes|yeah|no|well|now|please|pls|just|also|maybe|perhaps|fuse|first|next|finally|actually|instead|and|then|but|so|quickly|simply|kindly|try|i\ think|i\ guess)\b (\ to\b)?
            | (can|could|would|will|can't|couldn't|won't)\ (you|we|u)\b (\ (help\ me|mind|be\ able)\b)? (\ to\b)?
            | (can|could|may)\ i\ (have|get)\b
            | (i|we)('d|\ would)?\ (want|need|like|love|wish|prefer)\ (you\ )?to\b
            | (is|would)\ it\ (be\ )?possible\ to\b | why\ (don't|not)\ (you|we)?\b | why\ not\b | (how|what)\ about\b
            | let's\b | let\ us\b | help\ (me|us)\b (\ to\b)? | go\ ahead\ and\b | (you|we)\ (should|can|could|need\ to|have\ to)\b | time\ to\b
        ))+\W*
        """, Spaced)]
    private static partial Regex Opening();

    [GeneratedRegex(@"^\W*(that('s| is|s)? |it('s| is) |still )*(not (quite |really )?right|wrong)\b")]
    private static partial Regex Correction();

    [GeneratedRegex("""
        ^\W*( (what|which|who|whose|whom|why|where|how)\b | when\ (is|are|was|were|do|does|did|should|will|can)\b
            | (is|are|was|were|am|does|did|has|should|may|might|isn't|aren't|doesn't|don't\ you|shouldn't)\b
            | have\ (i|you|we|they)\b | (do|can|could|would|will|shall|must)\ (i|you|we|they|he|she|it|this|that|these|those|the|my|there|people|anyone)\b (?!.*\bbe\ (a\ (bit|little)\ )?(much\ )?(\w+er|more|less|moved|made|changed|in|on|at)\b) )
        | \b(tell|explain|know|wonder|wondering|understand|not\ sure|unsure|curious|ask|asking)\b .{0,20} \b(what|which|why|how|if|whether|where|when)\b
        """, Spaced)]
    private static partial Regex Question();

    /// <summary>An order said as a wish: "the logo should be on the left", "I want the title bigger".</summary>
    [GeneratedRegex("""
        \b(should|must|needs?\ to|ha(s|ve)\ to|ought\ to|(want|like|need|prefer|wish)\b.{1,60}\bto)\ (not\ )?(be|go|have|say|use|read|look|match|sit|stand|start|end|move)\b
        | ^\W*(can|could|would)\b .*\bbe\b
        | \b(want|like|need|needs|prefer|wish|rather\ have)\ (the|this|that|these|those|my|our|it|them|all|every|a|an|less|more|fewer)\b .*
          \b(bigger|smaller|larger|wider|narrower|taller|shorter|longer|thicker|thinner|bolder|lighter|darker|brighter|higher|lower|closer|tighter|rounder|cent(er|re)(ed|d)?|aligned|bold|left|right|top|bottom|gone|removed|red|orange|yellow|green|blue|purple|pink|black|white|gr[ae]y|brown|text|spacing|space|padding|margins?|contrast)\b
        """, Spaced)]
    private static partial Regex Wish();

    /// <summary>Orders whose first word alone says too little: "get rid of", "take out", "go with", "write ... on the button".</summary>
    [GeneratedRegex("""
        ^\W*( get\ (rid\ of | (the|this|that|these|those|it|them|my)\b.*\b(out|off|away|bigger|smaller|closer|aligned|to)) | take\b.*\b(out|off|away|down) | (go|switch)\ (with|for)\ (a|an|the)
            | line\b.*\bup | tone\ (it|this|that|the|down)\b | (have|lose|pick\ up|match|make\ sure)\ (the|all|every|this|that|these|those|it|them|my) | (write|type|say)\ .*(quoted|\b(on|in|under|above|below|next\ to)\ (the|this|that|my)\b) )\b
        """, Spaced)]
    private static partial Regex Phrase();

    /// <summary>An order without a verb: "logo a bit smaller", "bigger title", "less text", or a complaint that says it: "the text is too small".</summary>
    [GeneratedRegex("""
        ^\W*((a\ (bit|little|lot)|much|slightly|even)\ )*(
            (bigger|smaller|larger|wider|narrower|taller|shorter|longer|thicker|thinner|bolder|lighter|darker|brighter|higher|lower|closer|tighter|rounder)\b
            | (more|less|fewer)\ (\w+\ )?(text|words|space|spacing|padding|margin|contrast|bullets|lines)\b )
        | ^\W*(\w+\ ){1,5}(bigger|smaller|larger|wider|narrower|taller|shorter|longer|thicker|thinner|bolder|lighter|darker|brighter|higher|lower|tighter|rounder|in\ (bold|italics?|caps|uppercase|lowercase|red|orange|yellow|green|blue|purple|pink|black|white|gr[ae]y|brown))\W*(please|pls)?\W*$
        | ^\W*(the|this|that|these|those|my|it)\b.*('s|\ is|\ are|\ looks?|\ seems?|\ feels?)\ (\w+\ )?too\ (small|big|large|wide|narrow|long|short|tall|high|low|close|far|dark|light|bright|thick|thin|tight|loose|faint|pale)\b
        """, Spaced)]
    private static partial Regex Shorthand();

    [GeneratedRegex("""
        step[\ -]by[\ -]step | \b(walk|guide|talk|take)\ me\ through | \bguide\ me\b | \bwalk\ me\b | \b(show|teach)\ me\ how\b
        | \bwhere\ (do|can|should|would|could)\ (i|we)\b (?!\ (improve|start|focus|fix)\b) | \b(find|locate)\ (the|a)\ .{1,40}\b(button|menu|option|options|tool|setting|settings|panel|tab|command|shortcut|icon)\b | \bwhere('s|\ is|\ are)\ .{1,40}\ (button|menu|option|options|tool|setting|settings|panel|tab|command|shortcut|icon)\b
        | \b(what|which)\ (\w+\ )?(do|should)\ i\ (click|press|select|open)\b | \bwhat('s|\ is)\ the\ (shortcut|next\ step)\b
        """, Spaced)]
    private static partial Regex Guidance();

    [GeneratedRegex(@"(?:\bhow (?:(?:do|can|could|would|does) (?:i|we|you|one)|to|do you)|\b(?:way|steps) to) (?<rest>.*)")]
    private static partial Regex HowTo();

    [GeneratedRegex("^(go about |actually |quickly |just |easily )+")]
    private static partial Regex GoAbout();

    /// <summary>The goal is a quality, so the question is what to change rather than where to click.</summary>
    [GeneratedRegex(@"\b(better|nicer|good|great|professional|readable|legible|clearer|cleaner|balanced|consistent|modern|appealing|attractive|engaging|stand out|pop|feel|look|less|more)\b")]
    private static partial Regex Vague();

    /// <summary>A whole new design or picture, which is advice or a generated picture rather than a change to the open file.</summary>
    [GeneratedRegex("""
        ^\W*\w+\ (me\ |us\ )?(a|an|some|several|two|three|a\ few|new)\ ([\w-]+\ ){0,4}
            (poster|logo|illustration|drawing|painting|character|texture|pattern|icon|icons|sprite|wireframe|prototype|flyer|banner|invitation|mockup|infographic|presentation|deck|website|palette|moodboard|user\ flow|outline|suggestions?|ideas?|options|variations)\b
        | \b(into|as)\ (a|an|some)\ ([\w-]+\ ){0,3}(poster|logo|illustration|painting|drawing|wireframe|prototype|flyer|banner|infographic|presentation|deck|vector|pattern|story)\b
        | ^\W*\w+\ (me|us)\b
        """, Spaced)]
    private static partial Regex NewPicture();

    /// <summary>Pixels inside a photo need a generated picture; moving or resizing the photo itself is an edit.</summary>
    [GeneratedRegex("""
        ^\W*( (remove|erase|delete|replace|fix|clean|swap|extend|change)\b .* \b( (in|from|inside)\ (this|the|my|that)\ | background\ (of|in|from|behind)\ (this|the|my|that)\ )(\w+\ )?(photo|photograph|picture|image|selfie|portrait)
            | (sharpen|blur|brighten|soften|smooth)\b .* \b(photo|photograph|picture|image|selfie|portrait) )\b
        """, Spaced)]
    private static partial Regex InsidePhoto();

    /// <summary>A question about the words themselves, or verbs that are nouns here, as in "color theory" or "space between the cards is odd".</summary>
    [GeneratedRegex("""
        ^\W*translate\ quoted | ^\W*\w+\ (palettes?|schemes?|theory|wheel|ideas?|codes?|of|is|are|was|between|around|looks?|feels?|seems?|pinterest)\b
        """, Spaced)]
    private static partial Regex NotAnOrder();

    [GeneratedRegex(@"\b(slides?|titles?|subtitles?|headlines?|headings?|text|box(es)?|shapes?|tables?|charts?|graphs?|buttons?|lines?|arrows?|circles?|rectangles?|squares?|triangles?|columns?|rows?|sections?|frames?|layers?|cubes?|spheres?|cylinders?|planes?|objects?|materials?|lights?|cameras?|bullets?|lists?|footers?|headers?|captions?|borders?|copy|copies|duplicates?)\b")]
    private static partial Regex Part();

    [GeneratedRegex("""
        usability | accessib(le|ility) | poorly\ designed | \bcritique | \bfeedback\b | \bhonest\ opinion | \b(review|evaluate|assess|rate|judge|audit|roast|analy[sz]e)\ (this|my|the|these|our|it)\b
        | \b(layouts?|designs?|compositions?)\ (ideas|options|suggestions|alternatives|variations) | \b(ideas|options|suggestions|alternatives)\ (for|to)\ .{0,30}\b(layouts?|designs?|improv\w+)\b
        | \b(other|different|alternative|better|new)\ (layouts|compositions|ways\ to\ (arrange|lay\ out))\b
        | \bwhat('s|\ is|\ looks|\ feels)\ (\w+\ )?(wrong|off|missing|bad|weak|confusing)\b | \bwhat\ do\ you\ think\b | \bhow\ (does|do)\ (this|it|these|my|the)\b.{0,30}\blook\b
        | \b(what|which\ \w+|where)\ (should|could|can|would|needs?\ to)\ (i|we|you|be)\b .{0,12}\b(improved?|fix(ed)?|changed?|better)\b | \b(how|what)\b .*\bimprove | \bwhere\b .{0,20}\bimprove | \b(does|do)\ (this|it|these)\ (\w+\ )?(work\b(?!\ (in|with|on)\b) | look\b)
        | \bmake\ (this|it)\ better | \bhow\b .*\bmake\ (this|it|these|my|the)\b .*\b(better|nicer|good|great|professional|readable|legible|clearer|cleaner|balanced|consistent|modern|appealing|attractive|engaging|stand\ out|pop|less\ \w+|more\ \w+)\b
        | \b(any|find|spot|see|show\ me|list|check)\b .{0,20}\b(problems?|issues?|mistakes?|flaws?|errors?|weak(nesses|\ spots))\b
        | \b(why|is|are|looks?|feels?|seems?)\b .{0,50}\b(cluttered|messy|busy|unbalanced|amateur(ish)?|ugly|unprofessional|crowded|boring|bland|confusing|too\ much)\b
        | \bcolou?r\ palette | \b(suggest|recommend|need|want|what|which|give\ me|pick|choose)\b .{0,30}\b(palettes?\b(?!\ is) | colou?rs\ (should|would|could|go|goes|work|suit|fit|match|for|to\ use)\b)
        """, Spaced)]
    private static partial Regex Review();
}
