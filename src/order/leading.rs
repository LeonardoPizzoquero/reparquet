//! Sort by a few leading columns, chosen one at a time. The remaining ties keep the order of the table, which often
//! carries information of its own.
use rayon::prelude::*;

use crate::cost::Cost;
use crate::table::Table;

/// Pairs of neighbours that are priced to compare two columns.
const SAMPLE: usize = 40_000;
/// A further column must save at least this share.
const WORTH_IT: f64 = 0.9995;

/// Measures an order for real. The number is how many of the best estimates to measure at each step.
pub type Measure<'a, E> = (usize, &'a mut dyn FnMut(&[u32]) -> Result<i64, E>);

/// Choose up to `depth` leading columns.
///
/// With `measure`, the best few by the estimate are measured and the smallest wins.
pub fn leading_columns<E>(
    table: &Table,
    cost: &Cost,
    depth: usize,
    mut measure: Option<Measure<'_, E>>,
) -> Result<Vec<u32>, E> {
    let mut search = Groups::new(table);
    let mut best: Vec<u32> = (0..table.rows as u32).collect();
    let mut price = if measure.is_some() { f64::MAX } else { estimate(table, cost, &best) };
    for _ in 0..depth {
        let mut tried: Vec<(f64, usize)> =
            search.unused().into_par_iter().map(|i| (estimate(table, cost, &search.refine(i)), i)).collect();
        tried.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut choice: Option<(f64, usize)> = None;
        match &mut measure {
            None => choice = tried.first().copied(),
            Some((short, real)) => {
                for &(_, i) in tried.iter().take(*short) {
                    let size = real(&search.refine(i))? as f64;
                    if choice.is_none_or(|c| size < c.0) {
                        choice = Some((size, i));
                    }
                }
            }
        }
        let Some((found, i)) = choice.filter(|c| c.0 < price * WORTH_IT) else { break };
        price = found;
        best = search.refine(i);
        search.take(i, &best);
    }
    Ok(best)
}

fn estimate(table: &Table, cost: &Cost, order: &[u32]) -> f64 {
    let stride = (table.rows / SAMPLE).max(1);
    let pairs = (0..table.rows.saturating_sub(1)).step_by(stride);
    pairs.map(|i| f64::from(cost.pair(table, order[i] as usize, order[i + 1] as usize))).sum()
}

/// Rows grouped by the columns chosen so far, so that adding a column is two counting sorts instead of a full sort.
struct Groups<'a> {
    table: &'a Table,
    columns: Vec<usize>,
    chosen: Vec<usize>,
    /// The rows sorted by each single column.
    alone: Vec<Vec<u32>>,
    group: Vec<u32>,
    /// How many groups there are.
    count: usize,
}

impl<'a> Groups<'a> {
    fn new(table: &'a Table) -> Self {
        let columns = table.varying();
        let rows: Vec<u32> = (0..table.rows as u32).collect();
        let sort = |&c: &usize| counting_sort(&rows, &table.by_column[c], table.distinct[c] as usize);
        let alone = columns.par_iter().map(sort).collect();
        Groups { table, columns, chosen: vec![], alone, group: vec![0; table.rows], count: 1 }
    }

    fn unused(&self) -> Vec<usize> {
        (0..self.columns.len()).filter(|i| !self.chosen.contains(i)).collect()
    }

    /// The rows sorted by the chosen columns and then by column `i`.
    fn refine(&self, i: usize) -> Vec<u32> {
        if self.count == 1 {
            return self.alone[i].clone();
        }
        counting_sort(&self.alone[i], &self.group, self.count)
    }

    /// Add column `i`, whose refined order is `order`.
    fn take(&mut self, i: usize, order: &[u32]) {
        let ranks = &self.table.by_column[self.columns[i]];
        let mut next = vec![0; order.len()];
        let mut group = 0;
        for pair in order.windows(2) {
            let (a, b) = (pair[0] as usize, pair[1] as usize);
            if self.group[a] != self.group[b] || ranks[a] != ranks[b] {
                group += 1;
            }
            next[b] = group;
        }
        self.group = next;
        self.count = group as usize + 1;
        self.chosen.push(i);
    }
}

fn counting_sort(rows: &[u32], keys: &[u32], distinct: usize) -> Vec<u32> {
    let mut place = vec![0u32; distinct + 1];
    for &key in keys {
        place[key as usize + 1] += 1;
    }
    for i in 1..place.len() {
        place[i] += place[i - 1];
    }
    let mut out = vec![0; rows.len()];
    for &row in rows {
        let slot = &mut place[keys[row as usize] as usize];
        out[*slot as usize] = row;
        *slot += 1;
    }
    out
}
