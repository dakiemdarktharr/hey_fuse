// The list of terms: every clip that can be seen plays, the rest stand still.
const main = document.querySelector('main'), find = document.getElementById('find'), nav = document.querySelector('nav'), none = document.getElementById('none');
const calm = matchMedia('(prefers-reduced-motion: reduce)');
const leave = () => globalThis.chrome?.webview?.postMessage('close');
document.getElementById('close').onclick = leave;
const plain = w => w.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/[^a-z0-9]+/g, ' ').trim();
const cards = [], seen = new Set();
let group = '', held = null;

const make = ([number, kind, name, meaning]) => {
  const node = document.createElement('article'), clipBox = document.createElement('div'), stage = document.createElement('div'), h = document.createElement('h2'), p = document.createElement('p');
  clipBox.className = 'clip'; stage.className = 'stage'; clipBox.setAttribute('role', 'img'); clipBox.setAttribute('aria-label', name + ' in action');
  h.textContent = name; p.textContent = meaning; clipBox.append(stage); node.append(clipBox, h, p); node.dataset.number = number;
  const card = { number, kind, node, clipBox, stage, name: plain(name), all: plain(name + ' ' + meaning), draw: null, seconds: CLIPS[number].seconds };
  clipBox.addEventListener('mouseenter', () => held = card); clipBox.addEventListener('mouseleave', () => held = null);
  return card;
};
// Built the first time it is seen, so opening the window builds only a screenful.
const ready = card => card.draw ??= CLIPS[card.number].build(new Stage(card.stage));
const show = (card, t) => { ready(card)(t); };

const watch = new IntersectionObserver(list => { for (const e of list) { const card = cards.find(c => c.clipBox === e.target); e.isIntersecting ? seen.add(card) : seen.delete(card); if (e.isIntersecting && calm.matches) show(card, .5); } }, { rootMargin: '40px' });
const fit = new ResizeObserver(list => { for (const e of list) e.target.firstChild.style.transform = `scale(${e.contentRect.width / 320})`; });
for (const term of TERMS) { const card = make(term); cards.push(card); main.append(card.node); watch.observe(card.clipBox); fit.observe(card.clipBox); }

const filter = () => {
  const words = plain(find.value).split(' ').filter(Boolean), hit = [];
  for (const c of cards) { const on = (!group || c.kind === group) && words.every(w => c.all.includes(w)); c.node.hidden = !on; if (on) hit.push(c); }
  // Names before meanings.
  hit.sort((a, b) => words.length ? words.every(w => b.name.includes(w)) - words.every(w => a.name.includes(w)) || a.number - b.number : a.number - b.number);
  main.append(...hit.map(c => c.node));
  none.hidden = hit.length > 0; none.textContent = `No term matches “${find.value.trim()}”.`;
};
const kinds = ['', ...new Set(TERMS.map(t => t[1]))];
for (const k of kinds) { const b = document.createElement('button'); b.textContent = k || 'All'; b.setAttribute('aria-pressed', k === ''); b.onclick = () => { group = k; for (const o of nav.children) o.setAttribute('aria-pressed', o === b); filter(); scrollTo(0, 0); }; nav.append(b); }
find.addEventListener('input', () => { filter(); scrollTo(0, 0); });
addEventListener('keydown', e => { if (e.key === 'Escape') { if (find.value) { find.value = ''; filter(); } else leave(); } else if (e.key.length === 1 && !e.ctrlKey && !e.altKey && document.activeElement !== find) find.focus(); });

const frame0 = now => { requestAnimationFrame(frame0); if (document.hidden || globalThis.frozen) return; for (const c of calm.matches ? (held ? [held] : []) : seen) if (!c.node.hidden) show(c, now / 1000 / c.seconds % 1); };
requestAnimationFrame(frame0);
// Asked for a term by name from outside.
const lookUp = words => { find.value = words; group = ''; for (const o of nav.children) o.setAttribute('aria-pressed', o.textContent === 'All'); filter(); scrollTo(0, 0); };
find.focus();
