import { DEFAULT_PREFS, NATIVE_HOST_NAME, shouldIntercept } from "./rules.js";

const api = globalThis.browser ?? globalThis.chrome;

async function getPrefs() {
  const stored = await api.storage.local.get(DEFAULT_PREFS);
  return { ...DEFAULT_PREFS, ...stored };
}

async function getCookieHeader(url) {
  try {
    const cookies = await api.cookies.getAll({ url });
    if (!cookies || cookies.length === 0) return null;
    return cookies.map((c) => `${c.name}=${c.value}`).join("; ");
  } catch {
    return null;
  }
}

function sendNative(payload) {
  return new Promise((resolve) => {
    try {
      api.runtime.sendNativeMessage(NATIVE_HOST_NAME, payload, (response) => {
        if (api.runtime.lastError) {
          resolve({ type: "error", message: api.runtime.lastError.message });
          return;
        }
        resolve(response ?? { type: "error", message: "Empty response from native host" });
      });
    } catch (err) {
      resolve({ type: "error", message: String(err) });
    }
  });
}

async function forwardDownload({
  url,
  filename = null,
  referrer = null,
  mimeType = null,
  contentLength = null,
  forceDialog = true,
}) {
  const cookies = await getCookieHeader(url);
  return sendNative({
    type: "capture_download",
    url,
    filename,
    referrer,
    user_agent: navigator.userAgent,
    cookies,
    mime_type: mimeType,
    content_length: contentLength && contentLength > 0 ? contentLength : null,
    headers: {},
    force_dialog: forceDialog,
  });
}

api.runtime.onInstalled.addListener(() => {
  api.contextMenus.create({
    id: "downloadman-capture-link",
    title: "Download with DownloadMan",
    contexts: ["link"],
  });
});

api.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId !== "downloadman-capture-link" || !info.linkUrl) return;
  await forwardDownload({
    url: info.linkUrl,
    referrer: tab?.url ?? null,
    forceDialog: true,
  });
});

api.downloads.onCreated.addListener(async (item) => {
  const prefs = await getPrefs();
  if (!shouldIntercept(item, prefs)) return;

  const url = item.finalUrl || item.url;
  const resp = await forwardDownload({
    url,
    filename: item.filename ? item.filename.split(/[/\\]/).pop() : null,
    referrer: item.referrer || null,
    mimeType: item.mime || null,
    contentLength: item.fileSize > 0 ? item.fileSize : null,
    forceDialog: true,
  });

  // Only cancel the browser's built-in download once the desktop app confirms receipt.
  if (resp && resp.type === "accepted") {
    try {
      await api.downloads.cancel(item.id);
      await api.downloads.erase({ id: item.id });
    } catch {
      // Download may have already finished before cancel arrived.
    }
  }
});

api.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (message?.type === "ping_host") {
    void sendNative({ type: "ping" }).then(sendResponse);
    return true;
  }
  return false;
});
