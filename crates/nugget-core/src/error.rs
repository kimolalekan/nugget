#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("file error at {path}: {source}")]
    Io {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("couldn't read book.toml: {0}")]
    ManifestRead(#[from] toml::de::Error),
    #[error("couldn't write book.toml: {0}")]
    ManifestWrite(#[from] toml::ser::Error),
    #[error("document error: {0}")]
    Doc(#[from] nugget_doc::DocError),
    #[error("snapshot error: {0}")]
    Git(#[from] git2::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("no node with id {0}")]
    NodeNotFound(ulid::Ulid),
    #[error("unknown template \"{0}\"")]
    UnknownTemplate(String),
    #[error("{0} is not a Nugget project (no book.toml)")]
    NotAProject(std::path::PathBuf),
    #[error("{0} already exists")]
    AlreadyExists(std::path::PathBuf),
    #[error("can't export a project inside itself ({0})")]
    ExportIntoItself(std::path::PathBuf),
}

pub(crate) trait IoContext<T> {
    fn at(self, path: &std::path::Path) -> Result<T, CoreError>;
}

impl<T> IoContext<T> for Result<T, std::io::Error> {
    fn at(self, path: &std::path::Path) -> Result<T, CoreError> {
        self.map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })
    }
}
