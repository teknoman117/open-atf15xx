//! E5: a cut-based mapper with the macrocell cost model (`docs/plan/structural.md` E5, spec
//! F4.2a). An alternative to [`crate::opt::collapse_limited`]'s greedy inlining: which buried
//! combinatorial nodes become macrocells, and which are absorbed into their readers, is chosen
//! over the whole netlist by area flow, with the cost of a macrocell rather than of a LUT.
//!
//! * **Cuts.** For every combinatorial node and every cell (the roots), the cuts of at most
//!   [`CutOptions::k`] leaves (signals that are not mappable nodes, or mappable nodes kept as
//!   cells) through the node DAG, merged from the fanins' cuts (priority cuts: the
//!   [`CutOptions::per_node`] best kept per node). The node's own fanins are always one cut, also
//!   when wider than `k`.
//! * **Cost** of a cut: its function's truth table over the leaves, an irredundant SOP of it and
//!   of its complement (Minato–Morreale ISOP), and the macrocells of the smaller: one per 5
//!   product terms (the cascade helpers), infinite over the cell's product limit (as in
//!   `opt::data_limit`) or 30.
//! * **Area flow:** a cut's cost plus its node leaves' area flow divided by their fanout; each
//!   node's cut with the least is its best.
//! * **Cover:** from the roots (every cell that is not a mappable node, and nodes that special
//!   functions read), their best cuts, and the node leaves of those, recursively; each such cell's
//!   data becomes the ISOP of its cut function over the leaves, the nodes not reached are dropped.
//!
//! Nodes with a pin, a node number or `node = Some(0)` (kept by the design or an earlier pass),
//! active-low nodes and output-enabled cells are never absorbed. The nodes the cover keeps are
//! left unmarked, for `opt::collapse_limited` to inline further where that saves a macrocell. A cycle through the nodes (a
//! latch built from logic) leaves the design unchanged.

use crate::logic::{Signal, Sop};
use crate::netlist::{Design, Storage};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Knobs of [`map_cuts`].
#[derive(Clone, Copy, Debug)]
pub struct CutOptions {
    /// Leaves per cut (the truth tables have `2^k` bits).
    pub k: usize,
    /// Cuts kept per node.
    pub per_node: usize,
    /// The products a cell's data may have (`opt::data_limit`'s `max_products`).
    pub max_products: usize,
    /// What a cascade helper costs, relative to a macrocell of its own (1: the same). Below 1 when
    /// helpers are cheap: a PT-free input register's macrocell lends its PTs to a chain for free
    /// (`fit::place::pt_free_input_register`).
    pub helper_weight: f64,
    /// Area-recovery passes after the first cover: area flow again with the cover's own
    /// reference counts in place of the structural fanout.
    pub recover: usize,
}

impl Default for CutOptions {
    fn default() -> Self {
        CutOptions { k: 10, per_node: 8, max_products: 10, helper_weight: 1.0, recover: 0 }
    }
}

/// What [`map_cuts`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CutReport {
    /// Mappable combinatorial nodes before.
    pub nodes_before: usize,
    /// Of those, kept as cells.
    pub nodes_after: usize,
    /// The estimated macrocells of the cover (cells reached, with their helpers).
    pub est_macrocells: usize,
}

type Tt = Vec<u64>;

fn tt_words(n: usize) -> usize {
    ((1usize << n) + 63) / 64
}

fn tt_var(i: usize, n: usize) -> Tt {
    let w = tt_words(n);
    let mut t = vec![0u64; w];
    for b in 0..(1usize << n) {
        if (b >> i) & 1 == 1 {
            t[b / 64] |= 1 << (b % 64);
        }
    }
    t
}

fn tt_mask(n: usize) -> Tt {
    let bits = 1usize << n;
    let mut t = vec![u64::MAX; tt_words(n)];
    if bits < 64 {
        t[0] = (1u64 << bits) - 1;
    }
    t
}

fn tt_and(a: &Tt, b: &Tt) -> Tt {
    a.iter().zip(b).map(|(x, y)| x & y).collect()
}
fn tt_or(a: &Tt, b: &Tt) -> Tt {
    a.iter().zip(b).map(|(x, y)| x | y).collect()
}
fn tt_not(a: &Tt, mask: &Tt) -> Tt {
    a.iter().zip(mask).map(|(x, m)| !x & m).collect()
}
fn tt_zero(a: &Tt) -> bool {
    a.iter().all(|&x| x == 0)
}

/// The two cofactors of `t` (over `n` variables) by variable `v`, each as a function of all `n`
/// variables that does not depend on `v`.
fn cofactors(t: &Tt, v: usize, n: usize) -> (Tt, Tt) {
    let bits = 1usize << n;
    let mut c0 = vec![0u64; t.len()];
    let mut c1 = vec![0u64; t.len()];
    let get = |t: &Tt, b: usize| (t[b / 64] >> (b % 64)) & 1 == 1;
    for b in 0..bits {
        let b0 = b & !(1 << v);
        let b1 = b | (1 << v);
        if get(t, b0) {
            c0[b / 64] |= 1 << (b % 64);
        }
        if get(t, b1) {
            c1[b / 64] |= 1 << (b % 64);
        }
    }
    (c0, c1)
}

fn depends(t: &Tt, v: usize, n: usize) -> bool {
    let (a, b) = cofactors(t, v, n);
    a != b
}

/// A cube over the cut's variables: `(care mask, value mask)`.
type Cube = (u32, u32);

/// Minato–Morreale ISOP of an incompletely specified function `[lower, upper]` over `n`
/// variables, using variables below `top` only: the cubes and the function they cover.
fn isop(lower: &Tt, upper: &Tt, top: usize, n: usize, mask: &Tt) -> (Vec<Cube>, Tt) {
    if tt_zero(lower) {
        return (vec![], vec![0u64; lower.len()]);
    }
    if upper == mask {
        return (vec![(0, 0)], mask.clone());
    }
    // the highest variable below `top` that either bound depends on
    let mut v = top;
    while v > 0 {
        if depends(lower, v - 1, n) || depends(upper, v - 1, n) {
            break;
        }
        v -= 1;
    }
    assert!(v > 0, "isop: a non-constant bound depends on no variable");
    let x = v - 1;
    let (l0, l1) = cofactors(lower, x, n);
    let (u0, u1) = cofactors(upper, x, n);
    let (c0, r0) = isop(&tt_and(&l0, &tt_not(&u1, mask)), &u0, x, n, mask);
    let (c1, r1) = isop(&tt_and(&l1, &tt_not(&u0, mask)), &u1, x, n, mask);
    let lnew = tt_or(&tt_and(&l0, &tt_not(&r0, mask)), &tt_and(&l1, &tt_not(&r1, mask)));
    let (cs, rs) = isop(&lnew, &tt_and(&u0, &u1), x, n, mask);
    let xv = tt_var(x, n);
    let nx = tt_not(&xv, mask);
    let r = tt_or(&tt_or(&tt_and(&r0, &nx), &tt_and(&r1, &xv)), &rs);
    let mut cubes = Vec::with_capacity(c0.len() + c1.len() + cs.len());
    cubes.extend(c0.into_iter().map(|(c, v)| (c | 1 << x, v)));
    cubes.extend(c1.into_iter().map(|(c, v)| (c | 1 << x, v | 1 << x)));
    cubes.extend(cs);
    (cubes, r)
}

/// Product terms of an ISOP cover of `t` and of its complement.
fn isop_sizes(t: &Tt, n: usize) -> (Vec<Cube>, Vec<Cube>) {
    let mask = tt_mask(n);
    let f = isop(t, t, n, n, &mask).0;
    let nt = tt_not(t, &mask);
    let g = isop(&nt, &nt, n, n, &mask).0;
    (f, g)
}

/// Macrocells for `pts` product terms (one per 5: the cascade helpers), `None` over `limit`.
fn mcs(pts: usize, limit: usize) -> Option<usize> {
    if pts > limit.min(crate::capacity::MAX_CHAIN_PTS) {
        return None;
    }
    Some(1 + pts.saturating_sub(1) / crate::capacity::PTS_PER_MC)
}

#[derive(Clone, Debug)]
struct Cut {
    /// Leaf signal ids, sorted.
    leaves: Vec<u32>,
    /// The cut's own macrocells (`None`: over the limit).
    cost: Option<usize>,
    /// Area flow.
    af: f64,
    /// The node's own fanins (its data as written), whatever their number.
    native: bool,
}

/// Map the design's buried combinatorial nodes by cuts (see the module documentation). Returns
/// what it did; the design is unchanged (and `nodes_before == nodes_after`) when it does not
/// apply.
pub fn map_cuts(d: &mut Design, o: &CutOptions) -> CutReport {
    let mappable = |c: &crate::netlist::Cell| {
        !c.is_output && c.storage == Storage::Comb && c.node.is_none() && c.oe.is_none() && !c.active_low && c.pin.is_none()
    };
    let node_of: HashMap<String, usize> =
        d.cells.iter().enumerate().filter(|(_, c)| mappable(c)).map(|(i, c)| (c.name.clone(), i)).collect();
    let mut report = CutReport { nodes_before: node_of.len(), nodes_after: node_of.len(), est_macrocells: 0 };
    if node_of.is_empty() {
        return report;
    }
    // signal ids; a mappable node's signal is its combinatorial feedback
    let mut ids: HashMap<Signal, u32> = HashMap::new();
    let mut sigs: Vec<Signal> = vec![];
    let id = |s: &Signal, ids: &mut HashMap<Signal, u32>, sigs: &mut Vec<Signal>| -> u32 {
        *ids.entry(s.clone()).or_insert_with(|| {
            sigs.push(s.clone());
            (sigs.len() - 1) as u32
        })
    };
    let node_sig = |s: &Signal| -> Option<usize> {
        match s {
            Signal::Fb(n, false) => node_of.get(n).copied(),
            _ => None,
        }
    };
    // fanins (signal ids) of every cell's data, and the nodes forced to stay: those any special
    // function reads
    let n_cells = d.cells.len();
    // the ids in the signals' own order, not in the cells' (the cuts kept at the per-node cap tie
    // on their ids: with ids in cell order the result and the time depended on the order Yosys
    // listed the cells, 0.8 s or 20 s on a 24-bit compare; spec F9.13)
    let mut all: Vec<Signal> = d.cells.iter().flat_map(|c| c.data.signals()).collect();
    all.sort();
    all.dedup();
    for s in &all {
        id(s, &mut ids, &mut sigs);
    }
    let mut fanins: Vec<Vec<u32>> = vec![vec![]; n_cells];
    let mut forced: BTreeSet<usize> = BTreeSet::new();
    let mut fanout: Vec<usize> = vec![0; n_cells];
    for (i, c) in d.cells.iter().enumerate() {
        let mut f: Vec<u32> = c.data.signals().iter().map(|s| id(s, &mut ids, &mut sigs)).collect();
        f.sort();
        f.dedup();
        for s in c.data.signals() {
            if let Some(j) = node_sig(&s) {
                fanout[j] += 1;
            }
        }
        fanins[i] = f;
        for g in [&c.clk, &c.ce, &c.ar, &c.ap, &c.oe].into_iter().flatten() {
            for s in g.signals() {
                if let Some(j) = node_sig(&s) {
                    forced.insert(j);
                    fanout[j] += 1;
                }
            }
        }
    }
    // nodes read by the netlist's foldback products stay too
    for p in d.folds.values() {
        for (s, _) in p {
            if let Some(j) = node_sig(s) {
                forced.insert(j);
                fanout[j] += 1;
            }
        }
    }
    // a node that reads a cell outside `node_of` through its comb feedback, or itself, is fine;
    // a cycle among the mappable nodes is not: topological order or give up
    let mut order: Vec<usize> = vec![];
    let mut state: HashMap<usize, u8> = HashMap::new();
    fn visit(
        v: usize,
        fanins: &[Vec<u32>],
        sigs: &[Signal],
        node_of: &HashMap<String, usize>,
        state: &mut HashMap<usize, u8>,
        order: &mut Vec<usize>,
    ) -> bool {
        match state.get(&v) {
            Some(2) => return true,
            Some(1) => return false,
            _ => {}
        }
        state.insert(v, 1);
        for &f in &fanins[v] {
            if let Signal::Fb(n, false) = &sigs[f as usize] {
                if let Some(&u) = node_of.get(n) {
                    if !visit(u, fanins, sigs, node_of, state, order) {
                        return false;
                    }
                }
            }
        }
        state.insert(v, 2);
        order.push(v);
        true
    }
    let mut nodes: Vec<usize> = node_of.values().copied().collect();
    nodes.sort();
    for &v in &nodes {
        if !visit(v, &fanins, &sigs, &node_of, &mut state, &mut order) {
            return report;
        }
    }
    let is_node_id = |s: u32, sigs: &[Signal]| -> Option<usize> {
        match &sigs[s as usize] {
            Signal::Fb(n, false) => node_of.get(n).copied(),
            _ => None,
        }
    };
    // the function of cell `v` over the leaves `leaves`, evaluated through the nodes
    fn eval(
        v: usize,
        leaves: &[u32],
        d: &Design,
        ids: &HashMap<Signal, u32>,
        node_of: &HashMap<String, usize>,
        memo: &mut HashMap<usize, Tt>,
        vars: &[Tt],
        mask: &Tt,
    ) -> Option<Tt> {
        if let Some(t) = memo.get(&v) {
            return Some(t.clone());
        }
        let mut acc = vec![0u64; mask.len()];
        for p in &d.cells[v].data.0 {
            let mut prod = mask.clone();
            for (s, val) in p {
                let sid = ids[s];
                let t = if let Ok(k) = leaves.binary_search(&sid) {
                    vars[k].clone()
                } else {
                    let Signal::Fb(n, false) = s else { return None };
                    let u = *node_of.get(n)?;
                    eval(u, leaves, d, ids, node_of, memo, vars, mask)?
                };
                prod = if *val { tt_and(&prod, &t) } else { tt_and(&prod, &tt_not(&t, mask)) };
            }
            acc = tt_or(&acc, &prod);
        }
        memo.insert(v, acc.clone());
        Some(acc)
    }
    // the product limit of a cell's data and the product terms its special functions take
    let limit_of = |i: usize| crate::opt::data_limit(&d.cells[i], o.max_products);
    let special_pts = |i: usize| {
        let c = &d.cells[i];
        let single_pad = |s: &Option<Sop>| s.as_ref().map_or(false, |x| matches!(x.single_literal(), Some((Signal::Pad(_), _))));
        usize::from(c.clk.is_some() && !single_pad(&c.clk))
            + usize::from(c.ce.is_some())
            + usize::from(c.ar.is_some() && !single_pad(&c.ar))
            + usize::from(c.ap.is_some())
            + usize::from(c.oe.is_some() && !single_pad(&c.oe))
    };
    let isop_memo: std::cell::RefCell<HashMap<(usize, Tt), usize>> = Default::default();
    let cost_of = |i: usize, leaves: &[u32], native: bool| -> Option<usize> {
        let c = &d.cells[i];
        let pts = if native || leaves.len() > o.k {
            // as written (the cheaper polarity is the fitter's choice; the cover is the bound)
            c.data.0.len()
        } else {
            let n = leaves.len();
            let vars: Vec<Tt> = (0..n).map(|k| tt_var(k, n)).collect();
            let mask = tt_mask(n);
            let mut memo = HashMap::new();
            let t = eval(i, leaves, d, &ids, &node_of, &mut memo, &vars, &mask)?;
            if tt_zero(&t) || t == mask {
                0
            } else {
                // the same functions recur (a compare's bit slices): their cover sizes once
                *isop_memo.borrow_mut().entry((n, t)).or_insert_with_key(|(n, t)| {
                    let (f, g) = isop_sizes(t, *n);
                    f.len().min(g.len())
                })
            }
        };
        mcs(pts + special_pts(i), limit_of(i) + special_pts(i))
    };
    // a cut's cost: its macrocell, and its cascade helpers weighted
    let weigh = |m: usize| 1.0 + o.helper_weight * (m.saturating_sub(1)) as f64;
    // cuts, nodes in topological order, then the other cells
    let mut cuts: Vec<Vec<Cut>> = vec![vec![]; n_cells];
    let mut best_af: Vec<f64> = vec![f64::INFINITY; n_cells];
    let roots: Vec<usize> = (0..n_cells).filter(|i| !node_of.values().any(|v| v == i)).collect();
    for &v in order.iter().chain(roots.iter()) {
        let f = &fanins[v];
        // the merged cuts: fanin by fanin, a node fanin as itself or one of its cuts
        let mut partial: Vec<Vec<u32>> = vec![vec![]];
        let mut ok = f.len() <= 16;
        for &s in f.iter() {
            if !ok {
                break;
            }
            let mut opts: Vec<Vec<u32>> = vec![vec![s]];
            if let Some(u) = is_node_id(s, &sigs) {
                opts.extend(cuts[u].iter().filter(|c| c.leaves.len() <= o.k).map(|c| c.leaves.clone()));
            }
            let mut next: Vec<Vec<u32>> = vec![];
            for p in &partial {
                for c in &opts {
                    let mut u: Vec<u32> = p.iter().chain(c.iter()).copied().collect();
                    u.sort();
                    u.dedup();
                    if u.len() <= o.k {
                        next.push(u);
                    }
                }
            }
            next.sort();
            next.dedup();
            // by size, then by area flow (the node leaves' best cost shared among their
            // readers; inputs and registers cost nothing), then the ids: the cuts kept at the cap
            // are the cheaper ones of a size, not those with the smaller ids (spec F9.13)
            let flow =
                |c: &[u32]| -> f64 { c.iter().filter_map(|&l| is_node_id(l, &sigs)).map(|u| best_af[u] / fanout[u].max(1) as f64).sum() };
            let mut keyed: Vec<(usize, f64, Vec<u32>)> = next.drain(..).map(|c| (c.len(), flow(&c), c)).collect();
            keyed.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
            next = keyed.into_iter().map(|(_, _, c)| c).collect();
            // too many partial cuts: the smallest and the largest (a few large cuts are what a
            // wide function needs to fill a macrocell and its helpers; the smallest keep the
            // cheap ones)
            let cap = o.per_node * 8;
            if next.len() > cap {
                let tail = next.split_off(next.len() - cap / 2);
                next.truncate(cap / 2);
                next.extend(tail);
            }
            if next.is_empty() {
                ok = false;
            }
            partial = next;
        }
        let mut cands: Vec<Cut> = vec![Cut { leaves: f.clone(), cost: None, af: 0.0, native: true }];
        if ok {
            for p in partial {
                if p != *f {
                    cands.push(Cut { leaves: p, cost: None, af: 0.0, native: false });
                }
            }
        }
        // costs (a truth table and two covers each) only where they can matter: a cut's area flow
        // is its cost's weight (at least 1) plus its leaves' share, known beforehand; in the order
        // of that bound, once `per_node` cuts have a cost and the next bound exceeds the largest
        // of their area flows, no other cut can be among the kept ones (the result is that of
        // costing every cut; the native cut is always costed, it is the fallback)
        let leaf_flow: Vec<f64> = cands
            .iter()
            .map(|c| c.leaves.iter().filter_map(|&l| is_node_id(l, &sigs)).map(|u| best_af[u] / fanout[u].max(1) as f64).sum())
            .collect();
        let mut by_bound: Vec<usize> = (0..cands.len()).collect();
        by_bound.sort_by(|&a, &b| leaf_flow[a].total_cmp(&leaf_flow[b]).then(a.cmp(&b)));
        let mut finite: Vec<f64> = vec![];
        let mut costed = vec![false; cands.len()];
        for &k in std::iter::once(&0usize).chain(by_bound.iter()) {
            if costed[k] {
                continue;
            }
            if k != 0 && finite.len() >= o.per_node {
                finite.sort_by(|a, b| a.total_cmp(b));
                if 1.0 + leaf_flow[k] > finite[o.per_node - 1] {
                    break;
                }
            }
            costed[k] = true;
            let c = &mut cands[k];
            c.cost = cost_of(v, &c.leaves, c.native);
            c.af = match c.cost {
                None => f64::INFINITY,
                Some(m) => weigh(m) + leaf_flow[k],
            };
            if c.af.is_finite() {
                finite.push(c.af);
            }
        }
        for (k, c) in cands.iter_mut().enumerate() {
            if !costed[k] {
                c.af = f64::INFINITY;
            }
        }
        cands.sort_by(|a, b| a.af.partial_cmp(&b.af).unwrap().then(a.leaves.len().cmp(&b.leaves.len())));
        // keep the native cut whatever its rank: the fallback
        let native = cands.iter().position(|c| c.native).unwrap();
        let mut kept: Vec<Cut> = cands.iter().take(o.per_node).cloned().collect();
        if native >= o.per_node {
            kept.push(cands[native].clone());
        }
        best_af[v] = kept.first().map_or(f64::INFINITY, |c| c.af);
        cuts[v] = kept;
    }
    // the cover: roots, forced nodes, then the node leaves of their best cuts
    let cover = |cuts: &[Vec<Cut>]| -> BTreeMap<usize, Cut> {
        let mut chosen: BTreeMap<usize, Cut> = BTreeMap::new();
        let mut todo: Vec<usize> = roots.iter().copied().chain(forced.iter().copied()).collect();
        while let Some(v) = todo.pop() {
            if chosen.contains_key(&v) {
                continue;
            }
            let Some(c) = cuts[v].iter().find(|c| c.cost.is_some()).or_else(|| cuts[v].iter().find(|c| c.native)).cloned() else {
                continue;
            };
            for &l in &c.leaves {
                if let Some(u) = is_node_id(l, &sigs) {
                    todo.push(u);
                }
            }
            chosen.insert(v, c);
        }
        chosen
    };
    let mut chosen = cover(&cuts);
    // area recovery: the cuts ranked again by area flow with the cover's reference counts (a node
    // the cover keeps for several readers shares its cost among them; one it absorbs costs its
    // readers in full)
    for _ in 0..o.recover {
        let mut refs: Vec<usize> = vec![0; n_cells];
        for c in chosen.values() {
            for &l in &c.leaves {
                if let Some(u) = is_node_id(l, &sigs) {
                    refs[u] += 1;
                }
            }
        }
        let share = |u: usize| if refs[u] > 0 { refs[u] } else { fanout[u].max(1) } as f64;
        let mut af: Vec<f64> = vec![f64::INFINITY; n_cells];
        for &v in order.iter().chain(roots.iter()) {
            for c in cuts[v].iter_mut() {
                c.af = match c.cost {
                    None => f64::INFINITY,
                    Some(m) => weigh(m) + c.leaves.iter().filter_map(|&l| is_node_id(l, &sigs)).map(|u| af[u] / share(u)).sum::<f64>(),
                };
            }
            cuts[v].sort_by(|a, b| a.af.partial_cmp(&b.af).unwrap().then(a.leaves.len().cmp(&b.leaves.len())));
            af[v] = cuts[v].first().map_or(f64::INFINITY, |c| c.af);
        }
        let next = cover(&cuts);
        if next.keys().eq(chosen.keys()) && next.values().zip(chosen.values()).all(|(a, b)| a.leaves == b.leaves) {
            break;
        }
        chosen = next;
    }
    if chosen.values().any(|c| c.cost.is_none() && !c.native) {
        return report;
    }
    // rebuild: the chosen cells' data over their cut leaves; unreached nodes dropped
    let mut new_data: Vec<(usize, Sop)> = vec![];
    for (&v, c) in &chosen {
        if c.native {
            continue;
        }
        let n = c.leaves.len();
        let vars: Vec<Tt> = (0..n).map(|k| tt_var(k, n)).collect();
        let mask = tt_mask(n);
        let mut memo = HashMap::new();
        let Some(t) = eval(v, &c.leaves, d, &ids, &node_of, &mut memo, &vars, &mask) else { return report };
        let (cubes, _) = isop(&t, &t, n, n, &mask);
        let mut sop = Sop(vec![]);
        for (care, val) in cubes {
            let p: Vec<(Signal, bool)> =
                (0..n).filter(|k| care >> k & 1 == 1).map(|k| (sigs[c.leaves[k] as usize].clone(), val >> k & 1 == 1)).collect();
            sop.0.push(p);
        }
        new_data.push((v, sop.minimize()));
    }
    report.est_macrocells = chosen.values().filter_map(|c| c.cost).sum();
    for (v, s) in new_data {
        d.cells[v].data = s;
    }
    let keep: BTreeSet<String> = chosen.keys().map(|&v| d.cells[v].name.clone()).collect();
    let before = d.cells.len();
    d.cells.retain(|c| !node_of.contains_key(&c.name) || keep.contains(&c.name));
    report.nodes_after = report.nodes_before - (before - d.cells.len());
    // the nodes kept stay unmarked: `opt::collapse_limited`, which runs next, may still inline
    // one where that saves a macrocell (it marks the ones it rejects; the vendor fits the
    // `mux16` cover in 12 macrocells where the bare cover takes 13, 2026-11-29)
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ones(t: &Tt, n: usize) -> Vec<usize> {
        (0..1usize << n).filter(|b| t[b / 64] >> (b % 64) & 1 == 1).collect()
    }

    /// The ISOP covers exactly the function, in both polarities, for some functions of 4 and 7
    /// variables (parity: 8 and 64 products, irreducible; a majority; a mux).
    #[test]
    fn isop_covers_the_function() {
        for n in [4usize, 7] {
            let mask = tt_mask(n);
            let vars: Vec<Tt> = (0..n).map(|k| tt_var(k, n)).collect();
            let mut parity = vec![0u64; mask.len()];
            for v in &vars {
                parity = parity.iter().zip(v).zip(&mask).map(|((a, b), m)| (a ^ b) & m).collect();
            }
            let maj = tt_or(&tt_or(&tt_and(&vars[0], &vars[1]), &tt_and(&vars[1], &vars[2])), &tt_and(&vars[0], &vars[2]));
            let mux = tt_or(&tt_and(&vars[0], &vars[1]), &tt_and(&tt_not(&vars[0], &mask), &vars[2]));
            for (t, want) in [(&parity, Some(1usize << (n - 1))), (&maj, Some(3)), (&mux, None)] {
                let (cubes, cover) = isop(t, t, n, n, &mask);
                assert_eq!(&cover, t);
                let mut back = vec![0u64; mask.len()];
                for (care, val) in &cubes {
                    for b in 0..1usize << n {
                        if (b as u32 ^ val) & care == 0 {
                            back[b / 64] |= 1 << (b % 64);
                        }
                    }
                }
                assert_eq!(ones(&back, n), ones(t, n));
                if let Some(w) = want {
                    assert_eq!(cubes.len(), w);
                }
            }
        }
    }

    #[test]
    fn macrocells_by_product_terms() {
        assert_eq!(mcs(0, 10), Some(1));
        assert_eq!(mcs(5, 10), Some(1));
        assert_eq!(mcs(6, 10), Some(2));
        assert_eq!(mcs(11, 10), None);
        assert_eq!(mcs(30, 40), Some(6));
        assert_eq!(mcs(31, 40), None);
    }
}
