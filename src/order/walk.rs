//! Walk from row to row, always to the cheapest neighbour among several sorted lists: the "multiple lists" heuristic of
//! Lemire, Kaser and Gutarra (2012), with the price of [`Cost`] as the distance.
use rayon::prelude::*;

use super::sorted_by;
use crate::cost::Cost;
use crate::table::Table;

const NONE: u32 = u32::MAX;

/// Order the rows with a walk over up to `lists` sorted lists.
pub fn walk(table: &Table, cost: &Cost, lists: usize) -> Vec<u32> {
    let mut links = Links::new(table.rows, &list_keys(table, cost, lists), table);
    let mut order = Vec::with_capacity(table.rows);
    let mut near = Vec::new();
    let mut now = links.first;
    loop {
        order.push(now);
        links.remove(now, &mut near);
        let price = |row: u32| cost.pair(table, now as usize, row as usize);
        let next = near.iter().map(|&row| (price(row), row)).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        match next {
            Some((_, row)) => now = row,
            None => return order,
        }
    }
}

/// The columns each list is sorted by. The first list is the table's own order; the others begin with columns spread
/// from the most to the least expensive one.
fn list_keys(table: &Table, cost: &Cost, lists: usize) -> Vec<Vec<usize>> {
    let fewest_first = table.varying();
    let mut by_price = fewest_first.clone();
    by_price.sort_by(|&a, &b| cost.price_of_change(b).total_cmp(&cost.price_of_change(a)));
    let mut keys = vec![vec![], fewest_first.clone()];
    let step = (by_price.len() as f32 / (lists.max(3) - 2) as f32).max(1.0);
    let mut at = 0.0f32;
    while (at as usize) < by_price.len() && keys.len() < lists {
        let first = by_price[at as usize];
        let rest = fewest_first.iter().copied().filter(|&c| c != first);
        keys.push(std::iter::once(first).chain(rest).collect());
        at += step;
    }
    keys
}

/// The rows still to visit, linked in every list.
struct Links {
    lists: usize,
    before: Vec<u32>,
    after: Vec<u32>,
    first: u32,
}

impl Links {
    fn new(rows: usize, keys: &[Vec<usize>], table: &Table) -> Links {
        let orders: Vec<Vec<u32>> = keys.par_iter().map(|k| sorted_by(table, k)).collect();
        let lists = orders.len();
        let (mut before, mut after) = (vec![NONE; rows * lists], vec![NONE; rows * lists]);
        for (list, order) in orders.iter().enumerate() {
            for pair in order.windows(2) {
                after[pair[0] as usize * lists + list] = pair[1];
                before[pair[1] as usize * lists + list] = pair[0];
            }
        }
        Links { lists, before, after, first: orders[1][0] }
    }

    /// Take a row out of every list; `near` receives the rows that were next to it.
    fn remove(&mut self, row: u32, near: &mut Vec<u32>) {
        near.clear();
        for list in 0..self.lists {
            let at = row as usize * self.lists + list;
            let (before, after) = (self.before[at], self.after[at]);
            if before != NONE {
                self.after[before as usize * self.lists + list] = after;
            }
            if after != NONE {
                self.before[after as usize * self.lists + list] = before;
            }
            for neighbour in [before, after] {
                if neighbour != NONE && !near.contains(&neighbour) {
                    near.push(neighbour);
                }
            }
        }
    }
}
