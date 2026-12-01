//! The flow's cell orders (spec F9.13): functions of the netlist's structure and names, so that a
//! fit does not depend on the order in which the synthesis tool happened to list (or number) the
//! cells.
//!
//! The fitter places in cell order (outputs fill the blocks in that order, buried cells follow
//! it), and a block's limit is its 40 distinct UIM inputs. So cells that read the same signals
//! should come together: [`structural_order`] is a chain in which each next cell adds the fewest
//! signals not already read by the last [`WINDOW`] cells (a block's macrocells), the most shared
//! ones on a tie, then the fewest inputs; the natural order of the names (`q2` before `q10`)
//! decides only between cells that tie on all of these. [`natural_order`] is the flow's second
//! order; the search also tries the chain reversed and keeps the best fit.

use crate::netlist::Design;
use std::collections::{BTreeMap, VecDeque};

/// The cells the chain compares a candidate with: a block's macrocells.
pub const WINDOW: usize = 16;

/// Reorder `d.cells` into the structural chain order (see the module documentation). The result
/// depends only on the cells' functions and names, not on their order in `d.cells`.
pub fn structural_order(d: &mut Design) {
    let n = d.cells.len();
    if n < 2 {
        return;
    }
    // signal ids in the signals' own order (names), not in the order they are first met
    let mut ids: BTreeMap<&crate::logic::Signal, u32> = BTreeMap::new();
    for c in &d.cells {
        for s in c.input_refs() {
            ids.insert(s, 0);
        }
    }
    for (k, v) in ids.values_mut().enumerate() {
        *v = k as u32;
    }
    let ins: Vec<Vec<u32>> = d.cells.iter().map(|c| c.input_refs().into_iter().map(|s| ids[s]).collect()).collect();
    let keys: Vec<Vec<(bool, String, u64)>> = d.cells.iter().map(|c| natural_key(&c.name)).collect();
    let mut count = vec![0u32; ids.len()];
    let mut window: VecDeque<usize> = VecDeque::new();
    let mut left: Vec<usize> = (0..n).collect();
    let mut order: Vec<usize> = Vec::with_capacity(n);
    while !left.is_empty() {
        let (pos, _) = left
            .iter()
            .enumerate()
            .map(|(pos, &i)| {
                let new = ins[i].iter().filter(|&&x| count[x as usize] == 0).count();
                let shared = ins[i].len() - new;
                (pos, (new, std::cmp::Reverse(shared), ins[i].len(), &keys[i]))
            })
            .min_by(|a, b| a.1.cmp(&b.1))
            .expect("a cell left");
        let i = left.swap_remove(pos);
        order.push(i);
        for &x in &ins[i] {
            count[x as usize] += 1;
        }
        window.push_back(i);
        if window.len() > WINDOW {
            let j = window.pop_front().expect("window");
            for &x in &ins[j] {
                count[x as usize] -= 1;
            }
        }
    }
    let mut cells: Vec<Option<crate::netlist::Cell>> = std::mem::take(&mut d.cells).into_iter().map(Some).collect();
    d.cells = order.into_iter().map(|i| cells[i].take().expect("each cell once")).collect();
}

/// The cells in the natural order of their names (`q2` before `q10`): the flow's second cell
/// order (spec F9.13).
pub fn natural_order(d: &mut Design) {
    d.cells.sort_by_cached_key(|c| natural_key(&c.name));
}

/// A sort key that compares digit runs as numbers: `q2` < `q10`, `a[3]` < `a[12]`.
pub fn natural_key(s: &str) -> Vec<(bool, String, u64)> {
    let mut out = vec![];
    let mut rest = s;
    while !rest.is_empty() {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            let (d, r) = rest.split_at(digits);
            out.push((true, String::new(), d.parse().unwrap_or(u64::MAX)));
            rest = r;
        } else {
            let k = rest.char_indices().find(|(_, c)| c.is_ascii_digit()).map_or(rest.len(), |(k, _)| k);
            let (t, r) = rest.split_at(k);
            out.push((false, t.to_string(), 0));
            rest = r;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut v = vec!["q10", "q2", "a", "q1", "b3x", "b12"];
        v.sort_by_key(|s| natural_key(s));
        assert_eq!(v, ["a", "b3x", "b12", "q1", "q2", "q10"]);
    }
}
