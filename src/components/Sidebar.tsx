import {
  Archive,
  CheckCircle2,
  Clock,
  FileText,
  Film,
  FolderOpen,
  Layers,
  ListOrdered,
  Music,
  Package,
} from "lucide-react";
import type { CategoryRule, DownloadQueue, DownloadSnapshot, FilterKey } from "../lib/types";

interface NavItemProps {
  active: boolean;
  icon: typeof Layers;
  label: string;
  count: number;
  onClick: () => void;
}

// Module-level component so parent re-renders never unmount/remount sidebar items.
function NavItem({ active, icon: Icon, label, count, onClick }: NavItemProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-left text-[13px] transition-colors ${
        active
          ? "bg-accent/15 font-medium text-accent"
          : "text-fg hover:bg-surface-muted"
      }`}
    >
      <span className="flex items-center gap-2 truncate">
        <Icon className="h-4 w-4 shrink-0" />
        <span className="truncate">{label}</span>
      </span>
      <span className="ml-2 text-[11px] tabular-nums text-fg-muted">{count}</span>
    </button>
  );
}

interface SidebarProps {
  filter: FilterKey;
  onSelect: (filter: FilterKey) => void;
  items: DownloadSnapshot[];
  categories: CategoryRule[];
  queues: DownloadQueue[];
}

function categoryIcon(id: string) {
  switch (id) {
    case "compressed":
      return Archive;
    case "documents":
      return FileText;
    case "music":
      return Music;
    case "video":
      return Film;
    case "programs":
      return Package;
    default:
      return FolderOpen;
  }
}

export function Sidebar({ filter, onSelect, items, categories, queues }: SidebarProps) {
  const unfinishedCount = items.filter((i) => i.status !== "completed").length;
  const completedCount = items.filter((i) => i.status === "completed").length;

  return (
    <aside className="flex w-52 shrink-0 flex-col border-r border-border bg-surface-elevated p-2.5 select-none">
      <div className="mb-3 flex items-center gap-2 px-2 pt-1">
        <div className="flex h-7 w-7 items-center justify-center rounded-lg bg-gradient-to-br from-sky-500 to-blue-600 text-white shadow-sm">
          <Layers className="h-4 w-4" />
        </div>
        <div className="leading-tight">
          <div className="text-sm font-semibold">DownloadMan</div>
          <div className="text-[10px] text-fg-muted">Rust Engine v0.3</div>
        </div>
      </div>

      <div className="space-y-0.5">
        <NavItem
          active={filter === "all"}
          icon={Layers}
          label="All Downloads"
          count={items.length}
          onClick={() => onSelect("all")}
        />
        <NavItem
          active={filter === "unfinished"}
          icon={Clock}
          label="Unfinished"
          count={unfinishedCount}
          onClick={() => onSelect("unfinished")}
        />
        <NavItem
          active={filter === "completed"}
          icon={CheckCircle2}
          label="Completed"
          count={completedCount}
          onClick={() => onSelect("completed")}
        />
      </div>

      <div className="mt-4 px-2 pb-1 text-[10px] font-semibold uppercase tracking-wider text-fg-muted">
        Categories
      </div>
      <div className="space-y-0.5">
        {categories.map((cat) => (
          <NavItem
            key={cat.id}
            active={filter === `cat:${cat.id}`}
            icon={categoryIcon(cat.id)}
            label={cat.name}
            count={items.filter((i) => i.category_id === cat.id).length}
            onClick={() => onSelect(`cat:${cat.id}`)}
          />
        ))}
      </div>

      <div className="mt-4 px-2 pb-1 text-[10px] font-semibold uppercase tracking-wider text-fg-muted">
        Queues
      </div>
      <div className="space-y-0.5">
        {queues.map((q) => (
          <NavItem
            key={q.id}
            active={filter === `queue:${q.id}`}
            icon={ListOrdered}
            label={q.name}
            count={items.filter((i) => i.queue_id === q.id).length}
            onClick={() => onSelect(`queue:${q.id}`)}
          />
        ))}
      </div>
    </aside>
  );
}
