import { X } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/tauri";
import type { AppSettings, MediaToolsStatus } from "../lib/types";
import { useDownloadStore } from "../store/downloads";

export function SettingsModal({ onClose }: { onClose: () => void }) {
  const { settings, setSettings } = useDownloadStore();
  const [draft, setDraft] = useState<AppSettings>(() =>
    settings
      ? { ...settings }
      : {
          default_connections: 8,
          min_split_bytes: 1024 * 1024,
          global_speed_limit_bps: null,
          use_sparse_files: true,
          clipboard_monitor_enabled: false,
          auto_open_progress_window: true,
          show_new_download_dialog: true,
          minimize_to_tray_on_close: true,
          start_with_windows: false,
          theme: "system",
          check_updates_on_startup: true,
          after_queue_action: "none",
          base_download_dir: "",
          clipboard_extensions: [],
        },
  );
  const [saving, setSaving] = useState(false);
  const [tools, setTools] = useState<MediaToolsStatus | null>(null);
  const [extMsg, setExtMsg] = useState<string | null>(null);

  useEffect(() => {
    void api.getMediaToolsStatus().then(setTools).catch(() => {});
  }, []);

  const handleSave = async () => {
    setSaving(true);
    try {
      await api.updateSettings(draft);
      setSettings(draft);
      onClose();
    } finally {
      setSaving(false);
    }
  };

  const Toggle = ({
    label,
    checked,
    onChange,
  }: {
    label: string;
    checked: boolean;
    onChange: (val: boolean) => void;
  }) => (
    <label className="flex cursor-pointer items-center justify-between py-1.5 text-xs">
      <span>{label}</span>
      <input
        type="checkbox"
        checked={checked}
        onChange={(e) => onChange(e.target.checked)}
        className="h-4 w-4 accent-accent"
      />
    </label>
  );

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4">
      <div className="w-full max-w-md rounded-lg border border-border bg-surface-elevated p-4 shadow-xl">
        <div className="mb-3 flex items-center justify-between border-b border-border pb-2">
          <h2 className="text-sm font-semibold">Settings</h2>
          <button type="button" onClick={onClose} className="rounded p-1 hover:bg-surface-muted">
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-3">
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="mb-1 block text-xs text-fg-muted">Default Connections</label>
              <input
                type="number"
                min={1}
                max={32}
                value={draft.default_connections}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    default_connections: Math.max(1, Math.min(32, Number(e.target.value) || 8)),
                  })
                }
                className="w-full rounded border border-border bg-surface px-2 py-1 text-xs"
              />
            </div>
            <div>
              <label className="mb-1 block text-xs text-fg-muted">Theme</label>
              <select
                value={draft.theme}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    theme: e.target.value as AppSettings["theme"],
                  })
                }
                className="w-full rounded border border-border bg-surface px-2 py-1 text-xs"
              >
                <option value="system">System (Windows)</option>
                <option value="light">Light</option>
                <option value="dark">Dark</option>
              </select>
            </div>
          </div>

          <div className="divide-y divide-border/60 rounded-md border border-border bg-surface px-3 py-1">
            <Toggle
              label="Show New Download popup dialog"
              checked={draft.show_new_download_dialog}
              onChange={(v) => setDraft({ ...draft, show_new_download_dialog: v })}
            />
            <Toggle
              label="Auto-open Progress window on start"
              checked={draft.auto_open_progress_window}
              onChange={(v) => setDraft({ ...draft, auto_open_progress_window: v })}
            />
            <Toggle
              label="Use NTFS sparse .part files (recommended)"
              checked={draft.use_sparse_files}
              onChange={(v) => setDraft({ ...draft, use_sparse_files: v })}
            />
            <Toggle
              label="Clipboard URL monitor"
              checked={draft.clipboard_monitor_enabled}
              onChange={(v) => setDraft({ ...draft, clipboard_monitor_enabled: v })}
            />
            <Toggle
              label="Minimize to system tray on close"
              checked={draft.minimize_to_tray_on_close}
              onChange={(v) => setDraft({ ...draft, minimize_to_tray_on_close: v })}
            />
            <Toggle
              label="Start DownloadMan with Windows"
              checked={draft.start_with_windows}
              onChange={(v) => setDraft({ ...draft, start_with_windows: v })}
            />
            <Toggle
              label="Check for updates on startup"
              checked={draft.check_updates_on_startup}
              onChange={(v) => setDraft({ ...draft, check_updates_on_startup: v })}
            />
          </div>

          <div>
            <label className="mb-1 block text-xs text-fg-muted">When queue finishes</label>
            <select
              value={draft.after_queue_action}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  after_queue_action: e.target.value as AppSettings["after_queue_action"],
                })
              }
              className="w-full rounded border border-border bg-surface px-2 py-1 text-xs"
            >
              <option value="none">Do nothing</option>
              <option value="sleep">Sleep PC</option>
              <option value="shutdown">Shutdown PC (60s delay)</option>
            </select>
          </div>

          <div className="space-y-1 rounded-md border border-border bg-surface px-3 py-2 text-[11px]">
            <div className="font-semibold text-fg">Video Tools (YouTube / Streaming)</div>
            <div className="flex items-center justify-between text-fg-muted">
              <span>yt-dlp</span>
              <span className={tools?.yt_dlp_path ? "text-emerald-600 dark:text-emerald-300" : "text-amber-600"}>
                {tools?.yt_dlp_path ? `Installed (${tools.yt_dlp_version ?? "ok"})` : "Not found"}
              </span>
            </div>
            <div className="flex items-center justify-between text-fg-muted">
              <span>ffmpeg (optional merge)</span>
              <span className={tools?.ffmpeg_path ? "text-emerald-600 dark:text-emerald-300" : "text-amber-600"}>
                {tools?.ffmpeg_path ? "Installed" : "Not found"}
              </span>
            </div>
            {(!tools?.yt_dlp_path || !tools?.ffmpeg_path) && (
              <div className="pt-1 font-mono text-[10px] text-fg-muted">
                Install: winget install yt-dlp.yt-dlp Gyan.FFmpeg
              </div>
            )}
          </div>

          <div className="space-y-1.5 rounded-md border border-border bg-surface px-3 py-2 text-[11px]">
            <div className="flex items-center justify-between">
              <span className="font-semibold text-fg">Browser Extension Bridge</span>
              <button
                type="button"
                onClick={async () => {
                  try {
                    const msg = await api.registerNativeHost();
                    setExtMsg(msg);
                  } catch (err) {
                    setExtMsg(`Error: ${String(err)}`);
                  }
                }}
                className="rounded border border-border bg-surface-elevated px-2 py-0.5 text-[10px] hover:bg-surface-muted"
              >
                Repair Link
              </button>
            </div>
            <div className="font-mono text-[10px] text-fg-muted">
              Chrome ID: knleigknhccnfafjpjeginlhkijbcbgk
            </div>
            {extMsg && <div className="text-[10px] text-accent">{extMsg}</div>}
          </div>
        </div>

        <div className="mt-4 flex justify-end gap-2 border-t border-border pt-3">
          <button
            type="button"
            onClick={onClose}
            className="rounded-md border border-border px-3 py-1.5 text-xs hover:bg-surface-muted"
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={saving}
            onClick={() => void handleSave()}
            className="rounded-md bg-accent px-4 py-1.5 text-xs font-medium text-white hover:bg-accent-hover disabled:opacity-50"
          >
            Save Settings
          </button>
        </div>
      </div>
    </div>
  );
}
