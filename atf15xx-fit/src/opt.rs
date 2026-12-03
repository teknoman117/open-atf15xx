//! Netlist optimisations between the Yosys front end and the fitter (spec §F7.4).

use crate::capacity::mcs_for;
use crate::logic::{Signal, Sop};
use crate::netlist::{Cell, Design, Storage};

fn n_products(s: &Sop) -> usize {
    s.0.len()
}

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

/// Split products of cells that read more than [`MAX_SUPPORT`] signals into shared prefix
/// nodes (R4, spec F9.8): the literals common to the most wide products first, so a wide
/// counter's toggle functions become a carry *chain* (`C = en·q0…q30`, `T63 = C·q31…q62`)
/// instead of Yosys's lookahead tree. Returns the number of nodes made.
pub fn factor_wide(d: &mut Design) -> usize {
    use std::collections::BTreeMap;
    let mut made = 0;
    for _ in 0..64 {
        let hinted = |c: &Cell| -> usize {
            // signals with the foldback hints read replaced by what those read
            let mut s: std::collections::BTreeSet<Signal> = Default::default();
            for sig in c.data.signals() {
                match &sig {
                    Signal::Fb(n, false) if d.fold_hints.contains(n) => s.extend(d.cell(n).map(|h| h.data.signals()).unwrap_or_default()),
                    _ => {
                        s.insert(sig);
                    }
                }
            }
            s.len()
        };
        // (for a node the front end built flat on purpose: its foldback hints will be
        // foldbacks, which take no UIM input of their own, only those of what they read)
        let wide: Vec<usize> = (0..d.cells.len())
            .filter(|&i| {
                let c = &d.cells[i];
                if d.kept_wide.contains(&c.name) {
                    hinted(c) > MAX_SUPPORT
                } else {
                    c.data.support() > MAX_SUPPORT
                }
            })
            .collect();
        if wide.is_empty() {
            break;
        }
        let mut freq: BTreeMap<(Signal, bool), usize> = BTreeMap::new();
        for &i in &wide {
            for p in &d.cells[i].data.0 {
                for l in p {
                    *freq.entry(l.clone()).or_default() += 1;
                }
            }
        }
        // the widest cell's longest product, its most shared literals first
        let &w = wide.iter().max_by_key(|&&i| (d.cells[i].data.support(), std::cmp::Reverse(i))).unwrap();
        let Some(p) = d.cells[w].data.0.iter().max_by_key(|p| p.len()).cloned() else { break };
        let mut lits = p.clone();
        lits.sort_by(|a, b| freq[b].cmp(&freq[a]).then_with(|| a.cmp(b)));
        let k = (MAX_SUPPORT - 1).min(lits.len().saturating_sub(1));
        if k < 2 {
            break;
        }
        let mut head: Vec<(Signal, bool)> = lits[..k].to_vec();
        head.sort();
        let name = (0..).map(|n| format!("carry{n}")).find(|n| d.cell_index(n).is_none()).unwrap();
        let lit = (Signal::Fb(name.clone(), false), true);
        for c in d.cells.iter_mut() {
            let mut changed = false;
            let mut prods = c.data.0.clone();
            for q in prods.iter_mut() {
                if head.iter().all(|l| q.contains(l)) {
                    q.retain(|l| !head.contains(l));
                    q.push(lit.clone());
                    changed = true;
                }
            }
            if changed {
                let mut s = Sop::zero();
                for q in prods {
                    s.push(q);
                }
                c.data = s;
            }
        }
        d.cells.push(Cell {
            name,
            is_output: false,
            pin: None,
            node: Some(0),
            storage: Storage::Comb,
            data: Sop(vec![head]),
            active_low: false,
            clk: None,
            ce: None,
            ar: None,
            ap: None,
            oe: None,
        });
        made += 1;
    }
    made
}

/// Block-sized groups (spec F9.8a): for the cells that read more than `threshold` signals, the
/// product of the `group` register outputs shared by the most of their products becomes a
/// buried node (`group<n>`), and every product that contains it reads the node instead. Unlike
/// [`factor_wide`]'s chain (which only steps in above [`MAX_SUPPORT`] signals), a group holds
/// registers only, at most as many as a logic block has macrocells, and a reader reads the
/// groups below it side by side (`T63 = en·G0·G1·G2·q48…q62`): two levels whatever the width,
/// a block's worth of inputs per block, and nodes that depend on registers alone, which
/// [`crate::retime::retime_state_nodes`] can turn into registers (one level). Returns the number
/// of nodes made.
pub fn factor_groups(d: &mut Design, threshold: usize, group: usize) -> usize {
    use std::collections::BTreeMap;
    let mut made = 0;
    for _ in 0..64 {
        let wide: Vec<usize> = (0..d.cells.len()).filter(|&i| d.cells[i].data.support() > threshold).collect();
        if wide.is_empty() {
            break;
        }
        let is_reg = |l: &(Signal, bool)| matches!(l.0, Signal::Fb(_, true));
        // (shared over all cells, not the wide ones alone: in a counter every wide product has
        // all the low bits, and it is the readers among the narrow ones that tell bit 0 from
        // bit 15, so that a group is a run of neighbours)
        let mut freq: BTreeMap<(Signal, bool), usize> = BTreeMap::new();
        for c in &d.cells {
            for p in &c.data.0 {
                for l in p.iter().filter(|l| is_reg(l)) {
                    *freq.entry(l.clone()).or_default() += 1;
                }
            }
        }
        // the widest cell's product with the most register literals, its most shared ones first
        let &w = wide.iter().max_by_key(|&&i| (d.cells[i].data.support(), std::cmp::Reverse(i))).unwrap();
        let Some(p) = d.cells[w].data.0.iter().max_by_key(|p| p.iter().filter(|l| is_reg(l)).count()).cloned() else { break };
        let mut lits: Vec<(Signal, bool)> = p.into_iter().filter(|l| is_reg(l)).collect();
        lits.sort_by(|a, b| freq[b].cmp(&freq[a]).then_with(|| a.cmp(b)));
        lits.truncate(group);
        let mut head = lits;
        head.sort();
        // worth a macrocell only if it is a real group and several products share it
        let shared = d.cells.iter().flat_map(|c| c.data.0.iter()).filter(|q| head.iter().all(|l| q.contains(l))).count();
        if head.len() < 4 || shared < 3 {
            break;
        }
        let name = (0..).map(|n| format!("group{n}")).find(|n| d.cell_index(n).is_none()).unwrap();
        let lit = (Signal::Fb(name.clone(), false), true);
        for c in d.cells.iter_mut() {
            if !c.data.0.iter().any(|q| head.iter().all(|l| q.contains(l))) {
                continue;
            }
            let mut s = Sop::zero();
            for q in &c.data.0 {
                let mut q = q.clone();
                if head.iter().all(|l| q.contains(l)) {
                    q.retain(|l| !head.contains(l));
                    q.push(lit.clone());
                }
                s.push(q);
            }
            c.data = s;
        }
        d.cells.push(Cell {
            name,
            is_output: false,
            pin: None,
            node: Some(0),
            storage: Storage::Comb,
            data: Sop(vec![head]),
            active_low: false,
            clk: None,
            ce: None,
            ar: None,
            ap: None,
            oe: None,
        });
        made += 1;
    }
    made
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

pub fn collapse_limited(d: &mut Design, max_products: usize, ties: bool) {
    let mut rejected: std::collections::BTreeSet<String> = Default::default();
    loop {
        let mut progress = false;
        let mut cands: Vec<String> = d
            .cells
            .iter()
            .filter(|c| !c.is_output && c.storage == Storage::Comb && c.node.is_none() && c.oe.is_none())
            .map(|c| c.name.clone())
            .collect();
        if cands.is_empty() {
            break;
        }
        // smallest nodes first: they are the cheapest to inline
        cands.sort_by_key(|n| d.cell(n).map_or(0, |c| c.data.0.len()));
        for name in cands {
            let Some(i) = d.cell_index(&name) else { continue };
            let node = d.cells[i].clone();
            let s = Signal::Fb(name.clone(), false);
            let readers = readers_of(d, &name);
            // each polarity only where a reader reads it (`substitute` takes the complement for
            // the negated references only): a wide node's complement is costly and often unused
            let reads = |pos: bool| {
                readers.iter().any(|&r| {
                    let c = &d.cells[r];
                    [Some(&c.data), c.clk.as_ref(), c.ce.as_ref(), c.ar.as_ref(), c.ap.as_ref(), c.oe.as_ref()]
                        .into_iter()
                        .flatten()
                        .any(|x| x.0.iter().any(|p| p.iter().any(|(g, v)| *g == s && *v == pos)))
                })
            };
            let (as_written, other) = (|| node.data.minimize(), || node.data.complement());
            let (f, fnot) = if node.active_low {
                (if reads(true) { other() } else { Sop::zero() }, if reads(false) { as_written() } else { Sop::zero() })
            } else {
                (if reads(true) { as_written() } else { Sop::zero() }, if reads(false) { other() } else { Sop::zero() })
            };
            // tentative substitution; macrocell balance: the node's own macrocell is saved, each
            // reader may need more (a cascade neighbour) when its cover outgrows one macrocell
            let mut ok = true;
            let mut extra_mcs: isize = -1;
            let mut extra_pts: isize = -(cost(&node.data) as isize);
            let mut new = vec![];
            for &r in &readers {
                let c = &d.cells[r];
                let sub = |x: &Sop| x.substitute(&s, &f, &fnot).minimize();
                // support first: a wide function must not be complemented or costed
                let mut ins: Vec<Signal> = c.inputs().into_iter().filter(|x| *x != s).chain(node.inputs()).collect();
                ins.sort();
                ins.dedup();
                if ins.len() > MAX_SUPPORT {
                    ok = false;
                    break;
                }
                // a substitution that expands far beyond the limit is not minimised (a 20-bit
                // compare's carry into `lt`: 37,620 products, 19 s to minimise to the same 37,620;
                // spec F9.13: on the 140 benchmark builds no such expansion minimised to within
                // the limit, `ATF_COLLAPSE_CHECK` reports one)
                let limit = data_limit(c, max_products);
                let raw = c.data.substitute(&s, &f, &fnot);
                if raw.0.len() > RAW_EXPANSION * limit {
                    if std::env::var_os("ATF_COLLAPSE_CHECK").is_some() && cost(&raw.minimize()) <= limit {
                        eprintln!("collapse check: {name} into {} fits after all ({} raw products)", c.name, raw.0.len());
                    }
                    ok = false;
                    break;
                }
                let data = raw.minimize();
                if cost(&data) > limit {
                    ok = false;
                    break;
                }
                let mut slots = vec![];
                for slot in [&c.clk, &c.ce, &c.ar, &c.ap, &c.oe] {
                    let v = slot.as_ref().map(|x| sub(x));
                    if v.as_ref().map_or(false, |x| n_products(x) > 1 && n_products(&x.complement()) > 1) {
                        ok = false;
                    }
                    slots.push(v);
                }
                if !ok {
                    break;
                }
                extra_mcs += mcs_for(c, &data) as isize - mcs_for(c, &c.data) as isize;
                extra_pts += cost(&data) as isize - cost(&c.data) as isize;
                new.push((r, data, slots));
            }
            // a node with several readers is shared logic: duplicating it must not cost more
            // product terms than it saves (e.g. `!load` expanding into every bit of a register)
            let shared_ok = readers.len() <= 1 || extra_pts <= 0;
            if ok && shared_ok && (extra_mcs < 0 || ties && extra_mcs == 0) {
                for (r, data, slots) in new {
                    let c = &mut d.cells[r];
                    c.data = data;
                    let mut it = slots.into_iter();
                    for slot in [&mut c.clk, &mut c.ce, &mut c.ar, &mut c.ap, &mut c.oe] {
                        *slot = it.next().unwrap();
                    }
                }
                d.cells.remove(i);
                rejected.remove(&name);
                progress = true;
            } else {
                rejected.insert(name);
            }
        }
        if !progress {
            break;
        }
    }
    // what stays is a buried node; the fitter must not collapse it either
    for c in d.cells.iter_mut() {
        if rejected.contains(&c.name) && c.node.is_none() {
            c.node = Some(0);
        }
    }
}

/// Macrocells a cell needs for a data cover: one, plus a cascade neighbour when the cover does
/// not fit the PTs its special functions leave free.
/// `f` with buried combinatorial nodes substituted recursively, or None if the cover grows beyond
/// `budget` products (the analysis view used by toggle recovery: Yosys/ABC leave the register's
/// own Q hidden inside multi-level logic).
/// Exact evaluation of covers through the buried combinatorial nodes with BDDs
/// (`biodivine-lib-bdd`): linear in size for carry and compare chains, where SOP flattening
/// grows exponentially (an up/down counter's carry-lookahead network). Leaves are the
/// signals that are not substitutable nodes (the same nodes [`flatten`] substitutes).
struct BddNet<'a> {
    d: &'a Design,
    vars: biodivine_lib_bdd::BddVariableSet,
    var_of: std::collections::BTreeMap<Signal, biodivine_lib_bdd::BddVariable>,
    sig_of: Vec<Signal>,
    memo: std::collections::BTreeMap<String, biodivine_lib_bdd::Bdd>,
    /// A BDD grew past [`BDD_NODES`]: the answer is given up (the variables are in sorted
    /// order, exponential for an adder whose operands' bits sort apart: a 24-bit accumulator took
    /// 25 s at bit 19, tripling per bit, 2026-11-29).
    blown: bool,
    /// The budget was just exceeded in the `sop` of the node being computed (not yet recorded).
    fresh_blow: bool,
    /// The nodes whose BDD exceeded the budget, shared by the nets of all cells: a BDD's size
    /// depends only on its function and the relative order of its variables, which is the same
    /// (sorted) in every net, so such a node exceeds it in every net, and a cell whose cone
    /// contains it gives up at once instead of rebuilding it (`acc32`'s bits 25 to 31 rebuilt
    /// the same node for 20 s each, 2026-11-30).
    blown_nodes: &'a std::cell::RefCell<std::collections::BTreeSet<String>>,
}

/// Nodes a [`BddNet`] BDD may have before its analysis is given up.
const BDD_NODES: usize = 1 << 18;

/// (A node with a keep mark is structure the front end gave on purpose, e.g. the carries of an
/// accumulator, spec F9.15: the analyses that flatten treat it as a signal. Flattened, such
/// carries are covers of hundreds of products; a 16-bit accumulator's toggle analysis took
/// minutes.)
fn substitutable<'a>(d: &'a Design, s: &Signal) -> Option<&'a Cell> {
    match s {
        Signal::Fb(n, false) => d.cell(n).filter(|c| !c.is_output && c.storage == Storage::Comb && c.oe.is_none() && c.node.is_none()),
        _ => None,
    }
}

impl<'a> BddNet<'a> {
    /// A net over the leaves reachable from `roots` (at most `max_vars` of them).
    fn new(
        d: &'a Design,
        roots: &[&Sop],
        max_vars: usize,
        blown_nodes: &'a std::cell::RefCell<std::collections::BTreeSet<String>>,
    ) -> Option<BddNet<'a>> {
        let mut leaves: std::collections::BTreeSet<Signal> = Default::default();
        let mut seen: std::collections::BTreeSet<String> = Default::default();
        let mut stack: Vec<Signal> = roots.iter().flat_map(|r| r.signals()).collect();
        while let Some(s) = stack.pop() {
            match substitutable(d, &s) {
                Some(c) => {
                    if seen.insert(c.name.clone()) {
                        stack.extend(c.data.signals());
                    }
                }
                None => {
                    leaves.insert(s);
                }
            }
            if leaves.len() > max_vars {
                return None;
            }
        }
        let sig_of: Vec<Signal> = leaves.into_iter().collect();
        let vars = biodivine_lib_bdd::BddVariableSet::new_anonymous(sig_of.len() as u16);
        let var_of = vars.variables().into_iter().zip(sig_of.iter().cloned()).map(|(v, s)| (s, v)).collect();
        Some(BddNet { d, vars, var_of, sig_of, memo: Default::default(), blown: false, fresh_blow: false, blown_nodes })
    }

    fn lit(&mut self, s: &Signal, pos: bool) -> biodivine_lib_bdd::Bdd {
        let b = match substitutable(self.d, s) {
            Some(c) => {
                let name = c.name.clone();
                if let Some(b) = self.memo.get(&name) {
                    b.clone()
                } else if self.blown_nodes.borrow().contains(&name) {
                    self.blown = true;
                    return self.vars.mk_false();
                } else {
                    let (data, low) = (c.data.clone(), c.active_low);
                    let mut b = self.sop(&data);
                    if std::mem::take(&mut self.fresh_blow) {
                        self.blown_nodes.borrow_mut().insert(name);
                        return self.vars.mk_false();
                    }
                    if low {
                        b = b.not();
                    }
                    self.memo.insert(name, b.clone());
                    b
                }
            }
            None => self.vars.mk_var(self.var_of[s]),
        };
        if pos {
            b
        } else {
            b.not()
        }
    }

    /// The BDD of `f` (false, with `blown` set, once a product or the sum exceeds
    /// [`BDD_NODES`]: the operations stop as soon as their result does, instead of building it
    /// first; `acc32`'s bit 24 built a product far beyond the budget for 20 s, 2026-11-30).
    fn sop(&mut self, f: &Sop) -> biodivine_lib_bdd::Bdd {
        use biodivine_lib_bdd::{op_function, Bdd};
        let mut acc = self.vars.mk_false();
        for p in &f.0 {
            let mut t = self.vars.mk_true();
            for (s, pos) in p {
                if self.blown {
                    return self.vars.mk_false();
                }
                let l = self.lit(s, *pos);
                match Bdd::binary_op_with_limit(BDD_NODES, &t, &l, op_function::and) {
                    Some(x) => t = x,
                    None => return self.blow(),
                }
            }
            match Bdd::binary_op_with_limit(BDD_NODES, &acc, &t, op_function::or) {
                Some(x) => acc = x,
                None => return self.blow(),
            }
        }
        acc
    }

    fn blow(&mut self) -> biodivine_lib_bdd::Bdd {
        self.blown = true;
        self.fresh_blow = true;
        self.vars.mk_false()
    }

    fn var(&self, s: &Signal) -> Option<biodivine_lib_bdd::Bdd> {
        self.var_of.get(s).map(|v| self.vars.mk_var(*v))
    }

    /// A small cover of `b` (greedy-optimised DNF, then made irredundant); None beyond `max`.
    /// The cover and the raw DNF's clause count (before minimisation).
    fn cover(&self, b: &biodivine_lib_bdd::Bdd, max: usize) -> Option<(Sop, usize)> {
        let dnf = b
            ._to_optimized_dnf(true, &|dnf: &[biodivine_lib_bdd::BddPartialValuation]| if dnf.len() > max { Err(()) } else { Ok(()) })
            .ok()?;
        let raw = dnf.len();
        let mut s = Sop::zero();
        for clause in dnf {
            s.push(clause.to_values().into_iter().map(|(v, val)| (self.sig_of[v.to_index()].clone(), val)).collect());
        }
        Some((s.minimize(), raw))
    }
}

/// Toggle function of a D flip-flop by BDDs (see [`BddNet`]), for next-state functions too
/// large to flatten: `T = D' ⊕ Q` with `D' = e·D + !e·Q`. None if it does not depend on Q or
/// has more than `max` products; with the raw DNF's size (`BddNet::cover`).
fn bdd_toggle(
    d: &Design,
    c: &Cell,
    max: usize,
    blown_nodes: &std::cell::RefCell<std::collections::BTreeSet<String>>,
) -> Option<(Sop, usize)> {
    let q = Signal::Fb(c.name.clone(), true);
    let one = Sop::one();
    let roots: Vec<&Sop> = [Some(&c.data), c.ce.as_ref(), Some(&one)].into_iter().flatten().collect();
    let mut net = BddNet::new(d, &roots, 96, blown_nodes)?;
    let qb = net.var(&q)?;
    let mut dn = net.sop(&c.data);
    if c.active_low {
        dn = dn.not();
    }
    if let Some(e) = &c.ce {
        let eb = net.sop(e);
        dn = eb.and(&dn).or(&eb.not().and(&qb));
    }
    let t = dn.xor(&qb);
    if net.blown || t.is_false() {
        return None;
    }
    net.cover(&t, max)
}

/// Whether `f`, with the combinatorial nodes substituted, depends on more than `max` signals:
/// the leaves (an upper bound) first; then, only if there are more than `max`, the exact support
/// from a BDD whose variables follow a depth-first visit of the logic (interleaving the bits of
/// comparators and carry chains, where a sorted order is exponential), given up (false) beyond
/// [`SUPPORT_BDD_NODES`] nodes.
fn support_exceeds(d: &Design, f: &Sop, max: usize) -> bool {
    let mut order: Vec<Signal> = vec![];
    let mut seen_leaf: std::collections::BTreeSet<Signal> = Default::default();
    let mut seen_node: std::collections::BTreeSet<String> = Default::default();
    // depth-first, products and literals in order
    fn visit(
        d: &Design,
        f: &Sop,
        order: &mut Vec<Signal>,
        leaves: &mut std::collections::BTreeSet<Signal>,
        nodes: &mut std::collections::BTreeSet<String>,
    ) {
        for p in &f.0 {
            for (s, _) in p {
                match substitutable(d, s) {
                    Some(c) => {
                        if nodes.insert(c.name.clone()) {
                            visit(d, &c.data, order, leaves, nodes);
                        }
                    }
                    None => {
                        if leaves.insert(s.clone()) {
                            order.push(s.clone());
                        }
                    }
                }
            }
        }
    }
    visit(d, f, &mut order, &mut seen_leaf, &mut seen_node);
    if order.len() <= max || order.len() > 512 {
        return false;
    }
    let vars = biodivine_lib_bdd::BddVariableSet::new_anonymous(order.len() as u16);
    let var_of: std::collections::BTreeMap<Signal, biodivine_lib_bdd::BddVariable> = order.iter().cloned().zip(vars.variables()).collect();
    let mut memo: std::collections::BTreeMap<String, biodivine_lib_bdd::Bdd> = Default::default();
    fn build(
        d: &Design,
        f: &Sop,
        vars: &biodivine_lib_bdd::BddVariableSet,
        var_of: &std::collections::BTreeMap<Signal, biodivine_lib_bdd::BddVariable>,
        memo: &mut std::collections::BTreeMap<String, biodivine_lib_bdd::Bdd>,
    ) -> Option<biodivine_lib_bdd::Bdd> {
        let mut acc = vars.mk_false();
        for p in &f.0 {
            let mut t = vars.mk_true();
            for (s, pos) in p {
                let b = match substitutable(d, s) {
                    Some(c) => match memo.get(&c.name) {
                        Some(b) => b.clone(),
                        None => {
                            let mut b = build(d, &c.data, vars, var_of, memo)?;
                            if c.active_low {
                                b = b.not();
                            }
                            memo.insert(c.name.clone(), b.clone());
                            b
                        }
                    },
                    None => vars.mk_var(var_of[s]),
                };
                t = t.and(&if *pos { b } else { b.not() });
                if t.size() > SUPPORT_BDD_NODES {
                    return None;
                }
            }
            acc = acc.or(&t);
            if acc.size() > SUPPORT_BDD_NODES {
                return None;
            }
        }
        Some(acc)
    }
    build(d, f, &vars, &var_of, &mut memo).is_some_and(|b| b.support_set().len() > max)
}

/// The size at which [`support_exceeds`] gives up on its BDD.
const SUPPORT_BDD_NODES: usize = 50_000;

fn flatten(d: &Design, f: &Sop, budget: usize) -> Option<Sop> {
    // a cover can never have less support than the function it is: when the fully substituted
    // function depends on more than MAX_SUPPORT signals, the substitution below is bound to fail
    // (at the latest after its last node), so say so at once (see support_exceeds)
    if f.signals().iter().any(|s| substitutable(d, s).is_some()) && support_exceeds(d, f, MAX_SUPPORT) {
        return None;
    }
    let mut f = f.clone();
    for _ in 0..64 {
        let node = f.signals().into_iter().find_map(|s| substitutable(d, &s).map(|c| (s.clone(), c)));
        let Some((s, c)) = node else { return Some(f) };
        let (fv, fnot) = if c.active_low { (c.data.complement(), c.data.minimize()) } else { (c.data.minimize(), c.data.complement()) };
        f = f.substitute(&s, &fv, &fnot).minimize();
        if f.0.len() > budget || f.support() > MAX_SUPPORT {
            return None;
        }
    }
    None
}

/// What toggle recovery found for one D flip-flop, independent of the product limit (the netlist
/// passes run once per `max_products`; this analysis once per search, see [`toggle_analysis`]).
#[derive(Clone, Debug)]
pub enum ToggleCand {
    /// From the flattened next state: T, its cost, and the cost of the cover it replaces.
    Flat { t: Sop, cost_t: usize, cost_deff: usize },
    /// From BDDs (the next state does not flatten): T, and the raw DNF's clause count.
    Bdd { t: Sop, raw: usize },
}

/// The limit-independent part of [`recover_toggles`] for every cell: the flattening and the BDD
/// toggle covers (extracted up to the longest chain, the largest limit any pass uses).
pub fn toggle_analysis(d: &Design) -> Vec<Option<ToggleCand>> {
    // The flattened D of a wide counter bit with a synchronous wrap is large (it contains the
    // complement of the wrap compare) even though its toggle function is one or two products,
    // so the analysis budget is much larger than any cell could ever use.
    // (silicon, 2026-11-24: with 64 the vblink counter kept a 4-level carry network and failed at
    // 66.6 MHz; with 1024 every bit but one became a 1-2 product T flip-flop.)
    let budget = 1024;
    let dbg = std::env::var_os("ATF15XX_FLOW_DEBUG").is_some();
    let blown_nodes = std::cell::RefCell::new(std::collections::BTreeSet::new());
    d.cells
        .iter()
        .map(|c| {
            if c.storage != Storage::Dff {
                return None;
            }
            let q = Signal::Fb(c.name.clone(), true);
            let qp = Sop(vec![vec![(q.clone(), true)]]);
            let qn = Sop(vec![vec![(q.clone(), false)]]);
            let data = if c.active_low { c.data.complement() } else { c.data.clone() };
            let t0 = std::time::Instant::now();
            let flat = flatten(d, &data, budget);
            let t_flat = t0.elapsed().as_secs_f64();
            let Some(dflat) = flat else {
                // too large as a cover (a carry-lookahead network): compute the toggle function
                // exactly with BDDs instead (R4, spec F9.8)
                let r = bdd_toggle(d, c, crate::capacity::MAX_CHAIN_PTS, &blown_nodes).map(|(t, raw)| ToggleCand::Bdd { t, raw });
                if dbg && r.is_none() {
                    eprintln!(
                        "toggles: {}: D does not flatten within {budget} products (BDD: no small T; flatten {t_flat:.2} s, BDD {:.2} s)",
                        c.name,
                        t0.elapsed().as_secs_f64() - t_flat
                    );
                }
                return r;
            };
            let deff = match &c.ce {
                Some(e) => {
                    let Some(e) = flatten(d, e, budget) else {
                        if dbg {
                            eprintln!("toggles: {}: CE does not flatten", c.name);
                        }
                        return None;
                    };
                    e.and(&dflat).or(&e.complement().and(&qp)).minimize()
                }
                None => dflat.clone(),
            };
            if !deff.signals().contains(&q) {
                if dbg {
                    eprintln!("toggles: {}: next state does not depend on Q: {:?}", c.name, deff.signals());
                }
                return None;
            }
            let d1 = deff.substitute(&q, &Sop::one(), &Sop::zero()).minimize();
            let d0 = deff.substitute(&q, &Sop::zero(), &Sop::one()).minimize();
            // t = q ? !d1 : d0
            let t = qp.and(&d1.complement()).or(&qn.and(&d0)).minimize();
            // T may read Q itself (the T sum has the register feedback like any PT), e.g. for a
            // synchronous load: T = load·(d ⊕ Q) + !load·carry
            if dbg {
                eprintln!("toggles: {}: D' {} products, T {} products", c.name, cost(&deff), cost(&t));
            }
            Some(ToggleCand::Flat { cost_t: cost(&t), cost_deff: cost(&deff), t })
        })
        .collect()
}

/// Turn D flip-flops into T flip-flops where the toggle function is cheaper (spec F9.5), with
/// the analysis of [`toggle_analysis`] (made on this design, before any conversion: a
/// conversion changes no other cell's analysis, which reads only combinatorial nodes).
pub fn apply_toggles(d: &mut Design, max_products: usize, analysis: &[Option<ToggleCand>]) -> usize {
    let mut n = 0;
    for (i, a) in analysis.iter().enumerate() {
        let Some(a) = a else { continue };
        let c = &d.cells[i];
        let limit = data_limit(&Cell { ce: None, ..c.clone() }, max_products);
        let t = match a {
            // compare with the flattened D (with the CE folded in); nodes of the given form cost
            // macrocells too, so the flattened cover is the fair comparison
            ToggleCand::Flat { t, cost_t, cost_deff } if *cost_t <= limit && cost_t < cost_deff => t,
            // a toggle function wider than a block's UIM inputs (a wide counter) is accepted:
            // factor_wide splits its products into a shared carry chain; as before, its raw
            // cover must fit the limit too (the extraction stopped beyond it)
            ToggleCand::Bdd { t, raw } if *raw <= limit && cost(t) <= limit => t,
            _ => continue,
        };
        let t = t.clone();
        let c = &mut d.cells[i];
        c.storage = Storage::Tff;
        c.data = t;
        c.active_low = false;
        c.ce = None;
        n += 1;
    }
    n
}

/// [`toggle_analysis`] and [`apply_toggles`] in one.
pub fn recover_toggles(d: &mut Design, max_products: usize) -> usize {
    let a = toggle_analysis(d);
    apply_toggles(d, max_products, &a)
}

/// Substitute the buried combinatorial nodes on the paths from `target` into `f` (nodes whose
/// transitive support contains `target`); other nodes stay literals. None if it grows beyond
/// `budget` products.
fn flatten_through(d: &Design, f: &Sop, target: &Signal, budget: usize) -> Option<Sop> {
    use std::collections::BTreeMap;
    let mut memo: BTreeMap<String, bool> = BTreeMap::new();
    fn reaches(d: &Design, n: &str, target: &Signal, memo: &mut BTreeMap<String, bool>, depth: usize) -> bool {
        if let Some(&r) = memo.get(n) {
            return r;
        }
        memo.insert(n.to_string(), false);
        let Some(c) = d.cell(n) else { return false };
        let mut r = false;
        if depth < 200 {
            for s in c.data.signals() {
                if &s == target {
                    r = true;
                    break;
                }
                if let Signal::Fb(m, false) = &s {
                    if is_node(d, m) && reaches(d, m, target, memo, depth + 1) {
                        r = true;
                        break;
                    }
                }
            }
        }
        memo.insert(n.to_string(), r);
        r
    }
    let mut f = f.clone();
    for _ in 0..256 {
        let next = f.signals().into_iter().find_map(|s| match &s {
            Signal::Fb(n, false) if is_node(d, n) && reaches(d, n, target, &mut memo, 0) => Some((s.clone(), d.cell(n).unwrap())),
            _ => None,
        });
        let Some((s, c)) = next else { return Some(f) };
        let (fv, fnot) = if c.active_low { (c.data.complement(), c.data.minimize()) } else { (c.data.minimize(), c.data.complement()) };
        f = f.substitute(&s, &fv, &fnot).minimize();
        if f.0.len() > budget || f.support() > MAX_SUPPORT {
            return None;
        }
    }
    None
}

fn is_node(d: &Design, n: &str) -> bool {
    d.cell(n).map_or(false, |c| !c.is_output && c.storage == Storage::Comb && c.oe.is_none())
}

/// Minimise `f` using `dc` as don't-care set: expand each product by dropping literals while it
/// stays inside `f + dc`, then drop products covered by others (the on-set `f·!dc` stays
/// covered: products are only ever enlarged within `f + dc`).
fn minimize_dc(f: &Sop, dc: &Sop) -> Sop {
    let off = f.or(dc).complement();
    let inside = |p: &Vec<(Signal, bool)>| Sop(vec![p.clone()]).and(&off).minimize().is_zero();
    let mut prods: Vec<Vec<(Signal, bool)>> = f.minimize().0;
    for p in prods.iter_mut() {
        let mut k = 0;
        while k < p.len() {
            let mut q = p.clone();
            q.remove(k);
            if inside(&q) {
                *p = q;
            } else {
                k += 1;
            }
        }
    }
    let on = f.and(&dc.complement()).minimize();
    // greedy irredundant cover of the on-set
    let mut keep: Vec<Vec<(Signal, bool)>> = prods.clone();
    let mut i = 0;
    while i < keep.len() {
        let mut rest = keep.clone();
        rest.remove(i);
        if on.and(&Sop(rest.clone()).complement()).minimize().is_zero() {
            keep = rest;
        } else {
            i += 1;
        }
    }
    Sop(keep).minimize()
}

/// Recover clock enables. Yosys' `dfflegalize` turns enables and synchronous resets into
/// multiplexers in front of a plain D flip-flop, which makes every bit of a shift register or
/// loadable register pay for the hold path. With `D0`/`D1` the cofactors of the next state on Q
/// (through the nodes between Q and D), Q is held where `!D0·D1`; if Q never toggles (`D0 → D1`),
/// `CE = D0 + !D1` and `D = D0` with the hold region as don't-care. A multi-product CE becomes a
/// buried node shared by every register with the same enable. A register is a candidate when
/// its D cover shrinks; a multi-product enable is used only when at least two registers share it. Returns the number of converted registers.
pub fn recover_enables(d: &mut Design, max_products: usize) -> usize {
    use std::collections::BTreeMap;
    let mut cand: Vec<(usize, Sop, Sop, usize)> = vec![]; // (cell, ce, new d, saved MCs)
    for (i, c) in d.cells.iter().enumerate() {
        if c.storage != Storage::Dff || c.ce.is_some() || c.active_low {
            continue;
        }
        let dbg = std::env::var_os("ATF15XX_FLOW_DEBUG").is_some();
        let q = Signal::Fb(c.name.clone(), true);
        let Some(df) = flatten_through(d, &c.data, &q, 64) else {
            if dbg {
                eprintln!("enables: {}: does not flatten", c.name)
            }
            continue;
        };
        if !df.signals().contains(&q) {
            if dbg {
                eprintln!("enables: {}: no Q in {:?}", c.name, df.signals())
            }
            continue;
        }
        let d1 = df.substitute(&q, &Sop::one(), &Sop::zero()).minimize();
        let d0 = df.substitute(&q, &Sop::zero(), &Sop::one()).minimize();
        if !d0.and(&d1.complement()).minimize().is_zero() {
            continue; // toggles somewhere: not an enable
        }
        let hold = d0.complement().and(&d1).minimize();
        if hold.is_zero() {
            continue;
        }
        let ce = hold.complement().minimize();
        let nd = minimize_dc(&d0, &hold);
        let mut probe = c.clone();
        probe.ce = Some(Sop(vec![vec![(Signal::Fb("ce".into(), false), true)]]));
        let old = mcs_for(c, &df);
        let new = mcs_for(&probe, &nd);
        if dbg {
            eprintln!("enables: {}: D {} -> {} products, CE {} products, MCs {old} -> {new}", c.name, cost(&df), cost(&nd), ce.0.len())
        }
        if cost(&nd) > data_limit(&probe, max_products) {
            continue;
        }
        // the given form still has its multiplexer nodes (inlined later), so compare covers
        if cost(&nd) >= cost(&df) && new >= old {
            continue;
        }
        cand.push((i, ce, nd, 1));
    }
    // group by enable function
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (k, (_, ce, _, _)) in cand.iter().enumerate() {
        groups.entry(format!("{:?}", ce.0)).or_default().push(k);
    }
    let mut n = 0;
    let mut new_nodes = vec![];
    for (_, ks) in groups {
        let ce = cand[ks[0]].1.clone();
        let single = ce.0.len() == 1;
        let saved: usize = ks.iter().map(|&k| cand[k].3).sum();
        if !(single && saved > 0 || !single && ks.len() > 1) {
            continue;
        }
        let ce_sop = if single {
            ce
        } else {
            let base = format!("{}_ce", d.cells[cand[ks[0]].0].name);
            let name = (0..).map(|k| format!("{base}{k}")).find(|x| d.cell_index(x).is_none()).unwrap();
            new_nodes.push(Cell {
                name: name.clone(),
                is_output: false,
                pin: None,
                node: Some(0),
                storage: Storage::Comb,
                data: ce,
                active_low: false,
                clk: None,
                ce: None,
                ar: None,
                ap: None,
                oe: None,
            });
            Sop(vec![vec![(Signal::Fb(name, false), true)]])
        };
        for &k in &ks {
            let (i, _, nd, _) = &cand[k];
            let c = &mut d.cells[*i];
            c.data = nd.clone();
            c.ce = Some(ce_sop.clone());
            n += 1;
        }
    }
    d.cells.extend(new_nodes);
    n
}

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
        assert_eq!((factor_wide(&mut d), split_large(&mut d, 10)), (0, 0));
        assert_eq!(d.cell("carry").unwrap().data.0.len(), 12);
        let mut d = build(false);
        assert!(factor_wide(&mut d) > 0);
        let mut d = build(false);
        assert!(split_large(&mut d, 10) > 0);
    }

    #[test]
    fn toggle_recovery_on_counter_bit() {
        // q2' = q2 ^ (q0 & q1)
        let data = Sop(vec![
            vec![lit("q2", true, true), lit("q0", true, false)],
            vec![lit("q2", true, true), lit("q1", true, false)],
            vec![lit("q2", true, false), lit("q0", true, true), lit("q1", true, true)],
        ]);
        let mut d = Design::default();
        d.cells.push(Cell {
            name: "q2".into(),
            is_output: true,
            pin: None,
            node: None,
            storage: Storage::Dff,
            data,
            active_low: false,
            clk: Some(Sop(vec![vec![(Signal::Pad("clk".into()), true)]])),
            ce: None,
            ar: None,
            ap: None,
            oe: None,
        });
        assert_eq!(recover_toggles(&mut d, 10), 1);
        assert_eq!(d.cells[0].storage, Storage::Tff);
        assert_eq!(d.cells[0].data.0.len(), 1);
        // with a clock enable: if (en) q <= ~q  ->  T = en
        let mut c = d.cells[0].clone();
        c.storage = Storage::Dff;
        c.data = Sop(vec![vec![lit("q2", true, false)]]);
        c.ce = Some(Sop(vec![vec![(Signal::Pad("en".into()), true)]]));
        d.cells[0] = c;
        assert_eq!(recover_toggles(&mut d, 10), 1);
        assert_eq!(d.cells[0].data, Sop(vec![vec![(Signal::Pad("en".into()), true)]]));
        assert!(d.cells[0].ce.is_none());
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

    #[test]
    fn collapse_keeps_nodes_beyond_the_support_bound() {
        // n = a0 & ... & a29 (30 inputs), y = n & b0 & ... & b9: inlining would need 40 inputs
        let n: Vec<(Signal, bool)> = (0..30).map(|i| (Signal::Pad(format!("a{i}")), true)).collect();
        let mut y: Vec<(Signal, bool)> = (0..10).map(|i| (Signal::Pad(format!("b{i}")), true)).collect();
        y.push((Signal::Fb("n".into(), false), true));
        let mut d = Design::default();
        d.cells.push(cell("n", Sop(vec![n])));
        let mut out = cell("y", Sop(vec![y]));
        out.is_output = true;
        d.cells.push(out);
        collapse_limited(&mut d, 10, true);
        assert!(d.cell("n").is_some(), "the 30-input node must stay a buried node");
        assert!(d.cell("y").unwrap().inputs().len() <= MAX_SUPPORT);
    }

    /// Block-sized groups (spec F9.8a): the toggle functions of a 48-bit counter with enable,
    /// `T_i = en·q0…q(i-1)`. The groups are runs of 16 neighbouring bits, hold registers only,
    /// and the top bit reads them side by side.
    #[test]
    fn counter_bits_in_block_sized_groups() {
        let en = (Signal::Pad("en".into()), true);
        let mut d = Design::default();
        for i in 0..48 {
            let mut p = vec![en.clone()];
            p.extend((0..i).map(|j| lit(&format!("q{j}"), true, true)));
            let mut s = Sop::zero();
            s.push(p);
            d.cells.push(Cell { storage: Storage::Tff, is_output: true, ..cell(&format!("q{i}"), s) });
        }
        assert_eq!(factor_groups(&mut d, 20, 16), 2);
        let members = |n: &str| -> Vec<String> { d.cell(n).unwrap().data.0[0].iter().map(|(s, _)| s.name().to_string()).collect() };
        let mut g0 = members("group0");
        g0.sort_by_key(|n| n[1..].parse::<usize>().unwrap());
        assert_eq!(g0, (0..16).map(|j| format!("q{j}")).collect::<Vec<_>>());
        let mut g1 = members("group1");
        g1.sort_by_key(|n| n[1..].parse::<usize>().unwrap());
        assert_eq!(g1, (16..32).map(|j| format!("q{j}")).collect::<Vec<_>>());
        // q47 reads en, both groups and q32…q46
        let top = &d.cell("q47").unwrap().data;
        assert_eq!(top.support(), 1 + 2 + 15);
        assert!(top.0[0].contains(&lit("group0", false, true)) && top.0[0].contains(&lit("group1", false, true)));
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
