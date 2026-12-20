import { X } from "lucide-react";
import { useState } from "react";
import { api } from "../lib/tauri";
import type { DownloadQueue } from "../lib/types";
import { useDownloadStore } from "../store/downloads";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

export function SchedulerModal({ onClose }: { onClose: () => void }) {
  const { queues, setQueues } = useDownloadStore();
  const [editing, setEditing] = useState<DownloadQueue>(() =>
    queues[0]
      ? { ...queues[0] }
      : {
          id: "main",
          name: "Main Download Queue",
          max_concurrent: 3,
          speed_limit_bps: null,
          schedule_enabled: false,
          start_time_hhmm: "01:00",
          stop_time_hhmm: "06:00",
          active_days: 127,
          created_at: Math.floor(Date.now() / 1000),
        },
  );

  const toggleDay = (idx: number) => {
    setEditing({ ...editing, active_days: editing.active_days ^ (1 << idx) });
  };

  const handleSave = async () => {
    await api.upsertQueue(editing);
    const updated = await api.listQueues();
    setQueues(updated);
    onClose();
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4">
      <div className="w-full max-w-md rounded-lg border border-border bg-surface-elevated p-4 shadow-xl">
        <div className="mb-3 flex items-center justify-between border-b border-border pb-2">
          <h2 className="text-sm font-semibold">Queue & Scheduler</h2>
          <button type="button" onClick={onClose} className="rounded p-1 hover:bg-surface-muted">
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-3 text-xs">
          <div>
            <label className="mb-1 block text-fg-muted">Queue Name</label>
            <input
              type="text"
              value={editing.name}
              onChange={(e) => setEditing({ ...editing, name: e.target.value })}
              className="w-full rounded border border-border bg-surface px-2.5 py-1.5"
            />
          </div>

          <div>
            <label className="mb-1 block text-fg-muted">Max Concurrent Downloads</label>
            <input
              type="number"
              min={1}
              max={16}
              value={editing.max_concurrent}
              onChange={(e) =>
                setEditing({
                  ...editing,
                  max_concurrent: Math.max(1, Math.min(16, Number(e.target.value) || 1)),
                })
              }
              className="w-28 rounded border border-border bg-surface px-2.5 py-1.5 tabular-nums"
            />
          </div>

          <label className="flex cursor-pointer items-center justify-between rounded border border-border bg-surface px-3 py-2">
            <span>Enable schedule window</span>
            <input
              type="checkbox"
              checked={editing.schedule_enabled}
              onChange={(e) => setEditing({ ...editing, schedule_enabled: e.target.checked })}
              className="h-4 w-4 accent-accent"
            />
          </label>

          {editing.schedule_enabled && (
            <>
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="mb-1 block text-fg-muted">Start Time</label>
                  <input
                    type="time"
                    value={editing.start_time_hhmm ?? "01:00"}
                    onChange={(e) => setEditing({ ...editing, start_time_hhmm: e.target.value })}
                    className="w-full rounded border border-border bg-surface px-2.5 py-1.5"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-fg-muted">Stop Time</label>
                  <input
                    type="time"
                    value={editing.stop_time_hhmm ?? "06:00"}
                    onChange={(e) => setEditing({ ...editing, stop_time_hhmm: e.target.value })}
                    className="w-full rounded border border-border bg-surface px-2.5 py-1.5"
                  />
                </div>
              </div>

              <div>
                <label className="mb-1 block text-fg-muted">Active Days</label>
                <div className="flex flex-wrap gap-1.5">
                  {DAYS.map((day, idx) => {
                    const active = (editing.active_days & (1 << idx)) !== 0;
                    return (
                      <button
                        key={day}
                        type="button"
                        onClick={() => toggleDay(idx)}
                        className={`rounded px-2.5 py-1 text-[11px] font-medium ${
                          active
                            ? "bg-accent text-white"
                            : "border border-border bg-surface text-fg-muted"
                        }`}
                      >
                        {day}
                      </button>
                    );
                  })}
                </div>
              </div>
            </>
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
            onClick={() => void handleSave()}
            className="rounded-md bg-accent px-4 py-1.5 text-xs font-medium text-white hover:bg-accent-hover"
          >
            Save Queue
          </button>
        </div>
      </div>
    </div>
  );
}
