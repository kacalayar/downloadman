import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppSettings,
  BatchCreateResult,
  CategoryRule,
  ChecksumResult,
  DownloadQueue,
  DownloadRequest,
  DownloadSnapshot,
  MediaInfo,
  MediaToolsStatus,
  PendingCapture,
  ProbeResult,
  UpdateInfo,
} from "./types";

export const api = {
  probeUrl: (request: DownloadRequest) =>
    invoke<ProbeResult>("probe_url", { request }),

  createDownload: (
    request: DownloadRequest,
    startNow: boolean,
    captureToken?: string | null,
  ) =>
    invoke<DownloadSnapshot>("create_download", {
      request,
      startNow,
      captureToken: captureToken ?? null,
    }),

  startDownload: (id: string) => invoke<void>("start_download", { id }),
  pauseDownload: (id: string) => invoke<void>("pause_download", { id }),
  pauseAll: () => invoke<void>("pause_all"),
  deleteDownload: (id: string, deleteFile: boolean) =>
    invoke<void>("delete_download", { id, deleteFile }),

  refreshDownloadUrl: (id: string, newUrl: string) =>
    invoke<void>("refresh_download_url", {
      id,
      newUrl,
      headers: null,
      cookies: null,
    }),

  listDownloads: () => invoke<DownloadSnapshot[]>("list_downloads"),
  getDownloadDetail: (id: string) =>
    invoke<DownloadSnapshot>("get_download_detail", { id }),

  listQueues: () => invoke<DownloadQueue[]>("list_queues"),
  upsertQueue: (queue: DownloadQueue) => invoke<void>("upsert_queue", { queue }),
  listCategories: () => invoke<CategoryRule[]>("list_categories"),

  setGlobalSpeedLimit: (bps: number | null) =>
    invoke<void>("set_global_speed_limit", { bps }),
  setDownloadSpeedLimit: (id: string, bps: number | null) =>
    invoke<void>("set_download_speed_limit", { id, bps }),

  getSettings: () => invoke<AppSettings>("get_settings"),
  updateSettings: (settings: AppSettings) =>
    invoke<void>("update_settings", { settings }),

  getPendingCapture: (token: string) =>
    invoke<PendingCapture | null>("get_pending_capture", { token }),
  discardPendingCapture: (token: string) =>
    invoke<void>("discard_pending_capture", { token }),

  openNewDownloadWindow: (token?: string) =>
    invoke<void>("open_new_download_window", { token: token ?? null }),
  openProgressWindow: (id: string) =>
    invoke<void>("open_progress_window", { id }),

  openFile: (id: string) => invoke<void>("open_file", { id }),
  revealInExplorer: (id: string) => invoke<void>("reveal_in_explorer", { id }),

  expandBatchPattern: (pattern: string) =>
    invoke<string[]>("expand_batch_pattern", { pattern }),
  createBatchDownloads: (payload: {
    urls: string[];
    saveDir?: string | null;
    queueId?: string | null;
    maxConnections?: number | null;
  }) => invoke<BatchCreateResult>("create_batch_downloads", payload),

  verifyChecksum: (id: string, algorithm: "sha256" | "md5", expected?: string | null) =>
    invoke<ChecksumResult>("verify_checksum", {
      id,
      algorithm,
      expected: expected ?? null,
    }),

  checkForUpdates: () => invoke<UpdateInfo>("check_for_updates"),
  installUpdate: (
    installerUrl: string,
    installerName: string,
    expectedSha256: string | null,
  ) =>
    invoke<void>("install_update", {
      installerUrl,
      installerName,
      expectedSha256,
    }),
  cancelPowerAction: () => invoke<void>("cancel_power_action"),
  getMediaToolsStatus: () => invoke<MediaToolsStatus>("get_media_tools_status"),
  probeMediaFormats: (url: string) =>
    invoke<MediaInfo>("probe_media_formats_cmd", { url }),
  isVideoSite: (url: string) => invoke<boolean>("is_video_site", { url }),
  registerNativeHost: () => invoke<string>("register_native_host"),

  onSnapshots: (cb: (items: DownloadSnapshot[]) => void): Promise<UnlistenFn> =>
    listen<DownloadSnapshot[]>("downloads:snapshot", (e) => cb(e.payload)),
  onRemoved: (cb: (id: string) => void): Promise<UnlistenFn> =>
    listen<{ id: string }>("downloads:removed", (e) => cb(e.payload.id)),
  onPowerScheduled: (cb: (action: string) => void): Promise<UnlistenFn> =>
    listen<{ action: string }>("power:scheduled", (e) => cb(e.payload.action)),
};
