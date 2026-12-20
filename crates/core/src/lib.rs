pub mod batch;
pub mod categorizer;
pub mod checksum;
pub mod db;
pub mod disk;
pub mod error;
pub mod filename;
pub mod limiter;
pub mod manager;
pub mod models;
pub mod protocol;
pub mod queue;

pub use batch::expand_url_pattern;
pub use categorizer::{default_categories, match_category, system_downloads_dir};
pub use checksum::{compute_file_checksum, sha256_file_hex, ChecksumResult};
pub use db::Repository;
pub use error::CoreError;
pub use manager::DownloadManager;
pub use models::*;
pub use protocol::{
    hls::HlsProtocolHandler,
    http::HttpProtocolHandler,
    ytdlp::{
        detect_media_tools, is_ytdlp_site, probe_media_formats, MediaFormatOption, MediaInfo,
        MediaToolsStatus, YtDlpProtocolHandler, YTDLP_FORMAT_HEADER,
    },
    ProtocolHandler,
};
