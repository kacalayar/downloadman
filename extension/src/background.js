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

api.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (message?.type === "ping_host") {
    void sendNative({ type: "ping" }).then(sendResponse);
    return true;
  }
  if (message?.type === "capture_page_video" && message.url) {
    void forwardDownload({
      url: message.url,
      filename: null,
      referrer: message.referrer || sender?.tab?.url || null,
      forceDialog: true,
    }).then(sendResponse);
    return true;
  }
  if (message?.type === "get_detected_media") {
    const tabId = sender?.tab?.id;
    const entry = tabId != null ? detectedMediaByTab.get(tabId) : null;
    sendResponse(entry ?? null);
    return false;
  }
  return false;
});

// Lightweight webRequest media sniffer for non-YouTube MP4/WebM/HLS streams.
const detectedMediaByTab = new Map();

function isSniffableMedia(url, contentType) {
  if (!/^https?:\/\//i.test(url)) return false;
  if (/googlevideo\.com/i.test(url)) return false; // Handled via watch page + yt-dlp.
  const lowerUrl = url.split("?")[0].toLowerCase();
  if (lowerUrl.endsWith(".m3u8") || lowerUrl.endsWith(".mp4") || lowerUrl.endsWith(".webm")) {
    return true;
  }
  const ct = (contentType || "").toLowerCase();
  return (
    ct.includes("application/vnd.apple.mpegurl") ||
    ct.includes("application/x-mpegurl") ||
    ct.startsWith("video/mp4") ||
    ct.startsWith("video/webm")
  );
}

if (api.webRequest && api.webRequest.onHeadersReceived) {
  api.webRequest.onHeadersReceived.addListener(
    (details) => {
      if (details.tabId < 0) return;
      const ctHeader = (details.responseHeaders || []).find(
        (h) => h.name && h.name.toLowerCase() === "content-type",
      );
      if (isSniffableMedia(details.url, ctHeader?.value)) {
        detectedMediaByTab.set(details.tabId, {
          url: details.url,
          contentType: ctHeader?.value || null,
          ts: Date.now(),
        });
        if (api.tabs && api.tabs.sendMessage) {
          void api.tabs
            .sendMessage(details.tabId, { type: "media_detected", url: details.url })
            .catch(() => {});
        }
      }
    },
    { urls: ["<all_urls>"] },
    ["responseHeaders"],
  );
}

if (api.tabs && api.tabs.onRemoved) {
  api.tabs.onRemoved.addListener((tabId) => {
    detectedMediaByTab.delete(tabId);
  });
}
