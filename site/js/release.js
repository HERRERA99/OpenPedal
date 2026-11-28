// Picks the download links out of GitHub's "latest release" API answer, so
// the page never needs editing when a new version is published.

export const REPO = 'HERRERA99/OpenPedal';
export const LATEST_API = `https://api.github.com/repos/${REPO}/releases/latest`;
export const LATEST_PAGE = `https://github.com/${REPO}/releases/latest`;

/**
 * Returns `{ version, date, msi, zip, sums, page }` from a release object,
 * or `null` when it is not a usable stable release. Each asset is
 * `{ url, size }` or `null`.
 */
export function pickDownloads(release) {
  if (!release || release.draft || release.prerelease || !Array.isArray(release.assets)) return null;
  const find = (re) => {
    const a = release.assets.find((x) => re.test(x.name ?? ''));
    return a ? { url: a.browser_download_url, size: a.size } : null;
  };
  const msi = find(/^OpenPedal-.*-x64\.msi$/);
  if (!msi) return null;
  return {
    version: String(release.tag_name ?? '').replace(/^v/, ''),
    date: release.published_at ? release.published_at.slice(0, 10) : '',
    msi,
    zip: find(/^OpenPedal-.*-portable\.zip$/),
    sums: find(/^SHA256SUMS$/),
    page: release.html_url || LATEST_PAGE,
  };
}

/** "10.3 MB" style sizes (decimal units, one decimal place). */
export function formatBytes(bytes) {
  if (!Number.isFinite(bytes) || bytes < 0) return '';
  const units = ['B', 'KB', 'MB', 'GB'];
  let v = bytes;
  let i = 0;
  while (v >= 1000 && i < units.length - 1) {
    v /= 1000;
    i++;
  }
  return i === 0 ? `${v} B` : `${v.toFixed(1)} ${units[i]}`;
}

/** Fetches the latest release; resolves to `null` on any failure. */
export async function fetchLatest(fetchImpl = globalThis.fetch) {
  try {
    const res = await fetchImpl(LATEST_API, { headers: { Accept: 'application/vnd.github+json' } });
    if (!res.ok) return null;
    return pickDownloads(await res.json());
  } catch {
    return null;
  }
}
