export const NATIVE_HOST_NAME = "com.downloadman.host";

export const DEFAULT_EXTENSIONS = [
  "zip", "rar", "7z", "tar", "gz", "bz2", "xz", "zst", "iso",
  "exe", "msi", "msix", "appx", "dmg", "deb", "rpm", "apk",
  "mp4", "mkv", "webm", "avi", "mov", "wmv", "flv",
  "mp3", "flac", "wav", "aac", "ogg", "m4a", "opus",
  "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "epub"
];

export const DEFAULT_PREFS = {
  enabled: true,
  minSizeBytes: 0,
  excludedHosts: [],
  extensions: DEFAULT_EXTENSIONS,
};

export function shouldIntercept(item, prefs) {
  if (!prefs.enabled) return false;
  const rawUrl = item.finalUrl || item.url;
  if (!rawUrl) return false;

  let parsed;
  try {
    parsed = new URL(rawUrl);
  } catch {
    return false;
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return false;

  const host = parsed.hostname.toLowerCase();
  if (prefs.excludedHosts.some((h) => h && (host === h || host.endsWith(`.${h}`)))) {
    return false;
  }

  if (prefs.minSizeBytes > 0 && item.fileSize > 0 && item.fileSize < prefs.minSizeBytes) {
    return false;
  }

  const candidate = (item.filename || parsed.pathname || "").toLowerCase();
  const dotIdx = candidate.lastIndexOf(".");
  if (dotIdx === -1) return false;
  const ext = candidate.slice(dotIdx + 1);
  return prefs.extensions.includes(ext);
}
