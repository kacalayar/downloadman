pub mod categorizer;
pub mod db;
pub mod disk;
pub mod error;
pub mod filename;
pub mod limiter;
pub mod manager;
pub mod models;
pub mod protocol;
pub mod queue;

pub use categorizer::{default_categories, match_category, system_downloads_dir};
pub use db::Repository;
pub use error::CoreError;
pub use manager::DownloadManager;
pub use models::*;
pub use protocol::{http::HttpProtocolHandler, ProtocolHandler};
