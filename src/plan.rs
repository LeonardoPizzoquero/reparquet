//! Choose the row order and the encodings of one table.
use arrow::array::{RecordBatch, UInt32Array};
use arrow::compute::take_record_batch;

use crate::cost::Cost;
use crate::encoding::{ColumnEncoding, best_encodings};
use crate::order::{fewest_values_first, leading_columns, walk};
use crate::table::Table;
use crate::{Error, Options};

/// Candidates are compared at this compression level, which is fast and ranks them almost like the final one.
const QUICK: u32 = 3;
/// The best few of them are measured again at the final level.
const FINALISTS: usize = 3;
const DEPTH: usize = 4;
const SHORTLIST: usize = 6;
const LISTS: usize = 24;

/// How the rows of a table were ordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowOrder {
    /// As they came.
    Original,
    /// Sorted by every column, the ones with the fewest values first.
    FewestValuesFirst,
    /// Sorted by a few columns that the search chose.
    LeadingColumns,
    /// Row by row, always to the most similar one nearby.
    Walk,
}

impl RowOrder {
    /// A short name for reports.
    pub fn name(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::FewestValuesFirst => "fewest values first",
            Self::LeadingColumns => "leading columns",
            Self::Walk => "walk",
        }
    }
}

/// What was decided for one table.
#[derive(Clone, Debug)]
pub struct Plan {
    /// How the rows were ordered.
    pub kind: RowOrder,
    /// For each new row, the old one that goes there. `None`: the rows stay where they are.
    pub order: Option<Vec<u32>>,
    /// The encoding of each top-level column.
    pub encodings: Vec<ColumnEncoding>,
    /// Bytes of all columns under this plan.
    pub bytes: i64,
}

/// The rows of `batch` in this order.
pub fn reorder(batch: &RecordBatch, order: Option<&[u32]>) -> Result<RecordBatch, Error> {
    match order {
        None => Ok(batch.clone()),
        Some(order) => Ok(take_record_batch(batch, &UInt32Array::from(order.to_vec()))?),
    }
}

/// Find the plan that makes this table the smallest.
pub fn plan(batch: &RecordBatch, options: &Options) -> Result<Plan, Error> {
    let mut trial = Trial { batch, options, found: vec![], measured: vec![] };
    let table = if options.keep_order || batch.num_rows() < 2 || batch.num_columns() == 0 {
        None
    } else {
        Some(Table::new(batch)?)
    };
    let Some(table) = table.filter(|t| !t.varying().is_empty()) else {
        trial.measure(RowOrder::Original, None)?;
        return trial.finish();
    };
    let mut cost = Cost::new(&table);
    trial.add(&table, &cost, RowOrder::Original, None)?;
    trial.add(&table, &cost, RowOrder::FewestValuesFirst, Some(fewest_values_first(&table)))?;
    for round in 0..2 {
        if round > 0 {
            cost.learn(&trial.measured);
        }
        let (leading, walked) =
            rayon::join(|| leading_columns::<Error>(&table, &cost, DEPTH, None), || walk(&table, &cost, LISTS));
        trial.add(&table, &cost, RowOrder::LeadingColumns, Some(leading?))?;
        trial.add(&table, &cost, RowOrder::Walk, Some(walked))?;
    }
    let mut real = |order: &[u32]| quick_size(batch, order, options);
    let leading = leading_columns(&table, &cost, DEPTH, Some((SHORTLIST, &mut real)))?;
    trial.add(&table, &cost, RowOrder::LeadingColumns, Some(leading))?;
    trial.finish()
}

fn quick_size(batch: &RecordBatch, order: &[u32], options: &Options) -> Result<i64, Error> {
    let sizes = best_encodings(&reorder(batch, Some(order))?, QUICK, options.row_group_rows)?.1;
    Ok(sizes.iter().sum())
}

struct Trial<'a> {
    batch: &'a RecordBatch,
    options: &'a Options,
    /// The best orders so far, smallest first.
    found: Vec<(i64, RowOrder, Option<Vec<u32>>)>,
    /// Estimated bits and real bytes of every column, for each order that was tried.
    measured: Vec<(Vec<f64>, Vec<i64>)>,
}

impl Trial<'_> {
    fn add(&mut self, table: &Table, cost: &Cost, kind: RowOrder, order: Option<Vec<u32>>) -> Result<(), Error> {
        let bits = cost.columns(table, order.as_deref());
        let sizes = self.measure(kind, order)?;
        self.measured.push((bits, sizes));
        Ok(())
    }

    fn measure(&mut self, kind: RowOrder, order: Option<Vec<u32>>) -> Result<Vec<i64>, Error> {
        let rows = reorder(self.batch, order.as_deref())?;
        let sizes = best_encodings(&rows, QUICK, self.options.row_group_rows)?.1;
        self.found.push((sizes.iter().sum(), kind, order));
        self.found.sort_by_key(|f| f.0);
        self.found.dedup_by_key(|f| f.0);
        self.found.truncate(FINALISTS);
        Ok(sizes)
    }

    fn finish(self) -> Result<Plan, Error> {
        let mut best: Option<Plan> = None;
        for (_, kind, order) in self.found {
            let rows = reorder(self.batch, order.as_deref())?;
            let (encodings, sizes) = best_encodings(&rows, self.options.level, self.options.row_group_rows)?;
            let bytes = sizes.iter().sum();
            if best.as_ref().is_none_or(|b| bytes < b.bytes) {
                best = Some(Plan { kind, order, encodings, bytes });
            }
        }
        Ok(best.expect("at least one order is always measured"))
    }
}
