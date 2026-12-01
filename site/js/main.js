// Page behaviour: language, live download links, the pedal demo, the
// screenshot tabs and small scroll effects. Pure logic lives in curve.js,
// release.js and i18n.js (unit-tested); this file only wires the DOM.
import { process, deadzone, spline, PRESETS, curvePath } from './curve.js';
import { fetchLatest, formatBytes } from './release.js';
import { applyLang, detectLang } from './i18n.js';
import { loadGallery } from './gallery.js';

const doc = document;
doc.documentElement.classList.add('js');
const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)').matches;

function storage(key, value) {
  try {
    if (value === undefined) return localStorage.getItem(key);
    localStorage.setItem(key, value);
  } catch {
    /* private mode or blocked storage: the page works without it */
  }
  return null;
}

// ---------- language ----------
function setLang(lang) {
  applyLang(doc, lang);
  for (const b of doc.querySelectorAll('[data-lang]')) b.setAttribute('aria-pressed', String(b.dataset.lang === lang));
  doc.title = lang === 'es'
    ? 'OpenPedal: ajuste de pedales de simracing gratis para Windows'
    : 'OpenPedal: free pedal tuning for sim racing on Windows';
  updateShotAlt();
}
for (const b of doc.querySelectorAll('[data-lang]')) {
  b.addEventListener('click', () => {
    storage('openpedal-lang', b.dataset.lang);
    setLang(b.dataset.lang);
  });
}

// ---------- nav ----------
const nav = doc.querySelector('.nav');
const onScroll = () => nav.classList.toggle('scrolled', scrollY > 8);
addEventListener('scroll', onScroll, { passive: true });
onScroll();

// ---------- marquee: duplicate once for a seamless loop ----------
const track = doc.querySelector('.marquee-track');
if (track && !reducedMotion) {
  for (const s of [...track.children]) {
    const c = s.cloneNode(true);
    c.setAttribute('aria-hidden', 'true');
    track.append(c);
  }
}

// ---------- reveal on scroll ----------
const io = new IntersectionObserver(
  (entries) => {
    for (const e of entries) {
      if (e.isIntersecting) {
        e.target.classList.add('in');
        io.unobserve(e.target);
      }
    }
  },
  { rootMargin: '0px 0px -8% 0px', threshold: 0.12 },
);
doc.querySelectorAll('.reveal').forEach((el, i) => {
  el.style.transitionDelay = `${(i % 4) * 60}ms`;
  io.observe(el);
});

// ---------- bento spotlight ----------
for (const tile of doc.querySelectorAll('.tile')) {
  tile.addEventListener('pointermove', (e) => {
    const r = tile.getBoundingClientRect();
    tile.style.setProperty('--mx', `${e.clientX - r.left}px`);
    tile.style.setProperty('--my', `${e.clientY - r.top}px`);
  });
}

// ---------- screenshots ----------
const shot = doc.querySelector('.shot');
const tabs = [...doc.querySelectorAll('[data-shot]')];
function updateShotAlt() {
  const sel = tabs.find((t) => t.getAttribute('aria-selected') === 'true');
  if (shot && sel) shot.alt = `OpenPedal: ${sel.textContent.trim()}`;
}
function selectTab(tab, focus = false) {
  for (const t of tabs) {
    const on = t === tab;
    t.setAttribute('aria-selected', String(on));
    t.tabIndex = on ? 0 : -1;
  }
  if (focus) tab.focus();
  // On phones the tabs scroll sideways: keep the chosen one in view.
  const bar = tab.parentElement;
  if (bar && bar.scrollWidth > bar.clientWidth) {
    bar.scrollTo({ left: tab.offsetLeft - (bar.clientWidth - tab.offsetWidth) / 2, behavior: reducedMotion ? 'auto' : 'smooth' });
  }
  const src = `img/screens/${tab.dataset.shot}.png`;
  if (shot.getAttribute('src') === src) return;
  shot.classList.add('swapping');
  const img = new Image();
  img.onload = img.onerror = () => {
    shot.src = src;
    shot.classList.remove('swapping');
    updateShotAlt();
  };
  img.src = src;
}
tabs.forEach((t, i) => {
  t.tabIndex = t.getAttribute('aria-selected') === 'true' ? 0 : -1;
  t.addEventListener('click', () => selectTab(t));
  t.addEventListener('keydown', (e) => {
    const n = tabs.length;
    const to = { ArrowRight: i + 1, ArrowLeft: i - 1 + n, Home: 0, End: n - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    selectTab(tabs[to % n], true);
  });
});

// ---------- downloads ----------
fetchLatest().then((d) => {
  if (!d) return;
  for (const el of doc.querySelectorAll('.js-version')) el.textContent = el.closest('.pill') ? `v${d.version}` : d.version;
  for (const el of doc.querySelectorAll('.js-msi')) el.href = d.msi.url;
  for (const el of doc.querySelectorAll('.js-msi-size')) {
    const size = `MSI ${formatBytes(d.msi.size)}`;
    el.textContent = el.closest('.small') ? `${size} ·` : `· ${size}`;
  }
  for (const el of doc.querySelectorAll('.js-zip')) if (d.zip) el.href = d.zip.url;
  for (const el of doc.querySelectorAll('.js-sums')) if (d.sums) el.href = d.sums.url;
  for (const el of doc.querySelectorAll('.js-date')) el.textContent = d.date ? `· ${d.date}` : '';
});

// ---------- pedal lab ----------
const lab = doc.getElementById('lab');
if (lab) {
  const SIZE = 200;
  const state = {
    selected: 'brake',
    pedals: {
      clutch: { x: 0, held: false, preset: 'linear', dz: 2 },
      brake: { x: 0, held: false, preset: 'brake-soft-start', dz: 3 },
      throttle: { x: 0, held: false, preset: 'linear', dz: 2 },
    },
    demo: !reducedMotion,
    visible: true,
  };
  const els = {};
  for (const b of lab.querySelectorAll('.pedal')) {
    els[b.dataset.axis] = {
      btn: b,
      raw: b.querySelector('.raw'),
      out: b.querySelector('.out'),
      pct: b.querySelector('.pct'),
    };
  }
  const svg = lab.querySelector('.curve');
  const line = lab.querySelector('.curve-line');
  const dot = lab.querySelector('.curve-dot');
  const crossX = lab.querySelector('.cross-x');
  const crossY = lab.querySelector('.cross-y');
  const inEl = lab.querySelector('.js-in');
  const outEl = lab.querySelector('.js-out');
  const presetBtns = [...lab.querySelectorAll('[data-preset]')];
  const dz = lab.querySelector('.js-dz');
  const dzOut = lab.querySelector('.js-dz-out');
  const colour = { clutch: 'var(--clutch)', brake: 'var(--brake)', throttle: 'var(--throttle)' };

  const stopDemo = () => {
    if (!state.demo) return;
    state.demo = false;
    for (const p of Object.values(state.pedals)) p.held = false;
  };

  function select(axis) {
    state.selected = axis;
    const p = state.pedals[axis];
    for (const [a, e] of Object.entries(els)) e.btn.setAttribute('aria-pressed', String(a === axis));
    svg.style.color = colour[axis];
    line.setAttribute('d', curvePath(p.preset, SIZE));
    presetBtns.forEach((b) => {
      const on = b.dataset.preset === p.preset;
      b.setAttribute('aria-checked', String(on));
      b.tabIndex = on ? 0 : -1;
    });
    dz.value = p.dz;
    syncDz();
  }
  function syncDz() {
    dzOut.textContent = `${dz.value}%`;
    dz.style.setProperty('--p', `${(dz.value / dz.max) * 100}%`);
  }
  function hold(axis, on) {
    state.pedals[axis].held = on;
    els[axis].btn.classList.toggle('held', on);
  }

  for (const [axis, e] of Object.entries(els)) {
    e.btn.addEventListener('pointerdown', (ev) => {
      stopDemo();
      e.btn.setPointerCapture(ev.pointerId);
      select(axis);
      hold(axis, true);
    });
    for (const t of ['pointerup', 'pointercancel', 'lostpointercapture']) e.btn.addEventListener(t, () => hold(axis, false));
    e.btn.addEventListener('keydown', (ev) => {
      if ((ev.key === ' ' || ev.key === 'Enter') && !ev.repeat) {
        ev.preventDefault();
        stopDemo();
        select(axis);
        hold(axis, true);
      }
    });
    e.btn.addEventListener('keyup', (ev) => {
      if (ev.key === ' ' || ev.key === 'Enter') hold(axis, false);
    });
  }
  const keyAxis = { a: 'clutch', s: 'brake', d: 'throttle' };
  addEventListener('keydown', (ev) => {
    const axis = keyAxis[ev.key.toLowerCase()];
    if (!axis || ev.repeat || ev.ctrlKey || ev.metaKey || ev.altKey) return;
    if (ev.target.closest?.('input, textarea, select')) return;
    stopDemo();
    select(axis);
    hold(axis, true);
  });
  addEventListener('keyup', (ev) => {
    const axis = keyAxis[ev.key.toLowerCase()];
    if (axis) hold(axis, false);
  });
  addEventListener('blur', () => Object.keys(els).forEach((a) => hold(a, false)));

  presetBtns.forEach((b, i) => {
    b.addEventListener('click', () => {
      stopDemo();
      state.pedals[state.selected].preset = b.dataset.preset;
      select(state.selected);
    });
    b.addEventListener('keydown', (e) => {
      const n = presetBtns.length;
      const to = { ArrowRight: i + 1, ArrowDown: i + 1, ArrowLeft: i - 1 + n, ArrowUp: i - 1 + n }[e.key];
      if (to === undefined) return;
      e.preventDefault();
      presetBtns[to % n].focus();
      presetBtns[to % n].click();
    });
  });
  dz.addEventListener('input', () => {
    stopDemo();
    state.pedals[state.selected].dz = Number(dz.value);
    syncDz();
  });

  new IntersectionObserver(([e]) => (state.visible = e.isIntersecting)).observe(lab);

  // Idle demo: the brake presses and releases until the visitor takes over.
  let demoT = 0;
  let last = performance.now();
  function frame(now) {
    const dt = Math.min(0.05, (now - last) / 1000);
    last = now;
    if (state.visible) {
      if (state.demo) {
        demoT += dt;
        const phase = demoT % 3.2;
        state.pedals.brake.held = phase > 0.6 && phase < 1.9;
      }
      for (const [axis, p] of Object.entries(state.pedals)) {
        const target = p.held ? 1 : 0;
        // Faster release than press, like a real spring-loaded pedal.
        const k = p.held ? (axis === 'brake' ? 5 : 8) : 11;
        p.x += (target - p.x) * (1 - Math.exp(-k * dt));
        if (Math.abs(target - p.x) < 0.0005) p.x = target;
        const opts = { preset: p.preset, lower: p.dz / 100, upper: 0.02 };
        const out = process(p.x, opts);
        const e = els[axis];
        e.raw.style.height = `calc((100% - 12px) * ${p.x.toFixed(4)})`;
        e.out.style.height = `calc((100% - 12px) * ${out.toFixed(4)})`;
        e.pct.textContent = `${Math.round(out * 100)}%`;
        if (axis === state.selected) {
          const xin = deadzone(p.x, opts.lower, opts.upper);
          const y = spline(PRESETS[p.preset])(xin);
          const cx = xin * SIZE;
          const cy = (1 - y) * SIZE;
          dot.setAttribute('cx', cx.toFixed(2));
          dot.setAttribute('cy', cy.toFixed(2));
          crossX.setAttribute('x1', cx.toFixed(2));
          crossX.setAttribute('x2', cx.toFixed(2));
          crossX.setAttribute('y1', cy.toFixed(2));
          crossY.setAttribute('x2', cx.toFixed(2));
          crossY.setAttribute('y1', cy.toFixed(2));
          crossY.setAttribute('y2', cy.toFixed(2));
          inEl.textContent = `${Math.round(p.x * 100)}%`;
          outEl.textContent = `${Math.round(out * 100)}%`;
        }
      }
    }
    requestAnimationFrame(frame);
  }
  select(state.selected);
  requestAnimationFrame(frame);
}

setLang(detectLang({ query: location.search, stored: storage('openpedal-lang'), languages: navigator.languages || [] }));
loadGallery(doc);
