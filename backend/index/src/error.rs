use std::path::Path;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// This repository has no index yet.
    #[error("no index")]
    NoIndex,
    /// The index is encrypted and its key isn't known.
    #[error("the index is encrypted and locked")]
    Locked,
    /// Something kopia couldn't read when the index was made.
    #[error("kopia couldn't read this when the index was made, so what is in it isn't known")]
    NotHeld,
    #[error("the index is damaged: {0}")]
    Damaged(String),
    /// Written by another version of KopiaLens.
    #[error("the index has format {found}, this version reads {expected}")]
    Format { found: u32, expected: u32 },
    #[error("{path}: {source}")]
    File { path: String, source: std::io::Error },
    #[error(transparent)]
    Parquet(#[from] parquet::errors::ParquetError),
    #[error(transparent)]
    Arrow(#[from] arrow_schema::ArrowError),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    /// Nobody waits for the answer any more.
    #[error("cancelled")]
    Cancelled,
}

impl Error {
    pub fn file(path: &Path, source: std::io::Error) -> Self {
        Error::File { path: path.display().to_string(), source }
    }

    /// Whether a file isn't what was once written.
    pub fn is_damage(&self) -> bool {
        matches!(self, Error::Damaged(_) | Error::Parquet(_) | Error::Arrow(_) | Error::Json(_))
            || matches!(self, Error::File { source, .. } if source.kind() == std::io::ErrorKind::NotFound)
    }

    pub fn table(path: &Path, source: impl std::fmt::Display) -> Self {
        Error::Damaged(format!("{}: {source}", path.display()))
    }
}
