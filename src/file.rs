//! Read a file, write the smaller one, and check it.
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use arrow::array::{RecordBatch, RecordBatchReader};
use arrow::compute::concat_batches;
use arrow::datatypes::SchemaRef;
use parquet::arrow::ArrowWriter;
use parquet::arrow::arrow_reader::{ParquetRecordBatchReader, ParquetRecordBatchReaderBuilder};
use parquet::file::metadata::KeyValue;

use crate::encoding::properties;
use crate::{ColumnEncoding, Error, Options, RowOrder, plan, reorder};

/// Values that are held in memory at once when `chunk_rows` is not given.
const CHUNK_VALUES: usize = 1 << 27;
const BATCH_ROWS: usize = 1 << 16;

/// What was done to a file.
#[derive(Clone, Debug)]
pub struct Report {
    /// Rows in the file.
    pub rows: usize,
    /// Size of the file that was read.
    pub bytes_before: u64,
    /// Size of the file that was written.
    pub bytes_after: u64,
    /// How each chunk was ordered. Most files are one chunk.
    pub orders: Vec<RowOrder>,
    /// Name and encoding of every top-level column.
    pub encodings: Vec<(String, ColumnEncoding)>,
    /// The original was already smaller, so the new file is a copy of it.
    pub copied: bool,
}

/// Write the rows of `input` to a smaller file at `output`.
///
/// The new file is read back and compared before it takes its final name. If it would not be smaller, `output` is a
/// copy of `input`.
pub fn shrink(input: impl AsRef<Path>, output: impl AsRef<Path>, options: &Options) -> Result<Report, Error> {
    let (input, output) = (input.as_ref(), output.as_ref());
    if options.row_group_rows == 0 || options.chunk_rows == Some(0) {
        return Err(Error::Invalid("a row group and a chunk need at least one row".into()));
    }
    if fs::canonicalize(output).is_ok_and(|o| fs::canonicalize(input).is_ok_and(|i| i == o)) {
        return Err(Error::Invalid("the output must be another file".into()));
    }
    let partial = Partial::beside(output);
    let mut report = write(input, &partial.0, options)?;
    if report.bytes_after >= report.bytes_before {
        fs::copy(input, &partial.0)?;
        report.bytes_after = report.bytes_before;
        report.copied = true;
    }
    fs::rename(&partial.0, output)?;
    Ok(report)
}

fn write(input: &Path, output: &Path, options: &Options) -> Result<Report, Error> {
    let mut source = Chunks::open(input, options.chunk_rows)?;
    let schema = source.schema();
    let mut chunk = source.next()?;
    let names: Vec<String> = schema.fields().iter().map(|f| f.name().clone()).collect();
    let mut first = Some(match &chunk {
        Some(chunk) => plan(chunk, options)?,
        None => plan(&RecordBatch::new_empty(schema.clone()), options)?,
    });
    // a file has one encoding per column, so the first chunk decides for all of them
    let encodings: Vec<ColumnEncoding> = first.as_ref().map(|p| p.encodings.clone()).unwrap_or_default();
    let settings = properties(&names, &encodings, options.level, options.row_group_rows)?;
    let settings = settings.set_key_value_metadata(source.metadata.take()).build();
    let mut writer = ArrowWriter::try_new(File::create(output)?, schema.clone(), Some(settings))?;
    let mut plans = Vec::new();
    let mut rows = 0;
    while let Some(batch) = chunk {
        let chosen = match first.take() {
            Some(ready) => ready,
            None => plan(&batch, options)?,
        };
        writer.write(&reorder(&batch, chosen.order.as_deref())?)?;
        writer.flush()?;
        rows += batch.num_rows();
        plans.push((chosen.kind, chosen.order));
        chunk = source.next()?;
    }
    writer.close()?;
    check(input, output, options, &plans)?;
    Ok(Report {
        rows,
        bytes_before: fs::metadata(input)?.len(),
        bytes_after: fs::metadata(output)?.len(),
        orders: plans.into_iter().map(|p| p.0).collect(),
        encodings: names.into_iter().zip(encodings).collect(),
        copied: false,
    })
}

/// Read both files again and compare every row.
fn check(input: &Path, output: &Path, options: &Options, plans: &[(RowOrder, Option<Vec<u32>>)]) -> Result<(), Error> {
    let mut old = Chunks::open(input, options.chunk_rows)?;
    let mut new = Chunks::open(output, Some(old.rows))?;
    if old.schema() != new.schema() {
        return Err(Error::Mismatch("the columns differ".into()));
    }
    for (number, (_, order)) in plans.iter().enumerate() {
        let (Some(before), Some(after)) = (old.next()?, new.next()?) else {
            return Err(Error::Mismatch(format!("chunk {number} is missing")));
        };
        if let Some(order) = order {
            let mut seen = vec![false; before.num_rows()];
            let once = order.iter().all(|&row| !std::mem::replace(&mut seen[row as usize], true));
            if !once || order.len() != seen.len() {
                return Err(Error::Mismatch(format!("the order of chunk {number} is not a permutation")));
            }
        }
        if reorder(&before, order.as_deref())? != after {
            return Err(Error::Mismatch(format!("chunk {number} differs")));
        }
    }
    if old.next()?.is_some() || new.next()?.is_some() {
        return Err(Error::Mismatch("the number of rows differs".into()));
    }
    Ok(())
}

/// Reads a file in chunks of a fixed number of rows.
struct Chunks {
    reader: ParquetRecordBatchReader,
    metadata: Option<Vec<KeyValue>>,
    rows: usize,
    kept: Option<RecordBatch>,
}

impl Chunks {
    fn open(path: &Path, rows: Option<usize>) -> Result<Chunks, Error> {
        let builder = ParquetRecordBatchReaderBuilder::try_new(File::open(path)?)?;
        let columns = builder.schema().fields().len().max(1);
        let entries = builder.metadata().file_metadata().key_value_metadata();
        // the writer adds its own copy of the schema
        let entries = entries.map(|e| e.iter().filter(|kv| kv.key != "ARROW:schema").cloned().collect::<Vec<_>>());
        Ok(Chunks {
            metadata: entries.filter(|e| !e.is_empty()),
            rows: rows.unwrap_or((CHUNK_VALUES / columns).max(BATCH_ROWS)),
            reader: builder.with_batch_size(BATCH_ROWS).build()?,
            kept: None,
        })
    }

    fn schema(&self) -> SchemaRef {
        self.reader.schema()
    }

    fn next(&mut self) -> Result<Option<RecordBatch>, Error> {
        let mut parts = Vec::new();
        let mut missing = self.rows;
        while missing > 0 {
            let batch = match self.kept.take() {
                Some(batch) => batch,
                None => match self.reader.next() {
                    Some(batch) => batch?,
                    None => break,
                },
            };
            let here = batch.num_rows().min(missing);
            if here < batch.num_rows() {
                self.kept = Some(batch.slice(here, batch.num_rows() - here));
            }
            parts.push(batch.slice(0, here));
            missing -= here;
        }
        if parts.is_empty() { Ok(None) } else { Ok(Some(concat_batches(&self.schema(), &parts)?)) }
    }
}

/// A file that is being written. It is removed if it never gets its final name.
struct Partial(PathBuf);

impl Partial {
    fn beside(output: &Path) -> Partial {
        let mut name = output.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".{}.partial", std::process::id()));
        Partial(output.with_file_name(name))
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
