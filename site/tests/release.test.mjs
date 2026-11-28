import { test } from 'node:test';
import assert from 'node:assert/strict';
import { pickDownloads, formatBytes, fetchLatest, LATEST_API } from '../js/release.js';

const asset = (name, size = 1) => ({ name, size, browser_download_url: `https://example.test/${name}` });
const release = (over = {}) => ({
  tag_name: 'v0.3.0',
  published_at: '2026-11-28T10:00:00Z',
  html_url: 'https://github.com/HERRERA99/OpenPedal/releases/tag/v0.3.0',
  draft: false,
  prerelease: false,
  assets: [
    asset('latest.json'),
    asset('latest.json.sig'),
    asset('OpenPedal-0.3.0-x64.msi', 10309632),
    asset('OpenPedal-0.3.0-x64-portable.zip', 9000000),
    asset('SHA256SUMS'),
  ],
  ...over,
});

test('picks the MSI, ZIP and checksums of a stable release', () => {
  const d = pickDownloads(release());
  assert.equal(d.version, '0.3.0');
  assert.equal(d.date, '2026-11-28');
  assert.equal(d.msi.url, 'https://example.test/OpenPedal-0.3.0-x64.msi');
  assert.equal(d.msi.size, 10309632);
  assert.equal(d.zip.url, 'https://example.test/OpenPedal-0.3.0-x64-portable.zip');
  assert.equal(d.sums.url, 'https://example.test/SHA256SUMS');
});

test('rejects drafts, prereleases and releases without an MSI', () => {
  assert.equal(pickDownloads(release({ draft: true })), null);
  assert.equal(pickDownloads(release({ prerelease: true })), null);
  assert.equal(pickDownloads(release({ assets: [asset('SHA256SUMS')] })), null);
  assert.equal(pickDownloads(null), null);
  assert.equal(pickDownloads({ message: 'API rate limit exceeded' }), null);
});

test('missing ZIP is allowed', () => {
  const d = pickDownloads(release({ assets: [asset('OpenPedal-1.0.0-x64.msi')] }));
  assert.equal(d.zip, null);
  assert.equal(d.version, '0.3.0');
});

test('formatBytes uses decimal units', () => {
  assert.equal(formatBytes(512), '512 B');
  assert.equal(formatBytes(10309632), '10.3 MB');
  assert.equal(formatBytes(1500), '1.5 KB');
  assert.equal(formatBytes(-1), '');
  assert.equal(formatBytes(NaN), '');
});

test('fetchLatest resolves to null on network or HTTP errors', async () => {
  assert.equal(await fetchLatest(async () => { throw new Error('offline'); }), null);
  assert.equal(await fetchLatest(async () => ({ ok: false })), null);
  let url;
  const d = await fetchLatest(async (u) => {
    url = u;
    return { ok: true, json: async () => release() };
  });
  assert.equal(url, LATEST_API);
  assert.equal(d.version, '0.3.0');
});
