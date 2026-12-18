use std::path::PathBuf;
use thiserror::Error;

/// Structured errors for domain and infrastructure operations.
#[derive(Debug, Error)]
pub enum SorterError {
    #[error("operation cancelled by operator")]
    Cancelled,

    #[error("path does not exist: {0}")]
    PathNotFound(PathBuf),

    #[error("invalid path: {0}")]
    InvalidPath(String),

    #[error("unsafe destination path rejected: {0}")]
    UnsafeDestination(PathBuf),

    #[error("insufficient disk space: required {required_mb:.1} MB, available {available_mb:.1} MB")]
    InsufficientSpace { required_mb: f64, available_mb: f64 },

    #[error("file already exists at destination: {0}")]
    FileExists(PathBuf),

    #[error("size verification failed for {path}: expected {expected} B, got {actual} B")]
    SizeMismatch {
        path: PathBuf,
        expected: u64,
        actual: u64,
    },

    #[error("BLAKE3 verification failed for {path}: expected {expected}, got {actual}")]
    HashMismatch {
        path: PathBuf,
        expected: String,
        actual: String,
    },

    #[error("rule 1 integrity check failed: {0}")]
    RuleViolation(String),

    #[error("i/o error for {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("no reversible sort session found")]
    NothingToUndo,
}

impl SorterError {
    /// Constructs an I/O error with the offending path attached.
    #[must_use]
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
