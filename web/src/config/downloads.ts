export type DownloadChannel = 'mirror' | 'direct';

export const REPO_URL = 'https://github.com/Mars-Sea/PawCursor';
export const RELEASES_URL = `${REPO_URL}/releases/latest`;
export const RELEASES_API_URL = 'https://api.github.com/repos/Mars-Sea/PawCursor/releases/latest';
const DOWNLOAD_URL = `${RELEASES_URL}/download`;

const SEMVER_RE = /^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$/;

function normalizeVersionTag(raw: string | undefined): string | null {
  const trimmed = (raw ?? '').trim();
  if (!SEMVER_RE.test(trimmed)) return null;
  return trimmed.startsWith('v') || trimmed.startsWith('V') ? `v${trimmed.slice(1)}` : `v${trimmed}`;
}

function compareSemver(a: string, b: string): number {
  const ma = a.match(SEMVER_RE);
  const mb = b.match(SEMVER_RE);
  if (!ma || !mb) return 0;
  for (let i = 1; i <= 3; i += 1) {
    const diff = Number(ma[i]) - Number(mb[i]);
    if (diff !== 0) return diff;
  }
  if (!ma[4] && mb[4]) return 1;
  if (ma[4] && !mb[4]) return -1;
  return (ma[4] ?? '').localeCompare(mb[4] ?? '');
}

export const FALLBACK_APP_VERSION =
  normalizeVersionTag(typeof __APP_VERSION__ === 'string' ? __APP_VERSION__ : undefined) ?? 'v0.3.3';

export async function fetchLatestReleaseVersion(signal?: AbortSignal): Promise<string | null> {
  const controller = new AbortController();
  const timer = window.setTimeout(() => controller.abort(), 5000);
  const onAbort = () => controller.abort();
  signal?.addEventListener('abort', onAbort, { once: true });
  try {
    const res = await fetch(RELEASES_API_URL, {
      headers: { Accept: 'application/vnd.github+json' },
      signal: controller.signal,
    });
    if (!res.ok) return null;
    const data = (await res.json()) as { tag_name?: unknown };
    if (typeof data.tag_name !== 'string') return null;
    const remote = normalizeVersionTag(data.tag_name);
    if (!remote) return null;
    return compareSemver(remote, FALLBACK_APP_VERSION) >= 0 ? remote : FALLBACK_APP_VERSION;
  } catch {
    return null;
  } finally {
    window.clearTimeout(timer);
    signal?.removeEventListener('abort', onAbort);
  }
}

export const MAC_ARM64_URL = `${DOWNLOAD_URL}/PawCursor-macos-arm64.dmg`;
export const MAC_X64_URL = `${DOWNLOAD_URL}/PawCursor-macos-x86_64.dmg`;
export const WIN_X64_URL = `${DOWNLOAD_URL}/PawCursor-windows-x86_64.exe`;
export const WIN_ARM64_URL = `${DOWNLOAD_URL}/PawCursor-windows-arm64.exe`;
export const LINUX_X64_APPIMAGE_URL = `${DOWNLOAD_URL}/PawCursor-linux-x86_64.AppImage`;
export const LINUX_X64_DEB_URL = `${DOWNLOAD_URL}/PawCursor-linux-x86_64.deb`;
export const LINUX_ARM64_APPIMAGE_URL = `${DOWNLOAD_URL}/PawCursor-linux-arm64.AppImage`;
export const LINUX_ARM64_DEB_URL = `${DOWNLOAD_URL}/PawCursor-linux-arm64.deb`;

const DEFAULT_PRIMARY_PROXY = 'https://gh-proxy.com/';

function normalizeProxyPrefix(raw: string | undefined): string | null {
  const trimmed = (raw ?? '').trim();
  if (!trimmed) return null;
  if (!/^https?:\/\//i.test(trimmed)) return null;
  return trimmed.endsWith('/') ? trimmed : `${trimmed}/`;
}

interface MirrorNode {
  prefix: string;
  host: string;
}

function toMirrorNode(prefix: string): MirrorNode {
  let host = prefix.replace(/^https?:\/\//i, '').replace(/\/+$/, '');
  try {
    host = new URL(prefix).host;
  } catch {
    // Keep sanitized fallback string
  }
  return { prefix, host };
}

function buildMirrorNodes(): MirrorNode[] {
  const envPrimary = normalizeProxyPrefix(import.meta.env.VITE_DOWNLOAD_PROXY_PREFIX);
  const envFallback = normalizeProxyPrefix(import.meta.env.VITE_DOWNLOAD_PROXY_FALLBACK_PREFIX);

  const primary = envPrimary ?? DEFAULT_PRIMARY_PROXY;
  const prefixes = [primary];
  if (envFallback && envFallback !== primary) {
    prefixes.push(envFallback);
  }

  return prefixes.map(toMirrorNode);
}

export const MIRROR_NODES: readonly MirrorNode[] = buildMirrorNodes();

export function resolveDownloadUrl(
  directUrl: string,
  channel: DownloadChannel,
  mirrorIndex = 0,
): string {
  if (channel === 'direct' || directUrl === RELEASES_URL) {
    return directUrl;
  }
  const node = MIRROR_NODES[mirrorIndex] ?? MIRROR_NODES[0];
  if (!node) return directUrl;
  return `${node.prefix}${directUrl}`;
}
