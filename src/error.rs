use std::fmt;

/// What can go wrong.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// A file could not be read or written.
    Io(std::io::Error),
    /// The Parquet file is damaged or uses a feature that is not supported.
    Parquet(parquet::errors::ParquetError),
    /// A column has a type that cannot be handled.
    Arrow(arrow::error::ArrowError),
    /// The settings or the file make the request impossible.
    Invalid(String),
    /// The new file did not read back as the same rows. The original was not touched.
    Mismatch(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => e.fmt(f),
            Error::Parquet(e) => e.fmt(f),
            Error::Arrow(e) => e.fmt(f),
            Error::Invalid(message) => message.fmt(f),
            Error::Mismatch(message) => write!(f, "the new file does not hold the same rows ({message})"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
impl From<parquet::errors::ParquetError> for Error {
    fn from(e: parquet::errors::ParquetError) -> Self {
        Error::Parquet(e)
    }
}
impl From<arrow::error::ArrowError> for Error {
    fn from(e: arrow::error::ArrowError) -> Self {
        Error::Arrow(e)
    }
}
