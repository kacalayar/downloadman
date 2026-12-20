import { useVirtualizer } from "@tanstack/react-virtual";
import { useRef } from "react";
import { formatBytes, formatEta, formatSpeed, formatTimestamp, progressPercent } from "../lib/format";
import type { DownloadSnapshot } from "../lib/types";
import { StatusBadge } from "./StatusBadge";

interface DownloadTableProps {
  items: DownloadSnapshot[];
  selectedId: string | null;
  onSelect: (id: string) => void;
  onDoubleClick: (item: DownloadSnapshot) => void;
}

export function DownloadTable({
  items,
  selectedId,
  onSelect,
  onDoubleClick,
}: DownloadTableProps) {
  const parentRef = useRef<HTMLDivElement>(null);

  const rowVirtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => 44,
    overscan: 8,
  });

  if (items.length === 0) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center text-sm text-fg-muted">
        <p className="font-medium text-fg">No downloads yet</p>
        <p className="mt-1 text-xs">
          Click <span className="font-semibold">Add URL</span> or start a download in Chrome / Firefox.
        </p>
      </div>
    );
  }

  return (
    <div className="flex flex-1 flex-col overflow-hidden">
      <div className="grid grid-cols-[minmax(200px,2.2fr)_90px_130px_100px_90px_75px_120px] gap-2 border-b border-border bg-surface-muted/60 px-3 py-1.5 text-[11px] font-semibold uppercase tracking-wide text-fg-muted select-none">
        <div>File Name</div>
        <div className="text-right">Size</div>
        <div>Progress</div>
        <div>Status</div>
        <div className="text-right">Speed</div>
        <div className="text-right">ETA</div>
        <div className="text-right">Added</div>
      </div>

      <div ref={parentRef} className="flex-1 overflow-auto">
        <div
          className="relative w-full"
          style={{ height: `${rowVirtualizer.getTotalSize()}px` }}
        >
          {rowVirtualizer.getVirtualItems().map((vRow) => {
            const item = items[vRow.index];
            const pct = progressPercent(item.downloaded_bytes, item.total_size);
            const selected = item.id === selectedId;

            return (
              <div
                key={item.id}
                onClick={() => onSelect(item.id)}
                onDoubleClick={() => onDoubleClick(item)}
                className={`absolute left-0 top-0 grid w-full cursor-pointer grid-cols-[minmax(200px,2.2fr)_90px_130px_100px_90px_75px_120px] items-center gap-2 border-b border-border/60 px-3 text-xs transition-colors ${
                  selected ? "bg-accent/12" : "hover:bg-surface-muted/50"
                }`}
                style={{
                  height: `${vRow.size}px`,
                  transform: `translateY(${vRow.start}px)`,
                }}
              >
                <div className="truncate font-medium" title={item.filename}>
                  {item.filename}
                </div>
                <div className="text-right tabular-nums text-fg-muted">
                  {formatBytes(item.total_size)}
                </div>
                <div className="flex items-center gap-2">
                  <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-surface-muted">
                    <div
                      className={`h-full transition-[width] duration-150 ${
                        item.status === "completed"
                          ? "bg-emerald-500"
                          : item.status === "error"
                            ? "bg-rose-500"
                            : "bg-accent"
                      }`}
                      style={{ width: `${item.status === "completed" ? 100 : pct}%` }}
                    />
                  </div>
                  <span className="w-9 text-right text-[10px] tabular-nums text-fg-muted">
                    {item.total_size ? `${pct.toFixed(0)}%` : "—"}
                  </span>
                </div>
                <div>
                  <StatusBadge status={item.status} />
                </div>
                <div className="text-right tabular-nums text-fg-muted">
                  {item.status === "downloading" ? formatSpeed(item.speed_bps) : "—"}
                </div>
                <div className="text-right tabular-nums text-fg-muted">
                  {item.status === "downloading" ? formatEta(item.eta_seconds) : "—"}
                </div>
                <div className="text-right tabular-nums text-fg-muted">
                  {formatTimestamp(item.created_at)}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
