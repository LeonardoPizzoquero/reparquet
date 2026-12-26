//! How a column is written, and what that costs.
use arrow::array::RecordBatch;
use arrow::datatypes::DataType;
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, Encoding, ZstdLevel};
use parquet::file::metadata::RowGroupMetaData;
use parquet::file::properties::{WriterProperties, WriterPropertiesBuilder};
use parquet::schema::types::ColumnPath;
use rayon::prelude::*;

use crate::Error;

const DICTIONARY_LIMIT: usize = 16 << 20;

/// The encodings that are tried, all of them readable by the common Parquet readers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnEncoding {
    /// The writer's default: a dictionary, given up when it passes 1 MB.
    Dictionary,
    /// A dictionary of up to 16 MB.
    LargeDictionary,
    /// The values as they are.
    Plain,
    /// Differences between numbers, bit-packed.
    Delta,
    /// Text without the beginning it shares with the value above.
    DeltaText,
    /// All text lengths, then all texts.
    DeltaLength,
    /// The first bytes of all floats, then the second ones, and so on.
    ByteStreamSplit,
}

impl ColumnEncoding {
    /// A short name for reports.
    pub fn name(self) -> &'static str {
        match self {
            Self::Dictionary => "dictionary",
            Self::LargeDictionary => "large dictionary",
            Self::Plain => "plain",
            Self::Delta => "delta",
            Self::DeltaText => "delta text",
            Self::DeltaLength => "delta length",
            Self::ByteStreamSplit => "byte stream split",
        }
    }

    fn options(kind: &DataType) -> &'static [Self] {
        use DataType::{Binary, BinaryView, LargeBinary, LargeUtf8, Utf8, Utf8View};
        match kind {
            DataType::Null | DataType::Boolean | DataType::Dictionary(..) => &[Self::Dictionary],
            t if t.is_nested() => &[Self::Dictionary],
            Utf8 | LargeUtf8 | Utf8View | Binary | LargeBinary | BinaryView => {
                &[Self::Dictionary, Self::LargeDictionary, Self::Plain, Self::DeltaText, Self::DeltaLength]
            }
            t if t.is_floating() => &[Self::Dictionary, Self::LargeDictionary, Self::Plain, Self::ByteStreamSplit],
            t if t.is_integer() || t.is_temporal() => {
                &[Self::Dictionary, Self::LargeDictionary, Self::Plain, Self::Delta]
            }
            _ => &[Self::Dictionary, Self::LargeDictionary, Self::Plain],
        }
    }

    fn set(self, properties: WriterPropertiesBuilder, column: &str) -> WriterPropertiesBuilder {
        let path = ColumnPath::new(vec![column.to_string()]);
        let encoding = match self {
            Self::Dictionary => return properties,
            Self::LargeDictionary => {
                return properties.set_column_dictionary_page_size_limit(path, DICTIONARY_LIMIT);
            }
            Self::Plain => Encoding::PLAIN,
            Self::Delta => Encoding::DELTA_BINARY_PACKED,
            Self::DeltaText => Encoding::DELTA_BYTE_ARRAY,
            Self::DeltaLength => Encoding::DELTA_LENGTH_BYTE_ARRAY,
            Self::ByteStreamSplit => Encoding::BYTE_STREAM_SPLIT,
        };
        properties.set_column_dictionary_enabled(path.clone(), false).set_column_encoding(path, encoding)
    }
}

/// Writer settings for a file with these encodings, one per top-level column.
pub fn properties(
    names: &[String],
    encodings: &[ColumnEncoding],
    level: u32,
    group_rows: usize,
) -> Result<WriterPropertiesBuilder, Error> {
    let compression = Compression::ZSTD(ZstdLevel::try_new(i32::try_from(level).unwrap_or(i32::MAX))?);
    let base = WriterProperties::builder().set_compression(compression).set_max_row_group_row_count(Some(group_rows));
    Ok(names.iter().zip(encodings).fold(base, |p, (name, encoding)| encoding.set(p, name)))
}

/// The best encoding of every column, with its size in bytes.
pub fn best_encodings(
    batch: &RecordBatch,
    level: u32,
    group_rows: usize,
) -> Result<(Vec<ColumnEncoding>, Vec<i64>), Error> {
    let schema = batch.schema();
    let repeated =
        |c: usize| (0..schema.fields().len()).any(|o| o != c && schema.field(o).name() == schema.field(c).name());
    let mut jobs = Vec::new();
    for (c, field) in schema.fields().iter().enumerate() {
        // settings are kept by name, so columns that share a name must share the default
        let options =
            if repeated(c) { &[ColumnEncoding::Dictionary] } else { ColumnEncoding::options(field.data_type()) };
        jobs.extend(options.iter().map(|&encoding| (c, encoding)));
    }
    let size = |&(c, encoding): &(usize, ColumnEncoding)| column_size(batch, c, encoding, level, group_rows);
    let sizes = jobs.par_iter().map(size).collect::<Result<Vec<_>, _>>()?;
    let mut best = vec![(ColumnEncoding::Dictionary, i64::MAX); batch.num_columns()];
    for (&(c, encoding), &bytes) in jobs.iter().zip(&sizes) {
        if bytes < best[c].1 {
            best[c] = (encoding, bytes);
        }
    }
    Ok(best.into_iter().unzip())
}

fn column_size(
    batch: &RecordBatch,
    column: usize,
    encoding: ColumnEncoding,
    level: u32,
    group_rows: usize,
) -> Result<i64, Error> {
    let one = batch.project(&[column])?;
    let name = one.schema().field(0).name().clone();
    let properties = properties(&[name], &[encoding], level, group_rows)?.build();
    let mut writer = ArrowWriter::try_new(std::io::sink(), one.schema(), Some(properties))?;
    writer.write(&one)?;
    Ok(writer.close()?.row_groups().iter().map(RowGroupMetaData::compressed_size).sum())
}
