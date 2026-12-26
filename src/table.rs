//! A table reduced to what the search needs: for every column, the rank of each value.
use arrow::array::{Array, ArrayRef, RecordBatch};
use arrow::datatypes::DataType;
use arrow_row::{RowConverter, SortField};
use rayon::prelude::*;

use crate::Error;

/// The ranks of all values. Equal values share a rank, and ranks follow the order of the values.
pub struct Table {
    pub rows: usize,
    pub columns: usize,
    /// Ranks column by column.
    pub by_column: Vec<Vec<u32>>,
    /// The same ranks row by row, so that two rows can be compared quickly.
    by_row: Vec<u32>,
    /// Number of distinct values of each column.
    pub distinct: Vec<u32>,
    /// Whether close ranks mean close values (numbers, dates).
    pub ordered: Vec<bool>,
}

impl Table {
    pub fn new(batch: &RecordBatch) -> Result<Table, Error> {
        let by_column = batch.columns().par_iter().map(ranks).collect::<Result<Vec<_>, _>>()?;
        let ordered = batch.columns().iter().map(|c| c.data_type().is_numeric() || c.data_type().is_temporal());
        Ok(Table::from_ranks(by_column, ordered.collect()))
    }

    pub fn from_ranks(by_column: Vec<Vec<u32>>, ordered: Vec<bool>) -> Table {
        let rows = by_column.first().map_or(0, Vec::len);
        let columns = by_column.len();
        let distinct = by_column.iter().map(|c| c.iter().max().map_or(0, |x| x + 1)).collect();
        let mut by_row = vec![0; rows * columns];
        for (c, ranks) in by_column.iter().enumerate() {
            for (r, &rank) in ranks.iter().enumerate() {
                by_row[r * columns + c] = rank;
            }
        }
        Table { rows, columns, by_column, by_row, distinct, ordered }
    }

    pub fn row(&self, r: usize) -> &[u32] {
        &self.by_row[r * self.columns..(r + 1) * self.columns]
    }

    /// Columns with more than one value, the ones with the fewest values first.
    pub fn varying(&self) -> Vec<usize> {
        let mut columns: Vec<usize> = (0..self.columns).filter(|&c| self.distinct[c] > 1).collect();
        columns.sort_by_key(|&c| self.distinct[c]);
        columns
    }
}

fn ranks(column: &ArrayRef) -> Result<Vec<u32>, Error> {
    if matches!(column.data_type(), DataType::Null) {
        return Ok(vec![0; column.len()]);
    }
    let converter = RowConverter::new(vec![SortField::new(column.data_type().clone())])?;
    let keys = converter.convert_columns(std::slice::from_ref(column))?;
    let mut order: Vec<u32> = (0..column.len() as u32).collect();
    order.par_sort_unstable_by(|&a, &b| keys.row(a as usize).cmp(&keys.row(b as usize)));
    let mut out = vec![0; column.len()];
    let mut rank = 0;
    for i in 0..order.len() {
        if i > 0 && keys.row(order[i] as usize) != keys.row(order[i - 1] as usize) {
            rank += 1;
        }
        out[order[i] as usize] = rank;
    }
    Ok(out)
}
