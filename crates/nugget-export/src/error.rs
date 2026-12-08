#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error(transparent)]
    Core(#[from] nugget_core::CoreError),
    #[error("Typst couldn't typeset the book: {0}")]
    Typeset(String),
    #[error("EPUB error: {0}")]
    Epub(String),
    #[error("DOCX error: {0}")]
    Docx(String),
    #[error("{0}")]
    Import(String),
}
