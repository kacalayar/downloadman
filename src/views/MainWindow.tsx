import { ExternalLink, FolderOpen, RefreshCw } from "lucide-react";
import { useMemo, useState } from "react";
import { DownloadTable } from "../components/DownloadTable";
import { SegmentMapBar } from "../components/SegmentMapBar";
import { Sidebar } from "../components/Sidebar";
import { Toolbar } from "../components/Toolbar";
import { formatBytes, formatSpeed } from "../lib/format";
import { api } from "../lib/tauri";
import type { DownloadSnapshot } from "../lib/types";
import { useDownloadStore } from "../store/downloads";
import { SchedulerModal } from "./SchedulerModal";
import { SettingsModal } from "./SettingsModal";

const SPEED_PRESETS: Array<number | null> = [
  null,
  1024 * 1024,
  5 * 1024 * 1024,
  10 * 1024 * 1024,
];

export function MainWindow() {
  const {
    items,
    queues,
    categories,
    settings,
    filter,
    search,
    selectedId,
    setFilter,
    setSearch,
    setSelectedId,
    setSettings,
  } = useDownloadStore();

  const [showSettings, setShowSettings] = useState(false);
  const [showScheduler, setShowScheduler] = useState(false);
  const [refreshUrlOpen, setRefreshUrlOpen] = useState(false);
  const [newUrlInput, setNewUrlInput] = useState("");

  const filteredItems = useMemo(() => {
    const q = search.trim().toLowerCase();
    return items.filter((item) => {
      if (filter === "unfinished" && item.status === "completed") return false;
      if (filter === "completed" && item.status !== "completed") return false;
      if (filter.startsWith("cat:") && item.category_id !== filter.slice(4)) return false;
      if (filter.startsWith("queue:") && item.queue_id !== filter.slice(6)) return false;
      if (q && !item.filename.toLowerCase().includes(q) && !item.url.toLowerCase().includes(q)) {
        return false;
      }
      return true;
    });
  }, [items, filter, search]);

  const selected: DownloadSnapshot | null = useMemo(
    () => items.find((i) => i.id === selectedId) ?? null,
    [items, selectedId],
  );

  const totalSpeed = useMemo(
    () =>
      items.reduce(
        (sum, i) => (i.status === "downloading" ? sum + i.speed_bps : sum),
        0,
      ),
    [items],
  );

  const handleCycleSpeedLimit = async () => {
    const current = settings?.global_speed_limit_bps ?? null;
    const idx = SPEED_PRESETS.indexOf(current);
    const next = SPEED_PRESETS[(idx + 1) % SPEED_PRESETS.length];
    await api.setGlobalSpeedLimit(next);
    if (settings) {
      setSettings({ ...settings, global_speed_limit_bps: next });
    }
  };

  const handleRowDoubleClick = (item: DownloadSnapshot) => {
    if (item.status === "completed") {
      void api.openFile(item.id);
    } else {
      void api.openProgressWindow(item.id);
    }
  };

  const handleRefreshUrl = async () => {
    if (!selected || !newUrlInput.trim()) return;
    await api.refreshDownloadUrl(selected.id, newUrlInput.trim());
    setRefreshUrlOpen(false);
    setNewUrlInput("");
  };

  return (
    <div className="flex h-full w-full bg-surface text-fg">
      <Sidebar
        filter={filter}
        onSelect={setFilter}
        items={items}
        categories={categories}
        queues={queues}
      />

      <main className="flex flex-1 flex-col overflow-hidden">
        <Toolbar
          selected={selected}
          search={search}
          onSearchChange={setSearch}
          globalSpeedLimitBps={settings?.global_speed_limit_bps ?? null}
          onAddUrl={() => void api.openNewDownloadWindow()}
          onResume={() => selected && void api.startDownload(selected.id)}
          onPause={() => selected && void api.pauseDownload(selected.id)}
          onStopAll={() => void api.pauseAll()}
          onDelete={() => selected && void api.deleteDownload(selected.id, false)}
          onOpenScheduler={() => setShowScheduler(true)}
          onCycleSpeedLimit={() => void handleCycleSpeedLimit()}
          onOpenSettings={() => setShowSettings(true)}
        />

        <DownloadTable
          items={filteredItems}
          selectedId={selectedId}
          onSelect={setSelectedId}
          onDoubleClick={handleRowDoubleClick}
        />

        {/* Bottom IDM-style live segment & metadata panel */}
        {selected && (
          <section className="border-t border-border bg-surface-elevated px-4 py-2.5">
            <div className="mb-1.5 flex items-center justify-between gap-4">
              <div className="min-w-0">
                <div className="truncate text-xs font-semibold">{selected.filename}</div>
                <div className="truncate text-[11px] text-fg-muted">{selected.url}</div>
              </div>
              <div className="flex shrink-0 items-center gap-1.5">
                {selected.status === "completed" ? (
                  <>
                    <button
                      type="button"
                      onClick={() => void api.openFile(selected.id)}
                      className="flex items-center gap-1 rounded border border-border px-2 py-1 text-[11px] hover:bg-surface-muted"
                    >
                      <ExternalLink className="h-3 w-3" /> Open
                    </button>
                    <button
                      type="button"
                      onClick={() => void api.revealInExplorer(selected.id)}
                      className="flex items-center gap-1 rounded border border-border px-2 py-1 text-[11px] hover:bg-surface-muted"
                    >
                      <FolderOpen className="h-3 w-3" /> Show in Folder
                    </button>
                  </>
                ) : (
                  <>
                    <button
                      type="button"
                      onClick={() => void api.openProgressWindow(selected.id)}
                      className="rounded border border-border px-2 py-1 text-[11px] hover:bg-surface-muted"
                    >
                      Progress Window
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        setNewUrlInput(selected.url);
                        setRefreshUrlOpen((v) => !v);
                      }}
                      className="flex items-center gap-1 rounded border border-border px-2 py-1 text-[11px] hover:bg-surface-muted"
                    >
                      <RefreshCw className="h-3 w-3" /> Refresh Link
                    </button>
                  </>
                )}
              </div>
            </div>

            <SegmentMapBar
              segments={selected.segments}
              totalSize={selected.total_size}
              height={16}
            />

            <div className="mt-1.5 flex items-center justify-between text-[11px] text-fg-muted">
              <span>
                {formatBytes(selected.downloaded_bytes)} / {formatBytes(selected.total_size)} •{" "}
                Resume: {selected.supports_range ? "Yes" : "No"} • Segments:{" "}
                {selected.segments.length || 1}
              </span>
              <span className="text-rose-500">{selected.error_message ?? ""}</span>
            </div>

            {refreshUrlOpen && (
              <div className="mt-2 flex gap-2">
                <input
                  type="url"
                  value={newUrlInput}
                  onChange={(e) => setNewUrlInput(e.target.value)}
                  placeholder="Paste refreshed URL to resume partial download..."
                  className="flex-1 rounded border border-border bg-surface px-2 py-1 text-xs focus:border-accent focus:outline-none"
                />
                <button
                  type="button"
                  onClick={() => void handleRefreshUrl()}
                  className="rounded bg-accent px-3 py-1 text-xs font-medium text-white hover:bg-accent-hover"
                >
                  Update
                </button>
              </div>
            )}
          </section>
        )}

        {/* Status bar */}
        <footer className="flex items-center justify-between border-t border-border bg-surface-muted/40 px-3 py-1 text-[11px] text-fg-muted select-none">
          <span>{filteredItems.length} item(s)</span>
          <span className="tabular-nums">
            Total speed: {totalSpeed > 0 ? formatSpeed(totalSpeed) : "Idle"}
          </span>
        </footer>
      </main>

      {showSettings && <SettingsModal onClose={() => setShowSettings(false)} />}
      {showScheduler && <SchedulerModal onClose={() => setShowScheduler(false)} />}
    </div>
  );
}
