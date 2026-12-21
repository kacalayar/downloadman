import {
  CalendarClock,
  DownloadCloud,
  Gauge,
  ListPlus,
  Pause,
  Play,
  Plus,
  Search,
  Settings,
  Square,
  Trash2,
} from "lucide-react";
import { formatSpeed } from "../lib/format";
import type { DownloadSnapshot } from "../lib/types";

interface ToolbarBtnProps {
  icon: typeof Plus;
  label: string;
  onClick: () => void;
  disabled?: boolean;
  className?: string;
}

// Module-level component so parent re-renders never unmount/remount toolbar buttons.
function ToolbarBtn({
  icon: Icon,
  label,
  onClick,
  disabled = false,
  className = "text-fg-muted hover:bg-surface-muted hover:text-fg",
}: ToolbarBtnProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      title={label}
      aria-label={label}
      className={`flex h-9 w-9 shrink-0 items-center justify-center rounded-lg transition-colors disabled:cursor-not-allowed disabled:opacity-35 ${className}`}
    >
      <Icon className="h-[18px] w-[18px]" strokeWidth={2} />
    </button>
  );
}

interface ToolbarProps {
  selected: DownloadSnapshot | null;
  search: string;
  onSearchChange: (val: string) => void;
  globalSpeedLimitBps: number | null;
  onAddUrl: () => void;
  onOpenBatch: () => void;
  onResume: () => void;
  onPause: () => void;
  onStopAll: () => void;
  onDelete: () => void;
  onOpenScheduler: () => void;
  onCycleSpeedLimit: () => void;
  onCheckUpdates: () => void;
  onOpenSettings: () => void;
}

export function Toolbar({
  selected,
  search,
  onSearchChange,
  globalSpeedLimitBps,
  onAddUrl,
  onOpenBatch,
  onResume,
  onPause,
  onStopAll,
  onDelete,
  onOpenScheduler,
  onCycleSpeedLimit,
  onCheckUpdates,
  onOpenSettings,
}: ToolbarProps) {
  const canResume =
    selected &&
    (selected.status === "paused" ||
      selected.status === "queued" ||
      selected.status === "error");
  const canPause = selected && selected.status === "downloading";

  const speedLabel = globalSpeedLimitBps
    ? `Speed Limit: ${formatSpeed(globalSpeedLimitBps)} (click to cycle)`
    : "Speed Limit: Unlimited (click to cycle)";

  return (
    <header className="flex h-12 shrink-0 items-center justify-between gap-3 border-b border-border bg-surface-elevated px-3 select-none">
      <div className="flex shrink-0 items-center gap-1">
        <ToolbarBtn
          icon={Plus}
          label="Add URL"
          onClick={onAddUrl}
          className="bg-accent text-white shadow-sm hover:bg-accent-hover"
        />
        <ToolbarBtn
          icon={ListPlus}
          label="Batch Download"
          onClick={onOpenBatch}
          className="text-sky-600 hover:bg-sky-500/15 dark:text-sky-400"
        />

        <div className="mx-1.5 h-5 w-px bg-border" />

        <ToolbarBtn
          icon={Play}
          label="Resume"
          onClick={onResume}
          disabled={!canResume}
          className="text-emerald-600 hover:bg-emerald-500/15 dark:text-emerald-400"
        />
        <ToolbarBtn
          icon={Pause}
          label="Pause"
          onClick={onPause}
          disabled={!canPause}
          className="text-amber-600 hover:bg-amber-500/15 dark:text-amber-400"
        />
        <ToolbarBtn
          icon={Square}
          label="Stop All"
          onClick={onStopAll}
          className="text-rose-600 hover:bg-rose-500/15 dark:text-rose-400"
        />
        <ToolbarBtn
          icon={Trash2}
          label="Delete"
          onClick={onDelete}
          disabled={!selected}
          className="text-rose-600 hover:bg-rose-500/15 dark:text-rose-400"
        />

        <div className="mx-1.5 h-5 w-px bg-border" />

        <ToolbarBtn
          icon={CalendarClock}
          label="Queue & Scheduler"
          onClick={onOpenScheduler}
          className="text-indigo-600 hover:bg-indigo-500/15 dark:text-indigo-400"
        />
        <button
          type="button"
          onClick={onCycleSpeedLimit}
          title={speedLabel}
          aria-label={speedLabel}
          className={`flex h-9 shrink-0 items-center justify-center gap-1.5 rounded-lg px-2 transition-colors ${
            globalSpeedLimitBps
              ? "bg-amber-500/15 text-amber-700 hover:bg-amber-500/25 dark:text-amber-300"
              : "w-9 text-fg-muted hover:bg-surface-muted hover:text-fg"
          }`}
        >
          <Gauge className="h-[18px] w-[18px] shrink-0" strokeWidth={2} />
          {globalSpeedLimitBps && (
            <span className="whitespace-nowrap text-[11px] font-medium tabular-nums">
              {formatSpeed(globalSpeedLimitBps)}
            </span>
          )}
        </button>
        <ToolbarBtn
          icon={DownloadCloud}
          label="Check for Updates"
          onClick={onCheckUpdates}
          className="text-teal-600 hover:bg-teal-500/15 dark:text-teal-400"
        />
        <ToolbarBtn icon={Settings} label="Settings" onClick={onOpenSettings} />
      </div>

      <div className="relative w-48 shrink-0 lg:w-60">
        <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-fg-muted" />
        <input
          type="text"
          value={search}
          onChange={(e) => onSearchChange(e.target.value)}
          placeholder="Search downloads..."
          className="h-8 w-full rounded-lg border border-border bg-surface pl-8 pr-2.5 text-xs text-fg placeholder:text-fg-muted focus:border-accent focus:outline-none"
        />
      </div>
    </header>
  );
}
