//! An estimate, in bits, of what a row costs when it is written below another one.
//!
//! A value that repeats the one above is almost free. A different value costs about the entropy of its column, and a
//! number close to the one above costs less than a distant one.
use crate::table::Table;

/// Differences between ranks up to this size are priced by how small they are.
const NEAR: usize = 4096;

pub struct Cost {
    change: Vec<f32>,
    near: Vec<f32>,
    /// How many real bits an estimated bit of each column turned out to be worth.
    pub scale: Vec<f32>,
}

impl Cost {
    pub fn new(table: &Table) -> Cost {
        let rows = table.rows as f32;
        let change = table.by_column.iter().zip(&table.distinct).map(|(column, &distinct)| {
            let mut counts = vec![0u32; distinct as usize];
            for &rank in column {
                counts[rank as usize] += 1;
            }
            let entropy: f32 =
                counts.iter().filter(|&&n| n > 0).map(|&n| n as f32 / rows * (rows / n as f32).log2()).sum();
            entropy.max(0.0) + 1.0
        });
        let near = (0..NEAR).map(|d| if d == 0 { 0.0 } else { 1.5 * (d as f32 + 1.0).log2() + 1.0 });
        Cost { change: change.collect(), near: near.collect(), scale: vec![1.0; table.columns] }
    }

    /// Bits of the most expensive kind of change in a column.
    pub fn price_of_change(&self, column: usize) -> f32 {
        self.change[column]
    }

    /// Bits of a change in one column, before scaling.
    fn step(&self, table: &Table, column: usize, above: u32, value: u32) -> f32 {
        if above == value {
            return 0.0;
        }
        let change = self.change[column];
        let distance = above.abs_diff(value) as usize;
        if table.ordered[column] && distance < NEAR { change.min(self.near[distance]) } else { change }
    }

    /// Bits of writing row `b` below row `a`.
    pub fn pair(&self, table: &Table, a: usize, b: usize) -> f32 {
        let (above, below) = (table.row(a), table.row(b));
        let mut bits = 0.0;
        for c in 0..above.len() {
            if above[c] != below[c] {
                bits += self.scale[c] * self.step(table, c, above[c], below[c]);
            }
        }
        bits
    }

    /// Unscaled bits of every column in this order (`None`: the order of the table).
    pub fn columns(&self, table: &Table, order: Option<&[u32]>) -> Vec<f64> {
        let one = |c: usize| {
            let ranks = &table.by_column[c];
            let at = |i: usize| ranks[order.map_or(i, |o| o[i] as usize)];
            (1..table.rows).map(|i| f64::from(self.step(table, c, at(i - 1), at(i)))).sum()
        };
        (0..table.columns).map(one).collect()
    }

    /// Fit the scale of each column to the sizes that were measured: `(estimated bits, real bytes)` per order.
    pub fn learn(&mut self, measured: &[(Vec<f64>, Vec<i64>)]) {
        let n = measured.len() as f64;
        for c in 0..self.scale.len() {
            let mean_bits = measured.iter().map(|m| m.0[c]).sum::<f64>() / n;
            let mean_size = measured.iter().map(|m| m.1[c] as f64 * 8.0).sum::<f64>() / n;
            let (mut xy, mut xx) = (0.0, 0.0);
            for (bits, sizes) in measured {
                let (x, y) = (bits[c] - mean_bits, sizes[c] as f64 * 8.0 - mean_size);
                xy += x * y;
                xx += x * x;
            }
            let told_apart = xx >= 1.0 && xx.sqrt() >= 0.001 * mean_bits;
            self.scale[c] = if told_apart { (xy / xx).clamp(0.02, 6.0) as f32 } else { 1.0 };
        }
    }
}
