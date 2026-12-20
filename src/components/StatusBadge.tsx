import type { DownloadStatus } from "../lib/types";

const STYLES: Record<DownloadStatus, { label: string; className: string }> = {
  queued: {
    label: "Queued",
    className: "bg-slate-500/15 text-slate-600 dark:text-slate-300",
  },
  probing: {
    label: "Probing",
    className: "bg-amber-500/15 text-amber-700 dark:text-amber-300",
  },
  downloading: {
    label: "Downloading",
    className: "bg-accent/15 text-accent",
  },
  paused: {
    label: "Paused",
    className: "bg-amber-500/15 text-amber-700 dark:text-amber-300",
  },
  completed: {
    label: "Completed",
    className: "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300",
  },
  error: {
    label: "Error",
    className: "bg-rose-500/15 text-rose-700 dark:text-rose-300",
  },
};

export function StatusBadge({ status }: { status: DownloadStatus }) {
  const cfg = STYLES[status];
  return (
    <span
      className={`inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium ${cfg.className}`}
    >
      {cfg.label}
    </span>
  );
}
