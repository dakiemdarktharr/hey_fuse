namespace Fuse.Brain;

/// <summary>
/// What keeps a page from looking machine-made, for every page Fuse draws, so nobody has to ask for it. Where each rule comes from, with
/// the measurements, is in the project notes ("Slop design rules"). What code can see is also checked after drawing: SlopCheck in Fuse.Design.
/// </summary>
internal static class Taste
{
    public const string Rules = """
        Before drawing, settle these silently, from the product itself (its material, tools, places, words), never from habit:
        - 4 to 6 colours by hex, one of them for actions only. - One or two type families, clearly different in role. - One idea that would make no sense on any other product's page.
        Then ask of each choice: would I have done this for any similar page? If yes, choose again. Swap a rival's name into the headline: if it still fits, write a truer one.

        Words, the first thing that gives a page away. Every line must tell the reader something the things around it do not:
        - No label over a heading: no small caps, no kicker, no section name, no "01". The heading says it.
        - A heading stands alone unless the next line adds a fact. At most one heading in three has a line under it, and never one that says the heading again.
        - The opening is one headline, at most one sentence, and one action. No badge or pill above it, no reassurance under the button.
        - No caption that explains the picture beside it, no helper line, no status dot, no "A · B · C" lines, no slogan in the footer.
        - Say each thing once on the page. If a line can go and nothing is lost, it goes.
        - Write how it works, not only the gain: a real object, a real step, a real number the user gave. Headings are plain sentences or names, sentence case.
        - None of these: "not X, but Y", "Not X. Y.", rows of two or three short slogans, em dashes, "Elevate", "Seamless", "Unleash", "Supercharge", "Effortless", "Powerful", "All-in-one", "Get started", "Learn more". A button names what happens: "Download for Windows".
        - Never invent customers, numbers, quotes, ratings, awards or logos. Without proof there is no proof section.
        - A fact only the user can know and has not given (an address, a date, a price, an email, a person's name) stands as a plain gap in square brackets, such as "[address]", outside the pictured interface. Use few.

        Look:
        - Not the old default: purple or indigo, gradients, glow, glass, blobs, grid backdrops, emoji.
        - Nor the new default: cream paper with a serif headline and terracotta; near-black with one acid accent; hairline newspaper columns; one headline word in italic or in the accent colour; monospace labels.
        - Not from habit: Inter, Geist, Roboto, Poppins, Space Grotesk, Instrument Serif, Fraunces, Playfair Display. Google Fonts has a thousand others; take one that suits the subject.
        - Content stands on the page, grouped by space. A box only for what is truly an object, such as the product's own window. Never a box in a box, never a row of equal cards with icon, title and two lines.
        - No coloured stripe along a card, no arrows after link or button words, no numbered steps unless order matters, no row of big figures.
        - Sections differ in shape because their content differs. Not everything centred, not one radius everywhere; most things need no shadow and no radius.
        - Few text sizes, far apart: body 16 to 20, the headline at least three times that. Contrast at least 4.5:1. A strict grid and one spacing scale; a heading stands closer to its own content than to what came before.
        - Show the product at work: a believable piece of its interface with real content, large.

        What the user asks for goes before all of this. If they want purple, cards or a badge, they get it, done well.
        """;
}
