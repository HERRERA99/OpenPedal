import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { ES, detectLang, parseAttrSpec } from '../js/i18n.js';

const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
const keys = new Set([
  ...[...html.matchAll(/data-i18n="([^"]+)"/g)].map((m) => m[1]),
  ...[...html.matchAll(/data-i18n-attr="([^"]+)"/g)].flatMap((m) => parseAttrSpec(m[1]).map(([, k]) => k)),
]);

test('every key in index.html has a Spanish translation', () => {
  const missing = [...keys].filter((k) => !(k in ES));
  assert.deepEqual(missing, []);
});

test('no unused Spanish strings', () => {
  const unused = Object.keys(ES).filter((k) => !keys.has(k));
  assert.deepEqual(unused, []);
});

test('translations keep the same inline markup as the English text', () => {
  const tags = (s) => [...s.matchAll(/<\/?([a-z]+)/g)].map((m) => m[1]).join(',');
  for (const m of html.matchAll(/<([a-z0-9]+)[^>]*\sdata-i18n="([^"]+)"[^>]*>([\s\S]*?)<\/\1>/g)) {
    assert.equal(tags(ES[m[2]]), tags(m[3]), m[2]);
  }
});

test('detectLang: query, then stored choice, then browser, then English', () => {
  assert.equal(detectLang({ query: '?lang=es', stored: 'en', languages: ['en-US'] }), 'es');
  assert.equal(detectLang({ query: '?lang=xx', stored: 'es' }), 'es');
  assert.equal(detectLang({ languages: ['fr-FR', 'es-ES'] }), 'es');
  assert.equal(detectLang({ languages: ['de'] }), 'en');
  assert.equal(detectLang(), 'en');
});

test('parseAttrSpec splits attribute:key pairs', () => {
  assert.deepEqual(parseAttrSpec('content:a.b; alt:c'), [['content', 'a.b'], ['alt', 'c']]);
  assert.deepEqual(parseAttrSpec(''), []);
  assert.deepEqual(parseAttrSpec('broken'), []);
});
