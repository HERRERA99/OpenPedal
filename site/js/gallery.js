// Community profile gallery (docs/profile-sharing.md). gallery.json is written
// by tools/build_site.py from community/profiles/; each card can copy the
// profile's share code or download its file. Profile text is user content:
// it is only ever set with textContent.
import { shareCode } from './share.js';
import { applyLang } from './i18n.js';

// Current-language text of a hidden label, and its English original (what
// applyLang must remember for the cards, whatever language is shown now).
const label = (doc, id) => doc.getElementById(id)?.textContent ?? '';
const english = (doc, id) => {
  const el = doc.getElementById(id);
  return el?.dataset.i18nEn ?? el?.textContent ?? '';
};

function card(doc, entry) {
  const el = doc.createElement('article');
  el.className = 'gallery-card card';
  const title = doc.createElement('h3');
  title.textContent = entry.name;
  const device = doc.createElement('p');
  device.className = 'small muted';
  device.textContent = entry.deviceName;
  const notes = doc.createElement('p');
  notes.className = 'gallery-notes';
  notes.textContent = entry.notes;

  const actions = doc.createElement('div');
  actions.className = 'gallery-actions';
  const copy = doc.createElement('button');
  copy.type = 'button';
  copy.className = 'btn btn-primary btn-sm';
  copy.dataset.i18n = 'gallery.copy';
  copy.textContent = english(doc, 'gallery-copy');
  copy.addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText(await shareCode(entry.toml));
      copy.textContent = label(doc, 'gallery-copied');
      setTimeout(() => { copy.textContent = label(doc, 'gallery-copy'); }, 2000);
    } catch {
      /* no clipboard access: the download link still works */
    }
  });
  const download = doc.createElement('a');
  download.className = 'btn btn-ghost btn-sm';
  download.dataset.i18n = 'gallery.download';
  download.textContent = english(doc, 'gallery-download');
  download.download = entry.path.split('/').pop();
  download.href = URL.createObjectURL(new Blob([entry.toml], { type: 'application/toml' }));
  actions.append(copy, download);

  el.append(title, device, notes, actions);
  return el;
}

/** Loads gallery.json into `.gallery`; keeps the placeholder if missing. */
export async function loadGallery(doc) {
  const box = doc.querySelector('.gallery');
  if (!box) return;
  let entries;
  try {
    const r = await fetch('gallery.json', { cache: 'no-cache' });
    if (!r.ok) return;
    entries = await r.json();
  } catch {
    return;
  }
  if (!Array.isArray(entries) || entries.length === 0) return;
  box.replaceChildren(...entries.map((e) => card(doc, e)));
  // Cards keep their English text in data-i18n-en for language switches.
  applyLang(box, doc.documentElement.lang || 'en');
}
