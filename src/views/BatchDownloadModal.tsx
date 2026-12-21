import { X } from "lucide-react";
import { useState } from "react";
import { api } from "../lib/tauri";
import { useDownloadStore } from "../store/downloads";

export function BatchDownloadModal({ onClose }: { onClose: () => void }) {
  const { queues, settings } = useDownloadStore();
  const [pattern, setPattern] = useState("https://example.com/file[001-005].zip");
  const [preview, setPreview] = useState<string[]>([]);
  const [queueId, setQueueId] = useState(queues[0]?.id ?? "main");
  const [saveDir, setSaveDir] = useState(settings?.base_download_dir ?? "");
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  const handlePreview = async () => {
    setError(null);
    try {
      const expanded = await api.expandBatchPattern(pattern);
      setPreview(expanded);
    } catch (err) {
      setPreview([]);
      setError(String(err));
    }
  };

  const handleQueueAll = async () => {
    setSubmitting(true);
    setError(null);
    try {
      const urls = preview.length > 0 ? preview : await api.expandBatchPattern(pattern);
      const res = await api.createBatchDownloads({
        urls,
        saveDir: saveDir.trim() || null,
        queueId,
        maxConnections: settings?.default_connections ?? 8,
      });
      if (res.failed > 0) {
        setError(
          `Added ${res.added}, failed ${res.failed}${res.first_error ? `: ${res.first_error}` : ""}`,
        );
        setSubmitting(false);
        return;
      }
      onClose();
    } catch (err) {
      setError(String(err));
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4">
      <div className="w-full max-w-lg rounded-lg border border-border bg-surface-elevated p-4 shadow-xl">
        <div className="mb-3 flex items-center justify-between border-b border-border pb-2">
          <h2 className="text-sm font-semibold">Batch Download Pattern</h2>
          <button type="button" onClick={onClose} className="rounded p-1 hover:bg-surface-muted">
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-3 text-xs">
          <div>
            <label className="mb-1 block text-fg-muted">
              URL Pattern (use <code>[001-010]</code> or <code>[1-20:2]</code>, max 500)
            </label>
            <div className="flex gap-2">
              <input
                type="text"
                value={pattern}
                onChange={(e) => setPattern(e.target.value)}
                className="flex-1 rounded border border-border bg-surface px-2.5 py-1.5 font-mono text-xs focus:border-accent focus:outline-none"
              />
              <button
                type="button"
                onClick={() => void handlePreview()}
                className="rounded border border-border px-3 py-1.5 hover:bg-surface-muted"
              >
                Preview
              </button>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="mb-1 block text-fg-muted">Save To</label>
              <input
                type="text"
                value={saveDir}
                onChange={(e) => setSaveDir(e.target.value)}
                className="w-full rounded border border-border bg-surface px-2.5 py-1.5 text-xs"
              />
            </div>
            <div>
              <label className="mb-1 block text-fg-muted">Queue</label>
              <select
                value={queueId}
                onChange={(e) => setQueueId(e.target.value)}
                className="w-full rounded border border-border bg-surface px-2.5 py-1.5 text-xs"
              >
                {queues.map((q) => (
                  <option key={q.id} value={q.id}>
                    {q.name}
                  </option>
                ))}
              </select>
            </div>
          </div>

          {preview.length > 0 && (
            <div className="max-h-36 overflow-auto rounded border border-border bg-surface p-2 font-mono text-[11px] text-fg-muted">
              <div className="mb-1 font-sans text-[10px] font-semibold uppercase text-fg">
                Preview ({preview.length} URLs)
              </div>
              {preview.slice(0, 20).map((u) => (
                <div key={u} className="truncate">
                  {u}
                </div>
              ))}
              {preview.length > 20 && (
                <div className="mt-1 italic">...and {preview.length - 20} more</div>
              )}
            </div>
          )}

          {error && (
            <div className="rounded border border-rose-500/40 bg-rose-500/10 px-2.5 py-1.5 text-rose-600 dark:text-rose-300">
              {error}
            </div>
          )}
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
            disabled={submitting}
            onClick={() => void handleQueueAll()}
            className="rounded-md bg-accent px-4 py-1.5 text-xs font-medium text-white hover:bg-accent-hover disabled:opacity-50"
          >
            Queue All
          </button>
        </div>
      </div>
    </div>
  );
}
