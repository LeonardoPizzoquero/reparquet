//! reparquet makes Parquet files smaller without losing a row.
//!
//! Parquet compresses each column on its own, so a file shrinks when equal and similar values are close together.
//! reparquet searches for the row order that does this best, and for the best encoding of every column. The result is
//! an ordinary Parquet file. Only the order of the rows changes; [`Options::keep_order`] keeps even that.
//!
//! ```no_run
//! let report = reparquet::shrink("orders.parquet", "small.parquet", &reparquet::Options::default())?;
//! println!("{} -> {} bytes", report.bytes_before, report.bytes_after);
//! # Ok::<(), reparquet::Error>(())
//! ```
#![warn(clippy::pedantic)]
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, clippy::missing_errors_doc)]
#![allow(clippy::cast_sign_loss, clippy::must_use_candidate, clippy::missing_panics_doc)]

pub mod cli;
mod cost;
mod encoding;
mod error;
mod file;
mod order;
mod plan;
mod table;

pub use encoding::ColumnEncoding;
pub use error::Error;
pub use file::{Report, shrink};
pub use plan::{Plan, RowOrder, plan, reorder};

/// Settings of a run.
#[derive(Clone, Debug)]
pub struct Options {
    /// Zstandard level of the new file, from 1 to 22.
    pub level: u32,
    /// Leave the rows where they are and choose only the encodings.
    pub keep_order: bool,
    /// Rows of each row group in the new file.
    pub row_group_rows: usize,
    /// Rows that are held in memory and ordered together. `None`: as many as give about 128 million values.
    pub chunk_rows: Option<usize>,
}

impl Default for Options {
    fn default() -> Self {
        Options { level: 9, keep_order: false, row_group_rows: 1 << 20, chunk_rows: None }
    }
}
