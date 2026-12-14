// Adds the boxes of everything marked data-flaw or data-c (a control) to the page, so render.ps1 can read them.
addEventListener('load', () => {
  const box = e => { const r = e.getBoundingClientRect(); return [r.x, r.y, r.width, r.height].map(Math.round); };
  const out = {
    flaws: Object.fromEntries([...document.querySelectorAll('[data-flaw]')].map(e => [e.dataset.flaw, box(e)])),
    controls: [...document.querySelectorAll('[data-c]')].filter(e => e.offsetParent).map(e => { const [id, kind, name] = e.dataset.c.split('|'); return { id: +id, kind, name, bounds: box(e) }; }),
  };
  const s = document.createElement('script'); s.type = 'application/json'; s.id = 'boxes'; s.textContent = JSON.stringify(out); document.body.append(s);
});
