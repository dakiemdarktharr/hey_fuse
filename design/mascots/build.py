"""Draws the three mascot directions, one SVG per visible MascotMood.

    python design/mascots/build.py

Only paths, ellipses and strokes are used (no filters or masks), so the chosen
mascot can be converted to WPF geometry without losing anything.
"""
from math import cos, pi, sin
from pathlib import Path

MOODS = ["idle", "listening", "thinking", "talking", "pointing", "happy", "confused"]
HERE = Path(__file__).parent

MOTION = """<style>
@media (prefers-reduced-motion: no-preference){
.bob{animation:bob 2.4s ease-in-out infinite}
.pulse{animation:pulse 1s ease-in-out infinite;transform-box:fill-box;transform-origin:center}
.chew{animation:chew .42s ease-in-out infinite alternate;transform-box:fill-box;transform-origin:top}
.look{animation:look 2.2s ease-in-out infinite}
.hop{animation:hop .7s ease-in-out infinite alternate}
.run{animation:run .9s linear infinite}
@keyframes bob{50%{transform:translateY(-2px)}}
@keyframes pulse{50%{transform:scale(1.06)}}
@keyframes chew{to{transform:scaleY(.45)}}
@keyframes look{50%{transform:translateX(-4px)}}
@keyframes hop{to{transform:translateY(-5px)}}
@keyframes run{to{stroke-dashoffset:-9}}
}</style>"""


def svg(title, body):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" role="img">'
            f"<title>{title}</title>{MOTION}{body}</svg>\n")


def line(d, color, width, extra=""):
    return f'<path d="{d}" fill="none" stroke="{color}" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round" {extra}/>'


def outlined(d, fill, ink, round_=4, edge=6):
    """A filled shape with soft corners and an ink edge that survives at 32 px."""
    return (f'<path d="{d}" fill="{ink}" stroke="{ink}" stroke-width="{round_ + edge}" stroke-linejoin="round"/>'
            f'<path d="{d}" fill="{fill}" stroke="{fill}" stroke-width="{round_}" stroke-linejoin="round"/>')


def eyes(kind, x1, x2, y, ink, rx=4.6, ry=7.2):
    if kind == "smile":
        return "".join(line(f"M{x - 5} {y + 3}Q{x} {y - 6} {x + 5} {y + 3}", ink, 4) for x in (x1, x2))
    if kind == "uneven":
        return (f'<ellipse cx="{x1}" cy="{y}" rx="{rx + 1.4}" ry="{ry + 1.4}" fill="{ink}"/>'
                f'<ellipse cx="{x2}" cy="{y + 1}" rx="{rx - .8}" ry="{ry - 3}" fill="{ink}"/>'
                f'<circle cx="{x1 + 1.6}" cy="{y - 3}" r="2.1" fill="#fff"/>')
    dx, dy = {"up": (2, -4), "right": (4, 0), "wide": (0, 0)}.get(kind, (0, 0))
    grow = 1.4 if kind == "wide" else 0
    return "".join(
        f'<ellipse cx="{x + dx}" cy="{y + dy}" rx="{rx + grow}" ry="{ry + grow}" fill="{ink}"/>'
        f'<circle cx="{x + dx + 1.5}" cy="{y + dy - 2.8}" r="2" fill="#fff"/>' for x in (x1, x2))


# --- 1. Tia: a spark riding its own fuse -------------------------------------

def flame(cx, cy, w, tongues, scale=1.0):
    """Round where the cord enters, with uneven tongues of fire thrown up and sideways."""
    left, top, right = tongues
    pts = [(-w, 8), (-w - 7, left), (-w * .52, -13), (top, -40), (w * .42, -15), (w + 5, right), (w, 8)]
    p = [(cx + x * scale, cy + y * scale) for x, y in pts]
    r = w * scale
    d = f"M{p[0][0]:.1f} {p[0][1]:.1f}" + "".join(f"L{x:.1f} {y:.1f}" for x, y in p[1:])
    return d + f"C{cx + r:.1f} {cy + 25 * scale:.1f} {cx - r:.1f} {cy + 25 * scale:.1f} {p[0][0]:.1f} {p[0][1]:.1f}Z"


def tia(mood):
    ink, orange, core, cord = "#43160A", "#FF7417", "#FFC93C", "#F3E9DC"
    cx, cy = {"pointing": (62, 48), "happy": (50, 50), "confused": (38, 64), "thinking": (56, 48)}.get(mood, (54, 49))
    w, tongues = {
        "idle": (21, (-18, -3, -23)),
        "listening": (23, (-28, 0, -31)),
        "thinking": (20, (-14, -10, -22)),
        "talking": (22, (-20, 2, -25)),
        "pointing": (20, (-8, 16, -28)),
        "happy": (25, (-32, 0, -32)),
        "confused": (20, (-8, 8, -13)),
    }[mood]
    tail = {
        "idle": "M50 66C46 84 26 72 20 80C16 87 24 92 31 88",
        "listening": "M44 66C28 78 10 66 11 46C12 36 20 32 24 38",
        "thinking": "M50 66C46 86 18 68 16 80C15 92 38 93 37 82C36 75 27 75 27 81",
        "talking": "M50 66C44 84 30 70 22 78C16 86 24 92 31 88",
        "pointing": "M48 60C38 70 24 78 9 88",
        "happy": "M46 68C32 70 24 72 32 78C40 84 30 92 16 89",
        "confused": "M56 56C66 48 82 46 82 30C82 14 62 10 58 24",
    }[mood]
    head = flame(cx, cy, w, tongues)
    glow = flame(cx, cy + 3, w, tongues, .66)
    cord_svg = line(tail, ink, 12) + line(tail, cord, 6.5) + line(
        tail, "#B4552A", 6.5, 'stroke-dasharray="2.5 6.5" style="stroke-linecap:butt"' + (' class="run"' if mood == "thinking" else ""))
    look = {"listening": "wide", "thinking": "up", "pointing": "right", "happy": "smile", "confused": "uneven"}.get(mood, "open")
    face = eyes(look, cx - 8, cx + 8, cy + 1, ink)
    mouth = {
        "talking": f'<ellipse class="chew" cx="{cx}" cy="{cy + 12.5}" rx="4.6" ry="4.4" fill="{ink}"/>',
        "happy": f'<path d="M{cx - 7} {cy + 8}Q{cx} {cy + 19} {cx + 7} {cy + 8}Z" fill="{ink}"/>',
        "confused": line(f"M{cx - 5} {cy + 13}Q{cx - 1} {cy + 9} {cx + 5} {cy + 13}", ink, 3),
    }.get(mood, "")
    moving = {"idle": "bob", "listening": "pulse", "happy": "hop"}.get(mood, "")
    headsvg = (f'<g class="{moving}">' + outlined(head, orange, ink, 6, 6)
               + f'<path d="{glow}" fill="{core}" stroke="{core}" stroke-width="5" stroke-linejoin="round"/>{face}{mouth}</g>')
    # The cord is the question mark when confused, so the spark sits where its dot would be.
    return cord_svg + headsvg


# --- 2. Khung: a selection box that can be pulled out of shape ----------------

def khung(mood):
    ink, fill, light = "#3B0A26", "#F2408F", "#FFFFFF"
    corners = {
        "idle": [(22, 26), (74, 26), (74, 74), (22, 74)],
        "listening": [(14, 18), (82, 10), (72, 80), (24, 74)],
        "thinking": [(40, 12), (84, 36), (58, 82), (14, 56)],
        "talking": [(18, 30), (78, 30), (74, 78), (22, 78)],
        "pointing": [(24, 38), (87, 9), (74, 64), (12, 80)],
        "happy": [(14, 24), (82, 24), (72, 72), (24, 72)],
        "confused": [(20, 34), (66, 18), (82, 76), (28, 68)],
    }[mood]
    a, b, c, d = corners
    if mood == "happy":
        shape = f"M{a[0]} {a[1]}Q48 38 {b[0]} {b[1]}Q80 52 {c[0]} {c[1]}Q48 86 {d[0]} {d[1]}Q16 52 {a[0]} {a[1]}Z"
    else:
        shape = "M" + "L".join(f"{x} {y}" for x, y in corners) + "Z"
    cx, cy = sum(p[0] for p in corners) / 4, sum(p[1] for p in corners) / 4
    look = {"listening": "wide", "thinking": "up", "pointing": "right", "happy": "smile", "confused": "uneven"}.get(mood, "open")
    ey = cy - (5 if mood in ("talking", "happy") else 2)
    face = eyes(look, cx - 10, cx + 10, ey, ink, 5, 8)
    mouth = {
        "talking": f'<rect class="chew" x="{cx - 8}" y="{cy + 8}" width="16" height="10" fill="{ink}"/>',
        "happy": f'<path d="M{cx - 9} {cy + 7}Q{cx} {cy + 21} {cx + 9} {cy + 7}Z" fill="{ink}"/>',
        "confused": line(f"M{cx - 7} {cy + 15}L{cx} {cy + 11}L{cx + 8} {cy + 15}", ink, 3.4),
    }.get(mood, "")
    size = 13
    handles = "".join(
        f'<rect x="{x - size / 2}" y="{y - size / 2}" width="{size}" height="{size}" fill="{light}" stroke="{ink}" stroke-width="3.6"/>'
        for x, y in corners)
    moving = {"idle": "bob", "listening": "pulse", "happy": "hop", "thinking": "look"}.get(mood, "")
    return f'<g class="{moving}">' + outlined(shape, fill, ink, 1, 7) + face + mouth + handles + "</g>"


# --- 3. Tắc Kè: a chameleon whose eyes look two ways and whose tongue points ---

def tacke(mood):
    ink, skin, belly, crest = "#10301F", "#45C46B", "#C9F07A", "#1F8F5F"
    body = {
        "pointing": "M26 62C22 44 34 32 46 30L48 17C60 18 72 30 74 43C74 52 66 56 58 56C54 66 44 70 36 68C30 67 27 65 26 62Z",
        "listening": "M30 62C26 42 40 28 52 26L53 9C68 14 84 28 86 42C86 51 76 56 66 55C62 65 50 70 40 68C34 67 31 65 30 62Z",
    }.get(mood, "M30 62C26 44 40 31 52 29L55 16C68 18 84 31 86 44C86 53 76 57 66 56C62 66 50 70 40 68C34 67 31 65 30 62Z")
    tail = {
        "happy": "M36 60C20 58 10 46 18 36C25 28 37 35 32 43C28 48 22 45 24 41",
        "listening": "M36 62C20 64 10 54 14 44C17 37 26 38 26 45",
        "confused": "M36 62C24 60 24 74 14 70C6 66 10 58 14 60",
        "pointing": "M32 62C16 64 8 74 14 82C20 89 31 84 29 77C27 72 21 74 22 78",
    }.get(mood, "M36 62C20 62 10 72 15 81C21 90 34 85 32 77C30 71 22 73 23 78")
    s = -10 if mood == "pointing" else 0
    legs = f"M{46 + s * .5} 66L{43 + s * .5} 80L{49 + s * .5} 82M{62 + s} 60L{64 + s} 78L{71 + s} 80"
    ex, ey = 66 + s, 40
    px, py = {"thinking": (0, -5), "confused": (-4, 4), "pointing": (4, 1), "listening": (2, 0)}.get(mood, (2.5, 1))
    qx, qy = {"thinking": (0, -3), "confused": (3, -3), "pointing": (3, 0)}.get(mood, (1.5, 0))
    r = 13.5 if mood == "listening" else 12
    far = (f'<circle cx="{ex + 14}" cy="{ey - 16}" r="8" fill="{crest}" stroke="{ink}" stroke-width="3.4"/>'
           f'<circle cx="{ex + 14}" cy="{ey - 16}" r="4.6" fill="#fff"/><circle cx="{ex + 15 + qx * .6}" cy="{ey - 18 + qy * .6}" r="2.8" fill="{ink}"/>')
    if mood == "happy":
        near = (f'<circle cx="{ex}" cy="{ey}" r="{r}" fill="{belly}" stroke="{ink}" stroke-width="3.4"/>'
                + line(f"M{ex - 6} {ey + 3}Q{ex} {ey - 7} {ex + 6} {ey + 3}", ink, 4))
        far = f'<circle cx="{ex + 14}" cy="{ey - 16}" r="8" fill="{crest}" stroke="{ink}" stroke-width="3.4"/>'
    else:
        near = (f'<circle cx="{ex}" cy="{ey}" r="{r}" fill="{belly}" stroke="{ink}" stroke-width="3.4"/>'
                f'<circle cx="{ex}" cy="{ey}" r="{r - 4}" fill="#fff"/><g class="{"look" if mood == "thinking" else ""}">'
                f'<circle cx="{ex + px * .7}" cy="{ey + py * .7}" r="5" fill="{ink}"/></g>')
    mouth = {
        "talking": f'<g class="chew"><path d="M67 54Q79 55 87 46Q90 62 75 64Z" fill="{ink}" stroke="{ink}" stroke-width="3" stroke-linejoin="round"/><ellipse cx="77" cy="59.5" rx="4.5" ry="2.6" fill="#FF6B8B"/></g>',
        "pointing": line("M68 50Q80 50 89 34", ink, 8) + line("M68 50Q80 50 89 34", "#FF6B8B", 4)
                    + f'<circle cx="89" cy="32" r="5" fill="#FF6B8B" stroke="{ink}" stroke-width="2.6"/>',
        "confused": line("M74 55Q78 51 83 54", ink, 3),
        "happy": line("M70 54Q80 56 85 46", ink, 3.4),
    }.get(mood, line("M73 54Q80 54 84 49", ink, 3))
    bands = line("M40 45Q44 54 41 64", crest, 5) + line("M51 38Q54 50 51 62", crest, 5)
    if mood == "pointing":
        bands = line("M36 45Q40 54 37 64", crest, 5) + line("M46 40Q48 50 46 60", crest, 5)
    moving = {"idle": "bob", "listening": "pulse", "happy": "hop"}.get(mood, "")
    return (f'<g class="{moving}">' + line(tail, ink, 13) + line(tail, skin, 7)
            + line(legs, ink, 11) + line(legs, crest, 5) + far
            + outlined(body, skin, ink, 2, 6.5) + line(tail.split("C")[0] + "l-3 0", skin, 7) + bands + mouth + near + "</g>")


if __name__ == "__main__":
    for name, draw in {"tia": tia, "khung": khung, "tacke": tacke}.items():
        (HERE / name).mkdir(exist_ok=True)
        for mood in MOODS:
            (HERE / name / f"{mood}.svg").write_text(svg(f"{name} {mood}", draw(mood)), encoding="utf-8", newline="\n")
    print(f"wrote {3 * len(MOODS)} files")
