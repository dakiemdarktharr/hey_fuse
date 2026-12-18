// Fuse site: language, the island's clock, cards coming in. No network calls.
(function () {
  var root = document.documentElement;
  root.classList.add('js');

  // ---- language: Vietnamese first, English on request, remembered on this device ----
  var button = document.getElementById('lang');
  var saved = null;
  try { saved = localStorage.getItem('fuse-lang'); } catch (e) { /* storage blocked: stay Vietnamese */ }
  var fromUrl = /[?&]lang=(vi|en)\b/.exec(location.search);

  function setLang(lang) {
    root.setAttribute('data-lang', lang);
    root.lang = lang;
    button.textContent = lang === 'vi' ? 'EN' : 'VI';
    button.setAttribute('aria-label', lang === 'vi' ? 'Switch to English' : 'Chuyển sang tiếng Việt');
    document.querySelectorAll('img[data-alt-en]').forEach(function (img) {
      if (!img.dataset.altVi) img.dataset.altVi = img.alt;
      img.alt = lang === 'en' ? img.dataset.altEn : img.dataset.altVi;
    });
    document.querySelector('meta[name="description"]').content = lang === 'en'
      ? 'Fuse: an AI design buddy for Windows. Circle an area, get flaws marked on screen, argue back, fix step by step.'
      : 'Fuse: bạn thiết kế AI trên Windows. Khoanh một vùng, nhận lỗi ngay trên màn hình, cãi lại, sửa từng bước.';
  }
  setLang(fromUrl ? fromUrl[1] : saved === 'en' ? 'en' : 'vi');
  button.addEventListener('click', function () {
    var next = root.getAttribute('data-lang') === 'vi' ? 'en' : 'vi';
    setLang(next);
    try { localStorage.setItem('fuse-lang', next); } catch (e) { /* not remembered, still switched */ }
  });

  // ---- clock, like the island at rest ----
  var clock = document.getElementById('clock');
  function tick() {
    var now = new Date();
    var text = String(now.getHours()).padStart(2, '0') + ':' + String(now.getMinutes()).padStart(2, '0');
    clock.textContent = text;
    clock.dateTime = text;
    setTimeout(tick, 60000 - now.getSeconds() * 1000 - now.getMilliseconds() + 20);
  }
  tick();

  // ---- cards: each lands once, the first time it is seen ----
  var moves = document.querySelectorAll('.move');
  if (!('IntersectionObserver' in window)) {
    moves.forEach(function (m) { m.classList.add('in'); });
    return;
  }
  var seen = new IntersectionObserver(function (entries) {
    entries.forEach(function (e) {
      if (!e.isIntersecting) return;
      e.target.classList.add('in');
      seen.unobserve(e.target);
    });
  }, { rootMargin: '0px 0px -12% 0px', threshold: 0.12 });
  moves.forEach(function (m) { seen.observe(m); });
})();
