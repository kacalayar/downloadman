import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen, Loader2, Video } from "lucide-react";
import { useEffect, useState } from "react";
import { applyTheme, formatBytes } from "../lib/format";
import { api } from "../lib/tauri";
import type { DownloadQueue, MediaInfo, PendingCapture, ProbeResult } from "../lib/types";

const VIDEO_SITE_PATTERN =
  /(^|\.)(youtube\.com|youtu\.be|music\.youtube\.com|vimeo\.com|dailymotion\.com|twitch\.tv|tiktok\.com|twitter\.com|x\.com|facebook\.com|instagram\.com|reddit\.com)$/i;

function isVideoSiteUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw.trim());
    return (
      (parsed.protocol === "http:" || parsed.protocol === "https:") &&
      VIDEO_SITE_PATTERN.test(parsed.hostname)
    );
  } catch {
    return false;
  }
}

interface NewDownloadDialogProps {
  token: string | null;
}

export function NewDownloadDialog({ token }: NewDownloadDialogProps) {
  const [url, setUrl] = useState("");
  const [filename, setFilename] = useState("");
  const [saveDir, setSaveDir] = useState("");
  const [queueId, setQueueId] = useState("main");
  const [connections, setConnections] = useState(8);
  const [queues, setQueues] = useState<DownloadQueue[]>([]);
  const [capture, setCapture] = useState<PendingCapture | null>(null);
  const [probe, setProbe] = useState<ProbeResult | null>(null);
  const [mediaInfo, setMediaInfo] = useState<MediaInfo | null>(null);
  const [selectedFormatId, setSelectedFormatId] = useState<string>("");
  const [probing, setProbing] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        void handleCancel();
      }
    };
    window.addEventListener("keydown", onKeyDown);

    void (async () => {
      try {
        const [settings, queueList, pending] = await Promise.all([
          api.getSettings(),
          api.listQueues(),
          token ? api.getPendingCapture(token) : Promise.resolve(null),
        ]);
        applyTheme(settings.theme);
        setConnections(settings.default_connections);
        setSaveDir(settings.base_download_dir);
        setQueues(queueList);
        if (queueList[0]) setQueueId(queueList[0].id);

        if (pending) {
          setCapture(pending);
          setUrl(pending.url);
          if (pending.filename) setFilename(pending.filename);
          await runProbe(pending.url, pending);
        }
      } catch (err) {
        setError(`Failed to load dialog settings: ${String(err)}`);
      }
    })();

    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [token]);

  const runProbe = async (targetUrl: string, cap?: PendingCapture | null) => {
    const trimmed = targetUrl.trim();
    if (!trimmed) return;
    setProbing(true);
    setError(null);
    setMediaInfo(null);
    try {
      if (isVideoSiteUrl(trimmed)) {
        const info = await api.probeMediaFormats(trimmed);
        setMediaInfo(info);
        if (info.formats[0]) {
          setSelectedFormatId(info.formats[0].id);
        }
        const ext = info.formats[0]?.audio_only ? "m4a" : "mp4";
        setFilename(`${info.title}.${ext}`);
        setProbe(null);
        return;
      }

      const res = await api.probeUrl({
        url: trimmed,
        filename: cap?.filename ?? null,
        referrer: cap?.referrer ?? null,
        user_agent: cap?.user_agent ?? null,
        cookies: cap?.cookies ?? null,
        mime_type: cap?.mime_type ?? null,
        content_length: cap?.content_length ?? null,
        headers: cap?.headers ?? {},
      });
      setProbe(res);
      setFilename(res.filename);
      setSaveDir(res.suggested_dir);
    } catch (err) {
      setError(String(err));
    } finally {
      setProbing(false);
    }
  };

  const handleBrowse = async () => {
    const selected = await open({ directory: true, defaultPath: saveDir || undefined });
    if (typeof selected === "string") {
      setSaveDir(selected);
    }
  };

  const handleSubmit = async (startNow: boolean) => {
    if (!url.trim()) {
      setError("Please enter a valid HTTP or HTTPS URL.");
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      const headers: Record<string, string> = { ...(capture?.headers ?? {}) };
      if (selectedFormatId && isVideoSiteUrl(url)) {
        headers["x-dm-ytdlp-format"] = selectedFormatId;
      }

      await api.createDownload(
        {
          url: url.trim(),
          filename: filename.trim() || null,
          save_dir: saveDir.trim() || null,
          queue_id: queueId,
          referrer: capture?.referrer ?? null,
          user_agent: capture?.user_agent ?? null,
          cookies: capture?.cookies ?? null,
          mime_type: probe?.mime_type ?? capture?.mime_type ?? null,
          content_length: probe?.total_size ?? capture?.content_length ?? null,
          headers,
          max_connections: connections,
        },
        startNow,
        token,
      );
      await getCurrentWindow().close();
    } catch (err) {
      setError(String(err));
      setSubmitting(false);
    }
  };

  const handleCancel = async () => {
    if (token) {
      await api.discardPendingCapture(token);
    }
    await getCurrentWindow().close();
  };

  return (
    <div className="flex h-full flex-col justify-between bg-surface p-4 text-fg">
      <div className="space-y-3">
        <div className="flex items-center justify-between">
          <h1 className="text-sm font-semibold">New Download</h1>
          {capture && (
            <span className="rounded-full bg-accent/15 px-2 py-0.5 text-[10px] font-medium uppercase text-accent">
              from {capture.source}
            </span>
          )}
        </div>

        <div>
          <label className="mb-1 block text-xs text-fg-muted">Download URL</label>
          <div className="flex gap-2">
            <input
              type="url"
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              onBlur={() => {
                if (!probe && url.trim()) void runProbe(url, capture);
              }}
              placeholder="https://example.com/file.zip"
              className="flex-1 rounded-md border border-border bg-surface-elevated px-2.5 py-1.5 text-xs focus:border-accent focus:outline-none"
            />
            <button
              type="button"
              onClick={() => void runProbe(url, capture)}
              disabled={probing || !url.trim()}
              className="flex items-center gap-1 rounded-md border border-border bg-surface-elevated px-3 py-1.5 text-xs hover:bg-surface-muted disabled:opacity-50"
            >
              {probing && <Loader2 className="h-3 w-3 animate-spin" />}
              Check
            </button>
          </div>
        </div>

        <div className="grid grid-cols-[1fr_auto] gap-3">
          <div>
            <label className="mb-1 block text-xs text-fg-muted">File Name</label>
            <input
              type="text"
              value={filename}
              onChange={(e) => setFilename(e.target.value)}
              placeholder="Auto-detected from server"
              className="w-full rounded-md border border-border bg-surface-elevated px-2.5 py-1.5 text-xs focus:border-accent focus:outline-none"
            />
          </div>
          <div className="w-28">
            <label className="mb-1 block text-xs text-fg-muted">Size</label>
            <div className="rounded-md border border-border bg-surface-muted px-2.5 py-1.5 text-xs tabular-nums">
              {probe ? formatBytes(probe.total_size) : "—"}
            </div>
          </div>
        </div>

        <div>
          <label className="mb-1 block text-xs text-fg-muted">Save To</label>
          <div className="flex gap-2">
            <input
              type="text"
              value={saveDir}
              onChange={(e) => setSaveDir(e.target.value)}
              className="flex-1 rounded-md border border-border bg-surface-elevated px-2.5 py-1.5 text-xs focus:border-accent focus:outline-none"
            />
            <button
              type="button"
              onClick={() => void handleBrowse()}
              className="flex items-center gap-1 rounded-md border border-border bg-surface-elevated px-2.5 py-1.5 text-xs hover:bg-surface-muted"
            >
              <FolderOpen className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <div className="grid grid-cols-2 gap-3">
          <div>
            <label className="mb-1 block text-xs text-fg-muted">Queue</label>
            <select
              value={queueId}
              onChange={(e) => setQueueId(e.target.value)}
              className="w-full rounded-md border border-border bg-surface-elevated px-2.5 py-1.5 text-xs focus:border-accent focus:outline-none"
            >
              {queues.map((q) => (
                <option key={q.id} value={q.id}>
                  {q.name}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label className="mb-1 block text-xs text-fg-muted">Connections (1–32)</label>
            <input
              type="number"
              min={1}
              max={32}
              value={connections}
              onChange={(e) => setConnections(Math.max(1, Math.min(32, Number(e.target.value) || 1)))}
              className="w-full rounded-md border border-border bg-surface-elevated px-2.5 py-1.5 text-xs tabular-nums focus:border-accent focus:outline-none"
            />
          </div>
        </div>

        {mediaInfo && (
          <div className="space-y-1.5 rounded-md border border-accent/30 bg-accent/10 p-2.5 text-xs">
            <div className="flex items-center gap-1.5 font-medium text-accent">
              <Video className="h-3.5 w-3.5" />
              <span className="truncate">{mediaInfo.title}</span>
            </div>
            <div className="flex items-center gap-2">
              <label className="text-[11px] text-fg-muted">Quality:</label>
              <select
                value={selectedFormatId}
                onChange={(e) => {
                  const fmtId = e.target.value;
                  setSelectedFormatId(fmtId);
                  const chosen = mediaInfo.formats.find((f) => f.id === fmtId);
                  if (chosen) {
                    setFilename(`${mediaInfo.title}.${chosen.ext}`);
                  }
                }}
                className="flex-1 rounded border border-border bg-surface-elevated px-2 py-1 text-xs"
              >
                {mediaInfo.formats.map((f) => (
                  <option key={f.id} value={f.id}>
                    {f.label}
                    {f.approx_size ? ` (~${formatBytes(f.approx_size)})` : ""}
                  </option>
                ))}
              </select>
            </div>
          </div>
        )}

        {probe && (
          <div className="text-[11px] text-fg-muted">
            Resume supported:{" "}
            <span className={probe.supports_range ? "text-emerald-600 dark:text-emerald-400" : "text-amber-600"}>
              {probe.supports_range ? "Yes (multi-segment)" : "No (single stream)"}
            </span>
          </div>
        )}

        {error && (
          <div className="rounded border border-rose-500/40 bg-rose-500/10 px-2.5 py-1.5 text-xs text-rose-600 dark:text-rose-300">
            {error}
          </div>
        )}
      </div>

      <div className="mt-4 flex justify-end gap-2 border-t border-border pt-3">
        <button
          type="button"
          onClick={() => void handleCancel()}
          className="rounded-md border border-border bg-surface-elevated px-3.5 py-1.5 text-xs font-medium hover:bg-surface-muted"
        >
          Cancel
        </button>
        <button
          type="button"
          disabled={submitting}
          onClick={() => void handleSubmit(false)}
          className="rounded-md border border-border bg-surface-elevated px-3.5 py-1.5 text-xs font-medium hover:bg-surface-muted disabled:opacity-50"
        >
          Download Later
        </button>
        <button
          type="button"
          disabled={submitting}
          onClick={() => void handleSubmit(true)}
          className="rounded-md bg-accent px-4 py-1.5 text-xs font-medium text-white hover:bg-accent-hover disabled:opacity-50"
        >
          Start Download
        </button>
      </div>
    </div>
  );
}
