//! Netlist optimisations between the Yosys front end and the fitter (spec §F7.4).

use crate::logic::{Signal, Sop};
use crate::netlist::{Cell, Design, Storage};

/// Most distinct inputs a cell may get from inlining or analysis rewriting. A macrocell's PTs see
/// only its block's 40 UIM inputs (`crate::fit::UIM_INPUTS_PER_BLOCK`); staying well below
/// leaves room for the other cells of the block, and keeps carry chains as buried nodes.
pub const MAX_SUPPORT: usize = 32;

/// Products the fitter has to place for a data cover: it picks the cheaper polarity itself.
fn cost(s: &Sop) -> usize {
    let n = s.0.len();
    if n <= 1 {
        n
    } else if n > 4 && s.support() > 12 {
        // complementing a wide cover is exponential (a 16:1 mux): assume the given polarity
        n
    } else {
        n.min(s.complement().0.len())
    }
}

/// Product terms available for a cell's data: `max_products` (the cell's macrocell and its
/// cascade helpers, at most [`crate::capacity::MAX_CHAIN_PTS`]) minus the PTs its special functions may take (a clock that is a single literal usually goes
/// to a GCLK, so it is not counted).
pub fn data_limit(c: &Cell, max_products: usize) -> usize {
    let mut used = [&c.ce, &c.ar, &c.ap, &c.oe].iter().filter(|x| x.as_ref().map_or(false, |f| !f.is_one())).count();
    if c.clk.as_ref().map_or(false, |f| f.single_literal().is_none()) {
        used += 1;
    }
    max_products.saturating_sub(used).max(2)
}

/// Split data covers that exceed [`data_limit`] into buried OR nodes (`<cell>_s<k>`, at most
/// `limit` products each) so that every cell fits its macrocell and cascade helpers.
/// Returns the number of nodes created.
/// Intermediate cubes [`split_large`] spends on finding out whether the complement is cheaper.
const SPLIT_COMPLEMENT_CUBES: usize = 1 << 14;

pub fn split_large(d: &mut Design, max_products: usize) -> usize {
    let mut created = 0;
    let mut i = 0;
    while i < d.cells.len() {
        // (a node the front end built flat on purpose, a carry of spec F9.15, keeps its sum
        // as long as a cascade chain holds it)
        let limit =
            if d.kept_wide.contains(&d.cells[i].name) { crate::capacity::MAX_CHAIN_PTS } else { data_limit(&d.cells[i], max_products) };
        let c = &d.cells[i];
        if cost(&c.data) > limit {
            // work in the cheaper polarity (a complement too large to compute is not cheaper)
            let (mut data, flip) = match c.data.complement_if_smaller(c.data.0.len(), SPLIT_COMPLEMENT_CUBES) {
                Some(comp) => (comp, true),
                _ => (c.data.minimize(), false),
            };
            let base = c.name.clone();
            let mut nodes = vec![];
            let node_limit = data_limit(&Cell { ce: None, ar: None, ap: None, oe: None, clk: None, ..c.clone() }, max_products);
            while data.0.len() > limit {
                let take = node_limit.min(data.0.len() - limit + 1);
                let at = data.0.len() - take;
                let chunk: Vec<_> = data.0.split_off(at);
                let n = (0..)
                    .map(|k| format!("{base}_s{k}"))
                    .find(|n| d.cell_index(n).is_none() && !nodes.iter().any(|x: &Cell| &x.name == n))
                    .unwrap();
                let mut node = Cell {
                    name: n.clone(),
                    is_output: false,
                    pin: None,
                    node: Some(0),
                    storage: Storage::Comb,
                    data: Sop(chunk),
                    active_low: false,
                    clk: None,
                    ce: None,
                    ar: None,
                    ap: None,
                    oe: None,
                };
                node.data = node.data.minimize();
                data.0.push(vec![(Signal::Fb(n, false), true)]);
                nodes.push(node);
            }
            let c = &mut d.cells[i];
            c.data = data;
            if flip {
                c.active_low = !c.active_low;
            }
            created += nodes.len();
            d.cells.extend(nodes);
        }
        i += 1;
    }
    created
}

/// Logic levels (spec F4.2c): a combinatorial cell's depth is one more than the deepest
/// combinatorial cell it reads (registers and pins are at 0; a cell on a combinatorial loop
/// counts as 0). `data_only`: the data function's inputs only.
fn comb_depths(d: &Design) -> Vec<usize> {
    fn depth(d: &Design, i: usize, memo: &mut Vec<Option<usize>>, busy: &mut Vec<bool>) -> usize {
        if let Some(x) = memo[i] {
            return x;
        }
        if d.cells[i].storage != Storage::Comb || busy[i] {
            return 0;
        }
        busy[i] = true;
        let mut m = 0;
        for s in d.cells[i].data.signal_refs() {
            if let Signal::Fb(n, false) = s {
                if let Some(j) = d.cell_index(n) {
                    m = m.max(depth(d, j, memo, busy));
                }
            }
        }
        busy[i] = false;
        memo[i] = Some(m + 1);
        m + 1
    }
    let mut memo = vec![None; d.cells.len()];
    let mut busy = vec![false; d.cells.len()];
    (0..d.cells.len()).map(|i| depth(d, i, &mut memo, &mut busy)).collect()
}

/// The levels of logic in front of each cell's data (for a combinatorial cell its own depth),
/// and the deepest of all registers and outputs.
fn levels(d: &Design) -> (Vec<usize>, Vec<usize>, usize) {
    let depth = comb_depths(d);
    let fanin = |f: &Sop| -> usize {
        f.signal_refs()
            .into_iter()
            .filter_map(|s| match s {
                Signal::Fb(n, false) => d.cell_index(n).map(|j| depth[j]),
                _ => None,
            })
            .max()
            .unwrap_or(0)
    };
    let level: Vec<usize> = d
        .cells
        .iter()
        .enumerate()
        .map(|(i, c)| if c.storage == Storage::Comb { depth[i] } else { 1 + fanin(&c.data).max(c.ce.as_ref().map_or(0, &fanin)) })
        .collect();
    let worst =
        d.cells.iter().enumerate().filter(|(_, c)| c.storage != Storage::Comb || c.is_output).map(|(i, _)| level[i]).max().unwrap_or(0);
    (depth, level, worst)
}

/// Flatten the longest paths (spec F4.2c): while some register or output has the most levels
/// of logic in front of it (at least two), every such cell takes its deepest combinatorial
/// inputs into its own sum, if each then fits `max_products` ([`data_limit`]) and
/// [`MAX_SUPPORT`] signals. A round in which one of them does not fit is undone and ends the
/// pass: the longest path would stay as long. At most `rounds` rounds (levels removed). The
/// nodes stay for their other readers; unread ones are removed. Returns the rounds done.
pub fn flatten_critical(d: &mut Design, max_products: usize, rounds: usize) -> usize {
    let mut done = 0;
    while done < rounds {
        let (depth, level, worst) = levels(d);
        if worst < 2 {
            break;
        }
        let mut next = d.clone();
        let mut ok = true;
        'cells: for i in 0..d.cells.len() {
            let c = &d.cells[i];
            if (c.storage == Storage::Comb && !c.is_output) || level[i] < worst {
                continue;
            }
            // a clock enable on the longest path cannot be flattened (it is one product)
            let deep = |f: &Sop| -> Vec<usize> {
                f.signal_refs()
                    .into_iter()
                    .filter_map(|s| match s {
                        Signal::Fb(n, false) => d.cell_index(n).filter(|&j| depth[j] + 1 == worst && d.cells[j].storage == Storage::Comb),
                        _ => None,
                    })
                    .collect()
            };
            if c.ce.as_ref().is_some_and(|f| !deep(f).is_empty()) {
                ok = false;
                break;
            }
            let limit = data_limit(c, max_products);
            let mut data = c.data.clone();
            for j in deep(&c.data) {
                let n = &d.cells[j];
                if n.oe.is_some() || n.is_output {
                    ok = false;
                    break 'cells;
                }
                let sig = Signal::Fb(n.name.clone(), false);
                let negative = data.0.iter().any(|p| p.iter().any(|(s, pos)| *s == sig && !pos));
                let positive = data.0.iter().any(|p| p.iter().any(|(s, pos)| *s == sig && *pos));
                let other = |need: bool| if need { n.data.complement_within(SPLIT_COMPLEMENT_CUBES) } else { Some(Sop::zero()) };
                let (f, fnot) =
                    if n.active_low { (other(positive), Some(n.data.clone())) } else { (Some(n.data.clone()), other(negative)) };
                let (Some(f), Some(fnot)) = (f, fnot) else {
                    ok = false;
                    break 'cells;
                };
                data = data.substitute(&sig, &f, &fnot);
                if data.0.len() > limit * RAW_EXPANSION {
                    ok = false;
                    break 'cells;
                }
                data = data.minimize();
            }
            if data.0.len() > limit || data.support() > MAX_SUPPORT {
                ok = false;
                break;
            }
            next.cells[i].data = data;
        }
        if !ok {
            break;
        }
        *d = next;
        remove_dead(d);
        done += 1;
    }
    done
}

fn readers_of(d: &Design, name: &str) -> Vec<usize> {
    d.cells
        .iter()
        .enumerate()
        .filter(|(_, c)| c.name != name && c.inputs().iter().any(|s| matches!(s, Signal::Fb(n, false) if n == name)))
        .map(|(i, _)| i)
        .collect()
}

/// Inline buried combinatorial nodes into their readers when every reader's data function stays
/// within [`data_limit`] products after minimisation and the macrocell count does not grow
/// (`ties`: also when a saved node only becomes a cascade neighbour of its reader) (and special functions stay single
/// products). Nodes that cannot be inlined are kept (marked with node number 0 so that the fitter
/// does not collapse them either). Unlike `Design::collapse_comb_nodes` (the vendor's
/// unconditional collapse) this cannot blow up XOR-heavy logic exponentially.
/// [`collapse_limited`] does not minimise a substitution of more than this many products per
/// product of the reader's limit (spec F9.13).
const RAW_EXPANSION: usize = 64;

/// Recover asynchronous reset/set of latches. Yosys maps `if (r) q = 0; else if (le) q = d;` to a
/// plain latch with `LE = le + r`, `D = !r·d`, which has a hazard when `r` falls with `le` low
/// (`LE` closes while `D` rises from the same edge). If `LE` has a single-literal product `s` and
/// the data with `s` true is a constant, the latch becomes `LE|s=0`, `D|s=0` with `s` as AR
/// (constant 0) or AP (constant 1): the same function, without the race. Returns the count.
pub fn recover_latch_resets(d: &mut Design) -> usize {
    let mut n = 0;
    for c in d.cells.iter_mut() {
        if c.storage != Storage::Latch || c.ar.is_some() || c.ap.is_some() || c.active_low {
            continue;
        }
        let Some(le) = c.clk.clone() else { continue };
        let lits: Vec<(Signal, bool)> = le.0.iter().filter(|p| p.len() == 1).map(|p| p[0].clone()).collect();
        for (sig, pos) in lits {
            let (one, zero) = if pos { (Sop::one(), Sop::zero()) } else { (Sop::zero(), Sop::one()) };
            let data_on = c.data.substitute(&sig, &one, &zero).minimize();
            let (is0, is1) = (data_on.is_zero(), data_on.is_one());
            if !is0 && !is1 {
                continue;
            }
            let le_off = le.substitute(&sig, &zero, &one).minimize();
            if le_off.is_zero() {
                continue;
            }
            let lit = Sop(vec![vec![(sig.clone(), pos)]]);
            c.data = c.data.substitute(&sig, &zero, &one).minimize();
            c.clk = Some(le_off);
            if is0 {
                c.ar = Some(lit);
            } else {
                c.ap = Some(lit);
            }
            n += 1;
            break;
        }
    }
    n
}

/// Remove buried combinatorial nodes that nothing reads (after toggle recovery or inlining).
pub fn remove_dead(d: &mut Design) -> usize {
    let mut removed = 0;
    loop {
        let dead = d.cells.iter().position(|c| !c.is_output && c.storage == Storage::Comb && readers_of(d, &c.name).is_empty());
        match dead {
            Some(i) => {
                d.cells.remove(i);
                removed += 1;
            }
            None => return removed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(n: &str, reg: bool, pos: bool) -> (Signal, bool) {
        (Signal::Fb(n.into(), reg), pos)
    }

    /// A node the front end built flat on purpose (spec F9.15: a group carry over 12 bits,
    /// `Σ a_m·b_m·p_(m+1)…p_11`, its propagate nodes hinted as foldbacks): the passes leave it
    /// as it is. Without the mark its sum is split at the product limit and, reading 36
    /// signals with the hinted nodes counted, it is factored into a chain of nodes.
    #[test]
    fn kept_wide_nodes_stay_flat() {
        let pad = |n: String, pos: bool| (Signal::Pad(n), pos);
        let build = |kept: bool| {
            let mut d = Design::default();
            for l in 0..12 {
                let mut p = Cell::new(&format!("p{l}"));
                p.node = Some(0);
                p.data = Sop(vec![vec![pad(format!("a{l}"), true)], vec![pad(format!("b{l}"), true)]]);
                d.fold_hints.push(p.name.clone());
                d.cells.push(p);
            }
            let mut c = Cell::new("carry");
            c.node = Some(0);
            c.data = Sop((0..12)
                .map(|m| {
                    let mut q = vec![pad(format!("a{m}"), true), pad(format!("b{m}"), true)];
                    q.extend((m + 1..12).map(|l| lit(&format!("p{l}"), false, true)));
                    q
                })
                .collect());
            d.cells.push(c);
            let mut y = Cell::new("y");
            y.is_output = true;
            y.data = Sop(vec![vec![lit("carry", false, true)]]);
            d.cells.push(y);
            if kept {
                d.kept_wide.push("carry".into());
            }
            d
        };
        let mut d = build(true);
        assert_eq!(split_large(&mut d, 10), 0);
        assert_eq!(d.cell("carry").unwrap().data.0.len(), 12);
        let mut d = build(false);
        assert!(split_large(&mut d, 10) > 0);
    }

    fn cell(name: &str, data: Sop) -> Cell {
        Cell {
            name: name.into(),
            is_output: false,
            pin: None,
            node: None,
            storage: Storage::Comb,
            data,
            active_low: false,
            clk: None,
            ce: None,
            ar: None,
            ap: None,
            oe: None,
        }
    }

    /// The longest paths flattened (spec F4.2c): `z <= n1`, `n1 = a·n0 + b`, `n0 = c·d + e·f`,
    /// and a second register `y <= n0` one level shorter. One round takes `n1` into `z`; a
    /// second takes `n0` into both; a product limit that the flat sum passes ends the pass.
    #[test]
    fn longest_paths_flattened() {
        let pad = |n: &str| (Signal::Pad(n.into()), true);
        let build = || {
            let mut d = Design::default();
            d.cells.push(cell("n0", Sop(vec![vec![pad("c"), pad("d")], vec![pad("e"), pad("f")]])));
            d.cells.push(cell("n1", Sop(vec![vec![pad("a"), lit("n0", false, true)], vec![pad("b")]])));
            d.cells.push(Cell { storage: Storage::Dff, is_output: true, ..cell("z", Sop(vec![vec![lit("n1", false, true)]])) });
            d.cells.push(Cell { storage: Storage::Dff, is_output: true, ..cell("y", Sop(vec![vec![lit("n0", false, true)]])) });
            d
        };
        let mut d = build();
        assert_eq!(flatten_critical(&mut d, 10, 1), 1);
        assert!(d.cell("n1").is_none(), "n1 has no reader left");
        assert_eq!(d.cell("z").unwrap().data.0.len(), 2);
        assert!(d.cell("n0").is_some());
        let mut d = build();
        assert_eq!(flatten_critical(&mut d, 10, 9), 2);
        assert_eq!(d.cells.len(), 2);
        assert_eq!(d.cell("z").unwrap().data.0.len(), 3);
        assert_eq!(d.cell("y").unwrap().data.0.len(), 2);
        // z flat needs 3 products: with room for 2 the second round is undone
        let mut d = build();
        assert_eq!(flatten_critical(&mut d, 2, 9), 1);
        assert!(d.cell("n0").is_some());
    }
}
