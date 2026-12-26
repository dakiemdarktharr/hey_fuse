// The little stage every clip plays on: 320 x 180, a paper sheet, drawn as a function of one number that runs 0 to 1 and round again.
const INK = '#111', ORANGE = '#FF5C00', PAPER = '#F4F0E6', CARD = '#FFFDF7', GREY = '#B9B2A3', LINE = '#D9D2C2', DARK = '#2E2C29', GREEN = '#2F7D4F', RED = '#C4301C';
const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v));
const mix = (a, b, p) => a + (b - a) * p;
const ease = {
  linear: p => p,
  out: p => 1 - (1 - p) ** 3,
  in: p => p ** 3,
  io: p => p < .5 ? 4 * p ** 3 : 1 - (2 - 2 * p) ** 3 / 2,
  back: p => 1 + 2.7 * (p - 1) ** 3 + 1.7 * (p - 1) ** 2,
};
// Value at t of a list of [time, value] stops, eased between them.
function at(t, stops, e = ease.io) {
  if (t <= stops[0][0]) return stops[0][1];
  for (let i = 1; i < stops.length; i++) {
    const [b, w] = stops[i], [a, v] = stops[i - 1];
    if (t <= b) return b === a ? w : mix(v, w, e((t - a) / (b - a)));
  }
  return stops[stops.length - 1][1];
}
const during = (t, a, b) => t >= a && t < b;
// Damped spring from 0 to 1, s seconds after it was let go.
const spring = (s, damping = 6, speed = 16) => s <= 0 ? 0 : 1 - Math.exp(-damping * s) * Math.cos(speed * s);

class Part {
  constructor(node) { this.n = node; this.x = this.y = this.r = 0; this.s = 1; }
  // x and y move it from where it was put; s scales, r turns, o fades.
  to(v) {
    for (const k of ['x', 'y', 's', 'r', 'sx', 'sy']) if (k in v) this[k] = v[k];
    this.n.style.transform = `translate(${this.x}px,${this.y}px) rotate(${this.r}deg) scale(${this.sx ?? this.s},${this.sy ?? this.s})`;
    if ('o' in v) this.n.style.opacity = v.o;
    return this;
  }
  css(v) { Object.assign(this.n.style, v); return this; }
  say(words) { if (this.n.textContent !== words) this.n.textContent = words; return this; }
  size(w, h) { if (w != null) this.n.style.width = Math.max(0, w) + 'px'; if (h != null) this.n.style.height = Math.max(0, h) + 'px'; return this; }
}

class Stage {
  constructor(node) { this.n = node; }
  box(x, y, w, h, css = {}, words) {
    const n = document.createElement('div');
    Object.assign(n.style, { position: 'absolute', left: x + 'px', top: y + 'px', width: w + 'px', height: h + 'px' }, css);
    if (words != null) n.textContent = words;
    this.n.append(n);
    return new Part(n);
  }
  // A group to move several things as one.
  group(x = 0, y = 0, w = 320, h = 180, css = {}) { const p = this.box(x, y, w, h, css); const g = new Stage(p.n); g.part = p; return g; }
  card(x, y, w, h, css = {}, words) { return this.box(x, y, w, h, { background: CARD, border: `1.5px solid ${INK}`, borderRadius: '7px 9px 6px 10px', ...css }, words); }
  fill(x, y, w, h, color = LINE, css = {}) { return this.box(x, y, w, h, { background: color, borderRadius: '3px', ...css }); }
  words(x, y, words, size = 11, css = {}) { return this.box(x, y, 0, size * 1.25, { width: 'max-content', height: 'auto', fontSize: size + 'px', lineHeight: 1.25, whiteSpace: 'pre', ...css }, words); }
  // Lines of a paragraph nobody needs to read.
  lines(x, y, w, count = 3, gap = 9, color = LINE) { return Array.from({ length: count }, (_, i) => this.fill(x, y + i * gap, w * [1, .9, .96, .62][i === count - 1 ? 3 : i % 3], 4, color, { borderRadius: '2px' })); }
  button(x, y, w, h, words, css = {}) { return this.box(x, y, w, h, { background: ORANGE, color: INK, borderRadius: '6px 8px 5px 8px', fontSize: '11px', fontWeight: 700, display: 'grid', placeItems: 'center', whiteSpace: 'nowrap', ...css }, words); }
  // A measured gap, with its size.
  gap(x, y, w, h, words) {
    return this.box(x, y, w, h, { background: 'repeating-linear-gradient(45deg,#FF5C0055 0 3px,#FF5C0018 3px 6px)', color: '#B23F00', fontSize: '9px', fontWeight: 700, display: 'grid', placeItems: 'center', whiteSpace: 'nowrap' }, words);
  }
  svg(x, y, w, h, body) { const p = this.box(x, y, w, h); p.n.innerHTML = `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" style="overflow:visible;display:block">${body}</svg>`; p.q = s => p.n.querySelector(s); return p; }
  // The pointer: arrow, hand, text, grab, grabbing, no. Its hot spot is what goto places.
  pointer(kind = 'arrow') {
    const p = this.svg(0, 0, 24, 24, ''); p.n.style.zIndex = 50; p.n.style.pointerEvents = 'none';
    p.is = k => { if (p.kind !== k) { p.kind = k; p.n.querySelector('svg').innerHTML = POINTERS[k]; } return p; };
    p.goto = (x, y, s = 1) => p.to({ x, y, s });
    return p.is(kind);
  }
}
const o = `stroke="${INK}" stroke-width="1.4" stroke-linejoin="round" stroke-linecap="round" fill="#fff"`;
const POINTERS = {
  arrow: `<path d="M0 0 L0 15.5 L4 12 L6.6 18 L9.2 16.9 L6.6 11 L12 11 Z" ${o}/>`,
  hand: `<path transform="translate(-6 -1)" d="M5 1.8 a1.8 1.8 0 0 1 3.6 0 V9 l1 -.2 a1.6 1.6 0 0 1 2.6 .6 a1.6 1.6 0 0 1 2.8 .7 a1.6 1.6 0 0 1 2.4 1.4 V15 c0 4 -2 6 -5.5 6 c-3 0 -4.5 -1 -6 -3.5 L2.7 13.5 a1.6 1.6 0 0 1 2.3 -2 z" ${o}/>`,
  text: `<path d="M-3.5 -8 H-1 L0 -7 L1 -8 H3.5 M0 -7 V7 M-3.5 8 H-1 L0 7 L1 8 H3.5" fill="none" stroke="${INK}" stroke-width="1.7" stroke-linecap="round"/>`,
  grab: `<path transform="translate(-9 -8)" d="M3 9 V6 a1.6 1.6 0 0 1 3.2 0 V3.6 a1.6 1.6 0 0 1 3.2 0 V3 a1.6 1.6 0 0 1 3.2 0 v1.2 a1.6 1.6 0 0 1 3.2 0 V13 c0 4 -2 6 -5.5 6 c-3.5 0 -5 -1.5 -6.5 -4 L1.2 11 A1.5 1.5 0 0 1 3 9 z" ${o}/>`,
  grabbing: `<path transform="translate(-9 -8)" d="M3 11 V9 a1.6 1.6 0 0 1 3.2 -.6 a1.6 1.6 0 0 1 3.2 -.6 a1.6 1.6 0 0 1 3.2 .2 a1.6 1.6 0 0 1 3.2 .8 V13.5 c0 3.7 -2 5.5 -5.5 5.5 c-3.5 0 -5 -1.5 -6 -3.5 C3.5 14 3 12.5 3 11 z" ${o}/>`,
  no: `<circle r="7.5" fill="#fff" stroke="${RED}" stroke-width="2.6"/><path d="M-5.2 -5.2 L5.2 5.2" stroke="${RED}" stroke-width="2.6"/>`,
};
const CLIPS = {};
// clip(number, seconds, build): build puts the parts on the stage and returns what draws them at t.
const clip = (number, seconds, build) => { CLIPS[number] = { seconds, build }; };
