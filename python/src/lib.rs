//! Python bindings: thin wrappers, the rest is in `python/reparquet/__init__.py`.

use pyo3::prelude::*;

#[pymodule]
mod _reparquet {
    use std::path::PathBuf;

    use pyo3::exceptions::{PyOSError, PyRuntimeError, PyValueError};
    use pyo3::prelude::*;
    use reparquet::{Error, Options};

    #[pymodule_export]
    #[allow(non_upper_case_globals)]
    const __version__: &str = env!("CARGO_PKG_VERSION");

    /// Rows, bytes before and after, whether the file was copied, the row orders and the encodings by column.
    type Summary = (usize, u64, u64, bool, Vec<&'static str>, Vec<(String, &'static str)>);

    #[pyfunction]
    #[pyo3(signature = (source, target, level, keep_order, row_group_rows, chunk_rows))]
    fn shrink(
        py: Python<'_>,
        source: PathBuf,
        target: PathBuf,
        level: u32,
        keep_order: bool,
        row_group_rows: usize,
        chunk_rows: Option<usize>,
    ) -> PyResult<Summary> {
        let options = Options { level, keep_order, row_group_rows, chunk_rows };
        let report = py.detach(|| reparquet::shrink(source, target, &options)).map_err(|error| {
            let message = error.to_string();
            match error {
                Error::Io(_) => PyOSError::new_err(message),
                Error::Mismatch(_) => PyRuntimeError::new_err(message),
                _ => PyValueError::new_err(message),
            }
        })?;
        Ok((
            report.rows,
            report.bytes_before,
            report.bytes_after,
            report.copied,
            report.orders.iter().map(|order| order.name()).collect(),
            report.encodings.into_iter().map(|(name, encoding)| (name, encoding.name())).collect(),
        ))
    }

    /// Runs the command and returns its exit code.
    #[pyfunction]
    fn run_cli(py: Python<'_>, arguments: Vec<String>) -> u8 {
        py.detach(|| reparquet::cli::run(arguments, &mut std::io::stdout(), &mut std::io::stderr()))
    }
}
