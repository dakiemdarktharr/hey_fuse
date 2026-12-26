// ---- Layout
clip(1, 5, s => {
  const cols = Array.from({ length: 6 }, (_, i) => s.fill(16 + i * 49, 8, 43, 164, '#FF5C0030', { borderRadius: 0 }));
  const home = [[16, 16, 141, 50], [163, 16, 141, 50], [16, 74, 92, 40], [114, 74, 92, 40], [212, 74, 92, 40], [16, 122, 288, 42]];
  const off = [[9, 5, -4], [-7, 12, 3], [12, -6, 5], [-4, 9, -6], [6, 14, 4], [-9, 6, -2]];
  const cards = home.map(b => s.card(...b));
  return t => { const p = at(t, [[0, 0], [.18, 0], [.42, 1], [.85, 1], [1, 0]]); cols.forEach(c => c.to({ o: p })); cards.forEach((c, i) => c.to({ x: off[i][0] * (1 - p), y: off[i][1] * (1 - p), r: off[i][2] * (1 - p) })); };
});
clip(2, 4, s => {
  s.card(40, 14, 240, 152, { borderRadius: '4px' });
  const l = s.gap(41.5, 15.5, 30, 149), r = s.gap(248.5, 15.5, 30, 149), body = s.group();
  body.fill(72, 28, 176, 56, DARK); body.lines(72, 96, 176, 4, 12, GREY); const n = s.words(0, 82, '', 10, { fontWeight: 700, color: '#B23F00' });
  return t => { const w = at(t, [[0, 10], [.3, 30], [.7, 30], [1, 10]]); l.size(w).to({}); r.size(w).to({ x: 30 - w }); body.part.css({ transformOrigin: '160px 0' }).to({ sx: (237 - 2 * w) / 177, sy: 1 }); n.say(Math.round(w)).to({ x: 41 + w / 2 - 6 }); };
});
clip(3, 4, s => {
  const cards = [0, 1, 2].map(i => s.card(16, 34, 80, 112)), gaps = [0, 1].map(() => s.gap(16, 34, 10, 115)), n = s.words(0, 152, '', 11, { fontWeight: 700, color: '#B23F00' });
  return t => { const g = at(t, [[0, 6], [.35, 28], [.65, 28], [1, 6]]), w = (288 - 2 * g) / 3; cards.forEach((c, i) => c.size(w - 3).to({ x: i * (w + g) })); gaps.forEach((c, i) => c.size(g).to({ x: (i + 1) * w + i * g })); n.say('gap ' + Math.round(g)).to({ x: 16 + w + g / 2 - 18 }); };
});
clip(4, 4, s => {
  const c = s.card(0, 0, 100, 60), g = s.gap(0, 0, 0, 0), w = s.button(0, 0, 96, 34, 'Book a seat', { borderRadius: '2px' });
  return t => { const p = at(t, [[0, 2], [.35, 28], [.7, 28], [1, 2]]), W = 96 + 2 * p, H = 34 + 2 * p, x = 160 - W / 2, y = 90 - H / 2; c.size(W, H).to({ x: x - 1.5, y: y - 1.5 }); g.size(W, H).to({ x, y }); w.to({ x: 112, y: 73 }); };
});
clip(5, 5, s => {
  const shapes = [s.box(60, 62, 56, 56, { background: ORANGE, borderRadius: '50%' }), s.words(138, 68, 'Aa', 40, { fontWeight: 800 }), s.svg(222, 60, 60, 60, `<path d="M30 0 L38 21 L60 22 L43 36 L49 58 L30 45 L11 58 L17 36 L0 22 L22 21 Z" fill="${INK}"/>`)];
  const at3 = [[60, 62, 56, 56], [136, 68, 54, 50], [222, 60, 60, 60]], b = s.box(0, 0, 0, 0, { border: `1.5px solid ${ORANGE}` });
  const dots = [0, 1, 2, 3].map(() => s.box(-3.5, -3.5, 5, 5, { background: '#fff', border: `1.5px solid ${ORANGE}` }));
  return t => { const i = Math.floor(t * 3) % 3, u = t * 3 - i, a = at3[(i + 2) % 3], z = at3[i], p = at(u, [[0, 0], [.35, 1]]), [x, y, w, h] = a.map((v, k) => mix(v, z[k], p)); b.size(w, h).to({ x: x - 1.5, y: y - 1.5 }); dots.forEach((d, k) => d.to({ x: x + (k % 2) * w, y: y + (k > 1) * h })); };
});
clip(6, 5, s => {
  const zone = s.box(0, 0, 0, 0, { border: `1.5px dashed ${ORANGE}`, background: '#FF5C0022', borderRadius: '12px' });
  const a = s.button(92, 74, 62, 32, 'Save'), b = s.button(166, 74, 62, 32, 'Delete', { background: DARK, color: PAPER }), p = s.box(-9, -9, 18, 18, { background: '#11111155', borderRadius: '50%' });
  return t => { const g = at(t, [[0, 0], [.3, 0], [.5, 26], [.88, 26], [1, 0]]); a.to({ x: -g }); b.to({ x: g }); zone.size(62 + 2 * g, 32 + 2 * g).to({ x: 92 - 2 * g, y: 74 - g, o: clamp(g / 12) }); const tap = during(t, .1, .22) || during(t, .62, .74); p.to({ x: 158 - g * 1.0 - (t > .5 ? 10 : 0), y: 90, s: tap ? .8 : 1.15, o: during(t, .04, .28) || during(t, .56, .82) ? 1 : 0 }); a.css({ outline: tap ? `2px solid ${INK}` : 'none' }); b.css({ outline: tap && t < .3 ? `2px solid ${RED}` : 'none' }); };
});
clip(7, 6, s => {
  const f = s.card(0, 8, 100, 164, { borderRadius: '6px' }), cs = [0, 1, 2].map(() => s.fill(0, 0, 10, 10, DARK)), n = s.words(0, 0, '', 10, { fontWeight: 700, color: '#B23F00' });
  return t => { const w = at(t, [[0, 290], [.45, 96], [.55, 96], [1, 290]], ease.linear), x = 160 - w / 2, k = w > 220 ? 3 : w > 145 ? 2 : 1, g = 8, cw = (w - 20 - g * (k - 1)) / k, ch = k === 3 ? 110 : k === 2 ? 58 : 38; f.size(w).to({ x }); cs.forEach((c, i) => c.size(i === 2 && k === 2 ? w - 20 : cw, ch).to({ x: x + 11 + (i % k) * (cw + g), y: 34 + Math.floor(i / k) * (ch + g) })); n.say(k === 3 ? '1280 px' : k === 2 ? '768 px' : '390 px').to({ x: 142, y: 15 }); };
});
clip(8, 6, s => {
  const f = s.card(0, 10, 100, 160), nav = s.fill(0, 0, 10, 12, DARK), pic = s.fill(0, 0, 10, 10, ORANGE), ls = [0, 1, 2, 3].map(() => s.fill(0, 0, 10, 5, GREY));
  return t => { const w = at(t, [[0, 286], [.4, 92], [.6, 92], [1, 286]]), x = 160 - w / 2 + 10, W = w - 20, p = clamp((w - 130) / 90), pw = mix(W, W * .48, p); f.size(w).to({ x: x - 10 }); nav.size(W).to({ x, y: 20 }); pic.size(pw, mix(46, 116, p)).to({ x, y: 40 }); ls.forEach((l, i) => l.size(mix(W, W * .46, p) * [1, .9, .95, .6][i]).to({ x: mix(x, x + W * .54, p), y: mix(96, 52, p) + i * 14 })); };
});
clip(9, 6, s => {
  const g = [[134, 52, 90], [96, 128, 116], [28, 264, 146]].map(([x, w, h]) => ({ x, w, h })), f = s.card(0, 0, 10, 10), b = [0, 1, 2, 3].map(i => s.fill(0, 0, 10, 10, i ? GREY : ORANGE)), n = s.words(0, 158, '', 11, { fontWeight: 700 });
  return t => { const q = at(t, [[0, 0], [.2, 0], [.36, 1], [.55, 1], [.72, 2], [.92, 2], [1, 0]]), i = Math.min(1, Math.floor(q)), p = q - i, v = k => mix(g[i][k], g[i + 1][k], p), x = v('x'), w = v('w'), h = v('h'), y = 78 - h / 2; f.size(w, h).to({ x, y }); const W = w - 14, two = clamp(q), three = clamp(q - 1); b[0].size(W, h * .32).to({ x: x + 8.5, y: y + 9 }); [1, 2, 3].forEach(k => { const cw = mix(W, mix((W - 6) / 2, (W - 12) / 3, three), two); b[k].size(cw, mix(8, h * .4, two)).to({ x: x + 8.5 + two * (k - 1) * (cw + 6), y: y + h * .32 + 16 + (1 - two) * (k - 1) * 13, o: k === 3 ? 1 - two + three : 1 }); }); n.say(q < .5 ? 'phone first' : q < 1.5 ? 'then tablet' : 'then desktop').to({ x: 128 }); };
});
clip(10, 6, s => {
  s.card(20, 44, 277, 88); const c = [44, 70, 34].map((w, i) => s.button(0, 71, w, 36, '', { background: i === 1 ? ORANGE : DARK })), w = [44, 70, 34], n = s.words(20, 144, '', 11, { fontWeight: 700 });
  const lay = [[32, 84, 162], [84, 136, 214], [138, 190, 251], [32, 116, 251]], names = ['start', 'center', 'end', 'space-between'];
  return t => { const q = t * 4, i = Math.floor(q) % 4, p = at(q - i, [[0, 0], [.35, 1]]), a = lay[(i + 3) % 4], b = lay[i]; c.forEach((k, j) => k.to({ x: mix(a[j], b[j], p) })); n.say('justify: ' + names[i]); };
});
clip(11, 6, s => {
  for (let i = 0; i < 12; i++) s.box(17 + (i % 4) * 72, 10 + Math.floor(i / 4) * 54, 68, 50, { border: `1px dashed ${GREY}`, borderRadius: '4px' });
  const cell = (c, r, w, h) => [17 + c * 72, 10 + r * 54, w * 72 - 4, h * 54 - 4], A = [cell(0, 0, 4, 1), cell(0, 1, 1, 2), cell(1, 1, 3, 1), cell(1, 2, 3, 1)], B = [cell(0, 0, 2, 2), cell(2, 0, 2, 1), cell(2, 1, 1, 2), cell(3, 1, 1, 2)];
  B[3] = cell(3, 1, 1, 2); const k = [ORANGE, DARK, GREY, '#8A8375'].map(c => s.fill(0, 0, 1, 1, c));
  return t => { const p = at(t, [[0, 0], [.3, 0], [.45, 1], [.8, 1], [.95, 0]]); k.forEach((b, i) => { const [x, y, w, h] = A[i].map((v, j) => mix(v, B[i][j], p)); b.size(w, h).to({ x, y }); }); };
});
clip(12, 5, s => {
  const v = s.group(50, 6, 220, 112, { overflow: 'hidden', background: CARD, border: `1.5px solid ${INK}` }), w = v.group(), out = s.group(50, 119, 220, 56, { overflow: 'hidden', opacity: .3 }), z = out.group();
  const page = g => { g.fill(12, 12, 60, 8, DARK); g.fill(12, 30, 120, 12, INK); g.lines(12, 50, 110, 2); g.button(12, 74, 66, 22, 'Join'); g.fill(148, 28, 58, 68, ORANGE); [0, 1, 2].forEach(i => g.fill(12 + i * 68, 128, 58, 60, GREY)); }; page(w); page(z);
  s.box(30, 118, 260, 0, { borderTop: `2px dashed ${ORANGE}` }); s.words(277, 121, 'fold', 10, { fontWeight: 700, color: '#B23F00' });
  return t => { const y = -at(t, [[0, 0], [.4, 0], [.6, 84], [.8, 84], [1, 0]]); w.part.to({ y }); z.part.to({ y: y - 113 }); };
});
clip(13, 5, s => {
  const p = s.group(90, 0, 140, 330); p.fill(0, 6, 140, 34, DARK); p.fill(0, 48, 66, 60, GREY); p.fill(74, 48, 66, 60, GREY); p.lines(0, 120, 140, 4, 12, GREY); p.fill(0, 176, 140, 60, ORANGE); p.lines(0, 248, 140, 5, 12, GREY);
  const shade = 'rgba(17,17,17,.42)'; s.fill(0, 0, 320, 38, shade, { borderRadius: 0 }); s.fill(0, 142, 320, 38, shade, { borderRadius: 0 }); s.fill(0, 38, 74, 104, shade, { borderRadius: 0 }); s.fill(246, 38, 74, 104, shade, { borderRadius: 0 }); s.box(73, 37, 171, 102, { border: `2px solid ${ORANGE}`, borderRadius: '4px' });
  return t => p.part.to({ y: -at(t, [[0, 0], [.1, 0], [.5, 150], [.6, 150], [1, 0]]) });
});
clip(14, 5, s => {
  const w = s.group(0, 0, 320, 180, { perspective: '700px' }), c = [0, 1, 2].map(i => w.box(96, 40, 128, 84, { background: [GREY, CARD, ORANGE][i], border: `1.5px solid ${INK}`, borderRadius: '7px', fontSize: '10px', fontWeight: 700, padding: '6px' }, 'z ' + [1, 10, 100][i]));
  return t => { const p = at(t, [[0, 0], [.35, 1], [.7, 1], [1, 0]]); c.forEach((k, i) => { k.n.style.transform = `translate(${(i - 1) * mix(16, 40, p)}px,${(i - 1) * mix(12, -30, p) + 8}px) rotateX(${50 * p}deg) rotateZ(${-24 * p}deg)`; k.css({ boxShadow: `0 ${4 + i * 7 * p}px ${6 + i * 10 * p}px #0003` }); }); };
});
clip(15, 5, s => {
  s.card(50, 10, 217, 157); const h = s.words(0, 0, 'Slow bread', 20, { fontWeight: 800 }), l = s.lines(0, 0, 130, 3, 9, GREY), b = s.button(0, 0, 70, 24, 'Order');
  return t => { const p = at(t, [[0, 0], [.2, 0], [.45, 1], [.85, 1], [1, 0]]); h.to({ x: mix(58, 76, p), y: mix(14, 32, p) }); l.forEach((k, i) => k.to({ x: mix(58, 76, p), y: mix(40, 72, p) - i * 9 * 0 + i * mix(-2, 1, p) })); b.to({ x: mix(58, 76, p), y: mix(64, 120, p) }); };
});
clip(16, 5, s => {
  const big = s.words(30, 24, 'Ride home', 28, { fontWeight: 800, transformOrigin: '0 0' }), sub = s.words(30, 70, 'Bikes by the hour', 28, { transformOrigin: '0 0', fontWeight: 800 }), b = s.button(30, 116, 110, 32, 'Rent one'), dot = s.box(-7, -7, 14, 14, { background: '#11111133', border: `2px solid ${INK}`, borderRadius: '50%' });
  return t => { const p = at(t, [[0, 0], [.15, 0], [.32, 1], [.9, 1], [1, 0]]); big.to({ s: mix(.55, 1.15, p) }); sub.to({ s: mix(.55, .46, p), o: mix(1, .7, p) }); b.css({ background: p > .5 ? ORANGE : LINE }); const e = at(t, [[.36, 0], [.42, 0], [.52, 1], [.6, 1], [.7, 2], [.85, 2]]); dot.to({ x: e < 1 ? mix(220, 170, e) : mix(170, 150, e - 1), y: e < 1 ? mix(44, 78, e) : mix(78, 132, e - 1), o: during(t, .38, .9) ? 1 : 0 }); };
});
clip(17, 5, s => {
  s.words(18, 20, 'color.brand', 11, { fontFamily: 'Consolas,monospace' }); const sw = s.box(18, 38, 40, 40, { borderRadius: '7px', border: `1.5px solid ${INK}` }), hex = s.words(18, 84, '', 10, { fontFamily: 'Consolas,monospace' });
  const lines = s.svg(0, 0, 320, 180, `<path d="M62 58 C100 58 96 36 128 36 M62 58 H128 M62 58 C100 58 96 134 128 134" fill="none" stroke="${GREY}" stroke-width="1.5"/>`), b = s.button(130, 20, 74, 30, 'Buy'), c = s.card(130, 62, 170, 36), bar = s.fill(140, 76, 100, 8), tg = s.box(130, 120, 52, 28, { borderRadius: '14px' }); s.box(157, 123, 22, 22, { background: '#fff', borderRadius: '50%' }); s.words(216, 28, 'button', 10); s.words(196, 128, 'switch', 10);
  const C = ['#FF5C00', '#2F7D4F', '#2B5FD9']; return t => { const k = C[Math.floor(t * 3) % 3], late = C[Math.floor(Math.max(0, t * 3 - .12)) % 3]; sw.css({ background: k }); hex.say(k); b.css({ background: late, color: late === C[0] ? INK : '#fff' }); bar.css({ background: late }); tg.css({ background: late }); };
});
clip(18, 5, s => {
  const z = [12, 14, 16, 20, 24, 32], y = [18, 36, 56, 78, 105, 136], r = z.map((v, i) => [s.words(24, y[i] + 2, String(v), 10, { color: '#7A7365' }), s.words(54, y[i], 'Morning coffee', v, { fontWeight: v > 16 ? 800 : 500 })]);
  return t => r.forEach((k, i) => { const p = at(t, [[i * .08, 0], [i * .08 + .12, 1], [.92, 1], [1, 0]]); k.forEach(w => w.to({ x: (1 - p) * -14, o: p })); });
});
clip(19, 5, s => {
  const w = ['Good bread needs', 'time, warm hands', 'and very little', 'else at all.'].map(q => s.words(70, 90, q, 17)), base = w.map(() => s.fill(58, 90, 200, 1, ORANGE)), n = s.words(10, 80, '', 11, { fontWeight: 700, color: '#B23F00' });
  return t => { const h = at(t, [[0, 17], [.4, 34], [.6, 34], [1, 17]]); w.forEach((k, i) => { const y = (i - 1.5) * h; k.to({ y: y - 11 }); base[i].to({ y: y + 6 }); }); n.say((h / 17).toFixed(1)); };
});
clip(20, 5, s => { const w = s.words(0, 58, 'SEASIDE', 32, { fontWeight: 800, width: '320px', textAlign: 'center' }), n = s.words(0, 116, '', 11, { width: '320px', textAlign: 'center', color: '#B23F00', fontWeight: 700 }); return t => { const v = at(t, [[0, -3], [.45, 14], [.6, 14], [1, -3]]); w.css({ letterSpacing: v + 'px', textIndent: v + 'px' }); n.say((v / 32).toFixed(2) + ' em'); }; });

// ---- Interaction
clip(21, 5, s => {
  const z = s.box(124, 54, 72, 72, { border: `1.5px dashed ${ORANGE}`, background: '#FF5C0022', borderRadius: '10px' }), x = s.svg(148, 78, 24, 24, `<path d="M4 4 L20 20 M20 4 L4 20" stroke="${INK}" stroke-width="3" stroke-linecap="round"/>`), c = s.pointer(); s.words(204, 82, '44 px', 11, { fontWeight: 700, color: '#B23F00' });
  return t => { const p = at(t, [[0, 0], [.3, 1], [.7, 1], [1, 0]]), X = mix(260, 188, p), Y = mix(160, 116, p), inside = X < 196 && Y < 126, press = during(t, .45, .52); c.goto(X, Y, press ? .85 : 1).is(inside ? 'hand' : 'arrow'); z.css({ background: inside ? '#FF5C0055' : '#FF5C0018' }); x.to({ s: press ? .75 : 1 }); };
});
clip(22, 5, s => {
  const b = ['Copy', 'Paste'].map((w, i) => s.button(60 + i * 116, 72, 84, 36, w, { background: CARD, border: `1.5px solid ${INK}` })), g = s.gap(147, 72, 26, 39, ''), c = s.pointer(), n = s.words(118, 128, 'nothing happens', 11, { fontWeight: 700, color: RED });
  return t => { const x = at(t, [[0, 90], [.18, 90], [.32, 158], [.62, 158], [.78, 220], [.95, 220], [1, 90]]), k = x < 144 ? 0 : x > 176 ? 1 : -1, press = [.12, .45, .85].some(v => during(t, v, v + .06)); b.forEach((q, i) => q.css({ background: k === i ? ORANGE : CARD }).to({ s: press && k === i ? .94 : 1 })); c.goto(x, 92, press ? .85 : 1).is(k < 0 ? 'arrow' : 'hand'); n.to({ o: during(t, .45, .64) ? 1 : 0 }); };
});
const overThing = (n, kind, build) => clip(n, 4.5, s => { const [draw, hot] = build(s), c = s.pointer(); return t => { const p = at(t, [[0, 0], [.35, 1], [.65, 1], [1, 0]]), x = mix(46, hot[0], p), y = mix(150, hot[1], p), inside = x > hot[2] && x < hot[2] + hot[4] && y > hot[3] && y < hot[3] + hot[5]; draw(inside, t); c.goto(x, y, 1.5).is(inside ? kind : 'arrow'); }; });
overThing(23, 'hand', s => { const b = s.button(112, 66, 104, 42, 'See the menu'); return [on => b.css({ background: on ? '#FF7D33' : ORANGE }), [176, 90, 112, 66, 104, 42]]; });
clip(24, 5, s => { s.card(60, 24, 200, 130); s.fill(74, 38, 172, 40, LINE); s.lines(74, 90, 172, 4, 13, GREY); const c = s.pointer(); return t => c.goto(160 + 74 * Math.cos(t * 6.283), 92 + 40 * Math.sin(t * 6.283), 1.5); });
overThing(25, 'text', s => { s.card(90, 64, 154, 48); const w = s.words(104, 79, 'Edit me, please', 13); return [on => w.css({ background: on ? '#FF5C0044' : 'none' }), [190, 88, 90, 64, 154, 48]]; });
clip(26, 5, s => { const b = s.box(108, 58, 104, 66, { background: ORANGE, borderRadius: '9px 7px 10px 6px', border: `1.5px solid ${INK}` }), c = s.pointer('grab'); s.box(40, 58, 104, 66, { border: `1.5px dashed ${GREY}`, borderRadius: '8px' }).to({ x: 136 }); return t => { const hold = during(t, .18, .82), x = at(t, [[.22, -66], [.5, 68], [.6, 68], [.78, -66]]); b.to({ x, s: hold ? 1.05 : 1, r: hold ? at(t, [[.22, 0], [.35, 4], [.5, 0], [.62, 0], [.7, -4], [.78, 0]]) : 0 }).css({ boxShadow: hold ? '0 10px 18px #0004' : 'none' }); c.goto(160 + x, 94, 1.5).is(hold ? 'grabbing' : 'grab'); }; });
overThing(27, 'no', s => { s.button(112, 66, 104, 42, 'Pay now', { background: LINE, color: '#8A8375' }); return [() => { }, [166, 88, 112, 66, 104, 42]]; });
const typed = (w, t, a, b) => w.slice(0, Math.round(clamp((t - a) / (b - a)) * w.length));
clip(28, 5, s => { s.card(60, 66, 200, 44); const w = s.words(74, 79, '', 15), i = s.fill(74, 78, 2, 20, ORANGE); return t => { w.say(typed('hello there', t, .15, .55)); i.to({ x: w.n.offsetWidth + 1, o: during(t, .15, .55) || Math.floor(t * 10) % 2 === 0 ? 1 : 0 }); }; });
const key = (s, x, y, w, h, words) => s.box(x, y, w, h, { background: DARK, color: PAPER, borderRadius: '6px', fontSize: '11px', fontWeight: 700, display: 'grid', placeItems: 'center', boxShadow: '0 3px 0 #000' }, words);
clip(29, 5, s => { const b = ['Name', 'Email', 'Send'].map((w, i) => s.card(34 + i * 88, 46, 72, 34, { display: 'grid', placeItems: 'center', fontSize: '11px' }, w)), k = key(s, 134, 118, 52, 28, 'Tab'); return t => { const i = Math.floor(t * 3) % 3, u = t * 3 - i; b.forEach((q, j) => q.css({ outline: i === j ? `3px solid ${ORANGE}` : 'none', outlineOffset: '3px' })); k.to({ y: u > .86 ? 3 : 0 }); }; });
clip(30, 5, s => { s.words(24, 22, 'No signs', 10, { color: '#7A7365' }); s.words(180, 22, 'Signs', 10, { color: '#7A7365' }); s.words(24, 60, 'Read the story', 13); s.words(24, 100, 'Opening hours', 13); const a = s.words(180, 60, 'Read the story →', 13, { textDecoration: 'underline', textUnderlineOffset: '3px', color: '#B23F00' }); s.words(180, 100, 'Opening hours', 13); const v = s.svg(276, 102, 14, 14, `<path d="M2 4 L7 10 L12 4" fill="none" stroke="${ORANGE}" stroke-width="2.5" stroke-linecap="round"/>`); return t => { a.to({ x: 3 * Math.sin(t * 12.56) }); v.to({ y: 2.5 * Math.sin(t * 12.56) }); }; });
clip(31, 6, s => { const k = s.box(40, 66, 44, 44, { borderRadius: '50%', background: `repeating-conic-gradient(${DARK} 0 10deg,#55514A 10deg 20deg)` }), pin = s.fill(60, 68, 4, 14, ORANGE), tr = s.fill(120, 85, 76, 6, GREY), h = s.box(120, 78, 20, 20, { background: ORANGE, borderRadius: '50%', border: `1.5px solid ${INK}` }), b = s.button(232, 70, 58, 34, 'Push', { boxShadow: '0 5px 0 #B23F00' }); ['turn', 'slide', 'push'].forEach((w, i) => s.words([50, 144, 249][i], 128, w, 11, { color: '#7A7365' })); return t => { const r = at(t, [[0, 0], [.14, 130], [.3, 0]]); k.to({ r }); pin.css({ transformOrigin: '2px 20px' }).to({ r }); h.to({ x: at(t, [[.33, 0], [.47, 56], [.63, 0]]) }); const d = during(t, .7, .8) || during(t, .86, .94); b.to({ y: d ? 5 : 0 }).css({ boxShadow: d ? 'none' : '0 5px 0 #B23F00' }); }; });
overThing(32, 'hand', s => { const b = s.card(108, 52, 104, 74), l = s.lines(120, 66, 78, 3, 12, GREY); return [on => { b.to({ y: on ? -5 : 0 }).css({ boxShadow: on ? '0 10px 18px #0003' : 'none', borderColor: on ? ORANGE : INK, transition: 'all .18s ease-out' }); l.forEach(k => k.to({ y: on ? -5 : 0 }).css({ transition: 'all .18s ease-out' })); }, [180, 100, 108, 52, 104, 74]]; });
clip(33, 3, s => { const b = s.button(106, 66, 108, 46, 'Press me'), c = s.pointer('hand'); return t => { const d = during(t, .3, .55); b.to({ s: d ? .93 : 1 }).css({ background: d ? '#C74700' : ORANGE, transition: 'all .08s' }); c.goto(178, 94, d ? 1.3 : 1.5); }; });
clip(34, 5, s => { s.card(60, 40, 200, 34); const w = s.words(72, 50, '', 12), b = s.button(60, 92, 92, 34, 'Subscribe'); return t => { const v = typed('ana@mail.com', t, .15, .5); w.say(v); const on = v.length > 10 && t < .95; b.css({ background: on ? ORANGE : LINE, color: on ? INK : '#A79F8F' }).to({ s: during(t, .52, .58) ? 1.05 : 1 }); }; });
clip(35, 6, s => { s.words(38, 22, 'mouse', 11, { color: '#7A7365' }); s.words(196, 22, 'keyboard', 11, { color: '#7A7365' }); const a = s.button(32, 50, 92, 38, 'Reply'), b = s.button(190, 50, 92, 38, 'Reply'), c = s.pointer('hand'), k = key(s, 210, 118, 52, 28, 'Tab'); return t => { const m = during(t, .15, .25); c.goto(92, 78, m ? 1.25 : 1.5); a.to({ s: m ? .95 : 1 }); const d = during(t, .5, .56); k.to({ y: d ? 3 : 0 }); b.css({ outline: during(t, .53, .95) ? `3px solid ${INK}` : 'none', outlineOffset: '3px' }); }; });
