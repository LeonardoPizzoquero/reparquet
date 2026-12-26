//! Whole files: the rows must survive, whatever the columns are.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{
    ArrayRef, BooleanArray, Date32Array, DictionaryArray, Float64Array, Int64Array, ListArray, NullArray, RecordBatch,
    RecordBatchReader, StringArray, StructArray, TimestampMicrosecondArray, types::Int32Type,
};
use arrow::compute::concat_batches;
use arrow::datatypes::{DataType, Field, Fields};
use arrow_row::{RowConverter, SortField};
use parquet::arrow::ArrowWriter;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::file::metadata::KeyValue;
use parquet::file::properties::WriterProperties;
use reparquet::{Options, RowOrder, shrink};

/// A folder of its own for each test, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("reparquet-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write(path: &Path, batch: &RecordBatch) {
    let note = KeyValue::new("made-by".to_string(), "a test".to_string());
    let settings = WriterProperties::builder().set_key_value_metadata(Some(vec![note])).build();
    let mut writer =
        ArrowWriter::try_new(std::fs::File::create(path).unwrap(), batch.schema(), Some(settings)).unwrap();
    writer.write(batch).unwrap();
    writer.close().unwrap();
}

fn read(path: &Path) -> RecordBatch {
    let file = std::fs::File::open(path).unwrap();
    let reader = ParquetRecordBatchReaderBuilder::try_new(file).unwrap().build().unwrap();
    let schema = reader.schema();
    concat_batches(&schema, &reader.collect::<Result<Vec<_>, _>>().unwrap()).unwrap()
}

/// All rows in a form that can be compared, sorted.
fn rows(batch: &RecordBatch) -> Vec<Vec<u8>> {
    let fields = batch.schema().fields().iter().map(|f| SortField::new(f.data_type().clone())).collect();
    let keys = RowConverter::new(fields).unwrap().convert_columns(batch.columns()).unwrap();
    let mut rows: Vec<Vec<u8>> = keys.iter().map(|r| r.data().to_vec()).collect();
    rows.sort();
    rows
}

/// Numbers that look random and are the same on every run.
fn numbers(seed: u64, count: usize, below: u64) -> Vec<u64> {
    let mut state = seed;
    let mut next = || {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) % below
    };
    (0..count).map(|_| next()).collect()
}

/// Shops, their cities and sales in a shuffled order: sorting by shop pays off.
fn shops(count: usize) -> RecordBatch {
    let shop = numbers(1, count, 40);
    let price = numbers(2, count, 5000);
    let city: Vec<String> = shop.iter().map(|s| format!("a rather long city name {}", s / 3)).collect();
    let columns: Vec<(&str, ArrayRef)> = vec![
        ("shop", Arc::new(Int64Array::from_iter_values(shop.iter().map(|&s| s as i64 * 7919)))),
        ("city", Arc::new(StringArray::from(city))),
        ("price", Arc::new(Float64Array::from_iter_values(price.iter().map(|&p| p as f64 / 100.0)))),
    ];
    RecordBatch::try_from_iter(columns).unwrap()
}

#[test]
fn a_shuffled_table_gets_smaller_and_keeps_its_rows() {
    let folder = Folder::new("shops");
    let (old, new) = (folder.file("old.parquet"), folder.file("new.parquet"));
    let batch = shops(20_000);
    write(&old, &batch);
    let report = shrink(&old, &new, &Options::default()).unwrap();
    let level_only = shrink(&old, folder.file("kept.parquet"), &Options { keep_order: true, ..Options::default() });
    assert!(report.bytes_after < level_only.unwrap().bytes_after);
    assert_ne!(report.orders, [RowOrder::Original]);
    assert_eq!(report.bytes_after, std::fs::metadata(&new).unwrap().len());
    let after = read(&new);
    assert_eq!(after.schema(), read(&old).schema());
    assert_eq!(rows(&after), rows(&batch));
}

#[test]
fn keep_order_keeps_the_order() {
    let folder = Folder::new("order");
    let (old, new) = (folder.file("old.parquet"), folder.file("new.parquet"));
    write(&old, &shops(5_000));
    let report = shrink(&old, &new, &Options { keep_order: true, ..Options::default() }).unwrap();
    assert_eq!(report.orders, [RowOrder::Original]);
    assert_eq!(read(&new), read(&old));
}

#[test]
fn every_kind_of_column_survives() {
    let folder = Folder::new("kinds");
    let (old, new) = (folder.file("old.parquet"), folder.file("new.parquet"));
    let n = 3_000usize;
    let pick = numbers(3, n, 9);
    let some = |i: usize| (!pick[i].is_multiple_of(4)).then_some(pick[i] as i64);
    let floats = (0..n).map(|i| match pick[i] {
        0 => Some(f64::NAN),
        1 => Some(-0.0),
        2 => None,
        3 => Some(f64::INFINITY),
        p => Some(p as f64 / 3.0),
    });
    let words: Vec<Option<String>> = (0..n).map(|i| some(i).map(|p| format!("naïve ✓ {p}"))).collect();
    let tags: DictionaryArray<Int32Type> = pick.iter().map(|p| if *p > 4 { "high" } else { "low" }).collect();
    let lists = ListArray::from_iter_primitive::<arrow::datatypes::Int64Type, _, _>(
        (0..n).map(|i| some(i).map(|p| (0..p % 3).map(Some).collect::<Vec<_>>())),
    );
    let inner: Fields = vec![Field::new("x", DataType::Int64, true), Field::new("y", DataType::Utf8, true)].into();
    let point = StructArray::new(
        inner,
        vec![
            Arc::new((0..n).map(some).collect::<Int64Array>()) as ArrayRef,
            Arc::new(StringArray::from(words.clone())) as ArrayRef,
        ],
        None,
    );
    let columns: Vec<(&str, ArrayRef)> = vec![
        ("whole", Arc::new((0..n).map(some).collect::<Int64Array>())),
        ("float", Arc::new(floats.collect::<Float64Array>())),
        ("text", Arc::new(StringArray::from(words))),
        ("flag", Arc::new((0..n).map(|i| some(i).map(|p| p > 4)).collect::<BooleanArray>())),
        ("day", Arc::new((0..n).map(|i| some(i).map(|p| p as i32 * 30)).collect::<Date32Array>())),
        ("time", Arc::new((0..n).map(some).collect::<TimestampMicrosecondArray>())),
        ("nothing", Arc::new(NullArray::new(n))),
        ("a.name with \"dots\"", Arc::new(tags)),
        ("list", Arc::new(lists)),
        ("point", Arc::new(point)),
    ];
    write(&old, &RecordBatch::try_from_iter_with_nullable(columns.into_iter().map(|(n, c)| (n, c, true))).unwrap());
    let report = shrink(&old, &new, &Options::default()).unwrap();
    assert_eq!(report.rows, n);
    let (before, after) = (read(&old), read(&new));
    assert_eq!(before.schema(), after.schema());
    assert_eq!(rows(&before), rows(&after));
}

#[test]
fn a_table_larger_than_a_chunk_is_ordered_piece_by_piece() {
    let folder = Folder::new("chunks");
    let (old, new) = (folder.file("old.parquet"), folder.file("new.parquet"));
    let batch = shops(10_000);
    write(&old, &batch);
    let options = Options { chunk_rows: Some(3_000), row_group_rows: 1_000, ..Options::default() };
    let report = shrink(&old, &new, &options).unwrap();
    assert_eq!(report.orders.len(), 4);
    let after = read(&new);
    assert_eq!(rows(&after), rows(&batch));
    assert_eq!(rows(&after.slice(0, 3_000)), rows(&batch.slice(0, 3_000)), "a row left its chunk");
    let file = std::fs::File::open(&new).unwrap();
    let groups = ParquetRecordBatchReaderBuilder::try_new(file).unwrap().metadata().num_row_groups();
    assert_eq!(groups, if report.copied { 1 } else { 10 });
}

#[test]
fn small_and_empty_tables_work() {
    let folder = Folder::new("small");
    for count in [0, 1, 2] {
        let (old, new) = (folder.file(&format!("{count}.parquet")), folder.file(&format!("{count}-new.parquet")));
        write(&old, &shops(count));
        let report = shrink(&old, &new, &Options::default()).unwrap();
        assert!(report.bytes_after <= report.bytes_before);
        assert_eq!(rows(&read(&new)), rows(&read(&old)));
    }
}

#[test]
fn a_file_that_cannot_shrink_is_copied() {
    let folder = Folder::new("copy");
    let (old, once, twice) = (folder.file("0.parquet"), folder.file("1.parquet"), folder.file("2.parquet"));
    write(&old, &shops(4_000));
    shrink(&old, &once, &Options { level: 19, ..Options::default() }).unwrap();
    let report = shrink(&once, &twice, &Options { level: 1, keep_order: true, ..Options::default() }).unwrap();
    assert!(report.copied);
    assert_eq!(std::fs::read(&once).unwrap(), std::fs::read(&twice).unwrap());
}

#[test]
fn the_same_file_gives_the_same_result() {
    let folder = Folder::new("same");
    let old = folder.file("old.parquet");
    write(&old, &shops(6_000));
    let run = |name: &str| {
        shrink(&old, folder.file(name), &Options::default()).unwrap();
        std::fs::read(folder.file(name)).unwrap()
    };
    assert_eq!(run("a.parquet"), run("b.parquet"));
}

#[test]
fn notes_in_the_file_are_kept() {
    let folder = Folder::new("notes");
    let (old, new) = (folder.file("old.parquet"), folder.file("new.parquet"));
    write(&old, &shops(4_000));
    assert!(!shrink(&old, &new, &Options::default()).unwrap().copied);
    let reader = ParquetRecordBatchReaderBuilder::try_new(std::fs::File::open(&new).unwrap()).unwrap();
    let notes = reader.metadata().file_metadata().key_value_metadata().unwrap();
    assert!(notes.iter().any(|kv| kv.key == "made-by" && kv.value.as_deref() == Some("a test")));
}

#[test]
fn a_failure_leaves_nothing_behind() {
    let folder = Folder::new("failure");
    let old = folder.file("old.parquet");
    std::fs::write(&old, b"this is not a Parquet file").unwrap();
    assert!(shrink(&old, folder.file("new.parquet"), &Options::default()).is_err());
    assert!(shrink(&old, &old, &Options::default()).is_err());
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 1);
}
