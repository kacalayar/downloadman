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
  primary?: boolean;
}

// Module-level component so parent re-renders never unmount/remount toolbar buttons.
function ToolbarBtn({
  icon: Icon,
  label,
  onClick,
  disabled = false,
  primary = false,
}: ToolbarBtnProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      title={label}
      className={`flex items-center gap-1.5 rounded-md px-2.5 py-1.5 text-xs font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
        primary
          ? "bg-accent text-white hover:bg-accent-hover"
          : "text-fg hover:bg-surface-muted"
      }`}
    >
      <Icon className="h-3.5 w-3.5" />
      <span className="hidden sm:inline">{label}</span>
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

  return (
    <header className="flex items-center justify-between gap-2 border-b border-border bg-surface-elevated px-3 py-2 select-none">
      <div className="flex items-center gap-1">
        <ToolbarBtn icon={Plus} label="Add URL" onClick={onAddUrl} primary />
        <ToolbarBtn icon={ListPlus} label="Batch" onClick={onOpenBatch} />
        <div className="mx-1 h-4 w-px bg-border" />
        <ToolbarBtn icon={Play} label="Resume" onClick={onResume} disabled={!canResume} />
        <ToolbarBtn icon={Pause} label="Pause" onClick={onPause} disabled={!canPause} />
        <ToolbarBtn icon={Square} label="Stop All" onClick={onStopAll} />
        <ToolbarBtn icon={Trash2} label="Delete" onClick={onDelete} disabled={!selected} />
        <div className="mx-1 h-4 w-px bg-border" />
        <ToolbarBtn icon={CalendarClock} label="Scheduler" onClick={onOpenScheduler} />
        <button
          type="button"
          onClick={onCycleSpeedLimit}
          title="Click to cycle global speed limit"
          className={`flex items-center gap-1.5 rounded-md px-2.5 py-1.5 text-xs font-medium transition-colors ${
            globalSpeedLimitBps
              ? "bg-amber-500/15 text-amber-700 dark:text-amber-300"
              : "text-fg hover:bg-surface-muted"
          }`}
        >
          <Gauge className="h-3.5 w-3.5" />
          <span className="tabular-nums">
            {globalSpeedLimitBps ? formatSpeed(globalSpeedLimitBps) : "Unlimited"}
          </span>
        </button>
        <ToolbarBtn icon={DownloadCloud} label="Updates" onClick={onCheckUpdates} />
        <ToolbarBtn icon={Settings} label="Settings" onClick={onOpenSettings} />
      </div>

      <div className="relative w-48 lg:w-64">
        <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-fg-muted" />
        <input
          type="text"
          value={search}
          onChange={(e) => onSearchChange(e.target.value)}
          placeholder="Search downloads..."
          className="w-full rounded-md border border-border bg-surface py-1 pl-8 pr-2.5 text-xs text-fg placeholder:text-fg-muted focus:border-accent focus:outline-none"
        />
      </div>
    </header>
  );
}
