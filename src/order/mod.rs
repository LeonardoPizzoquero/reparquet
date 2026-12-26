//! Ways to order the rows of a table. An order lists, for each new row, the old one that goes there.
mod leading;
mod walk;

pub use leading::leading_columns;
pub use walk::walk;

use crate::table::Table;

/// Rows sorted by these columns, ties in the order of the table.
pub fn sorted_by(table: &Table, columns: &[usize]) -> Vec<u32> {
    let mut order: Vec<u32> = (0..table.rows as u32).collect();
    order.sort_by(|&a, &b| {
        let keys = columns.iter().map(|&c| &table.by_column[c]);
        keys.map(|k| k[a as usize].cmp(&k[b as usize])).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal)
    });
    order
}

/// The usual recipe: sort by every column, the ones with the fewest values first.
pub fn fewest_values_first(table: &Table) -> Vec<u32> {
    sorted_by(table, &table.varying())
}
