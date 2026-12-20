import type { DownloadSegment } from "../lib/types";

interface SegmentMapBarProps {
  segments: DownloadSegment[];
  totalSize: number | null;
  height?: number;
}

/**
 * Signature IDM-style real-time segment map showing every parallel HTTP chunk
 * positioned proportionally across the file byte range.
 */
export function SegmentMapBar({
  segments,
  totalSize,
  height = 18,
}: SegmentMapBarProps) {
  if (!totalSize || totalSize <= 0 || segments.length === 0) {
    return (
      <div
        className="relative w-full overflow-hidden rounded border border-border bg-surface-muted"
        style={{ height }}
      >
        <div className="flex h-full items-center justify-center text-[10px] text-fg-muted">
          Single stream
        </div>
      </div>
    );
  }

  return (
    <div
      className="relative w-full overflow-hidden rounded border border-border bg-surface-muted"
      style={{ height }}
      title={`${segments.length} segment(s)`}
    >
      {segments.map((seg) => {
        const end = seg.end_offset ?? totalSize - 1;
        const leftPct = (seg.start_offset / totalSize) * 100;
        const widthPct = Math.max(0.25, ((end - seg.start_offset + 1) / totalSize) * 100);
        const span = Math.max(1, end - seg.start_offset + 1);
        const done = Math.max(0, Math.min(span, seg.current_offset - seg.start_offset));
        const fillPct = (done / span) * 100;

        const barColor =
          seg.state === "failed"
            ? "bg-rose-500"
            : seg.state === "completed"
              ? "bg-emerald-500"
              : seg.state === "active"
                ? "bg-accent"
                : "bg-sky-400/70";

        return (
          <div
            key={seg.seg_index}
            className="absolute top-0 h-full border-r border-surface/70"
            style={{ left: `${leftPct}%`, width: `${widthPct}%` }}
          >
            <div
              className={`h-full transition-[width] duration-150 ${barColor}`}
              style={{ width: `${fillPct}%` }}
            />
          </div>
        );
      })}
    </div>
  );
}
