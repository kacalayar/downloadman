import { getCurrentWindow } from "@tauri-apps/api/window";
import { FolderOpen, Pause, Play } from "lucide-react";
import { useEffect, useState } from "react";
import { SegmentMapBar } from "../components/SegmentMapBar";
import { SpeedSparkline } from "../components/SpeedSparkline";
import { StatusBadge } from "../components/StatusBadge";
import {
  applyTheme,
  formatBytes,
  formatEta,
  formatSpeed,
  progressPercent,
} from "../lib/format";
import { api } from "../lib/tauri";
import type { DownloadSnapshot } from "../lib/types";

export function ProgressWindow({ downloadId }: { downloadId: string }) {
  const [snap, setSnap] = useState<DownloadSnapshot | null>(null);
  const [samples, setSamples] = useState<number[]>([]);
  const [limitKb, setLimitKb] = useState("");
  const [loadError, setLoadError] = useState<string | null>(null);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") void getCurrentWindow().close();
    };
    window.addEventListener("keydown", onKeyDown);

    void (async () => {
      try {
        const [settings, detail] = await Promise.all([
          api.getSettings(),
          api.getDownloadDetail(downloadId),
        ]);
        applyTheme(settings.theme);
        setSnap(detail);
        if (detail.speed_limit_bps) {
          setLimitKb(String(Math.round(detail.speed_limit_bps / 1024)));
        }

        unlisten = await api.onSnapshots((items) => {
          const found = items.find((i) => i.id === downloadId);
          if (!found) return;
          setSnap(found);
          if (found.status === "downloading") {
            setSamples((prev) => [...prev.slice(-49), found.speed_bps]);
          }
        });
      } catch (err) {
        setLoadError(String(err));
      }
    })();
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      if (unlisten) unlisten();
    };
  }, [downloadId]);

  if (loadError) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 bg-surface p-4 text-center text-xs">
        <div className="text-rose-500">{loadError}</div>
        <button
          type="button"
          onClick={() => void getCurrentWindow().close()}
          className="rounded-md bg-accent px-3 py-1.5 font-medium text-white"
        >
          Close
        </button>
      </div>
    );
  }

  if (!snap) {
    return (
      <div className="flex h-full items-center justify-center bg-surface text-xs text-fg-muted">
        Loading download details...
      </div>
    );
  }

  const pct = snap.status === "completed" ? 100 : progressPercent(snap.downloaded_bytes, snap.total_size);

  const handleApplyLimit = async () => {
    const val = Number(limitKb);
    const bps = Number.isFinite(val) && val > 0 ? Math.round(val * 1024) : null;
    await api.setDownloadSpeedLimit(snap.id, bps);
  };

  return (
    <div className="flex h-full flex-col justify-between bg-surface p-4 text-fg">
      <div className="space-y-3">
        <div className="flex items-start justify-between gap-3">
          <div className="min-w-0">
            <h1 className="truncate text-sm font-semibold">{snap.filename}</h1>
            <div className="truncate text-[11px] text-fg-muted">{snap.url}</div>
          </div>
          <StatusBadge status={snap.status} />
        </div>

        <div className="grid grid-cols-2 gap-x-4 gap-y-1 rounded-md border border-border bg-surface-elevated p-2.5 text-xs">
          <div className="text-fg-muted">Downloaded</div>
          <div className="text-right tabular-nums">
            {formatBytes(snap.downloaded_bytes)} / {formatBytes(snap.total_size)} ({pct.toFixed(1)}%)
          </div>
          <div className="text-fg-muted">Transfer rate</div>
          <div className="text-right font-medium tabular-nums text-accent">
            {snap.status === "downloading" ? formatSpeed(snap.speed_bps) : "—"}
          </div>
          <div className="text-fg-muted">Time left</div>
          <div className="text-right tabular-nums">
            {snap.status === "downloading" ? formatEta(snap.eta_seconds) : "—"}
          </div>
          <div className="text-fg-muted">Resume capability</div>
          <div className="text-right">{snap.supports_range ? "Yes" : "No"}</div>
        </div>

        <SegmentMapBar segments={snap.segments} totalSize={snap.total_size} height={20} />
        <SpeedSparkline samples={samples} height={46} />

        {snap.error_message && (
          <div className="rounded border border-rose-500/40 bg-rose-500/10 px-2 py-1 text-[11px] text-rose-600 dark:text-rose-300">
            {snap.error_message}
          </div>
        )}
      </div>

      <div className="mt-3 flex items-center justify-between border-t border-border pt-3">
        <div className="flex items-center gap-1.5 text-xs">
          <span className="text-fg-muted">Limit (KB/s):</span>
          <input
            type="number"
            min={0}
            value={limitKb}
            onChange={(e) => setLimitKb(e.target.value)}
            placeholder="0 = off"
            className="w-20 rounded border border-border bg-surface-elevated px-2 py-1 text-xs tabular-nums focus:border-accent focus:outline-none"
          />
          <button
            type="button"
            onClick={() => void handleApplyLimit()}
            className="rounded border border-border px-2 py-1 text-[11px] hover:bg-surface-muted"
          >
            Set
          </button>
        </div>

        <div className="flex items-center gap-2">
          {snap.status === "completed" ? (
            <button
              type="button"
              onClick={() => void api.revealInExplorer(snap.id)}
              className="flex items-center gap-1 rounded-md bg-accent px-3 py-1.5 text-xs font-medium text-white hover:bg-accent-hover"
            >
              <FolderOpen className="h-3.5 w-3.5" /> Show in Folder
            </button>
          ) : snap.status === "downloading" ? (
            <button
              type="button"
              onClick={() => void api.pauseDownload(snap.id)}
              className="flex items-center gap-1 rounded-md bg-amber-500 px-3 py-1.5 text-xs font-medium text-white hover:bg-amber-600"
            >
              <Pause className="h-3.5 w-3.5" /> Pause
            </button>
          ) : (
            <button
              type="button"
              onClick={() => void api.startDownload(snap.id)}
              className="flex items-center gap-1 rounded-md bg-accent px-3 py-1.5 text-xs font-medium text-white hover:bg-accent-hover"
            >
              <Play className="h-3.5 w-3.5" /> Resume
            </button>
          )}
          <button
            type="button"
            onClick={() => void getCurrentWindow().close()}
            className="rounded-md border border-border px-3 py-1.5 text-xs hover:bg-surface-muted"
          >
            Close
          </button>
        </div>
      </div>
    </div>
  );
}
