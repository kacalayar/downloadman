use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("Invalid URL: {0}")]
    InvalidUrl(String),

    #[error("Unsupported protocol scheme: {0}")]
    UnsupportedScheme(String),

    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),

    #[error("HTTP server returned unexpected status {status}: {message}")]
    HttpStatus { status: u16, message: String },

    #[error("Download not found: {0}")]
    NotFound(String),

    #[error("Queue not found: {0}")]
    QueueNotFound(String),

    #[error("Database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("Filesystem I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Download cancelled")]
    Cancelled,

    #[error("Server changed resource during resume (expected ETag/length mismatch); restart required")]
    ResourceChanged,

    #[error("Internal error: {0}")]
    Internal(String),
}
