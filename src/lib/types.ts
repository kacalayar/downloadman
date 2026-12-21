export type DownloadStatus =
  | "queued"
  | "probing"
  | "downloading"
  | "paused"
  | "completed"
  | "error";

export type SegmentState = "pending" | "active" | "completed" | "failed";

export interface DownloadSegment {
  seg_index: number;
  start_offset: number;
  current_offset: number;
  end_offset: number | null;
  state: SegmentState;
}

export interface DownloadSnapshot {
  id: string;
  url: string;
  filename: string;
  save_dir: string;
  category_id: string;
  queue_id: string | null;
  status: DownloadStatus;
  total_size: number | null;
  downloaded_bytes: number;
  speed_bps: number;
  eta_seconds: number | null;
  supports_range: boolean;
  mime_type: string | null;
  max_connections: number;
  speed_limit_bps: number | null;
  error_message: string | null;
  created_at: number;
  completed_at: number | null;
  segments: DownloadSegment[];
}

export interface DownloadRequest {
  url: string;
  filename?: string | null;
  save_dir?: string | null;
  queue_id?: string | null;
  referrer?: string | null;
  user_agent?: string | null;
  cookies?: string | null;
  mime_type?: string | null;
  content_length?: number | null;
  headers?: Record<string, string>;
  max_connections?: number | null;
  speed_limit_bps?: number | null;
}

export interface ProbeResult {
  final_url: string;
  filename: string;
  category_id: string;
  suggested_dir: string;
  total_size: number | null;
  supports_range: boolean;
  etag: string | null;
  last_modified: string | null;
  mime_type: string | null;
}

export interface DownloadQueue {
  id: string;
  name: string;
  max_concurrent: number;
  speed_limit_bps: number | null;
  schedule_enabled: boolean;
  start_time_hhmm: string | null;
  stop_time_hhmm: string | null;
  active_days: number;
  created_at: number;
}

export interface CategoryRule {
  id: string;
  name: string;
  extensions: string[];
  mime_prefixes: string[];
  default_dir: string;
}

export interface AppSettings {
  default_connections: number;
  min_split_bytes: number;
  global_speed_limit_bps: number | null;
  use_sparse_files: boolean;
  clipboard_monitor_enabled: boolean;
  auto_open_progress_window: boolean;
  show_new_download_dialog: boolean;
  minimize_to_tray_on_close: boolean;
  start_with_windows: boolean;
  theme: "system" | "light" | "dark";
  check_updates_on_startup: boolean;
  after_queue_action: "none" | "sleep" | "shutdown";
  base_download_dir: string;
  clipboard_extensions: string[];
}

export interface UpdateInfo {
  update_available: boolean;
  current_version: string;
  latest_version: string;
  release_url: string;
  release_notes: string;
  installer_name: string | null;
  installer_url: string | null;
  expected_sha256: string | null;
}

export interface ChecksumResult {
  algorithm: string;
  actual: string;
  expected: string | null;
  matched: boolean | null;
}

export interface BatchCreateResult {
  added: number;
  failed: number;
  first_error: string | null;
}

export interface MediaToolsStatus {
  yt_dlp_path: string | null;
  ffmpeg_path: string | null;
  yt_dlp_version: string | null;
  ffmpeg_version: string | null;
}

export interface MediaFormatOption {
  id: string;
  label: string;
  ext: string;
  height: number | null;
  approx_size: number | null;
  audio_only: boolean;
}

export interface MediaInfo {
  title: string;
  duration_seconds: number | null;
  extractor: string | null;
  formats: MediaFormatOption[];
}

export interface PendingCapture {
  token: string;
  url: string;
  filename: string | null;
  referrer: string | null;
  user_agent: string | null;
  cookies: string | null;
  mime_type: string | null;
  content_length: number | null;
  headers: Record<string, string>;
  source: string;
}

export type FilterKey =
  | "all"
  | "unfinished"
  | "completed"
  | `cat:${string}`
  | `queue:${string}`;
