(() => {
  const api = globalThis.browser ?? globalThis.chrome;
  const BUTTON_ID = "downloadman-floating-video-btn";

  const SUPPORTED_VIDEO_SITES = [
    /(^|\.)youtube\.com$/i,
    /(^|\.)youtu\.be$/i,
    /(^|\.)vimeo\.com$/i,
    /(^|\.)dailymotion\.com$/i,
    /(^|\.)twitch\.tv$/i,
  ];

  function isSupportedWatchPage() {
    const host = location.hostname;
    if (!SUPPORTED_VIDEO_SITES.some((re) => re.test(host))) return false;
    if (/youtube\.com$/i.test(host)) {
      return (
        location.pathname.startsWith("/watch") ||
        location.pathname.startsWith("/shorts/") ||
        location.pathname.startsWith("/live/")
      );
    }
    return true;
  }

  let activeVideoUrl = null;
  let btn = null;

  function ensureButton() {
    if (btn && document.body.contains(btn)) return btn;
    btn = document.createElement("button");
    btn.id = BUTTON_ID;
    btn.type = "button";
    btn.textContent = "↓ Download with DownloadMan";
    Object.assign(btn.style, {
      position: "fixed",
      top: "76px",
      right: "20px",
      zIndex: "2147483647",
      padding: "8px 14px",
      borderRadius: "999px",
      border: "1px solid rgba(255,255,255,0.22)",
      background: "linear-gradient(135deg, #0ea5e9, #2563eb)",
      color: "#ffffff",
      fontFamily: '"Segoe UI", system-ui, sans-serif',
      fontSize: "12px",
      fontWeight: "600",
      cursor: "pointer",
      boxShadow: "0 8px 24px rgba(0,0,0,0.35)",
      opacity: "0.92",
      transition: "transform 120ms ease, opacity 120ms ease",
      display: "none",
    });

    btn.addEventListener("mouseenter", () => {
      btn.style.opacity = "1";
      btn.style.transform = "translateY(-1px)";
    });
    btn.addEventListener("mouseleave", () => {
      btn.style.opacity = "0.92";
      btn.style.transform = "translateY(0)";
    });
    btn.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      const targetUrl = activeVideoUrl || location.href;
      api.runtime.sendMessage({
        type: "capture_page_video",
        url: targetUrl,
        referrer: location.href,
        title: document.title.replace(/\s*-\s*YouTube$/i, "").trim(),
      });
    });

    document.body.appendChild(btn);
    return btn;
  }

  function findDirectVideoSrc() {
    const videos = Array.from(document.querySelectorAll("video"));
    for (const v of videos) {
      const rect = v.getBoundingClientRect();
      if (rect.width < 200 || rect.height < 120) continue;
      const src = v.currentSrc || v.src || "";
      if (/^https?:\/\//i.test(src) && !src.startsWith("blob:")) {
        return src;
      }
      const source = v.querySelector("source[src]");
      if (source && /^https?:\/\//i.test(source.src)) {
        return source.src;
      }
    }
    return null;
  }

  function refreshVisibility() {
    if (!document.body || document.hidden) return;
    const button = ensureButton();

    if (isSupportedWatchPage()) {
      activeVideoUrl = location.href;
      button.style.display = "block";
      return;
    }

    const directSrc = findDirectVideoSrc();
    if (directSrc) {
      activeVideoUrl = directSrc;
      button.style.display = "block";
      return;
    }

    button.style.display = activeVideoUrl ? "block" : "none";
  }

  // Receive push notifications from background webRequest sniffer instead of polling every tab.
  api.runtime.onMessage.addListener((message) => {
    if (message?.type === "media_detected" && message.url) {
      activeVideoUrl = message.url;
      refreshVisibility();
    }
  });

  // Check once on initial load in case media arrived before content script mounted.
  api.runtime.sendMessage({ type: "get_detected_media" }, (resp) => {
    if (resp && resp.url) {
      activeVideoUrl = resp.url;
      refreshVisibility();
    }
  });

  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) refreshVisibility();
  });

  let lastHref = location.href;
  const observer = new MutationObserver(() => {
    if (location.href !== lastHref) {
      lastHref = location.href;
      setTimeout(refreshVisibility, 300);
    }
  });

  if (document.body) {
    refreshVisibility();
    observer.observe(document.documentElement, { childList: true, subtree: true });
  } else {
    document.addEventListener("DOMContentLoaded", () => {
      refreshVisibility();
      observer.observe(document.documentElement, { childList: true, subtree: true });
    });
  }

  // SPA navigations (e.g. YouTube) are handled by the MutationObserver above.
})();
