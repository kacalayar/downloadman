use crate::categorizer::default_categories;
use crate::error::CoreError;
use crate::models::{
    AppSettings, CategoryRule, DownloadQueue, DownloadRecord, DownloadSegment, DownloadStatus,
    SegmentState,
};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Thread-safe SQLite repository running in WAL mode with bundled SQLite.
#[derive(Clone)]
pub struct Repository {
    conn: Arc<Mutex<Connection>>,
}

impl Repository {
    pub fn open(db_path: &Path, base_download_dir: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;

        let repo = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        repo.migrate()?;
        repo.seed_defaults(base_download_dir)?;
        Ok(repo)
    }

    fn with_conn<T, F>(&self, f: F) -> Result<T, CoreError>
    where
        F: FnOnce(&mut Connection) -> Result<T, CoreError>,
    {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| CoreError::Internal("database mutex poisoned".to_string()))?;
        f(&mut guard)
    }

    fn migrate(&self) -> Result<(), CoreError> {
        self.with_conn(|conn| {
            conn.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS queues (
                    id               TEXT PRIMARY KEY,
                    name             TEXT NOT NULL,
                    max_concurrent   INTEGER NOT NULL DEFAULT 3,
                    speed_limit_bps  INTEGER,
                    schedule_enabled INTEGER NOT NULL DEFAULT 0,
                    start_time_hhmm  TEXT,
                    stop_time_hhmm   TEXT,
                    active_days      INTEGER NOT NULL DEFAULT 127,
                    created_at       INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS categories (
                    id                 TEXT PRIMARY KEY,
                    name               TEXT NOT NULL,
                    extensions_json    TEXT NOT NULL,
                    mime_prefixes_json TEXT NOT NULL,
                    default_dir        TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS downloads (
                    id               TEXT PRIMARY KEY,
                    url              TEXT NOT NULL,
                    final_url        TEXT,
                    filename         TEXT NOT NULL,
                    save_dir         TEXT NOT NULL,
                    part_path        TEXT NOT NULL,
                    category_id      TEXT NOT NULL REFERENCES categories(id),
                    queue_id         TEXT REFERENCES queues(id) ON DELETE SET NULL,
                    protocol         TEXT NOT NULL DEFAULT 'http',
                    status           TEXT NOT NULL,
                    total_size       INTEGER,
                    downloaded_bytes INTEGER NOT NULL DEFAULT 0,
                    supports_range   INTEGER NOT NULL DEFAULT 0,
                    etag             TEXT,
                    last_modified    TEXT,
                    mime_type        TEXT,
                    headers_json     TEXT NOT NULL DEFAULT '{}',
                    cookies          TEXT,
                    referrer         TEXT,
                    user_agent       TEXT,
                    max_connections  INTEGER NOT NULL DEFAULT 8,
                    speed_limit_bps  INTEGER,
                    error_message    TEXT,
                    created_at       INTEGER NOT NULL,
                    completed_at     INTEGER
                );

                CREATE TABLE IF NOT EXISTS download_segments (
                    id             INTEGER PRIMARY KEY AUTOINCREMENT,
                    download_id    TEXT NOT NULL REFERENCES downloads(id) ON DELETE CASCADE,
                    seg_index      INTEGER NOT NULL,
                    start_offset   INTEGER NOT NULL,
                    current_offset INTEGER NOT NULL,
                    end_offset     INTEGER,
                    state          TEXT NOT NULL,
                    UNIQUE(download_id, seg_index)
                );

                CREATE TABLE IF NOT EXISTS settings (
                    key   TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );

                CREATE INDEX IF NOT EXISTS idx_downloads_status ON downloads(status);
                CREATE INDEX IF NOT EXISTS idx_downloads_queue ON downloads(queue_id);
                CREATE INDEX IF NOT EXISTS idx_segments_download ON download_segments(download_id);
                "#,
            )?;
            Ok(())
        })
    }

    fn seed_defaults(&self, base_download_dir: &Path) -> Result<(), CoreError> {
        let categories = default_categories(base_download_dir);
        self.with_conn(|conn| {
            let cat_count: i64 =
                conn.query_row("SELECT COUNT(*) FROM categories", [], |r| r.get(0))?;
            if cat_count == 0 {
                let tx = conn.transaction()?;
                for cat in &categories {
                    tx.execute(
                        "INSERT INTO categories (id, name, extensions_json, mime_prefixes_json, default_dir)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![
                            cat.id,
                            cat.name,
                            serde_json::to_string(&cat.extensions)?,
                            serde_json::to_string(&cat.mime_prefixes)?,
                            cat.default_dir,
                        ],
                    )?;
                }
                tx.commit()?;
            }

            let queue_count: i64 =
                conn.query_row("SELECT COUNT(*) FROM queues", [], |r| r.get(0))?;
            if queue_count == 0 {
                let now = Utc::now().timestamp();
                conn.execute(
                    "INSERT INTO queues (id, name, max_concurrent, schedule_enabled, active_days, created_at)
                     VALUES (?1, ?2, ?3, 0, 127, ?4)",
                    params!["main", "Main Download Queue", 3i64, now],
                )?;
            }

            let settings_exists: i64 = conn.query_row(
                "SELECT COUNT(*) FROM settings WHERE key = 'app_settings'",
                [],
                |r| r.get(0),
            )?;
            if settings_exists == 0 {
                let defaults = AppSettings {
                    base_download_dir: base_download_dir.to_string_lossy().into_owned(),
                    ..AppSettings::default()
                };
                conn.execute(
                    "INSERT INTO settings (key, value) VALUES ('app_settings', ?1)",
                    params![serde_json::to_string(&defaults)?],
                )?;
            }
            Ok(())
        })
    }

    /// Transitions any downloads left `downloading` / `probing` after an unexpected exit to `paused`.
    pub fn recover_interrupted_downloads(&self) -> Result<(), CoreError> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE downloads SET status = 'paused' WHERE status IN ('downloading', 'probing')",
                [],
            )?;
            conn.execute(
                "UPDATE download_segments SET state = 'pending' WHERE state = 'active'",
                [],
            )?;
            Ok(())
        })
    }

    pub fn load_settings(&self) -> Result<AppSettings, CoreError> {
        self.with_conn(|conn| {
            let raw: Option<String> = conn
                .query_row(
                    "SELECT value FROM settings WHERE key = 'app_settings'",
                    [],
                    |r| r.get(0),
                )
                .optional()?;
            match raw {
                Some(json) => Ok(serde_json::from_str(&json)?),
                None => Ok(AppSettings::default()),
            }
        })
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), CoreError> {
        let json = serde_json::to_string(settings)?;
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO settings (key, value) VALUES ('app_settings', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![json],
            )?;
            Ok(())
        })
    }

    pub fn list_categories(&self) -> Result<Vec<CategoryRule>, CoreError> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, name, extensions_json, mime_prefixes_json, default_dir FROM categories",
            )?;
            let rows = stmt.query_map([], |row| {
                let ext_json: String = row.get(2)?;
                let mime_json: String = row.get(3)?;
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    ext_json,
                    mime_json,
                    row.get::<_, String>(4)?,
                ))
            })?;
            let mut out = Vec::new();
            for row in rows {
                let (id, name, ext_json, mime_json, default_dir) = row?;
                out.push(CategoryRule {
                    id,
                    name,
                    extensions: serde_json::from_str(&ext_json).unwrap_or_default(),
                    mime_prefixes: serde_json::from_str(&mime_json).unwrap_or_default(),
                    default_dir,
                });
            }
            Ok(out)
        })
    }

    pub fn list_queues(&self) -> Result<Vec<DownloadQueue>, CoreError> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, name, max_concurrent, speed_limit_bps, schedule_enabled,
                        start_time_hhmm, stop_time_hhmm, active_days, created_at
                 FROM queues ORDER BY created_at ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(DownloadQueue {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    max_concurrent: r.get::<_, i64>(2)?.max(1) as u32,
                    speed_limit_bps: r.get::<_, Option<i64>>(3)?.map(|v| v.max(0) as u64),
                    schedule_enabled: r.get::<_, i64>(4)? != 0,
                    start_time_hhmm: r.get(5)?,
                    stop_time_hhmm: r.get(6)?,
                    active_days: r.get::<_, i64>(7)? as u8,
                    created_at: r.get(8)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn upsert_queue(&self, queue: &DownloadQueue) -> Result<(), CoreError> {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO queues (id, name, max_concurrent, speed_limit_bps, schedule_enabled,
                                     start_time_hhmm, stop_time_hhmm, active_days, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET
                   name = excluded.name,
                   max_concurrent = excluded.max_concurrent,
                   speed_limit_bps = excluded.speed_limit_bps,
                   schedule_enabled = excluded.schedule_enabled,
                   start_time_hhmm = excluded.start_time_hhmm,
                   stop_time_hhmm = excluded.stop_time_hhmm,
                   active_days = excluded.active_days",
                params![
                    queue.id,
                    queue.name,
                    queue.max_concurrent.max(1) as i64,
                    queue.speed_limit_bps.map(|v| v as i64),
                    i64::from(queue.schedule_enabled),
                    queue.start_time_hhmm,
                    queue.stop_time_hhmm,
                    i64::from(queue.active_days),
                    queue.created_at,
                ],
            )?;
            Ok(())
        })
    }

    pub fn insert_download(&self, rec: &DownloadRecord) -> Result<(), CoreError> {
        let headers_json = serde_json::to_string(&rec.headers)?;
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO downloads (
                    id, url, final_url, filename, save_dir, part_path, category_id, queue_id,
                    protocol, status, total_size, downloaded_bytes, supports_range, etag,
                    last_modified, mime_type, headers_json, cookies, referrer, user_agent,
                    max_connections, speed_limit_bps, error_message, created_at, completed_at
                ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                    ?9, ?10, ?11, ?12, ?13, ?14,
                    ?15, ?16, ?17, ?18, ?19, ?20,
                    ?21, ?22, ?23, ?24, ?25
                )",
                params![
                    rec.id,
                    rec.url,
                    rec.final_url,
                    rec.filename,
                    rec.save_dir,
                    rec.part_path,
                    rec.category_id,
                    rec.queue_id,
                    rec.protocol,
                    rec.status.as_str(),
                    rec.total_size.map(|v| v as i64),
                    rec.downloaded_bytes as i64,
                    i64::from(rec.supports_range),
                    rec.etag,
                    rec.last_modified,
                    rec.mime_type,
                    headers_json,
                    rec.cookies,
                    rec.referrer,
                    rec.user_agent,
                    rec.max_connections.max(1) as i64,
                    rec.speed_limit_bps.map(|v| v as i64),
                    rec.error_message,
                    rec.created_at,
                    rec.completed_at,
                ],
            )?;
            Ok(())
        })
    }

    pub fn update_download_record(&self, rec: &DownloadRecord) -> Result<(), CoreError> {
        let headers_json = serde_json::to_string(&rec.headers)?;
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE downloads SET
                    url = ?2,
                    final_url = ?3,
                    filename = ?4,
                    save_dir = ?5,
                    part_path = ?6,
                    category_id = ?7,
                    queue_id = ?8,
                    status = ?9,
                    total_size = ?10,
                    downloaded_bytes = ?11,
                    supports_range = ?12,
                    etag = ?13,
                    last_modified = ?14,
                    mime_type = ?15,
                    headers_json = ?16,
                    cookies = ?17,
                    referrer = ?18,
                    user_agent = ?19,
                    max_connections = ?20,
                    speed_limit_bps = ?21,
                    error_message = ?22,
                    completed_at = ?23
                 WHERE id = ?1",
                params![
                    rec.id,
                    rec.url,
                    rec.final_url,
                    rec.filename,
                    rec.save_dir,
                    rec.part_path,
                    rec.category_id,
                    rec.queue_id,
                    rec.status.as_str(),
                    rec.total_size.map(|v| v as i64),
                    rec.downloaded_bytes as i64,
                    i64::from(rec.supports_range),
                    rec.etag,
                    rec.last_modified,
                    rec.mime_type,
                    headers_json,
                    rec.cookies,
                    rec.referrer,
                    rec.user_agent,
                    rec.max_connections.max(1) as i64,
                    rec.speed_limit_bps.map(|v| v as i64),
                    rec.error_message,
                    rec.completed_at,
                ],
            )?;
            Ok(())
        })
    }

    /// Transitions only non-completed downloads to `paused` so a late pause never
    /// overwrites a `completed` download.
    pub fn pause_download_if_active(&self, id: &str) -> Result<(), CoreError> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE downloads SET status = 'paused'
                 WHERE id = ?1 AND status IN ('queued', 'probing', 'downloading')",
                params![id],
            )?;
            Ok(())
        })
    }

    pub fn list_all_segments(
        &self,
    ) -> Result<std::collections::HashMap<String, Vec<DownloadSegment>>, CoreError> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT download_id, seg_index, start_offset, current_offset, end_offset, state
                 FROM download_segments
                 ORDER BY download_id ASC, seg_index ASC",
            )?;
            let mut map: std::collections::HashMap<String, Vec<DownloadSegment>> =
                std::collections::HashMap::new();
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    DownloadSegment {
                        seg_index: r.get::<_, i64>(1)? as u32,
                        start_offset: r.get::<_, i64>(2)? as u64,
                        current_offset: r.get::<_, i64>(3)? as u64,
                        end_offset: r.get::<_, Option<i64>>(4)?.map(|v| v as u64),
                        state: SegmentState::from_db(&r.get::<_, String>(5)?),
                    },
                ))
            })?;
            for row in rows {
                let (dl_id, seg) = row?;
                map.entry(dl_id).or_default().push(seg);
            }
            Ok(map)
        })
    }

    pub fn set_download_status(
        &self,
        id: &str,
        status: DownloadStatus,
        error_message: Option<&str>,
    ) -> Result<(), CoreError> {
        let completed_at = (status == DownloadStatus::Completed).then(|| Utc::now().timestamp());
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE downloads SET status = ?2, error_message = ?3,
                    completed_at = COALESCE(?4, completed_at)
                 WHERE id = ?1",
                params![id, status.as_str(), error_message, completed_at],
            )?;
            Ok(())
        })
    }

    pub fn set_download_speed_limit(&self, id: &str, limit_bps: Option<u64>) -> Result<(), CoreError> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE downloads SET speed_limit_bps = ?2 WHERE id = ?1",
                params![id, limit_bps.map(|v| v as i64)],
            )?;
            Ok(())
        })
    }

    pub fn get_download(&self, id: &str) -> Result<Option<DownloadRecord>, CoreError> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT id, url, final_url, filename, save_dir, part_path, category_id, queue_id,
                        protocol, status, total_size, downloaded_bytes, supports_range, etag,
                        last_modified, mime_type, headers_json, cookies, referrer, user_agent,
                        max_connections, speed_limit_bps, error_message, created_at, completed_at
                 FROM downloads WHERE id = ?1",
                params![id],
                row_to_download,
            )
            .optional()
            .map_err(CoreError::from)
        })
    }

    pub fn list_downloads(&self) -> Result<Vec<DownloadRecord>, CoreError> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, url, final_url, filename, save_dir, part_path, category_id, queue_id,
                        protocol, status, total_size, downloaded_bytes, supports_range, etag,
                        last_modified, mime_type, headers_json, cookies, referrer, user_agent,
                        max_connections, speed_limit_bps, error_message, created_at, completed_at
                 FROM downloads ORDER BY created_at DESC",
            )?;
            let rows = stmt.query_map([], row_to_download)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn delete_download(&self, id: &str) -> Result<(), CoreError> {
        self.with_conn(|conn| {
            conn.execute("DELETE FROM downloads WHERE id = ?1", params![id])?;
            Ok(())
        })
    }

    pub fn replace_segments(
        &self,
        download_id: &str,
        segments: &[DownloadSegment],
        downloaded_bytes: u64,
    ) -> Result<(), CoreError> {
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "DELETE FROM download_segments WHERE download_id = ?1",
                params![download_id],
            )?;
            {
                let mut stmt = tx.prepare(
                    "INSERT INTO download_segments (
                        download_id, seg_index, start_offset, current_offset, end_offset, state
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )?;
                for seg in segments {
                    stmt.execute(params![
                        download_id,
                        i64::from(seg.seg_index),
                        seg.start_offset as i64,
                        seg.current_offset as i64,
                        seg.end_offset.map(|v| v as i64),
                        seg.state.as_str(),
                    ])?;
                }
            }
            tx.execute(
                "UPDATE downloads SET downloaded_bytes = ?2 WHERE id = ?1",
                params![download_id, downloaded_bytes as i64],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn list_segments(&self, download_id: &str) -> Result<Vec<DownloadSegment>, CoreError> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT seg_index, start_offset, current_offset, end_offset, state
                 FROM download_segments
                 WHERE download_id = ?1
                 ORDER BY seg_index ASC",
            )?;
            let rows = stmt.query_map(params![download_id], |r| {
                Ok(DownloadSegment {
                    seg_index: r.get::<_, i64>(0)? as u32,
                    start_offset: r.get::<_, i64>(1)? as u64,
                    current_offset: r.get::<_, i64>(2)? as u64,
                    end_offset: r.get::<_, Option<i64>>(3)?.map(|v| v as u64),
                    state: SegmentState::from_db(&r.get::<_, String>(4)?),
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }
}

fn row_to_download(r: &rusqlite::Row<'_>) -> rusqlite::Result<DownloadRecord> {
    let headers_json: String = r.get(16)?;
    let headers: BTreeMap<String, String> = serde_json::from_str(&headers_json).unwrap_or_default();
    Ok(DownloadRecord {
        id: r.get(0)?,
        url: r.get(1)?,
        final_url: r.get(2)?,
        filename: r.get(3)?,
        save_dir: r.get(4)?,
        part_path: r.get(5)?,
        category_id: r.get(6)?,
        queue_id: r.get(7)?,
        protocol: r.get(8)?,
        status: DownloadStatus::from_db(&r.get::<_, String>(9)?),
        total_size: r.get::<_, Option<i64>>(10)?.map(|v| v.max(0) as u64),
        downloaded_bytes: r.get::<_, i64>(11)?.max(0) as u64,
        supports_range: r.get::<_, i64>(12)? != 0,
        etag: r.get(13)?,
        last_modified: r.get(14)?,
        mime_type: r.get(15)?,
        headers,
        cookies: r.get(17)?,
        referrer: r.get(18)?,
        user_agent: r.get(19)?,
        max_connections: r.get::<_, i64>(20)?.max(1) as u32,
        speed_limit_bps: r.get::<_, Option<i64>>(21)?.map(|v| v.max(0) as u64),
        error_message: r.get(22)?,
        created_at: r.get(23)?,
        completed_at: r.get(24)?,
    })
}
