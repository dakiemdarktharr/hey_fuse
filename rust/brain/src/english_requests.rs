//! Reads an English request by its shape: asking how to do something is guidance, an order to change something is an edit, and a
//! sentence that opens like a question is never an edit. Unclear orders lean towards an edit, because the user still approves the plan.

use std::sync::LazyLock;

use fuse_contracts::RequestKind;
use regex::Regex;

const CHANGES: &str = "make change move resize rename replace swap switch remove delete erase add insert put place position align center centre \
    rotate flip crop scale enlarge shrink increase decrease reduce shorten lengthen extend stretch widen narrow rewrite \
    reword rephrase translate simplify fix correct update edit adjust tweak set turn recolor recolour color colour paint \
    fill bold italicize underline group ungroup duplicate copy merge split combine hide unhide bring send raise lower drag \
    push pull nudge shift space distribute round lighten darken brighten soften sharpen blur trim cut clean tidy organize \
    organise rearrange reorder sort apply use convert redesign restyle redo remake rework improve polish give match \
    capitalize animate straighten spread double halve tighten loosen separate connect link format fit lock unlock bevel \
    extrude mirror smooth bump drop ditch relocate modify alter restore wrap number indent label justify";
/// Orders that make something new. They change the document only when they name a part of one.
const CREATES: &str = "create draw build generate start";
/// Other things people do inside a design app, which someone can ask how to do.
const APP_STEPS: &str = "select open close save export import install find undo zoom print share record preview enable disable get";
/// "How do I improve this?" wants an opinion, not the next button to press.
const JUDGEMENTS: &str = "fix correct improve polish simplify redesign rework redo remake restyle";

fn has(words: &str, word: &str) -> bool {
    words.split(' ').any(|w| w == word)
}

pub fn route(said: &str) -> RequestKind {
    let text = without_quotes(said);
    let text = text.as_str();
    if GUIDANCE.is_match(text)
        || found_without(&WHERE_DO_I, text, &OPINION)
        || HOW_TO.captures_iter(text).any(|how| asks_for_steps(&how["rest"]))
    {
        RequestKind::LiveGuidance
    } else if sentences(text).any(is_edit) {
        RequestKind::EditPlan
    } else if is_review(text) {
        RequestKind::RegionSuggestions
    } else {
        RequestKind::Question
    }
}

/// Whether something is found that this does not follow.
fn found_without(what: &Regex, text: &str, next: &Regex) -> bool {
    what.find_iter(text).any(|found| !next.is_match(&text[found.end()..]))
}

/// Words in quotes are the user's copy, not part of the order.
pub fn without_quotes(said: &str) -> String {
    let said = said.replace('’', "'");
    let (mut text, mut at, mut is_after_word) = (String::with_capacity(said.len()), 0, false);
    while let Some(c) = said[at..].chars().next() {
        let after = at + c.len_utf8();
        let closing = match c {
            '"' => Some('"'),
            '“' => Some('”'),
            // An apostrophe inside a word is no quote.
            '\'' if !is_after_word => Some('\''),
            _ => None,
        };
        let end = closing.and_then(|closing| {
            let end = after + said[after..].find(closing)? + closing.len_utf8();
            (closing != '\'' || !said[end..].starts_with(is_word)).then_some(end)
        });
        is_after_word = is_word(c);
        match end {
            Some(_) => text.push_str("quoted"),
            None => text.push(c),
        }
        at = end.unwrap_or(after);
    }
    text
}

fn is_word(c: char) -> bool {
    static WORD: LazyLock<Regex> = LazyLock::new(|| regex(r"\w"));
    WORD.is_match(c.encode_utf8(&mut [0; 4]))
}

/// Cut where a sentence ends: at its marks, when a space or nothing follows them, so "12.5" stays whole.
fn sentences(text: &str) -> impl Iterator<Item = &str> {
    static MARKS: LazyLock<Regex> = LazyLock::new(|| regex(r"[.!?;\n]+"));
    let mut start = 0;
    let mut marks = MARKS.find_iter(text);
    let mut is_over = false;
    std::iter::from_fn(move || {
        if is_over {
            return None;
        }
        for mark in marks.by_ref() {
            let is_followed = text[mark.end()..].chars().next().is_none_or(char::is_whitespace);
            // A line break among the marks is a space after the ones before it.
            let end = if is_followed { mark.end() } else { mark.start() + mark.as_str().rfind('\n').unwrap_or(0) };
            if end > mark.start() {
                let sentence = &text[start..mark.start()];
                start = end;
                return Some(sentence);
            }
        }
        is_over = true;
        Some(&text[start..])
    })
}

fn asks_for_steps(rest: &str) -> bool {
    let verb = verb(&GO_ABOUT.replace(rest, ""));
    (has(CHANGES, &verb) || has(CREATES, &verb) || has(APP_STEPS, &verb))
        && !has(JUDGEMENTS, &verb)
        && !NEW_PICTURE.is_match(rest)
        && !VAGUE.is_match(rest)
}

fn is_edit(sentence: &str) -> bool {
    let said = OPENING.replace(sentence, "");
    if CORRECTION.is_match(&said) {
        return true;
    }
    if is_question(&said) {
        return false;
    }
    WISH.is_match(&said) || CLAUSES.split(&said).any(|clause| is_order(&OPENING.replace(clause, "")))
}

fn is_question(said: &str) -> bool {
    QUESTION.is_match(said)
        || ASKS_WHETHER.find(said).is_some_and(|asks| {
            let rest = &said[asks.end()..];
            !CHANGED.is_match(rest.split('\n').next().unwrap_or(rest))
        })
}

fn is_order(clause: &str) -> bool {
    let verb = verb(clause);
    if has(CREATES, &verb) {
        PART.is_match(clause) && !NEW_PICTURE.is_match(clause)
    } else if has(CHANGES, &verb) {
        !NOT_AN_ORDER.is_match(clause) && !NEW_PICTURE.is_match(clause) && !INSIDE_PHOTO.is_match(clause)
    } else {
        PHRASE.is_match(clause) || SHORTHAND.is_match(clause)
    }
}

fn is_review(text: &str) -> bool {
    REVIEW.is_match(text)
        || DOES_THIS_WORK.iter().any(|works| found_without(works, text, &WHERE_IT_WORKS))
        || PALETTE.find_iter(text).any(|p| !text[p.end()..].starts_with(" is") && WANTED.is_match(&text[..p.start()]))
}

/// The first word, with "making" read as "make" and "cropping" as "crop".
fn verb(text: &str) -> String {
    let word = FIRST_WORD.captures(text).map_or("", |found| found.get(1).map_or("", |word| word.as_str()));
    let Some(stem) = word.strip_suffix("ing").filter(|stem| stem.len() >= 3) else { return word.into() };
    // Only letters from a to z, so bytes are letters.
    let end = stem.as_bytes();
    if has(CHANGES, stem) {
        stem.into()
    } else if end[end.len() - 1] == end[end.len() - 2] {
        stem[..stem.len() - 1].into()
    } else {
        format!("{stem}e")
    }
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

static CLAUSES: LazyLock<Regex> = LazyLock::new(|| regex(r"\s*[,:]\s*|\s+-+\s+|\s+(?:and|then|but|so)\s+"));

static FIRST_WORD: LazyLock<Regex> = LazyLock::new(|| regex(r"^\W*([a-z]+)"));

/// Politeness and lead-ins before the actual order.
static OPENING: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?x) ^(\W* (
            (hey|hi|hello|ok|okay|yes|yeah|no|well|now|please|pls|just|also|maybe|perhaps|fuse|first|next|finally|actually|instead|and|then|but|so|quickly|simply|kindly|try|i\ think|i\ guess)\b (\ to\b)?
            | (can|could|would|will|can't|couldn't|won't)\ (you|we|u)\b (\ (help\ me|mind|be\ able)\b)? (\ to\b)?
            | (can|could|may)\ i\ (have|get)\b
            | (i|we)('d|\ would)?\ (want|need|like|love|wish|prefer)\ (you\ )?to\b
            | (is|would)\ it\ (be\ )?possible\ to\b | why\ (don't|not)\ (you|we)?\b | why\ not\b | (how|what)\ about\b
            | let's\b | let\ us\b | help\ (me|us)\b (\ to\b)? | go\ ahead\ and\b | (you|we)\ (should|can|could|need\ to|have\ to)\b | time\ to\b
        ))+\W*",
    )
});

static CORRECTION: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^\W*(that('s| is|s)? |it('s| is) |still )*(not (quite |really )?right|wrong)\b"));

/// A sentence that opens like a question. The ones with "can you" and the like are in [`ASKS_WHETHER`].
static QUESTION: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?x) ^\W*( (what|which|who|whose|whom|why|where|how)\b | when\ (is|are|was|were|do|does|did|should|will|can)\b
            | (is|are|was|were|am|does|did|has|should|may|might|isn't|aren't|doesn't|don't\ you|shouldn't)\b
            | have\ (i|you|we|they)\b )
        | \b(tell|explain|know|wonder|wondering|understand|not\ sure|unsure|curious|ask|asking)\b .{0,20} \b(what|which|why|how|if|whether|where|when)\b",
    )
});

/// "Can the badge ..." is a question, unless [`CHANGED`] follows.
static ASKS_WHETHER: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?x) ^\W*((do|can|could|would|will|shall|must)\ (i|you|we|they|he|she|it|this|that|these|those|the|my|there|people|anyone)\b)")
});

static CHANGED: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?x) \bbe\ (a\ (bit|little)\ )?(much\ )?(\w+er|more|less|moved|made|changed|in|on|at)\b"));

/// An order said as a wish: "the logo should be on the left", "I want the title bigger".
static WISH: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?x) \b(should|must|needs?\ to|ha(s|ve)\ to|ought\ to|(want|like|need|prefer|wish)\b.{1,60}\bto)\ (not\ )?(be|go|have|say|use|read|look|match|sit|stand|start|end|move)\b
        | ^\W*(can|could|would)\b .*\bbe\b
        | \b(want|like|need|needs|prefer|wish|rather\ have)\ (the|this|that|these|those|my|our|it|them|all|every|a|an|less|more|fewer)\b .*
          \b(bigger|smaller|larger|wider|narrower|taller|shorter|longer|thicker|thinner|bolder|lighter|darker|brighter|higher|lower|closer|tighter|rounder|cent(er|re)(ed|d)?|aligned|bold|left|right|top|bottom|gone|removed|red|orange|yellow|green|blue|purple|pink|black|white|gr[ae]y|brown|text|spacing|space|padding|margins?|contrast)\b",
    )
});

/// Orders whose first word alone says too little: "get rid of", "take out", "go with", "write ... on the button".
static PHRASE: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?x) ^\W*( get\ (rid\ of | (the|this|that|these|those|it|them|my)\b.*\b(out|off|away|bigger|smaller|closer|aligned|to)) | take\b.*\b(out|off|away|down) | (go|switch)\ (with|for)\ (a|an|the)
            | line\b.*\bup | tone\ (it|this|that|the|down)\b | (have|lose|pick\ up|match|make\ sure)\ (the|all|every|this|that|these|those|it|them|my) | (write|type|say)\ .*(quoted|\b(on|in|under|above|below|next\ to)\ (the|this|that|my)\b) )\b",
    )
});

/// An order without a verb: "logo a bit smaller", "bigger title", "less text", or a complaint that says it: "the text is too small".
static SHORTHAND: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?x) ^\W*((a\ (bit|little|lot)|much|slightly|even)\ )*(
            (bigger|smaller|larger|wider|narrower|taller|shorter|longer|thicker|thinner|bolder|lighter|darker|brighter|higher|lower|closer|tighter|rounder)\b
            | (more|less|fewer)\ (\w+\ )?(text|words|space|spacing|padding|margin|contrast|bullets|lines)\b )
        | ^\W*(\w+\ ){1,5}(bigger|smaller|larger|wider|narrower|taller|shorter|longer|thicker|thinner|bolder|lighter|darker|brighter|higher|lower|tighter|rounder|in\ (bold|italics?|caps|uppercase|lowercase|red|orange|yellow|green|blue|purple|pink|black|white|gr[ae]y|brown))\W*(please|pls)?\W*$
        | ^\W*(the|this|that|these|those|my|it)\b.*('s|\ is|\ are|\ looks?|\ seems?|\ feels?)\ (\w+\ )?too\ (small|big|large|wide|narrow|long|short|tall|high|low|close|far|dark|light|bright|thick|thin|tight|loose|faint|pale)\b",
    )
});

static GUIDANCE: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?x) step[\ -]by[\ -]step | \b(walk|guide|talk|take)\ me\ through | \bguide\ me\b | \bwalk\ me\b | \b(show|teach)\ me\ how\b
        | \b(find|locate)\ (the|a)\ .{1,40}\b(button|menu|option|options|tool|setting|settings|panel|tab|command|shortcut|icon)\b | \bwhere('s|\ is|\ are)\ .{1,40}\ (button|menu|option|options|tool|setting|settings|panel|tab|command|shortcut|icon)\b
        | \b(what|which)\ (\w+\ )?(do|should)\ i\ (click|press|select|open)\b | \bwhat('s|\ is)\ the\ (shortcut|next\ step)\b",
    )
});

static HOW_TO: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?:\bhow (?:(?:do|can|could|would|does) (?:i|we|you|one)|to|do you)|\b(?:way|steps) to) (?<rest>.*)"));

static GO_ABOUT: LazyLock<Regex> = LazyLock::new(|| regex(r"^(go about |actually |quickly |just |easily )+"));

/// The goal is a quality, so the question is what to change rather than where to click.
static VAGUE: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"\b(better|nicer|good|great|professional|readable|legible|clearer|cleaner|balanced|consistent|modern|appealing|attractive|engaging|stand out|pop|feel|look|less|more)\b",
    )
});

/// A whole new design or picture, which is advice or a generated picture rather than a change to the open file.
static NEW_PICTURE: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?x) ^\W*\w+\ (me\ |us\ )?(a|an|some|several|two|three|a\ few|new)\ ([\w-]+\ ){0,4}
            (poster|logo|illustration|drawing|painting|character|texture|pattern|icon|icons|sprite|wireframe|prototype|flyer|banner|invitation|mockup|infographic|presentation|deck|website|palette|moodboard|user\ flow|outline|suggestions?|ideas?|options|variations)\b
        | \b(into|as)\ (a|an|some)\ ([\w-]+\ ){0,3}(poster|logo|illustration|painting|drawing|wireframe|prototype|flyer|banner|infographic|presentation|deck|vector|pattern|story)\b
        | ^\W*\w+\ (me|us)\b",
    )
});

/// Pixels inside a photo need a generated picture; moving or resizing the photo itself is an edit.
static INSIDE_PHOTO: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?x) ^\W*( (remove|erase|delete|replace|fix|clean|swap|extend|change)\b .* \b( (in|from|inside)\ (this|the|my|that)\ | background\ (of|in|from|behind)\ (this|the|my|that)\ )(\w+\ )?(photo|photograph|picture|image|selfie|portrait)
            | (sharpen|blur|brighten|soften|smooth)\b .* \b(photo|photograph|picture|image|selfie|portrait) )\b",
    )
});

/// A question about the words themselves, or verbs that are nouns here, as in "color theory" or "space between the cards is odd".
static NOT_AN_ORDER: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?x) ^\W*translate\ quoted | ^\W*\w+\ (palettes?|schemes?|theory|wheel|ideas?|codes?|of|is|are|was|between|around|looks?|feels?|seems?|pinterest)\b",
    )
});

static PART: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"\b(slides?|titles?|subtitles?|headlines?|headings?|text|box(es)?|shapes?|tables?|charts?|graphs?|buttons?|lines?|arrows?|circles?|rectangles?|squares?|triangles?|columns?|rows?|sections?|frames?|layers?|cubes?|spheres?|cylinders?|planes?|objects?|materials?|lights?|cameras?|bullets?|lists?|footers?|headers?|captions?|borders?|copy|copies|duplicates?)\b",
    )
});

static REVIEW: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?x) usability | accessib(le|ility) | poorly\ designed | \bcritique | \bfeedback\b | \bhonest\ opinion | \b(review|evaluate|assess|rate|judge|audit|roast|analy[sz]e)\ (this|my|the|these|our|it)\b
        | \b(layouts?|designs?|compositions?)\ (ideas|options|suggestions|alternatives|variations) | \b(ideas|options|suggestions|alternatives)\ (for|to)\ .{0,30}\b(layouts?|designs?|improv\w+)\b
        | \b(other|different|alternative|better|new)\ (layouts|compositions|ways\ to\ (arrange|lay\ out))\b
        | \bwhat('s|\ is|\ looks|\ feels)\ (\w+\ )?(wrong|off|missing|bad|weak|confusing)\b | \bwhat\ do\ you\ think\b | \bhow\ (does|do)\ (this|it|these|my|the)\b.{0,30}\blook\b
        | \b(what|which\ \w+|where)\ (should|could|can|would|needs?\ to)\ (i|we|you|be)\b .{0,12}\b(improved?|fix(ed)?|changed?|better)\b | \b(how|what)\b .*\bimprove | \bwhere\b .{0,20}\bimprove | \b(does|do)\ (this|it|these)\ (\w+\ )?look\b
        | \bmake\ (this|it)\ better | \bhow\b .*\bmake\ (this|it|these|my|the)\b .*\b(better|nicer|good|great|professional|readable|legible|clearer|cleaner|balanced|consistent|modern|appealing|attractive|engaging|stand\ out|pop|less\ \w+|more\ \w+)\b
        | \b(any|find|spot|see|show\ me|list|check)\b .{0,20}\b(problems?|issues?|mistakes?|flaws?|errors?|weak(nesses|\ spots))\b
        | \b(why|is|are|looks?|feels?|seems?)\b .{0,50}\b(cluttered|messy|busy|unbalanced|amateur(ish)?|ugly|unprofessional|crowded|boring|bland|confusing|too\ much)\b
        | \bcolou?r\ palette | \b(suggest|recommend|need|want|what|which|give\ me|pick|choose)\b .{0,30}\b(colou?rs\ (should|would|could|go|goes|work|suit|fit|match|for|to\ use)\b)",
    )
});

/// "Where do I ..." asks for steps, unless it goes on like [`OPINION`].
static WHERE_DO_I: LazyLock<Regex> = LazyLock::new(|| regex(r"\bwhere (do|can|should|would|could) (i|we)\b"));
static OPINION: LazyLock<Regex> = LazyLock::new(|| regex(r"^ (improve|start|focus|fix)\b"));

/// "Does this work?" asks for a review, "does this work in Figma?" does not. The word between is optional, so both ways are tried.
static DOES_THIS_WORK: LazyLock<[Regex; 2]> =
    LazyLock::new(|| [regex(r"\b(does|do) (this|it|these) work\b"), regex(r"\b(does|do) (this|it|these) \w+ work\b")]);
static WHERE_IT_WORKS: LazyLock<Regex> = LazyLock::new(|| regex(r"^ (in|with|on)\b"));

/// "Which palette fits" asks for one, "what a palette is" does not.
static PALETTE: LazyLock<Regex> = LazyLock::new(|| regex(r"\bpalettes?\b"));
static WANTED: LazyLock<Regex> = LazyLock::new(|| regex(r"\b(suggest|recommend|need|want|what|which|give me|pick|choose)\b.{0,30}\z"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_are_left_out_and_apostrophes_are_not() {
        assert_eq!(without_quotes("say \"a b\" and “c” or 'd e'."), "say quoted and quoted or quoted.");
        assert_eq!(without_quotes("don’t touch the user's 'x'y"), "don't touch the user's 'x'y");
        assert_eq!(without_quotes("an open \"quote"), "an open \"quote");
    }

    #[test]
    fn sentences_end_at_marks_before_a_space() {
        let cut = |text| sentences(text).collect::<Vec<_>>();
        assert_eq!(cut("set 12.5 now. then?! stop"), ["set 12.5 now", " then", " stop"]);
        assert_eq!(cut("a.\nb\nc."), ["a", "\nb\nc", ""]);
        assert_eq!(cut(""), [""]);
    }
}
