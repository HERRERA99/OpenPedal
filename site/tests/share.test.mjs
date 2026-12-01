import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { shareCode, readShareCode, SHARE_PREFIX } from '../js/share.js';

const toml = readFileSync(new URL('../../community/profiles/thrustmaster-t3pm/gt-trail-braking.toml', import.meta.url), 'utf8')
  .replace(/\r\n/g, '\n');

test('share codes round-trip and look like the app\'s', async () => {
  const code = await shareCode(toml);
  assert.ok(code.startsWith(SHARE_PREFIX));
  assert.match(code.slice(SHARE_PREFIX.length), /^[A-Za-z0-9_-]+$/, 'base64url without padding');
  assert.equal(await readShareCode(code), toml);
  // Pasted with line breaks and text around it.
  const wrapped = `Try this: ${code.slice(0, 40)}\n ${code.slice(40)}\n`;
  assert.equal(await readShareCode(wrapped), toml);
});

test('the code the Rust test imports decodes to the gallery profile', async () => {
  const fixture = readFileSync(new URL('../../crates/openpedal-storage/tests/fixtures/js-share-code.txt', import.meta.url), 'utf8');
  assert.equal(await readShareCode(fixture), toml);
});

test('not a code', async () => {
  await assert.rejects(readShareCode('hello'));
});
