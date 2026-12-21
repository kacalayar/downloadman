import { ask } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  DownloadCloud,
  ExternalLink,
  FolderOpen,
  Power,
  RefreshCw,
  ShieldCheck,
  X,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { DownloadTable } from "../components/DownloadTable";
import { SegmentMapBar } from "../components/SegmentMapBar";
import { Sidebar } from "../components/Sidebar";
import { Toolbar } from "../components/Toolbar";
import { formatBytes, formatSpeed } from "../lib/format";
import { api } from "../lib/tauri";
import type { ChecksumResult, DownloadSnapshot, UpdateInfo } from "../lib/types";
import { useDownloadStore } from "../store/downloads";
import { BatchDownloadModal } from "./BatchDownloadModal";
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
  const [showBatch, setShowBatch] = useState(false);
  const [refreshUrlOpen, setRefreshUrlOpen] = useState(false);
  const [newUrlInput, setNewUrlInput] = useState("");

  // Updater state
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [updateStatus, setUpdateStatus] = useState<string | null>(null);
  const [installingUpdate, setInstallingUpdate] = useState(false);

  // Checksum verifier state
  const [checksumOpen, setChecksumOpen] = useState(false);
  const [checksumAlgo, setChecksumAlgo] = useState<"sha256" | "md5">("sha256");
  const [expectedHash, setExpectedHash] = useState("");
  const [checksumResult, setChecksumResult] = useState<ChecksumResult | null>(null);
  const [hashing, setHashing] = useState(false);

  // Scheduled power action banner
  const [powerAction, setPowerAction] = useState<string | null>(null);

  useEffect(() => {
    let unlistenPower: (() => void) | undefined;
    void api.onPowerScheduled((action) => setPowerAction(action)).then((fn) => {
      unlistenPower = fn;
    });
    return () => {
      if (unlistenPower) unlistenPower();
    };
  }, []);

  useEffect(() => {
    if (!settings?.check_updates_on_startup) return;
    void api
      .checkForUpdates()
      .then((info) => {
        if (info.update_available) setUpdateInfo(info);
      })
      .catch(() => {
        // Silent when offline or rate-limited on startup.
      });
  }, [settings?.check_updates_on_startup]);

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

  const handleCheckUpdates = async () => {
    setUpdateStatus("Checking for updates...");
    try {
      const info = await api.checkForUpdates();
      if (info.update_available) {
        setUpdateInfo(info);
        setUpdateStatus(null);
      } else {
        setUpdateStatus(`You're up to date (v${info.current_version})`);
        setTimeout(() => setUpdateStatus(null), 3000);
      }
    } catch (err) {
      setUpdateStatus(`Update check failed: ${String(err)}`);
      setTimeout(() => setUpdateStatus(null), 4000);
    }
  };

  const handleInstallUpdate = async () => {
    if (!updateInfo?.installer_url || !updateInfo.installer_name) return;
    setInstallingUpdate(true);
    setUpdateStatus("Downloading & verifying update (SHA-256)...");
    try {
      await api.installUpdate(
        updateInfo.installer_url,
        updateInfo.installer_name,
        updateInfo.expected_sha256,
      );
    } catch (err) {
      setUpdateStatus(`Update failed: ${String(err)}`);
      setInstallingUpdate(false);
    }
  };

  const handleVerifyChecksum = async () => {
    if (!selected) return;
    setHashing(true);
    setChecksumResult(null);
    try {
      const res = await api.verifyChecksum(
        selected.id,
        checksumAlgo,
        expectedHash.trim() || null,
      );
      setChecksumResult(res);
    } catch (err) {
      setChecksumResult({
        algorithm: checksumAlgo,
        actual: String(err),
        expected: null,
        matched: false,
      });
    } finally {
      setHashing(false);
    }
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
          onOpenBatch={() => setShowBatch(true)}
          onResume={() => selected && void api.startDownload(selected.id)}
          onPause={() => selected && void api.pauseDownload(selected.id)}
          onStopAll={() => void api.pauseAll()}
          onDelete={() => {
            if (!selected) return;
            void (async () => {
              if (selected.status !== "completed") {
                const ok = await ask(
                  `Remove "${selected.filename}" and discard partial progress?`,
                  { title: "Confirm Delete", kind: "warning" },
                );
                if (!ok) return;
              }
              await api.deleteDownload(selected.id, false);
            })();
          }}
          onOpenScheduler={() => setShowScheduler(true)}
          onCycleSpeedLimit={() => void handleCycleSpeedLimit()}
          onCheckUpdates={() => void handleCheckUpdates()}
          onOpenSettings={() => setShowSettings(true)}
        />

        {/* Update Available Banner */}
        {updateInfo?.update_available && (
          <div className="flex items-center justify-between gap-2 border-b border-accent/30 bg-accent/10 px-3 py-1.5 text-xs">
            <div className="flex items-center gap-2">
              <DownloadCloud className="h-4 w-4 text-accent" />
              <span>
                <strong>DownloadMan v{updateInfo.latest_version}</strong> is available (current: v
                {updateInfo.current_version})
              </span>
            </div>
            <div className="flex items-center gap-1.5">
              {updateInfo.installer_url && updateInfo.expected_sha256 ? (
                <button
                  type="button"
                  disabled={installingUpdate}
                  onClick={() => void handleInstallUpdate()}
                  className="rounded bg-accent px-2.5 py-1 text-[11px] font-medium text-white hover:bg-accent-hover disabled:opacity-50"
                >
                  {installingUpdate ? "Installing..." : "Update Now"}
                </button>
              ) : (
                <button
                  type="button"
                  onClick={() => void openUrl(updateInfo.release_url)}
                  className="rounded border border-accent/40 px-2.5 py-1 text-[11px] font-medium text-accent hover:bg-accent/15"
                >
                  Open Release
                </button>
              )}
              <button
                type="button"
                onClick={() => setUpdateInfo(null)}
                className="rounded p-0.5 hover:bg-surface-muted"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>
        )}

        {/* Scheduled Power Action Banner */}
        {powerAction && (
          <div className="flex items-center justify-between gap-2 border-b border-amber-500/40 bg-amber-500/15 px-3 py-1.5 text-xs">
            <div className="flex items-center gap-2">
              <Power className="h-4 w-4 text-amber-600 dark:text-amber-300" />
              <span>Queue finished — scheduled {powerAction}.</span>
            </div>
            {powerAction === "shutdown" && (
              <button
                type="button"
                onClick={() => {
                  void api.cancelPowerAction();
                  setPowerAction(null);
                }}
                className="rounded border border-amber-500/50 px-2 py-0.5 text-[11px] font-medium hover:bg-amber-500/20"
              >
                Cancel Shutdown
              </button>
            )}
          </div>
        )}

        <DownloadTable
          items={filteredItems}
          selectedId={selectedId}
          onSelect={(id) => {
            setSelectedId(id);
            setChecksumResult(null);
          }}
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
                    <button
                      type="button"
                      onClick={() => setChecksumOpen((v) => !v)}
                      className="flex items-center gap-1 rounded border border-border px-2 py-1 text-[11px] hover:bg-surface-muted"
                    >
                      <ShieldCheck className="h-3 w-3" /> Checksum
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

            {checksumOpen && selected.status === "completed" && (
              <div className="mt-2 space-y-1.5 rounded border border-border bg-surface p-2 text-xs">
                <div className="flex gap-2">
                  <select
                    value={checksumAlgo}
                    onChange={(e) => setChecksumAlgo(e.target.value as "sha256" | "md5")}
                    className="rounded border border-border bg-surface-elevated px-2 py-1 text-xs"
                  >
                    <option value="sha256">SHA-256</option>
                    <option value="md5">MD5</option>
                  </select>
                  <input
                    type="text"
                    value={expectedHash}
                    onChange={(e) => setExpectedHash(e.target.value)}
                    placeholder="Optional expected hash to compare..."
                    className="flex-1 rounded border border-border bg-surface-elevated px-2 py-1 font-mono text-[11px]"
                  />
                  <button
                    type="button"
                    disabled={hashing}
                    onClick={() => void handleVerifyChecksum()}
                    className="rounded bg-accent px-3 py-1 text-xs font-medium text-white hover:bg-accent-hover disabled:opacity-50"
                  >
                    {hashing ? "Hashing..." : "Verify"}
                  </button>
                </div>
                {checksumResult && (
                  <div className="flex items-center justify-between gap-2 font-mono text-[11px]">
                    <span className="truncate text-fg-muted">{checksumResult.actual}</span>
                    {checksumResult.matched !== null && (
                      <span
                        className={`shrink-0 rounded px-1.5 py-0.5 font-sans text-[10px] font-semibold ${
                          checksumResult.matched
                            ? "bg-emerald-500/20 text-emerald-600 dark:text-emerald-300"
                            : "bg-rose-500/20 text-rose-600 dark:text-rose-300"
                        }`}
                      >
                        {checksumResult.matched ? "MATCH" : "MISMATCH"}
                      </span>
                    )}
                  </div>
                )}
              </div>
            )}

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
          <span>
            {filteredItems.length} item(s)
            {updateStatus ? ` • ${updateStatus}` : ""}
          </span>
          <span className="tabular-nums">
            Total speed: {totalSpeed > 0 ? formatSpeed(totalSpeed) : "Idle"}
          </span>
        </footer>
      </main>

      {showSettings && <SettingsModal onClose={() => setShowSettings(false)} />}
      {showScheduler && <SchedulerModal onClose={() => setShowScheduler(false)} />}
      {showBatch && <BatchDownloadModal onClose={() => setShowBatch(false)} />}
    </div>
  );
}
