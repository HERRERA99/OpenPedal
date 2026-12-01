// Profile share codes, as the app makes them (crates/openpedal-storage/src/
// share.rs): "OPENPEDAL1:" + base64url (no padding) of the profile TOML
// compressed with raw DEFLATE. tests/share.test.mjs round-trips them, and a
// Rust test imports a code made here.

export const SHARE_PREFIX = 'OPENPEDAL1:';

function base64url(bytes) {
  let bin = '';
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

function fromBase64url(text) {
  const b64 = text.replace(/-/g, '+').replace(/_/g, '/');
  const bin = atob(b64 + '='.repeat((4 - (b64.length % 4)) % 4));
  return Uint8Array.from(bin, (c) => c.charCodeAt(0));
}

async function pipe(bytes, stream) {
  const out = new Blob([bytes]).stream().pipeThrough(stream);
  return new Uint8Array(await new Response(out).arrayBuffer());
}

/** The share code of a profile's TOML text. */
export async function shareCode(toml) {
  const packed = await pipe(new TextEncoder().encode(toml), new CompressionStream('deflate-raw'));
  return SHARE_PREFIX + base64url(packed);
}

/** The TOML inside a share code (whitespace inside the code is ignored). */
export async function readShareCode(code) {
  const i = code.indexOf(SHARE_PREFIX);
  if (i < 0) throw new Error('not an OpenPedal profile code');
  const body = code.slice(i + SHARE_PREFIX.length).replace(/\s+/g, '');
  const bytes = await pipe(fromBase64url(body), new DecompressionStream('deflate-raw'));
  return new TextDecoder().decode(bytes);
}
