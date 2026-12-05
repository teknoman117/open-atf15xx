//! The mapper (spec F11): which functions become cells.
//!
//! A netlist comes from the front end as small nodes (gates, the pieces of words). A cell of
//! the target ([`arch::PlaArch`]) holds far more than a gate: a sum of product terms over any
//! of its block's inputs. The mapper chooses a *cover*: a set of nodes that become cells, each
//! with a *cut* (the signals it reads) through the nodes it absorbs, such that the cells are
//! few and the paths through them short. It is the one place where that trade is made:
//!
//! 1. **Cuts** ([`Mapper::new`]). For every node, in topological order, the cuts that merging
//!    its fanins' cuts gives, each with the function of the node over the cut's leaves as two
//!    covers (the function's and its complement's): by truth table and irredundant cover
//!    ([`tt`]) up to [`tt::MAX_VARS`] leaves, by composing the fanins' covers ([`cover`])
//!    beyond. A cut is as wide as a block's inputs allow; what bounds it is its product terms.
//! 2. **Cost** of a cut as a cell: the product terms of the cheaper of its modes (either
//!    polarity; for a register also the toggle function of a T flip-flop), the cell's special
//!    product terms, and from them the cells it takes and the delay expansion adds, all read
//!    off the architecture.
//! 3. **Delay**: arrival times in ns in two classes, paths from registers and paths from pins
//!    (a fit is ranked by its register-to-register period and its pin-to-pin delay, spec
//!    F8.7; a path from a pin to a register is in neither).
//! 4. **Cover for a delay bound** ([`Mapper::map`]): the fastest cover's delay is the lowest
//!    bound; for a bound, required times from the endpoints, then per node the cut of least
//!    area among those that arrive in time, by area flow and then by exact local area.
//!    Sweeping the bound gives the trade-off between cells and delay, one mapping per point.
//!
//! The result of a mapping is a netlist again ([`Design`]): the cover's cells with their
//! functions over their cuts, the nodes it absorbed gone.

pub mod arch;
pub mod check;
pub mod choices;
pub mod cover;
pub mod tt;

use crate::logic::{Signal, Sop};
use crate::netlist::{Design, Storage};
use arch::PlaArch;
use cover::{Cover, Cube};
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// What a mapping is asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct MapOptions {
    /// Product terms a cell may have, expansion included (at most the architecture's).
    pub max_terms: usize,
    /// Leaves a cut may have (at most 64, and at most a block's inputs).
    pub max_inputs: usize,
    /// Cuts kept per node.
    pub cuts: usize,
    /// Registers may become T flip-flops.
    pub toggles: bool,
    /// Nodes that stay cells (the design's kept nodes).
    pub keep: Vec<String>,
    /// Nodes behind registers may become registers in front of them (spec F11.5).
    pub retime: bool,
    /// The XOR term also on cuts of more leaves than a truth table has (spec F11.4). Off by
    /// default: measured on the RTL tests (2026-12-03) 4 runs better, 6 worse.
    pub wide_xor: bool,
}

impl MapOptions {
    pub fn for_arch(a: &PlaArch) -> MapOptions {
        MapOptions {
            max_terms: a.max_terms(),
            max_inputs: a.block_inputs.min(36),
            cuts: 16,
            toggles: a.t_flip_flop,
            keep: vec![],
            retime: true,
            wide_xor: false,
        }
    }
}

/// A mapping: the netlist of one cover, and what the mapper expects of it.
#[derive(Clone, Debug)]
pub struct Mapping {
    pub design: Design,
    /// Cells of the cover, and the cells expansion takes beside them.
    pub cells: usize,
    pub helpers: usize,
    /// Nodes built as foldbacks, and cells whose sums foldbacks factor.
    pub folds: usize,
    pub factored: usize,
    /// The cover's area in cells ([`PlaArch::area`] of every cell, at the mapping's weight).
    pub area: f64,
    /// The delay the mapper expects (ns): the longer of the register-to-register period and
    /// the pin-to-pin delay.
    pub delay: f64,
    /// Registers made T flip-flops, registers given a clock enable, nodes absorbed.
    pub toggles: usize,
    pub enables: usize,
    /// Nodes made registers that compute them a clock earlier, and registers that nothing
    /// reads any more, left out.
    pub retimed: usize,
    pub dropped: usize,
    pub absorbed: usize,
}

/// Covers of truth tables met before: (variables, table) -> its cover and its complement's.
type Memo = FxHashMap<(u8, tt::Tt), Arc<(Option<Cover>, Option<Cover>)>>;

const NEVER: f64 = f64::NEG_INFINITY;
/// Arrival times of a signal: on paths from registers, on paths from pins.
type Arr = [f64; 2];

fn later(a: Arr, b: Arr) -> Arr {
    [a[0].max(b[0]), a[1].max(b[1])]
}
fn plus(a: Arr, d: f64) -> Arr {
    [a[0] + d, a[1] + d]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// The function on the sum (a combinatorial cell, a D flip-flop, a latch).
    Data,
    /// The toggle function on the sum of a T flip-flop.
    Toggle,
    /// One leaf on the cell's XOR term, the rest of the function on the sum.
    Xor,
    /// A register with a clock enable: where the next state is the state the enable is off,
    /// and the data (or the toggle function) is free there.
    Enable,
}

/// A register's function with a clock enable ([`Mode::Enable`]).
#[derive(Clone, Debug)]
struct Enable {
    /// The enable: one product of the leaves.
    ce: Cube,
    /// The cover is the toggle function's (a T flip-flop), not the data's.
    toggle: bool,
    cover: Arc<Cover>,
    /// The cover is the complement's.
    low: bool,
}

#[derive(Clone, Debug)]
struct Cut {
    /// Signal ids, sorted.
    leaves: Vec<u32>,
    /// Covers of the node's value over the leaves and of its complement (none: over the cap).
    pos: Option<Arc<Cover>>,
    neg: Option<Arc<Cover>>,
    /// The same for the toggle function `value ⊕ Q` (registers that may become T flip-flops).
    tog: Option<(Arc<Cover>, Option<Arc<Cover>>)>,
    /// With a leaf on the XOR term ([`Mode::Xor`]): the leaf's index, and the covers of `g`
    /// and of its complement, where the value is `g ⊕ leaf`.
    xor: Option<(u8, Arc<(Option<Cover>, Option<Cover>)>)>,
    enable: Option<Enable>,
    /// Product terms as a cell (the special ones included) in its cheaper mode; `usize::MAX`
    /// if it cannot be a cell.
    terms: usize,
    mode: Mode,
    /// The node can be a foldback with this cut: its value or its complement is one product.
    fold: Option<FoldKind>,
    /// With its sum factored by foldbacks (as the product-term planner does, spec F4.6a): the
    /// product terms left (the special ones included) and the foldbacks used.
    factored: Option<(usize, usize)>,
    /// A retimed cut: the register it copies clock and reset from (a cell's index), and
    /// whether the new register stores the complement (the covers are the stored value's).
    retime: Option<(usize, bool)>,
}

/// How a node is a foldback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FoldKind {
    /// Its value is the complement of one product: the foldback is the node.
    Nand,
    /// Its value is one product: the foldback is its complement, and its readers read that
    /// (a reader of the node itself reads the product's signals).
    And,
}

/// A cover factored by foldbacks for a cell with `free` terms ([`cover::factor`]): `mine` (the
/// cover of the chosen polarity) or, if that still does not fit and `other` (the other
/// polarity's) factors to fewer products, `other`, as the product-term planner chooses
/// (`Planner::factor_sum`). The sum (variables from `n` up are its foldbacks), the foldbacks'
/// products, and whether it is `other`'s.
fn factored_cover(mine: &Cover, other: Option<&Cover>, n: usize, free: usize) -> Option<(Cover, Vec<Cube>, bool)> {
    let a = cover::factor(mine, n, free)?;
    if a.0.len() > free {
        if let Some(b) = other.filter(|o| !o.is_empty() && !o.iter().any(|c| c.care == 0)).and_then(|o| cover::factor(o, n, free)) {
            if b.0.len() < a.0.len() {
                return Some((b.0, b.1, true));
            }
        }
    }
    Some((a.0, a.1, false))
}

/// The cover of a cut's mode that foldbacks may factor, the other polarity's (where the sum may
/// have either), and whether the first is the complement's.
fn factor_choice<'c>(
    mode: Mode,
    pos: Option<&'c Cover>,
    neg: Option<&'c Cover>,
    tog: Option<&'c Cover>,
    enable: Option<&'c Enable>,
    invert: bool,
) -> Option<(&'c Cover, Option<&'c Cover>, bool)> {
    match mode {
        Mode::Data => match (pos, neg) {
            (Some(p), Some(ng)) if invert && ng.len() < p.len() => Some((ng, Some(p), true)),
            (Some(p), ng) => Some((p, ng.filter(|_| invert), false)),
            (None, Some(ng)) if invert => Some((ng, None, true)),
            _ => None,
        },
        Mode::Toggle => tog.map(|t| (t, None, false)),
        Mode::Enable => enable.map(|e| (&*e.cover, None, e.low)),
        Mode::Xor => None,
    }
}

/// Nodes a decision diagram of [`bdd_covers`] may have.
const BDD_NODES: usize = 5_000;

/// The covers of a wide function by a decision diagram (`biodivine-lib-bdd`): the sum `local`
/// of products of the signals `fanins`, each `covers[i]` over the `n` leaves; the cover of the
/// function and of its complement, each none over `cap` cubes or if a diagram outgrows
/// [`BDD_NODES`] (the variables are in the leaves' order, which is no order chosen for the
/// function: a compare of two words does).
fn bdd_covers(
    local: &[Vec<(u32, bool)>],
    fanins: &[u32],
    covers: &[(Option<Cover>, Option<Cover>)],
    n: usize,
    cap: usize,
) -> (Option<Cover>, Option<Cover>) {
    use biodivine_lib_bdd::{op_function, Bdd, BddPartialValuation, BddVariableSet};
    let set = BddVariableSet::new_anonymous(n as u16);
    let vars = set.variables();
    let and = |a: &Bdd, b: &Bdd| Bdd::binary_op_with_limit(BDD_NODES, a, b, op_function::and);
    let or = |a: &Bdd, b: &Bdd| Bdd::binary_op_with_limit(BDD_NODES, a, b, op_function::or);
    let of_cover = |c: &Cover| -> Option<Bdd> {
        let mut sum = set.mk_false();
        for q in c {
            let mut values = BddPartialValuation::empty();
            let mut care = q.care;
            while care != 0 {
                let i = care.trailing_zeros() as usize;
                care &= care - 1;
                values.set_value(vars[i], q.val >> i & 1 == 1);
            }
            sum = or(&sum, &set.mk_conjunctive_clause(&values))?;
        }
        Some(sum)
    };
    let build = || -> Option<Bdd> {
        let fts: Vec<Bdd> = covers
            .iter()
            .map(|(p, ng)| match (p, ng) {
                (Some(p), _) => of_cover(p),
                (None, Some(ng)) => of_cover(ng).map(|b| b.not()),
                (None, None) => None,
            })
            .collect::<Option<_>>()?;
        let fi = |s: u32| fanins.binary_search(&s).expect("a fanin");
        let mut f = set.mk_false();
        for p in local {
            let mut t = set.mk_true();
            for &(s, val) in p {
                let l = &fts[fi(s)];
                t = if val { and(&t, l)? } else { and(&t, &l.not())? };
            }
            f = or(&f, &t)?;
        }
        Some(f)
    };
    let Some(f) = build() else { return (None, None) };
    let cover = |b: &Bdd| -> Option<Cover> {
        let dnf = b._to_optimized_dnf(true, &|d: &[BddPartialValuation]| if d.len() > cap { Err(()) } else { Ok(()) }).ok()?;
        let cubes: Cover = dnf
            .into_iter()
            .map(|clause| {
                let mut q = Cube::ONE;
                for (v, val) in clause.to_values() {
                    q.care |= 1 << v.to_index();
                    q.val |= (val as u64) << v.to_index();
                }
                q
            })
            .collect();
        Some(cover::tidy(cubes)).filter(|c| c.len() <= cap)
    };
    (cover(&f), cover(&f.not()))
}

/// The toggle function `f ⊕ leaf q` of a wide function by a decision diagram: its cover and
/// its complement's (none over `cap` cubes), from the cover `pos` of `f`.
fn bdd_toggle(pos: &Cover, q: usize, n: usize, cap: usize) -> Option<(Cover, Option<Cover>)> {
    use biodivine_lib_bdd::{op_function, Bdd, BddPartialValuation, BddVariableSet};
    let set = BddVariableSet::new_anonymous(n as u16);
    let vars = set.variables();
    let mut f = set.mk_false();
    for c in pos {
        let mut values = BddPartialValuation::empty();
        let mut care = c.care;
        while care != 0 {
            let i = care.trailing_zeros() as usize;
            care &= care - 1;
            values.set_value(vars[i], c.val >> i & 1 == 1);
        }
        f = Bdd::binary_op_with_limit(BDD_NODES, &f, &set.mk_conjunctive_clause(&values), op_function::or)?;
    }
    let t = Bdd::binary_op_with_limit(BDD_NODES, &f, &set.mk_var(vars[q]), op_function::xor)?;
    let cover = |b: &Bdd| -> Option<Cover> {
        let dnf = b._to_optimized_dnf(true, &|d: &[BddPartialValuation]| if d.len() > cap { Err(()) } else { Ok(()) }).ok()?;
        let cubes: Cover = dnf
            .into_iter()
            .map(|clause| {
                let mut x = Cube::ONE;
                for (v, val) in clause.to_values() {
                    x.care |= 1 << v.to_index();
                    x.val |= (val as u64) << v.to_index();
                }
                x
            })
            .collect();
        Some(cover::tidy(cubes)).filter(|c| c.len() <= cap)
    };
    Some((cover(&t)?, cover(&t.not())))
}

/// Which retimed cuts a selection may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ret {
    No,
    /// Those of the enumeration ([`Mapper::retimed_cuts`]).
    Enumerated,
    /// Those through the covers too ([`Mapper::retime_through`]).
    Through,
}

/// How a node of the cover is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    /// A cell with its sum as it is; more terms than a cell's come by expansion.
    Cell,
    /// A cell with its sum factored by foldbacks.
    Factored,
    /// A foldback.
    Fold,
    /// A register that computes the node's value a clock earlier (a cut of the node's
    /// [`Node::retimed`]).
    Retimed,
}

const STYLES: [Style; 3] = [Style::Cell, Style::Factored, Style::Fold];

struct Node {
    comb: bool,
    /// Not in the cover unless a cell reads it.
    free: bool,
    /// Readers may absorb it.
    through: bool,
    /// The cell's value is the complement of its data.
    low: bool,
    special: usize,
    /// A D flip-flop whose clock enable the mapper may choose (none given, not inverted).
    may_enable: bool,
    /// One product term may go on the cell's XOR (not a T flip-flop's: its Q is there).
    xor_ok: bool,
    /// Its data as products of (signal id, polarity).
    local: Vec<Vec<(u32, bool)>>,
    fanins: Vec<u32>,
    /// Signal id of its own Q (registers whose data reads it, for the toggle function).
    q: Option<u32>,
    may_toggle: bool,
    /// May be built as a foldback (given a cut whose complement is one product).
    may_fold: bool,
    is_output: bool,
    cuts: Vec<Cut>,
    /// Readers among the nodes' data.
    fanout: usize,
    /// A register others can be retimed over: a D flip-flop without clock enable or preset;
    /// its clock and reset as an index (registers with the same index have the same).
    clock: Option<u32>,
    /// A combinatorial node that may become a register (not a pin's, not kept by number).
    may_retime: bool,
    /// Its retimed cuts (spec F11.5): over the leaves of its registers' data.
    retimed: Vec<Cut>,
    /// How many of them the enumeration made (the first; the others are through a cover).
    enumerated: usize,
    /// Structural choices (spec F11.3a): signal ids of combinatorial nodes whose value is this
    /// node's (a register's: its next state); its cuts include theirs.
    alts: Vec<u32>,
}

/// The cuts of a netlist for an architecture; [`Mapper::map`] covers it for a delay bound.
pub struct Mapper<'a> {
    d: &'a Design,
    arch: PlaArch,
    opts: MapOptions,
    sigs: Vec<Signal>,
    /// Signal id -> the combinatorial node that drives it.
    driver: Vec<Option<usize>>,
    /// Signal id -> arrival of a signal no node drives.
    source: Vec<Arr>,
    nodes: Vec<Node>,
    /// Combinatorial nodes in topological order, then the others.
    order: Vec<usize>,
    /// Foldback signals of the netlist: signal id -> the signals its product reads.
    fold_reads: FxHashMap<u32, Vec<u32>>,
    /// Signal id of a register's Q -> the register.
    reg_of: Vec<Option<usize>>,
    /// (test hook) no factored sums.
    no_factored: bool,
    /// Some retimed cut reads the node itself or a node behind it ([`Mapper::retime_through`]):
    /// arrivals are then not final after one pass in order ([`Mapper::settle`]).
    looped: bool,
    /// (profile, `ATF15XX_FLOW_DEBUG`) seconds in: narrow covers, wide covers, diagrams,
    /// retimed cuts; and the calls of each.
    spent: std::cell::RefCell<[(f64, usize); 4]>,
}

/// One selection: per node its cut, how it is built, the arrival of its value where it is used
/// next ([`Mapper::variant`]), its foldback level and its area flow.
struct Sel {
    cut: Vec<usize>,
    style: Vec<Style>,
    out: Vec<Arr>,
    /// A retimed node's own endpoint: the arrival at its register's D input plus the setup.
    end: Vec<f64>,
    level: Vec<u8>,
    flow: Vec<f64>,
    /// A retimed cut may be taken while a node it reads has no arrival yet (the search of
    /// [`Mapper::fastest`], which starts from every node as early as it can be).
    hopeful: bool,
}

/// What a mapping pays, in cells, for what a device has little of. A fit that fails for one of
/// them is mapped again at a higher price.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prices {
    /// A cell or term that expansion takes (see [`PlaArch::area`]): 1 at its full cost, less
    /// where the neighbours have terms to spare.
    pub helper: f64,
    /// A foldback; none: no node becomes one.
    pub fold: Option<f64>,
    /// A leaf of a cell's cut beyond half a block's inputs (0: none). A block's cells share
    /// its inputs; cells that each read most of them leave the placement no way to route
    /// (spec F11.9: the price after a fit failed for that).
    pub input: f64,
}

impl Prices {
    /// Helpers at their full cost, no foldbacks.
    pub const PLAIN: Prices = Prices { helper: 1.0, fold: None, input: 0.0 };
}

impl<'a> Mapper<'a> {
    /// Enumerate the cuts of `d` (see the module documentation).
    pub fn new(d: &'a Design, arch: &PlaArch, opts: &MapOptions) -> Mapper<'a> {
        let mut opts = opts.clone();
        // (a test hook for finding which mode or style a result comes from:
        // ATF15XX_MAP_OFF=toggle,enable,xor,fold,factored,retime takes them out)
        let off = std::env::var("ATF15XX_MAP_OFF").unwrap_or_default();
        let off = |what: &str| off.split(',').any(|x| x == what);
        let mut reduced = arch.clone();
        reduced.t_flip_flop &= !off("toggle");
        reduced.clock_enable &= !off("enable");
        reduced.xor_term &= !off("xor");
        if off("fold") && off("factored") {
            reduced.foldback = None;
        }
        opts.retime &= !off("retime");
        opts.toggles &= !off("toggle");
        let (no_fold, no_factored) = (off("fold"), off("factored"));
        let arch = &reduced;
        opts.max_terms = opts.max_terms.min(arch.max_terms());
        opts.max_inputs = opts.max_inputs.min(64).min(arch.block_inputs);
        // signal ids in the signals' own order (not the cells': the result must not depend on
        // the order the front end lists cells in, spec F9.13)
        let mut sigs: Vec<Signal> = d.cells.iter().flat_map(|c| c.data.signals()).collect();
        for p in d.folds.values() {
            sigs.extend(p.iter().map(|(s, _)| s.clone()));
        }
        for c in &d.cells {
            if c.storage == Storage::Dff {
                sigs.push(Signal::Fb(c.name.clone(), true));
            }
        }
        for alts in d.choices.values() {
            sigs.extend(alts.iter().map(|a| Signal::Fb(a.clone(), false)));
        }
        sigs.sort();
        sigs.dedup();
        let id_of: FxHashMap<&Signal, u32> = sigs.iter().enumerate().map(|(i, s)| (s, i as u32)).collect();
        let index: FxHashMap<&str, usize> = d.cells.iter().enumerate().map(|(i, c)| (c.name.as_str(), i)).collect();
        // nodes that must stay: read by a special function or by a foldback of the netlist
        let mut forced: Vec<bool> = vec![false; d.cells.len()];
        let mut mark = |s: &Signal| {
            if let Signal::Fb(n, _) = s {
                if let Some(&i) = index.get(n.as_str()) {
                    forced[i] = true;
                }
            }
        };
        for c in &d.cells {
            for g in [&c.clk, &c.ce, &c.ar, &c.ap, &c.oe].into_iter().flatten() {
                g.signal_refs().into_iter().for_each(&mut mark);
            }
        }
        for p in d.folds.values() {
            p.iter().for_each(|(s, _)| mark(s));
        }
        let single_pad = |s: &Option<Sop>| s.as_ref().is_some_and(|x| matches!(x.single_literal(), Some((Signal::Pad(_), _))));
        // the clocks and resets of the registers others can be retimed over
        let mut clocks: Vec<(&Sop, &Option<Sop>)> = vec![];
        let mut nodes: Vec<Node> = d
            .cells
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let comb = c.storage == Storage::Comb;
                let kept = c.is_output || c.node.is_some() || c.oe.is_some() || c.pin.is_some() || forced[i] || opts.keep.contains(&c.name);
                let special = usize::from(c.clk.is_some() && !single_pad(&c.clk))
                    + usize::from(c.ce.is_some())
                    + usize::from(c.ar.is_some() && !single_pad(&c.ar))
                    + usize::from(c.ap.is_some())
                    + usize::from(c.oe.as_ref().is_some_and(|x| x.single_literal().is_none() && !x.is_one()));
                let local: Vec<Vec<(u32, bool)>> = c.data.0.iter().map(|p| p.iter().map(|(s, v)| (id_of[s], *v)).collect()).collect();
                let mut fanins: Vec<u32> = local.iter().flatten().map(|l| l.0).collect();
                fanins.sort_unstable();
                fanins.dedup();
                let q = id_of.get(&Signal::Fb(c.name.clone(), true)).copied();
                let clock = (c.storage == Storage::Dff && c.ce.is_none() && c.ap.is_none()).then_some(()).and(c.clk.as_ref()).map(|clk| {
                    let key = (clk, &c.ar);
                    let at = clocks.iter().position(|x| *x == key).unwrap_or_else(|| {
                        clocks.push(key);
                        clocks.len() - 1
                    });
                    at as u32
                });
                Node {
                    comb,
                    // (with retiming a buried register is in the cover only while something
                    // reads it)
                    free: !kept && (comb || (opts.retime && c.storage != Storage::Latch)),
                    through: comb && c.node.is_none() && !opts.keep.contains(&c.name) && !d.opaque.contains(&c.name),
                    low: c.active_low,
                    special,
                    xor_ok: arch.xor_term && matches!(c.storage, Storage::Comb | Storage::Dff),
                    may_enable: arch.clock_enable && c.storage == Storage::Dff && c.ce.is_none() && !c.active_low,
                    local,
                    fanins,
                    q,
                    may_toggle: opts.toggles && arch.t_flip_flop && c.storage == Storage::Dff && !c.active_low,
                    may_fold: arch.foldback.is_some()
                        && !no_fold
                        && comb
                        && !c.is_output
                        && c.pin.is_none()
                        && c.oe.is_none()
                        && !opts.keep.contains(&c.name)
                        && (c.node.is_none() || d.fold_hints.contains(&c.name)),
                    is_output: c.is_output,
                    cuts: vec![],
                    fanout: 0,
                    clock,
                    may_retime: opts.retime
                        && comb
                        && !c.is_output
                        && c.pin.is_none()
                        && c.oe.is_none()
                        && !opts.keep.contains(&c.name)
                        && matches!(c.node, None | Some(0)),
                    retimed: vec![],
                    enumerated: 0,
                    alts: vec![],
                }
            })
            .collect();
        let mut driver: Vec<Option<usize>> = vec![None; sigs.len()];
        let mut reg_of: Vec<Option<usize>> = vec![None; sigs.len()];
        let mut source: Vec<Arr> = vec![[NEVER, NEVER]; sigs.len()];
        let dl = &arch.delays;
        for (k, s) in sigs.iter().enumerate() {
            match s {
                Signal::Pad(_) => source[k] = [NEVER, dl.pin_in],
                Signal::Fb(n, true) => {
                    source[k] = [dl.reg_out, NEVER];
                    reg_of[k] = index.get(n.as_str()).copied().filter(|&i| !nodes[i].comb);
                }
                Signal::Fb(n, false) => match index.get(n.as_str()) {
                    Some(&i) if nodes[i].comb => driver[k] = Some(i),
                    // the combinatorial feedback of a registered cell: from both
                    _ => source[k] = [dl.reg_out, dl.pin_in],
                },
                Signal::Fold(_) => {}
            }
        }
        let fold_reads: FxHashMap<u32, Vec<u32>> = d
            .folds
            .iter()
            .filter_map(|(key, p)| Some((*id_of.get(&Signal::Fold(key.clone()))?, p.iter().map(|(s, _)| id_of[s]).collect())))
            .collect();
        for i in 0..nodes.len() {
            for &f in &nodes[i].fanins.clone() {
                if let Some(u) = driver[f as usize].or(reg_of[f as usize]) {
                    nodes[u].fanout += 1;
                }
            }
        }
        // the structural choices: each alternative a free combinatorial node, read through the
        // node it stands for
        for (name, alts) in &d.choices {
            let Some(&v) = index.get(name.as_str()) else { continue };
            for a in alts {
                let sig = id_of[&Signal::Fb(a.clone(), false)];
                if let Some(u) = driver[sig as usize].filter(|&u| nodes[u].free && nodes[u].through && u != v) {
                    nodes[v].alts.push(sig);
                    nodes[u].fanout += 1;
                }
            }
        }
        // topological order of the combinatorial nodes; a cycle (a latch built of gates) is
        // broken at the node that closes it: nobody looks through it, and it arrives as a pin
        let n = nodes.len();
        let deps = |v: usize, nodes: &[Node], driver: &[Option<usize>]| -> Vec<usize> {
            let mut out = vec![];
            let mut todo: Vec<u32> = nodes[v].fanins.iter().chain(&nodes[v].alts).copied().collect();
            let mut seen_folds: Vec<u32> = vec![];
            while let Some(s) = todo.pop() {
                if let Some(u) = driver[s as usize] {
                    out.push(u);
                } else if let Some(r) = fold_reads.get(&s) {
                    if !seen_folds.contains(&s) {
                        seen_folds.push(s);
                        todo.extend(r);
                    }
                }
            }
            out.sort_unstable();
            out.dedup();
            out
        };
        let mut state = vec![0u8; n];
        let mut order: Vec<usize> = Vec::with_capacity(n);
        for root in 0..n {
            if !nodes[root].comb || state[root] != 0 {
                continue;
            }
            // iterative depth-first search: (node, its dependencies, the next one to visit)
            let mut stack: Vec<(usize, Vec<usize>, usize)> = vec![(root, deps(root, &nodes, &driver), 0)];
            state[root] = 1;
            while let Some((v, dv, k)) = stack.last_mut() {
                if *k < dv.len() {
                    let u = dv[*k];
                    *k += 1;
                    match state[u] {
                        0 => {
                            state[u] = 1;
                            let du = deps(u, &nodes, &driver);
                            stack.push((u, du, 0));
                        }
                        1 => {
                            // `u` is on the stack: the edge closes a cycle
                            nodes[u].through = false;
                            nodes[u].free = false;
                            nodes[u].may_fold = false;
                            nodes[u].may_retime = false;
                            for k in 0..driver.len() {
                                if driver[k] == Some(u) {
                                    driver[k] = None;
                                    source[k] = [NEVER, dl.pin_in];
                                }
                            }
                        }
                        _ => {}
                    }
                } else {
                    state[*v] = 2;
                    order.push(*v);
                    stack.pop();
                }
            }
        }
        order.extend((0..n).filter(|&i| !nodes[i].comb));
        let mut m = Mapper {
            d,
            arch: arch.clone(),
            opts,
            sigs,
            driver,
            source,
            nodes,
            order,
            fold_reads,
            reg_of,
            no_factored,
            looped: false,
            spent: Default::default(),
        };
        m.enumerate();
        m
    }

    /// Arrival of signal `s` at a block's inputs, by the arrivals `out` of the nodes' values.
    fn leaf_arr(&self, s: u32, out: &[Arr]) -> Arr {
        match self.driver[s as usize] {
            Some(u) => out[u],
            None => match self.fold_reads.get(&s) {
                // a foldback of the netlist: its product's signals, through the foldback (the
                // reader adds the interconnect once, as the foldback's own term does)
                Some(r) => plus(r.iter().fold([NEVER, NEVER], |a, &x| later(a, self.leaf_arr(x, out))), self.arch.delays.foldback),
                None => self.source[s as usize],
            },
        }
    }

    /// Delay through a cell with `terms` product terms.
    fn cell_delay(&self, terms: usize) -> f64 {
        let dl = &self.arch.delays;
        dl.route + dl.array + self.arch.expand_delay(terms)
    }

    /// Area of a cut of node `v` as a cell, with expansion weighed by `weight`. A cut that
    /// cannot be a cell (more terms than a cell has: only ever a node's own function, which
    /// the passes behind the mapper split) counts as the cells its terms would fill.
    fn cut_area(&self, c: &Cut, weight: f64) -> f64 {
        if c.terms == usize::MAX {
            return f64::INFINITY;
        }
        self.arch.area(c.terms, weight).unwrap_or_else(|| c.terms.div_ceil(self.arch.cell_terms) as f64)
    }

    /// [`Mapper::cut_area`] at `prices`, its leaves' price included.
    fn priced_area(&self, c: &Cut, prices: &Prices) -> f64 {
        self.cut_area(c, prices.helper) + self.input_price(c, prices)
    }

    /// What a cut's leaves cost at `prices` (see [`Prices::input`]).
    fn input_price(&self, c: &Cut, prices: &Prices) -> f64 {
        prices.input * c.leaves.len().saturating_sub(self.arch.block_inputs / 2) as f64
    }

    fn enumerate(&mut self) {
        let mut memo: Memo = FxHashMap::default();
        // arrivals and area flows of the best cuts so far, to rank the cuts by
        let mut out: Vec<Arr> = vec![[NEVER, NEVER]; self.nodes.len()];
        let mut flow: Vec<f64> = vec![0.0; self.nodes.len()];
        let comb_out = self.arch.delays.comb_out;
        for oi in 0..self.order.len() {
            let v = self.order[oi];
            let cuts = self.cuts_of(v, &out, &flow, &mut memo);
            // the node's arrival and flow by its best cuts (as cells)
            let mut best_key = f64::INFINITY;
            let mut best_flow = f64::INFINITY;
            for c in cuts.iter() {
                let Some((d, area)) = self.as_cell(c) else { continue };
                let at = c.leaves.iter().fold([NEVER, NEVER], |a, &l| later(a, self.leaf_arr(l, &out)));
                let a = plus(at, d + if self.nodes[v].comb { comb_out } else { 0.0 });
                let f = area + self.leaf_flow(&c.leaves, &flow);
                if self.key(a) < best_key {
                    best_key = self.key(a);
                    out[v] = a;
                }
                best_flow = best_flow.min(f);
            }
            flow[v] = if best_flow.is_finite() { best_flow } else { 1.0 };
            self.nodes[v].cuts = cuts;
        }
        // the retimed cuts, once every register has its cuts
        let mut at = vec![0usize; self.nodes.len()];
        for (k, &v) in self.order.iter().enumerate() {
            at[v] = k;
        }
        for oi in 0..self.order.len() {
            let v = self.order[oi];
            if self.nodes[v].may_retime {
                let t0 = std::time::Instant::now();
                self.nodes[v].retimed = self.retimed_cuts(v, &at, &mut memo);
                self.nodes[v].enumerated = self.nodes[v].retimed.len();
                let mut s = self.spent.borrow_mut();
                s[3].0 += t0.elapsed().as_secs_f64();
                s[3].1 += 1;
            }
        }
        if std::env::var_os("ATF15XX_FLOW_DEBUG").is_some() {
            let s = self.spent.borrow();
            eprintln!(
                "mapper profile: narrow covers {:.2} s ({}), wide covers {:.2} s ({}), diagrams {:.2} s ({}), retimed cuts {:.2} s ({} nodes)",
                s[0].0, s[0].1, s[1].0, s[1].1, s[2].0, s[2].1, s[3].0, s[3].1
            );
        }
    }

    /// The node behind a leaf, if it is one: the combinatorial node that drives it, or the
    /// register whose output it is.
    fn child(&self, l: u32) -> Option<usize> {
        self.driver[l as usize].or(self.reg_of[l as usize])
    }

    /// The retimed cuts of combinatorial node `v` (spec F11.5): for a cut of `v` whose leaves
    /// are registers of one clock and reset, the node's value a clock earlier is that cut's
    /// function of the registers' data; over a cut of each register's data that is a function
    /// of the leaves of those. The data's leaves must come before `v` in the order (`at`). The
    /// registers power up and reset to 0, so where the node's value is 1 at all registers 0 the
    /// new register stores the complement. The few with the fewest terms are kept.
    fn retimed_cuts(&self, v: usize, at: &[usize], memo: &mut Memo) -> Vec<Cut> {
        let node = &self.nodes[v];
        let cap = (2 * self.opts.max_terms).max(16);
        let mut out: Vec<Cut> = vec![];
        for c in &node.cuts {
            let regs: Option<Vec<usize>> =
                c.leaves.iter().map(|&l| self.reg_of[l as usize].filter(|&r| self.nodes[r].clock.is_some())).collect();
            let Some(regs) = regs.filter(|r| !r.is_empty() && r.iter().all(|&x| self.nodes[x].clock == self.nodes[r[0]].clock)) else {
                continue;
            };
            let (own, low) = match (&c.pos, &c.neg) {
                (Some(p), _) => (p, false),
                (None, Some(ng)) => (ng, true),
                _ => continue,
            };
            let local: Vec<Vec<(u32, bool)>> = own
                .iter()
                .map(|q| (0..c.leaves.len()).filter(|&i| q.care >> i & 1 == 1).map(|i| (c.leaves[i], q.val >> i & 1 == 1)).collect())
                .collect();
            // the node's value with every register at 0
            let at_zero = own.iter().any(|q| q.val == 0) ^ low;
            // per register one of its data's cuts
            let mut partial: Vec<(Vec<u32>, Vec<u16>)> = vec![(vec![], vec![])];
            for &r in &regs {
                let mut next: Vec<(Vec<u32>, Vec<u16>)> = vec![];
                for (leaves, choice) in &partial {
                    for (k, rc) in self.nodes[r].cuts.iter().enumerate() {
                        let before = |l: &u32| self.driver[*l as usize].is_none_or(|u| at[u] < at[v]);
                        if (rc.pos.is_none() && rc.neg.is_none()) || !rc.leaves.iter().all(before) {
                            continue;
                        }
                        let mut u: Vec<u32> = leaves.iter().chain(&rc.leaves).copied().collect();
                        u.sort_unstable();
                        u.dedup();
                        if u.len() <= self.opts.max_inputs {
                            let mut ch = choice.clone();
                            ch.push(k as u16);
                            next.push((u, ch));
                        }
                    }
                }
                let mut seen: std::collections::BTreeSet<Vec<u32>> = Default::default();
                next.retain(|(l, _)| seen.insert(l.clone()));
                // the data over pins and registers first (a node among its leaves is a level in
                // front of the new register), then the smaller
                let nodes = |l: &Vec<u32>| l.iter().filter(|&&x| self.driver[x as usize].is_some()).count();
                next.sort_by(|a, b| nodes(&a.0).cmp(&nodes(&b.0)).then(a.0.len().cmp(&b.0.len())).then(a.0.cmp(&b.0)));
                next.truncate(12);
                partial = next;
            }
            // (the first of them: the composition of a wide function is the mapper's most
            // expensive step, and a node has a cut of registers per level it looks back)
            // (two of them: the one with the fewest nodes among its leaves, and the one with
            // the fewest leaves)
            let fewest = (0..partial.len()).min_by_key(|&k| (partial[k].0.len(), k));
            let picks: Vec<(Vec<u32>, Vec<u16>)> =
                partial.iter().enumerate().filter(|(k, _)| *k == 0 || Some(*k) == fewest).map(|(_, x)| x.clone()).collect();
            for (leaves, choice) in picks {
                let pos_of = |s: u32| leaves.binary_search(&s).expect("a leaf of the cut") as u8;
                let covers: Vec<(Option<Cover>, Option<Cover>)> = regs
                    .iter()
                    .zip(&choice)
                    .map(|(&r, &k)| {
                        let rc = &self.nodes[r].cuts[k as usize];
                        let map: Vec<u8> = rc.leaves.iter().map(|&l| pos_of(l)).collect();
                        let re = |x: &Option<Arc<Cover>>| x.as_ref().map(|x| x.iter().map(|q| q.remap(&map)).collect::<Cover>());
                        (re(&rc.pos), re(&rc.neg))
                    })
                    .collect();
                out.extend(self.retimed_cut(&local, low, &c.leaves, &covers, leaves, at_zero, regs[0], cap, memo));
            }
        }
        let size = |c: &Cut| c.factored.map_or(c.terms, |f| f.0);
        out.sort_by(|a, b| {
            size(a).cmp(&size(b)).then(a.leaves.len().cmp(&b.leaves.len())).then(a.leaves.cmp(&b.leaves)).then(a.factored.cmp(&b.factored))
        });
        out.dedup_by(|a, b| a.leaves == b.leaves && a.factored == b.factored);
        out.truncate(6);
        out
    }

    /// A retimed cut from its parts: the node's function `local` (inverted if `low`) over the
    /// signals `fanins`, each of them next clock being `covers[i]` over `leaves`; `at_zero`: the
    /// node's value while every register is 0 (the new register then stores the complement);
    /// `source`: the register whose clock and reset the new one gets. The cut with its sum
    /// factored by foldbacks, where that is fewer terms, and the cut flat; none over the
    /// limits.
    #[allow(clippy::too_many_arguments)]
    fn retimed_cut(
        &self,
        local: &[Vec<(u32, bool)>],
        low: bool,
        fanins: &[u32],
        covers: &[(Option<Cover>, Option<Cover>)],
        leaves: Vec<u32>,
        at_zero: bool,
        source: usize,
        cap: usize,
        memo: &mut Memo,
    ) -> Vec<Cut> {
        let mut out = vec![];
        let n = leaves.len();
        let (pos, neg, _) = self.value_covers(local, low, fanins, covers, n, cap, true, memo);
        // the stored value: the node's, or its complement
        let (pos, neg) = if at_zero { (neg, pos) } else { (pos, neg) };
        let special = self.nodes[source].special;
        let terms = match (&pos, &neg, self.arch.invert) {
            (Some(a), Some(b), true) => a.len().min(b.len()),
            (Some(a), _, _) => a.len(),
            (None, Some(b), true) => b.len(),
            _ => return out,
        } + special;
        if terms > self.opts.max_terms {
            return out;
        }
        let flat = Cut {
            leaves,
            pos: pos.map(Arc::new),
            neg: neg.map(Arc::new),
            tog: None,
            xor: None,
            enable: None,
            terms,
            mode: Mode::Data,
            fold: None,
            factored: None,
            retime: Some((source, at_zero)),
        };
        // the same with its sum factored by foldbacks (a cut of its own: a retimed cut
        // with `factored` is built factored). Where the data reads pins, the
        // foldback's delay is on a setup path
        if self.arch.foldback.is_some() && !self.no_factored && terms > self.arch.cell_terms {
            if let Some((mine, other, _)) =
                factor_choice(Mode::Data, flat.pos.as_deref(), flat.neg.as_deref(), None, None, self.arch.invert)
            {
                let free = self.arch.cell_terms.saturating_sub(special).max(1);
                if let Some((sum, folds, _)) = factored_cover(mine, other, flat.leaves.len(), free) {
                    if !folds.is_empty() && sum.len() + special < terms {
                        out.push(Cut { factored: Some((sum.len() + special, folds.len())), ..flat.clone() });
                    }
                }
            }
        }
        out.push(flat);
        out
    }

    /// Retimed cuts **through a cover** (spec F11.5a): what [`Mapper::retimed_cuts`] cannot
    /// know before a cover is chosen. A node of the cover `sel` whose chosen cut reads only
    /// signals with a known next value becomes a register of that function of the next
    /// values: a register's next value is its data by the cut the cover gave it (through the
    /// cells of the cover, where the cuts taken blind go around them and are wide); a
    /// combinatorial node's is its own retimed function, the one of the cover or the one
    /// made here just before, so that a chain of such nodes (the carries of an accumulator,
    /// the "all below are zero" signals of a counter) is retimed link by link. The new cuts
    /// are added to the nodes' retimed cuts; the number added.
    fn retime_through(&mut self, sel: &Sel) -> usize {
        let mut memo: Memo = FxHashMap::default();
        let cap = (2 * self.opts.max_terms).max(16);
        let mut at = vec![0usize; self.nodes.len()];
        for (k, &v) in self.order.iter().enumerate() {
            at[v] = k;
        }
        let (used, _) = self.cover(sel);
        // per combinatorial node its next value: (the cut, whether its covers are the complement's)
        let mut next: Vec<Option<Cut>> = vec![None; self.nodes.len()];
        for v in 0..self.nodes.len() {
            if used[v] && sel.style[v] == Style::Retimed {
                next[v] = Some(self.chosen(v, sel).clone());
            }
        }
        let mut added: Vec<(usize, Cut)> = vec![];
        let mut looped = false;
        let trace = std::env::var_os("ATF15XX_MAP_TRACE_THROUGH").is_some();
        let name = |v: usize| self.d.cells[v].name.clone();
        for oi in 0..self.order.len() {
            let v = self.order[oi];
            if trace && used[v] && self.nodes[v].comb {
                eprintln!(
                    "through {}: may_retime {} style {:?} leaves {}",
                    name(v),
                    self.nodes[v].may_retime,
                    sel.style[v],
                    self.chosen(v, sel).leaves.len()
                );
            }
            if !used[v] || !self.nodes[v].may_retime || sel.style[v] == Style::Retimed {
                continue;
            }
            let c = self.chosen(v, sel);
            let (own, low) = match (&c.pos, &c.neg) {
                (Some(p), _) => (p.clone(), false),
                (None, Some(ng)) => (ng.clone(), true),
                _ => continue,
            };
            // per leaf: the cut that is its next value, whether that cut's covers are the
            // complement's, and its value while every register is 0
            let mut sources: Vec<(Cut, bool, bool)> = vec![];
            let mut clock = None;
            for &l in &c.leaves {
                let (cut, inverted, group) = if let Some(r) = self.reg_of[l as usize].filter(|&r| self.nodes[r].clock.is_some()) {
                    // (the cover's cut of its data, or the first with covers)
                    let rc = self.chosen(r, sel);
                    let has = |x: &Cut| x.pos.is_some() || x.neg.is_some();
                    let Some(rc) = Some(rc).filter(|x| has(x)).or_else(|| self.nodes[r].cuts.iter().find(|x| has(x))) else {
                        break;
                    };
                    (rc.clone(), false, self.nodes[r].clock)
                } else if let Some(n) = self.driver[l as usize].and_then(|u| next[u].as_ref()) {
                    let (source, inverted) = n.retime.expect("a retimed cut");
                    (n.clone(), inverted, self.nodes[source].clock)
                } else {
                    break;
                };
                if *clock.get_or_insert(group) != group {
                    break;
                }
                sources.push((cut, inverted, inverted));
            }
            if sources.len() != c.leaves.len() || sources.is_empty() {
                if trace {
                    eprintln!("  no next value for leaf {:?}", c.leaves.get(sources.len()).map(|&l| &self.sigs[l as usize]));
                }
                continue;
            }
            let mut leaves: Vec<u32> = sources.iter().flat_map(|s| s.0.leaves.iter().copied()).collect();
            leaves.sort_unstable();
            leaves.dedup();
            // (a leaf may be the node itself or a node behind it: the new register closes the
            // loop, as a register's data may read what reads the register)
            let before = |l: &u32| self.driver[*l as usize].is_none_or(|u| at[u] < at[v]);
            if leaves.len() > self.opts.max_inputs {
                continue;
            }
            looped |= !leaves.iter().all(before);
            let pos_of = |s: u32| leaves.binary_search(&s).expect("a leaf of the cut") as u8;
            let covers: Vec<(Option<Cover>, Option<Cover>)> = sources
                .iter()
                .map(|(cut, inverted, _)| {
                    let map: Vec<u8> = cut.leaves.iter().map(|&l| pos_of(l)).collect();
                    let re = |x: &Option<Arc<Cover>>| x.as_ref().map(|x| x.iter().map(|q| q.remap(&map)).collect::<Cover>());
                    // (a retimed cut's covers are the stored value's)
                    if *inverted {
                        (re(&cut.neg), re(&cut.pos))
                    } else {
                        (re(&cut.pos), re(&cut.neg))
                    }
                })
                .collect();
            let local: Vec<Vec<(u32, bool)>> = own
                .iter()
                .map(|q| (0..c.leaves.len()).filter(|&i| q.care >> i & 1 == 1).map(|i| (c.leaves[i], q.val >> i & 1 == 1)).collect())
                .collect();
            // the node's value while every register is 0: its leaves that are registers are 0,
            // a leaf that is a node has its own value there
            let zero: u64 = sources.iter().enumerate().fold(0, |m, (i, s)| m | (u64::from(s.2) << i));
            let at_zero = own.iter().any(|q| (q.val ^ zero) & q.care == 0) ^ low;
            let source = match &sources[0].0.retime {
                Some((s, _)) => *s,
                None => self.reg_of[c.leaves[0] as usize].expect("a register"),
            };
            let fanins = c.leaves.clone();
            let cuts = self.retimed_cut(&local, low, &fanins, &covers, leaves, at_zero, source, cap, &mut memo);
            let known = |x: &Cut| self.nodes[v].retimed.iter().any(|y| y.leaves == x.leaves && y.factored == x.factored);
            if trace {
                eprintln!(
                    "  -> {} cuts: {:?}",
                    cuts.len(),
                    cuts.iter().map(|x| (x.terms, x.factored, x.leaves.len(), known(x))).collect::<Vec<_>>()
                );
            }
            for cut in cuts {
                if cut.factored.is_none() {
                    next[v] = Some(cut.clone());
                }
                if !known(&cut) {
                    added.push((v, cut));
                }
            }
        }
        let n = added.len();
        for (v, cut) in added {
            self.nodes[v].retimed.push(cut);
        }
        self.looped |= looped && n > 0;
        n
    }

    /// Retimed cuts through the covers of the delay bounds `bounds` (see
    /// [`Mapper::retime_through`]), `rounds` times or until a round adds none. Before the
    /// bounds are swept: the lowest bound may fall with them.
    pub fn refine(&mut self, bounds: &[f64], prices: &Prices, rounds: usize) -> usize {
        if !self.opts.retime {
            return 0;
        }
        let mut total = 0;
        for _ in 0..rounds {
            let mut n = 0;
            for &b in bounds {
                let sel = self.select(b, prices, Ret::Through);
                n += self.retime_through(&sel);
            }
            total += n;
            if n == 0 {
                break;
            }
        }
        total
    }

    /// The area flow the leaves of a cut bring: each free node's own flow, shared among its
    /// readers.
    fn leaf_flow(&self, leaves: &[u32], flow: &[f64]) -> f64 {
        leaves
            .iter()
            .filter_map(|&l| self.child(l))
            .filter(|&u| self.nodes[u].free)
            .map(|u| flow[u] / self.nodes[u].fanout.max(1) as f64)
            .sum()
    }

    /// The cuts of node `v`: its own fanins (always, first), and of the merges of its fanins'
    /// cuts the best by delay, by area flow and by how much they absorb.
    fn cuts_of(&self, v: usize, out: &[Arr], flow: &[f64], memo: &mut Memo) -> Vec<Cut> {
        let node = &self.nodes[v];
        let cap = self.opts.cuts * 4;
        // a partial cut: its leaves, and per fanin so far the choice (0: the fanin itself, k:
        // cut k−1 of its driver)
        let mut partial: Vec<(Vec<u32>, Vec<u16>)> = vec![(vec![], vec![])];
        let stats = |leaves: &[u32]| -> (usize, f64, usize, f64) {
            let a = leaves.iter().fold([NEVER, NEVER], |a, &l| later(a, self.leaf_arr(l, out)));
            let through = leaves.iter().filter(|&&l| self.driver[l as usize].is_some_and(|u| self.nodes[u].through)).count();
            (leaves.len(), self.key(a), through, self.leaf_flow(leaves, flow))
        };
        for &s in &node.fanins {
            let mut next: Vec<(Vec<u32>, Vec<u16>)> = vec![];
            let through = self.driver[s as usize].filter(|&u| self.nodes[u].through);
            for (leaves, choice) in &partial {
                let mut push = |extra: &[u32], k: u16| {
                    let mut u: Vec<u32> = leaves.iter().chain(extra).copied().collect();
                    u.sort_unstable();
                    u.dedup();
                    if u.len() <= self.opts.max_inputs || (k == 0 && choice.iter().all(|&c| c == 0)) {
                        let mut ch = choice.clone();
                        ch.push(k);
                        next.push((u, ch));
                    }
                };
                push(&[s], 0);
                if let Some(u) = through {
                    for (k, c) in self.nodes[u].cuts.iter().enumerate() {
                        if c.pos.is_some() || c.neg.is_some() {
                            push(&c.leaves, k as u16 + 1);
                        }
                    }
                }
            }
            // one partial cut per set of leaves; the node's own fanins stay first
            let native = next.iter().position(|(_, ch)| ch.iter().all(|&k| k == 0)).expect("the fanins themselves");
            next.swap(0, native);
            let mut seen: std::collections::BTreeSet<Vec<u32>> = Default::default();
            next.retain(|(l, _)| seen.insert(l.clone()));
            if next.len() > cap {
                let st: Vec<(usize, f64, usize, f64)> = next.iter().map(|(l, _)| stats(l)).collect();
                let mut keep = vec![false; next.len()];
                keep[0] = true;
                let by = |cmp: &dyn Fn(usize, usize) -> std::cmp::Ordering, keep: &mut Vec<bool>| {
                    let mut idx: Vec<usize> = (1..next.len()).collect();
                    idx.sort_by(|&a, &b| cmp(a, b).then(next[a].0.cmp(&next[b].0)));
                    idx.into_iter().take(cap / 3).for_each(|i| keep[i] = true);
                };
                // the smallest, the earliest, the ones that absorb the most
                by(&|a, b| st[a].0.cmp(&st[b].0).then(st[a].3.total_cmp(&st[b].3)), &mut keep);
                by(&|a, b| st[a].1.total_cmp(&st[b].1).then(st[a].0.cmp(&st[b].0)), &mut keep);
                by(&|a, b| st[a].2.cmp(&st[b].2).then(st[a].0.cmp(&st[b].0)), &mut keep);
                let mut k = 0;
                next.retain(|_| {
                    k += 1;
                    keep[k - 1]
                });
            }
            partial = next;
        }
        let mut cuts: Vec<Cut> = partial.into_iter().filter_map(|(leaves, choice)| self.cut(v, leaves, &choice, None, memo)).collect();
        // the cuts of the node's structural choices, as cuts of the node (spec F11.3a)
        for &a in &node.alts {
            let u = self.driver[a as usize].expect("an alternative is a node");
            for (k, c) in self.nodes[u].cuts.iter().enumerate() {
                if (c.pos.is_some() || c.neg.is_some()) && !cuts.iter().any(|x| x.leaves == c.leaves) {
                    if let Some(x) = self.cut(v, c.leaves.clone(), &[k as u16 + 1], Some(a), memo) {
                        cuts.push(x);
                    }
                }
            }
        }
        if cuts.len() <= self.opts.cuts {
            return cuts;
        }
        // of the cuts, the node's own, and the best by delay, by area flow, by absorption
        let st: Vec<(f64, f64, usize, usize)> = cuts
            .iter()
            .map(|c| {
                let (_, key, through, lf) = stats(&c.leaves);
                let (d, area) = self.as_cell(c).unwrap_or((0.0, f64::INFINITY));
                (key + d, area + lf, through, c.terms)
            })
            .collect();
        let mut keep = vec![false; cuts.len()];
        keep[0] = true;
        let share = (self.opts.cuts - 1).div_ceil(3);
        let mut by = |cmp: &dyn Fn(usize, usize) -> std::cmp::Ordering| {
            let mut idx: Vec<usize> = (1..cuts.len()).collect();
            idx.sort_by(|&a, &b| cmp(a, b).then(cuts[a].leaves.len().cmp(&cuts[b].leaves.len())).then(cuts[a].leaves.cmp(&cuts[b].leaves)));
            idx.into_iter().filter(|&i| !keep[i]).take(share).collect::<Vec<_>>().into_iter().for_each(|i| keep[i] = true);
        };
        by(&|a, b| st[a].0.total_cmp(&st[b].0).then(st[a].1.total_cmp(&st[b].1)));
        by(&|a, b| st[a].1.total_cmp(&st[b].1).then(st[a].0.total_cmp(&st[b].0)));
        by(&|a, b| st[a].2.cmp(&st[b].2).then(st[a].3.cmp(&st[b].3)));
        let mut k = 0;
        cuts.retain(|_| {
            k += 1;
            keep[k - 1]
        });
        cuts
    }

    /// The cut of node `v` with these leaves, each fanin read as `choice` says: its covers and
    /// its cost. None if the node's function over the leaves has no cover within the caps (the
    /// node's own fanins always give a cut). With `alt`, the node's value is that of its
    /// structural choice `alt` (a signal), read through `alt`'s cut `choice[0] − 1`.
    fn cut(&self, v: usize, leaves: Vec<u32>, choice: &[u16], alt: Option<u32>, memo: &mut Memo) -> Option<Cut> {
        let node = &self.nodes[v];
        let n = leaves.len();
        let native = alt.is_none() && choice.iter().all(|&k| k == 0);
        let alt_local: Vec<Vec<(u32, bool)>>;
        let (local, fanins, low): (&[Vec<(u32, bool)>], &[u32], bool) = match alt {
            None => (&node.local, &node.fanins, node.low),
            Some(a) => {
                alt_local = vec![vec![(a, true)]];
                (&alt_local, std::slice::from_ref(alt.as_ref().expect("given")), false)
            }
        };
        let cap = (2 * self.opts.max_terms).max(16);
        let at = |s: u32| leaves.binary_search(&s).expect("a leaf of the cut") as u8;
        // per fanin: its covers over the cut's leaves (the fanin's value and its complement)
        let fanin_covers: Vec<(Option<Cover>, Option<Cover>)> = fanins
            .iter()
            .zip(choice)
            .map(|(&s, &k)| {
                if k == 0 {
                    let bit = 1u64 << at(s);
                    (Some(vec![Cube { care: bit, val: bit }]), Some(vec![Cube { care: bit, val: 0 }]))
                } else {
                    let c = &self.nodes[self.driver[s as usize].expect("a driven fanin")].cuts[k as usize - 1];
                    let map: Vec<u8> = c.leaves.iter().map(|&l| at(l)).collect();
                    let re = |x: &Option<Arc<Cover>>| x.as_ref().map(|x| x.iter().map(|q| q.remap(&map)).collect::<Cover>());
                    (re(&c.pos), re(&c.neg))
                }
            })
            .collect();
        let (pos, neg, table) = self.value_covers(local, low, fanins, &fanin_covers, n, cap, false, memo);
        let own_q = node.q.and_then(|q| leaves.binary_search(&q).ok());
        let q = own_q.filter(|_| node.may_toggle);
        let mut enable: Option<(usize, Enable)> = None;
        let mut tog: Option<(Cover, Option<Cover>)> = None;
        // with one leaf on the cell's XOR term and the rest on the sum: the product terms, the
        // leaf and the rest's covers
        let mut xor: Option<(usize, u8, Arc<(Option<Cover>, Option<Cover>)>)> = None;
        if let Some(t) = &table {
            let vars: Vec<tt::Tt> = (0..n).map(|i| tt::var(i, n)).collect();
            let mut covers = |t: tt::Tt| -> Arc<(Option<Cover>, Option<Cover>)> {
                memo.entry((n as u8, t))
                    .or_insert_with_key(|(_, t)| Arc::new((tt::isop(t, n, cap), tt::isop(&tt::not(t, n), n, cap))))
                    .clone()
            };
            if let Some(q) = q {
                let c = covers(tt::xor(t, &vars[q]));
                if let Some(t) = &c.0 {
                    tog = Some((t.clone(), c.1.clone()));
                }
            }
            // a clock enable: the next state is Q where `hold`; if the rest is one product,
            // that is the enable, and the data (or the toggle function) is free where it is off
            if let Some(qi) = own_q.filter(|_| node.may_enable) {
                let (f0, f1) = tt::cofactors(t, qi, n);
                let hold = tt::and_not(&f1, &f0);
                let ce = if tt::is_zero(&hold) { None } else { tt::isop(&tt::not(&hold, n), n, 1) };
                if let Some(&[ce]) = ce.as_deref() {
                    let mut offer = |lower: tt::Tt, upper: tt::Tt, toggle: bool, low: bool| {
                        if let Some(c) = tt::isop_between(&lower, &upper, n, cap) {
                            if enable.as_ref().is_none_or(|b| c.len() + 1 < b.0) {
                                enable = Some((c.len() + 1, Enable { ce, toggle, cover: Arc::new(c), low }));
                            }
                        }
                    };
                    offer(tt::and_not(t, &hold), tt::or(t, &hold), false, false);
                    if self.arch.invert {
                        offer(tt::not(&tt::or(t, &hold), n), tt::not(&tt::and_not(t, &hold), n), false, true);
                    }
                    if node.may_toggle {
                        let tg = tt::xor(t, &vars[qi]);
                        offer(tt::and_not(&tg, &hold), tt::or(&tg, &hold), true, false);
                    }
                }
            }
            // where the plain cover needs expansion: f = g ⊕ x for a leaf x costs 1 + |g| (the
            // fitter finds the split itself, spec F4.6b; here it is costed and handed over)
            let plain = [&pos, &neg].into_iter().flatten().map(|x| x.len()).min();
            if node.xor_ok && pos.is_some() && plain.is_some_and(|p| p + node.special > self.arch.cell_terms) {
                for (i, x) in vars.iter().enumerate() {
                    let g = covers(tt::xor(t, x));
                    if let Some(m) = [&g.0, &g.1].into_iter().flatten().map(|x| x.len()).min() {
                        if xor.as_ref().is_none_or(|b| m + 1 < b.0) {
                            xor = Some((m + 1, i as u8, g));
                        }
                    }
                }
            }
        } else {
            if let (Some(q), Some(p), Some(ng)) = (q, &pos, &neg) {
                let bit = 1u64 << q;
                let with = |c: &Cover, val: u64| -> Cover { c.iter().filter_map(|x| x.and(Cube { care: bit, val })).collect() };
                let t = cover::tidy(with(p, 0).into_iter().chain(with(ng, bit)).collect());
                let nt = cover::tidy(with(p, bit).into_iter().chain(with(ng, 0)).collect());
                if t.len() <= cap {
                    tog = Some((t, Some(nt).filter(|x| x.len() <= cap)));
                }
                // composed covers are not minimised: where the toggle function would need
                // expansion (a counter bit's is one product, and comes out of the composition
                // as one per bit below it), a decision diagram of it gives its cover
                let size = tog.as_ref().map_or(usize::MAX, |(t, nt)| t.len().min(nt.as_ref().map_or(usize::MAX, |x| x.len())));
                if size + node.special > self.arch.cell_terms {
                    if let Some((t, nt)) = bdd_toggle(p, q, n, cap) {
                        if t.len().min(nt.as_ref().map_or(usize::MAX, |x| x.len())) < size {
                            tog = Some((t, nt));
                        }
                    }
                }
            }
            // a clock enable, as for the narrow cuts: with f0 and f1 the next state's cofactors
            // by Q, the state is held where f1·!f0; if the complement of that is one product, it
            // is the enable, and the function with the enable's literals set is the data
            if let (Some(qi), Some(p), Some(ng)) = (own_q.filter(|_| node.may_enable), &pos, &neg) {
                let bit = 1u64 << qi;
                let cof = |c: &Cover, val: u64| -> Cover {
                    cover::tidy(
                        c.iter()
                            .filter(|x| x.care & bit == 0 || x.val & bit == val)
                            .map(|x| Cube { care: x.care & !bit, val: x.val & !bit })
                            .collect(),
                    )
                };
                let hold = cover::complement(&cof(p, 0), cap).and_then(|nf0| cover::and(&cof(p, bit), &nf0, cap));
                let ce = hold.filter(|h| !h.is_empty()).and_then(|h| cover::complement(&h, 1));
                if let Some(&[ce]) = ce.as_deref() {
                    let given = |c: &Cover| -> Cover {
                        cover::tidy(
                            c.iter()
                                .filter(|x| x.and(ce).is_some())
                                .map(|x| Cube { care: x.care & !ce.care, val: x.val & !ce.care })
                                .collect(),
                        )
                    };
                    for (c, low) in [(given(p), false), (given(ng), true)] {
                        if (!low || self.arch.invert) && enable.as_ref().is_none_or(|b| c.len() + 1 < b.0) {
                            enable = Some((c.len() + 1, Enable { ce, toggle: false, cover: Arc::new(c), low }));
                        }
                    }
                }
            }
            // the XOR term, as for the narrow cuts, where the plain cover needs expansion:
            // `g = f ⊕ x` for a leaf x, its covers from the function's (`f·!x + !f·x` and
            // `f·x + !f·!x`), cubes that differ in x alone merged (`cover::tidy`)
            if let (true, Some(p), Some(ng)) = (node.xor_ok && self.opts.wide_xor, &pos, &neg) {
                if p.len().min(ng.len()) + node.special > self.arch.cell_terms {
                    for i in 0..n {
                        let bit = 1u64 << i;
                        let with = |c: &Cover, val: u64| -> Cover { c.iter().filter_map(|x| x.and(Cube { care: bit, val })).collect() };
                        let g = cover::tidy(with(p, 0).into_iter().chain(with(ng, bit)).collect());
                        let gbar = cover::tidy(with(p, bit).into_iter().chain(with(ng, 0)).collect());
                        let m = g.len().min(gbar.len());
                        if xor.as_ref().is_none_or(|b| m + 1 < b.0) && m <= cap {
                            xor = Some((m + 1, i as u8, Arc::new((Some(g), Some(gbar)))));
                        }
                    }
                }
            }
        }
        if pos.is_none() && neg.is_none() && !native {
            return None;
        }
        // as a cell: the cheaper polarity, or the toggle function's
        let size = |a: Option<usize>, b: Option<usize>| match (a, b, self.arch.invert) {
            (Some(a), Some(b), true) => Some(a.min(b)),
            (Some(a), None, _) | (Some(a), Some(_), false) => Some(a),
            (None, Some(b), true) => Some(b),
            _ => None,
        };
        let len = |x: &Option<Cover>| x.as_ref().map(|x| x.len());
        // (without an inverter the sum has the polarity the cell asks for)
        let data_terms = if self.arch.invert || !node.low { size(len(&pos), len(&neg)) } else { len(&neg) };
        // (a register that always toggles is `D = !Q`: a T flip-flop without a term of its own,
        // lending its terms, is a macrocell setting no vendor fit and no bench image has, F2.9a)
        let constant = |c: &Cover| c.is_empty() || c.iter().any(|x| x.care == 0);
        let tog_terms = tog.as_ref().filter(|(t, _)| !constant(t)).and_then(|(t, nt)| size(Some(t.len()), nt.as_ref().map(|x| x.len())));
        let (mut terms, mut mode) = (data_terms, Mode::Data);
        if tog_terms.is_some_and(|t| data_terms.is_none_or(|d| t < d)) {
            (terms, mode) = (tog_terms, Mode::Toggle);
        }
        let xor = xor.filter(|x| terms.is_none_or(|t| x.0 < t));
        if let Some(x) = &xor {
            (terms, mode) = (Some(x.0), Mode::Xor);
        }
        let enable = enable.filter(|e| terms.is_none_or(|t| e.0 < t));
        if let Some(e) = &enable {
            (terms, mode) = (Some(e.0), Mode::Enable);
        }
        let own = terms.map(|t| t + node.special);
        let one = |x: &Option<Cover>| x.as_ref().is_some_and(|x| x.len() == 1 && x[0].care != 0);
        let fold = match (one(&neg) && pos.is_some(), one(&pos)) {
            (true, _) if std::env::var("ATF15XX_MAP_OFF").map_or(true, |v| !v.contains("nand")) => Some(FoldKind::Nand),
            (false, true) if std::env::var("ATF15XX_MAP_OFF").map_or(true, |v| !v.contains("turned")) => Some(FoldKind::And),
            _ => None,
        };
        // the sum factored by foldbacks, where it has more terms than the cell (also where
        // it has more than a cell can have at all: factored it may fit)
        let mut factored = None;
        let extra = node.special + usize::from(mode == Mode::Enable);
        if self.arch.foldback.is_some() && !self.no_factored {
            let choice = factor_choice(
                mode,
                pos.as_ref(),
                neg.as_ref(),
                tog.as_ref().map(|t| &t.0),
                enable.as_ref().map(|e| &e.1),
                self.arch.invert,
            );
            if let Some((mine, other, _)) = choice.filter(|c| c.0.len() + extra > self.arch.cell_terms) {
                let free = self.arch.cell_terms.saturating_sub(extra).max(1);
                if let Some((sum, folds, _)) = factored_cover(mine, other, n, free) {
                    let left = sum.len() + extra;
                    if !folds.is_empty() && left <= self.opts.max_terms && own.is_none_or(|flat| left < flat) {
                        factored = Some((left, folds.len()));
                    }
                }
            }
        }
        let terms = match own {
            Some(t) if t <= self.opts.max_terms.max(node.special + 2) => t,
            // the node's own function always is a cut: what is too wide for a cell is split
            // behind the mapper
            _ if native => own.unwrap_or(node.local.len() + node.special),
            _ => usize::MAX,
        };
        Some(Cut {
            leaves,
            pos: pos.map(Arc::new),
            neg: neg.map(Arc::new),
            tog: tog.map(|(t, nt)| (Arc::new(t), nt.map(Arc::new))),
            xor: xor.filter(|_| mode == Mode::Xor).map(|(_, i, g)| (i, g)),
            enable: enable.map(|e| e.1),
            terms,
            mode,
            fold,
            factored,
            retime: None,
        })
    }

    /// The covers of a function over `n` leaves: the sum `local` of products of the signals
    /// `fanins` (sorted), signal `fanins[i]` being `covers[i]` over the leaves (its value's
    /// cover, its complement's), the whole inverted if `low`. Up to [`tt::MAX_VARS`] leaves by
    /// truth table (returned too) and irredundant cover; beyond by composing the covers.
    #[allow(clippy::too_many_arguments)]
    fn value_covers(
        &self,
        local: &[Vec<(u32, bool)>],
        low: bool,
        fanins: &[u32],
        covers: &[(Option<Cover>, Option<Cover>)],
        n: usize,
        cap: usize,
        diagram: bool,
        memo: &mut Memo,
    ) -> (Option<Cover>, Option<Cover>, Option<tt::Tt>) {
        let fi = |s: u32| fanins.binary_search(&s).expect("a fanin");
        let started = std::time::Instant::now();
        let spend = |k: usize| {
            let mut s = self.spent.borrow_mut();
            s[k].0 += started.elapsed().as_secs_f64();
            s[k].1 += 1;
        };
        if n <= tt::MAX_VARS {
            let vars: Vec<tt::Tt> = (0..n).map(|i| tt::var(i, n)).collect();
            let fts: Vec<tt::Tt> = covers
                .iter()
                .map(|(p, ng)| match (p, ng) {
                    (Some(p), _) => tt::of_cover(p, &vars, n),
                    (None, Some(ng)) => tt::not(&tt::of_cover(ng, &vars, n), n),
                    (None, None) => unreachable!("a cut without a cover is not offered"),
                })
                .collect();
            let mut t = tt::zeros(n);
            for p in local {
                let mut x = tt::ones(n);
                for &(s, val) in p {
                    let f = &fts[fi(s)];
                    x = if val { tt::and(&x, f) } else { tt::and_not(&x, f) };
                }
                t = tt::or(&t, &x);
            }
            if low {
                t = tt::not(&t, n);
            }
            let c = memo
                .entry((n as u8, t.clone()))
                .or_insert_with_key(|(_, t)| Arc::new((tt::isop(t, n, cap), tt::isop(&tt::not(t, n), n, cap))))
                .clone();
            spend(0);
            return (c.0.clone(), c.1.clone(), Some(t));
        }
        // the sum of its products of the fanins' covers
        let lit = |s: u32, val: bool| -> Option<&Cover> {
            let (p, ng) = &covers[fi(s)];
            if val { p } else { ng }.as_ref()
        };
        let mut data: Option<Cover> = Some(vec![]);
        'sum: for p in local {
            let mut x: Cover = vec![Cube::ONE];
            for &(s, val) in p {
                match lit(s, val).and_then(|f| cover::and(&x, f, cap)) {
                    Some(y) => x = y,
                    None => {
                        data = None;
                        break 'sum;
                    }
                }
            }
            let sum = cover::or(data.as_ref().expect("so far"), &x);
            if sum.len() > cap {
                data = None;
                break;
            }
            data = Some(sum);
        }
        // its complement: of the cover, or by De Morgan from the fanins' other covers
        let mut ndata = data.as_ref().and_then(|c| cover::complement(c, cap));
        if ndata.is_none() {
            let mut x: Option<Cover> = Some(vec![Cube::ONE]);
            'product: for p in local {
                let mut any: Cover = vec![];
                for &(s, val) in p {
                    match lit(s, !val) {
                        Some(f) => any = cover::or(&any, f),
                        None => {
                            x = None;
                            break 'product;
                        }
                    }
                }
                x = cover::and(x.as_ref().expect("so far"), &any, cap);
                if x.is_none() {
                    break;
                }
            }
            ndata = x;
        }
        if data.is_none() {
            data = ndata.as_ref().and_then(|c| cover::complement(c, cap));
        }
        // what composing the covers did not give, a decision diagram may: the function built
        // from the fanins' diagrams, and its covers from that. For the retimed cuts only
        // (`diagram`): there a product of many small covers is large before it is small (the
        // next state of "all of these counter bits are 1"); a cut of a node that lacks a
        // cover lacks it because it is large, and a diagram for each cost 27 ms of the 28 a
        // cut took (`uart_tx`)
        spend(1);
        if diagram && (data.is_none() || ndata.is_none()) {
            let t0 = std::time::Instant::now();
            let (p, ng) = bdd_covers(local, fanins, covers, n, cap);
            data = data.or(p);
            ndata = ndata.or(ng);
            let mut s = self.spent.borrow_mut();
            s[2].0 += t0.elapsed().as_secs_f64();
            s[2].1 += 1;
        }
        if low {
            (ndata, data, None)
        } else {
            (data, ndata, None)
        }
    }

    /// Arrival and foldback level of the inputs of a cut under a selection.
    fn inputs(&self, c: &Cut, sel: &Sel) -> (Arr, u8) {
        c.leaves.iter().fold(([NEVER, NEVER], 0), |(a, lv), &l| (later(a, self.leaf_arr(l, &sel.out)), lv.max(self.leaf_level(l, sel))))
    }

    /// Foldback levels behind signal `s`: 0 for a cell, a pin or a register.
    fn leaf_level(&self, s: u32, sel: &Sel) -> u8 {
        match self.driver[s as usize] {
            Some(u) => sel.level[u],
            None => u8::from(self.fold_reads.contains_key(&s)),
        }
    }

    /// Cut `k` of node `v` for a style: one of its retimed cuts, or one of its cuts.
    fn the_cut(&self, v: usize, k: usize, style: Style) -> &Cut {
        if style == Style::Retimed {
            &self.nodes[v].retimed[k]
        } else {
            &self.nodes[v].cuts[k]
        }
    }

    /// The cut a selection gives node `v`.
    fn chosen(&self, v: usize, sel: &Sel) -> &Cut {
        self.the_cut(v, sel.cut[v], sel.style[v])
    }

    /// Node `v` with cut `k` built in `style`, under the selection of the nodes before it: the
    /// arrival of its value where it is used next (a combinatorial cell's and a foldback's at a
    /// block's inputs, a register's at its D input), its foldback level, its own area, and the
    /// endpoint it adds itself (a retimed node's register: its D arrival and setup). None if it
    /// cannot be built that way.
    fn variant(&self, v: usize, k: usize, style: Style, sel: &Sel, prices: &Prices) -> Option<(Arr, u8, f64, f64)> {
        let node = &self.nodes[v];
        let c = self.the_cut(v, k, style);
        let dl = &self.arch.delays;
        // (a retimed cut that reads a node behind this one, which has no arrival yet in the
        // first pass over the nodes: not a way yet)
        if style == Style::Retimed
            && self.looped
            && !sel.hopeful
            && c.leaves.iter().any(|&l| self.driver[l as usize].is_some_and(|u| sel.out[u] == [NEVER, NEVER]))
        {
            return None;
        }
        let (at, level) = self.inputs(c, sel);
        let cell = |terms: usize, more: f64| {
            let sum = plus(at, self.cell_delay(terms.min(self.arch.max_terms())) + more);
            if node.comb {
                plus(sum, dl.comb_out)
            } else {
                sum
            }
        };
        match style {
            Style::Cell => (c.terms != usize::MAX).then(|| (cell(c.terms, 0.0), 0, self.priced_area(c, prices), NEVER)),
            Style::Factored => {
                let (fb, price, (terms, folds)) = (self.arch.foldback?, prices.fold?, c.factored?);
                if level as usize + 1 > fb.levels {
                    return None;
                }
                let area = self.arch.area(terms, prices.helper)? + folds as f64 * price + self.input_price(c, prices);
                Some((cell(terms, dl.foldback), 0, area, NEVER))
            }
            Style::Fold => {
                let (fb, price) = (self.arch.foldback?, prices.fold?);
                if !node.may_fold || c.fold.is_none() || level as usize + 1 > fb.levels {
                    return None;
                }
                Some((plus(at, dl.foldback), level + 1, price, NEVER))
            }
            // a register: its output where a register's is, and its data's arrival an endpoint
            // (the paths from registers; one from a pin is a setup path, as any register's)
            Style::Retimed => match c.factored {
                None => Some((
                    [dl.reg_out, NEVER],
                    0,
                    self.priced_area(c, prices),
                    at[0] + self.cell_delay(c.terms.min(self.arch.max_terms())) + dl.setup,
                )),
                // (a retimed cut with its sum factored)
                Some((terms, folds)) => {
                    let (fb, price) = (self.arch.foldback?, prices.fold?);
                    if level as usize + 1 > fb.levels {
                        return None;
                    }
                    let area = self.arch.area(terms, prices.helper)? + folds as f64 * price + self.input_price(c, prices);
                    Some(([dl.reg_out, NEVER], 0, area, at[0] + self.cell_delay(terms) + dl.foldback + dl.setup))
                }
            },
        }
    }

    /// The ways to build node `v`: (cut, style); with `retimed` also as a register of its own.
    fn variants(&self, v: usize, retimed: Ret) -> impl Iterator<Item = (usize, Style)> + '_ {
        let n = match retimed {
            Ret::No => 0,
            Ret::Enumerated => self.nodes[v].enumerated.min(self.nodes[v].retimed.len()),
            Ret::Through => self.nodes[v].retimed.len(),
        };
        (0..self.nodes[v].cuts.len()).flat_map(|k| STYLES.map(|s| (k, s))).chain((0..n).map(|k| (k, Style::Retimed)))
    }

    /// The delay key of an arrival: what it would add to the design's delay if a register (the
    /// paths from registers) and an output buffer (the paths from pins) came right behind it.
    fn key(&self, a: Arr) -> f64 {
        let dl = &self.arch.delays;
        (a[0] + dl.setup).max(a[1] + dl.pad_out)
    }

    /// The design's delay under a selection: the latest register input and the latest output
    /// of its cover.
    fn delay(&self, sel: &Sel) -> f64 {
        let dl = &self.arch.delays;
        let (used, _) = self.cover(sel);
        let mut worst = 0f64;
        for (v, node) in self.nodes.iter().enumerate() {
            if !used[v] {
                continue;
            }
            if !node.comb {
                worst = worst.max(sel.out[v][0] + dl.setup);
            } else if node.is_output {
                worst = worst.max(sel.out[v][1] + dl.pad_out);
            }
            worst = worst.max(sel.end[v]);
        }
        worst
    }

    #[allow(clippy::too_many_arguments)]
    fn take(&self, sel: &mut Sel, v: usize, k: usize, style: Style, out: Arr, level: u8, flow: f64, end: f64) {
        sel.cut[v] = k;
        sel.style[v] = style;
        sel.out[v] = out;
        sel.level[v] = level;
        sel.flow[v] = flow;
        sel.end[v] = end;
    }

    /// One pass over the nodes in order: per node the way that arrives first (of equals the
    /// one of less area flow). A retimed node's own endpoint (its register's data) counts as
    /// its arrival; with `bound` it only has to be within the bound, and the node arrives as
    /// a register does.
    fn pass_fastest(&self, sel: &mut Sel, prices: &Prices, retimed: Ret, bound: Option<f64>) {
        for &v in &self.order {
            let mut best: Option<(f64, f64, usize, Style, Arr, u8, f64)> = None;
            for (k, style) in self.variants(v, retimed) {
                let Some((out, level, area, end)) = self.variant(v, k, style, sel, prices) else { continue };
                let f = area + self.leaf_flow(&self.the_cut(v, k, style).leaves, &sel.flow);
                let key = match bound {
                    None => self.key(out).max(end),
                    Some(t) if end <= t + 1e-6 => self.key(out),
                    Some(_) => continue,
                };
                if best.is_none_or(|b| (key, f) < (b.0, b.1)) {
                    best = Some((key, f, k, style, out, level, end));
                }
            }
            let (_, f, k, style, out, level, end) = best.expect("a node has its own cut");
            self.take(sel, v, k, style, out, level, f, end);
        }
    }

    /// Per node the way that arrives first (of equals the one of less area flow).
    ///
    /// With retimed cuts through a cover ([`Mapper::retime_through`]) a node's best way is not
    /// a matter of the node alone: as a register of its own it arrives at once, and what it
    /// costs is an endpoint, its data's arrival, often through a long chain (a carry). That
    /// endpoint need not be early, only within the design's delay. So the lowest delay `T` is
    /// searched for which the pass, with every such endpoint allowed up to `T`, gives a
    /// design of delay at most `T` (a bound that works keeps working when raised: more ways
    /// are allowed and none arrives later).
    fn fastest(&self, prices: &Prices, retimed: Ret) -> Sel {
        let n = self.nodes.len();
        let fresh = || Sel {
            cut: vec![0; n],
            style: vec![Style::Cell; n],
            out: vec![[NEVER, NEVER]; n],
            end: vec![NEVER; n],
            level: vec![0; n],
            flow: vec![0.0; n],
            hopeful: false,
        };
        let mut sel = fresh();
        self.pass_fastest(&mut sel, prices, retimed, None);
        if !(retimed == Ret::Through && self.looped) {
            return sel;
        }
        // (once more, now that every node has an arrival for the cuts that read nodes behind
        // their own; then the times as they are)
        self.pass_fastest(&mut sel, prices, retimed, None);
        self.settle(&mut sel, prices, retimed);
        let (mut lo, mut hi) = (0.0, self.delay(&sel));
        while hi - lo > 0.25 {
            let mid = (lo + hi) / 2.0;
            // from every node as early as it can be (a retimed node's data may read nodes
            // that are early only if it is a register): passes until no node changes its way
            let mut s = fresh();
            s.hopeful = true;
            for _ in 0..8 {
                let before = (s.cut.clone(), s.style.clone());
                self.pass_fastest(&mut s, prices, retimed, Some(mid));
                if before == (s.cut.clone(), s.style.clone()) {
                    break;
                }
            }
            s.hopeful = false;
            self.settle(&mut s, prices, retimed);
            let d = self.delay(&s);
            if d <= mid + 1e-6 {
                hi = d;
                sel = s;
            } else {
                lo = mid;
            }
        }
        sel
    }

    /// The arrivals and endpoints of a selection as they are. One pass in order leaves them
    /// final unless a retimed node's data reads a node behind it ([`Mapper::retime_through`]):
    /// its endpoint was taken with that node's arrival of the pass before. A retimed node's
    /// own arrival is a register's whatever it reads, so one more pass in order gives every
    /// arrival, and the endpoints follow.
    fn settle(&self, sel: &mut Sel, prices: &Prices, retimed: Ret) {
        if !(retimed == Ret::Through && self.looped) {
            return;
        }
        for _ in 0..2 {
            for &v in &self.order {
                if let Some((out, level, _, end)) = self.variant(v, sel.cut[v], sel.style[v], sel, prices) {
                    sel.out[v] = out;
                    sel.level[v] = level;
                    sel.end[v] = end;
                }
            }
        }
    }

    /// (debug) The cells of the fastest cover whose own endpoint is the design's delay, each
    /// with how it is built and what it reads.
    pub fn critical(&self, prices: &Prices) -> Vec<String> {
        let sel = self.fastest(prices, Ret::Through);
        let dl = &self.arch.delays;
        let worst = self.delay(&sel);
        let (used, _) = self.cover(&sel);
        let mut out = vec![];
        for v in 0..self.nodes.len() {
            let node = &self.nodes[v];
            let end = if !used[v] {
                NEVER
            } else if !node.comb {
                sel.out[v][0] + dl.setup
            } else if node.is_output {
                sel.out[v][1] + dl.pad_out
            } else {
                NEVER
            }
            .max(if used[v] { sel.end[v] } else { NEVER });
            if end >= worst - 1e-6 {
                let c = self.chosen(v, &sel);
                let late: Vec<String> = c
                    .leaves
                    .iter()
                    .filter(|&&l| self.driver[l as usize].is_some())
                    .map(|&l| format!("{}@{:.0}", self.sigs[l as usize].name(), self.leaf_arr(l, &sel.out)[0]))
                    .collect();
                out.push(format!(
                    "{} ({:?}, {} terms{}, {} leaves; nodes read: {})",
                    self.d.cells[v].name,
                    sel.style[v],
                    c.terms,
                    c.factored.map_or(String::new(), |f| format!(", factored {f:?}")),
                    c.leaves.len(),
                    late.join(" ")
                ));
            }
        }
        out
    }

    /// The lowest delay bound a cover can meet (ns), by the mapper's delays.
    pub fn fastest_delay(&self, prices: &Prices) -> f64 {
        self.delay(&self.fastest(prices, Ret::Through))
    }

    /// What one more level of cells costs (ns): the step of a sweep over delay bounds.
    pub fn level(&self) -> f64 {
        let dl = &self.arch.delays;
        dl.route + dl.array + dl.comb_out
    }

    /// The nodes of the cover a selection gives, and how many of its nodes read each node.
    fn cover(&self, sel: &Sel) -> (Vec<bool>, Vec<u32>) {
        let n = self.nodes.len();
        let mut used = vec![false; n];
        let mut refs = vec![0u32; n];
        let mut todo: Vec<usize> = (0..n).filter(|&v| !self.nodes[v].free).collect();
        for &v in &todo {
            used[v] = true;
        }
        while let Some(v) = todo.pop() {
            for &l in &self.chosen(v, sel).leaves {
                if let Some(u) = self.child(l) {
                    refs[u] += 1;
                    if !used[u] {
                        used[u] = true;
                        todo.push(u);
                    }
                }
            }
        }
        (used, refs)
    }

    /// Required times of the cover's nodes for delay bound `t`, each where [`Mapper::variant`]
    /// gives the node's arrival.
    fn required(&self, sel: &Sel, used: &[bool], t: f64) -> Vec<Arr> {
        let dl = &self.arch.delays;
        let mut req: Vec<Arr> = vec![[f64::INFINITY, f64::INFINITY]; self.nodes.len()];
        // the retimed nodes first: their registers' data are endpoints of the paths from
        // registers whatever is required of the nodes themselves, and may read nodes behind
        // them, which the sweep below has passed by then
        for &v in &self.order {
            if used[v] && sel.style[v] == Style::Retimed {
                let c = self.chosen(v, sel);
                let through = match c.factored {
                    Some((terms, _)) => self.cell_delay(terms) + dl.foldback,
                    None => self.cell_delay(c.terms.min(self.arch.max_terms())),
                };
                self.require(&c.leaves, [t - dl.setup - through, f64::INFINITY], &mut req);
            }
        }
        for &v in self.order.iter().rev() {
            if !used[v] {
                continue;
            }
            let node = &self.nodes[v];
            let c = self.chosen(v, sel);
            if sel.style[v] == Style::Retimed {
                continue;
            }
            if !node.comb {
                req[v][0] = req[v][0].min(t - dl.setup);
            } else if node.is_output {
                req[v][1] = req[v][1].min(t - dl.pad_out);
            }
            let out = if node.comb { dl.comb_out } else { 0.0 };
            let through = match (sel.style[v], c.factored) {
                (Style::Fold, _) => dl.foldback,
                (Style::Factored, Some((terms, _))) => self.cell_delay(terms) + dl.foldback + out,
                _ => self.cell_delay(c.terms.min(self.arch.max_terms())) + out,
            };
            self.require(&c.leaves, plus(req[v], -through), &mut req);
        }
        req
    }

    /// Pass a requirement at a block's inputs on to the nodes that drive `leaves` (through the
    /// netlist's foldbacks).
    fn require(&self, leaves: &[u32], at: Arr, req: &mut [Arr]) {
        for &l in leaves {
            if let Some(u) = self.driver[l as usize] {
                req[u] = [req[u][0].min(at[0]), req[u][1].min(at[1])];
            } else if let Some(r) = self.fold_reads.get(&l) {
                self.require(r, plus(at, -self.arch.delays.foldback), req);
            }
        }
    }

    /// A cover for delay bound `target` (ns; below [`Mapper::fastest_delay`] it is that) at
    /// `prices`.
    pub fn map(&self, target: f64, prices: &Prices) -> Mapping {
        const EPS: f64 = 1e-6;
        // with every retimed cut; then, at the bound that reaches, with the retimed cuts of the
        // enumeration alone and with none: of those that meet the bound the smallest. Retiming where it pays: a node as a register of its own is the
        // fastest way, but not always a smaller one (the registers it reads may all be read
        // elsewhere), and the cuts through a cover are more ways for the area steps to go
        // wrong as well as right
        let mut sel = self.select(target, prices, Ret::Through);
        let bound = target.max(self.delay(&sel));
        let area = |sel: &Sel| -> f64 {
            let (used, _) = self.cover(sel);
            (0..used.len()).filter(|&v| used[v]).map(|v| self.own_area(v, sel, prices)).sum()
        };
        let through = self.nodes.iter().any(|n| n.retimed.len() > n.enumerated);
        let any = self.nodes.iter().any(|n| !n.retimed.is_empty());
        // (against a cover with cuts through the cover, one of equal area must also be no
        // slower: the smallest cover of all has no bound, and there the faster of two equal
        // ones is the gain)
        let mut newer = through;
        for (ret, on) in [(Ret::Enumerated, through), (Ret::No, any)] {
            if on {
                let other = self.select(bound, prices, ret);
                let (a, b) = (area(&other), area(&sel));
                let smaller = a < b - EPS || (a <= b + EPS && (!newer || self.delay(&other) <= self.delay(&sel) + EPS));
                if self.delay(&other) <= bound + EPS && smaller {
                    sel = other;
                    newer = false;
                }
            }
        }
        self.emit(&sel, prices)
    }

    /// The selection of [`Mapper::map`], with or without retimed nodes.
    fn select(&self, target: f64, prices: &Prices, retimed: Ret) -> Sel {
        const EPS: f64 = 1e-6;
        let mut sel = self.fastest(prices, retimed);
        let target = target.max(self.delay(&sel));
        let meets = |a: Arr, end: f64, r: Arr| a[0] <= r[0] + EPS && a[1] <= r[1] + EPS && end <= target + EPS;
        // area flow under the required times, with the cover's own reference counts
        for _ in 0..3 {
            let (used, refs) = self.cover(&sel);
            let req = self.required(&sel, &used, target);
            let share = |u: usize| if refs[u] > 0 { refs[u] as f64 } else { self.nodes[u].fanout.max(1) as f64 };
            for &v in &self.order {
                let mut best: Option<(f64, f64, usize, Style, Arr, u8, f64)> = None;
                for (k, style) in self.variants(v, retimed) {
                    let Some((out, level, area, end)) = self.variant(v, k, style, &sel, prices) else { continue };
                    if !meets(out, end, if used[v] { req[v] } else { [f64::INFINITY; 2] }) {
                        continue;
                    }
                    let lf: f64 = self
                        .the_cut(v, k, style)
                        .leaves
                        .iter()
                        .filter_map(|&l| self.child(l))
                        .filter(|&u| self.nodes[u].free)
                        .map(|u| sel.flow[u] / share(u))
                        .sum();
                    if best.is_none_or(|b| (area + lf, self.key(out)) < (b.0, b.1)) {
                        best = Some((area + lf, self.key(out), k, style, out, level, end));
                    }
                }
                match best {
                    Some((f, _, k, style, out, level, end)) => self.take(&mut sel, v, k, style, out, level, f, end),
                    // no way in time: the leaves moved since the required times were taken.
                    // The fastest way now; the next round sees the new times
                    None => {
                        let (k, style, out, level, end) = self
                            .variants(v, retimed)
                            .filter_map(|(k, style)| {
                                self.variant(v, k, style, &sel, prices).map(|(out, level, _, end)| (k, style, out, level, end))
                            })
                            .min_by(|a, b| self.key(a.2).max(a.4).total_cmp(&self.key(b.2).max(b.4)))
                            .expect("a node has its own cut");
                        let f = sel.flow[v];
                        self.take(&mut sel, v, k, style, out, level, f, end);
                    }
                }
            }
            self.settle(&mut sel, prices, retimed);
        }
        // exact local area: per node of the cover the way whose own area and the area of the
        // nodes only it needs are the least, among the ways that arrive in time
        for _ in 0..2 {
            let (used, mut refs) = self.cover(&sel);
            let req = self.required(&sel, &used, target);
            for &v in &self.order {
                if !used[v] || (self.nodes[v].free && refs[v] == 0) {
                    continue;
                }
                let current = (sel.cut[v], sel.style[v]);
                self.deref(self.chosen(v, &sel), &sel, &mut refs, prices);
                // (of equal areas the way that reads fewer nodes that are only there while they
                // are read: a node that several cells read costs none of them anything, so none
                // would leave it; this way they do, and it goes)
                let mut best: Option<((f64, usize, f64), usize, Style, Arr, u8, f64)> = None;
                for (k, style) in self.variants(v, retimed) {
                    let Some((out, level, own, end)) = self.variant(v, k, style, &sel, prices) else { continue };
                    if !meets(out, end, req[v]) && (k, style) != current {
                        continue;
                    }
                    let c = self.the_cut(v, k, style);
                    let area = own + self.reference(c, &sel, &mut refs, prices);
                    self.deref(c, &sel, &mut refs, prices);
                    let shared = c.leaves.iter().filter(|&&l| self.driver[l as usize].is_some_and(|u| self.nodes[u].free)).count();
                    let rank = (area, shared, self.key(out));
                    if best.as_ref().is_none_or(|b| rank < b.0) {
                        best = Some((rank, k, style, out, level, end));
                    }
                }
                // (none: the current way became impossible as the nodes before it changed, a
                // foldback now a level too deep; the fastest way that is possible)
                let best = best.or_else(|| {
                    self.variants(v, retimed)
                        .filter_map(|(k, style)| {
                            self.variant(v, k, style, &sel, prices).map(|(out, level, _, end)| ((0.0, 0, 0.0), k, style, out, level, end))
                        })
                        .min_by(|a, b| self.key(a.3).max(a.5).total_cmp(&self.key(b.3).max(b.5)))
                });
                if let Some((_, k, style, out, level, end)) = best {
                    let f = sel.flow[v];
                    self.take(&mut sel, v, k, style, out, level, f, end);
                }
                self.reference(self.chosen(v, &sel), &sel, &mut refs, prices);
            }
            self.settle(&mut sel, prices, retimed);
        }
        sel
    }

    /// The area of node `u` as the selection builds it.
    fn own_area(&self, u: usize, sel: &Sel, prices: &Prices) -> f64 {
        let c = self.chosen(u, sel);
        match (sel.style[u], prices.fold, c.factored) {
            (Style::Fold, Some(p), _) => p,
            (Style::Factored | Style::Retimed, Some(p), Some((terms, folds))) => {
                self.arch.area(terms, prices.helper).unwrap_or(f64::INFINITY) + folds as f64 * p + self.input_price(c, prices)
            }
            _ => self.priced_area(c, prices),
        }
    }

    /// Take a cut into the cover: the area of the free nodes that only it reads.
    fn reference(&self, c: &Cut, sel: &Sel, refs: &mut [u32], prices: &Prices) -> f64 {
        let mut area = 0.0;
        for &l in &c.leaves {
            if let Some(u) = self.child(l) {
                refs[u] += 1;
                if refs[u] == 1 && self.nodes[u].free {
                    area += self.own_area(u, sel, prices) + self.reference(self.chosen(u, sel), sel, refs, prices);
                }
            }
        }
        area
    }

    /// Take a cut out of the cover again.
    fn deref(&self, c: &Cut, sel: &Sel, refs: &mut [u32], prices: &Prices) -> f64 {
        let mut area = 0.0;
        for &l in &c.leaves {
            if let Some(u) = self.child(l) {
                refs[u] -= 1;
                if refs[u] == 0 && self.nodes[u].free {
                    area += self.own_area(u, sel, prices) + self.deref(self.chosen(u, sel), sel, refs, prices);
                }
            }
        }
        area
    }

    /// The netlist of a selection's cover.
    fn emit(&self, sel: &Sel, prices: &Prices) -> Mapping {
        let (used, _) = self.cover(sel);
        let mut d = self.d.clone();
        let (mut cells, mut helpers, mut toggles, mut enables, mut retimed, mut area) = (0, 0, 0, 0, 0, 0.0);
        let mut flat: Vec<String> = vec![];
        let mut given: Vec<(String, (Sop, Sop))> = vec![];
        let mut kept_as_is = 0;
        let mut new_folds: Vec<(String, Vec<(Signal, bool)>)> = vec![];
        let mut folds: Vec<String> = vec![];
        let mut factored = 0;
        let mut xors = vec![];
        // the nodes built as the foldback of their complement: every reader's literal turns
        let mut turned = vec![false; self.sigs.len()];
        for (v, node) in self.nodes.iter().enumerate() {
            if used[v] && sel.style[v] == Style::Fold && node.cuts[sel.cut[v]].fold == Some(FoldKind::And) {
                for (k, t) in turned.iter_mut().enumerate() {
                    *t |= self.driver[k] == Some(v);
                }
            }
        }
        // the retimed nodes: their readers read the new register's output, turned where it
        // stores the complement
        let mut renamed: Vec<Option<Signal>> = vec![None; self.sigs.len()];
        for (v, node) in self.nodes.iter().enumerate() {
            if let (true, Style::Retimed, Some((_, inverted))) = (used[v], sel.style[v], self.chosen(v, sel).retime) {
                let _ = node;
                for k in 0..self.sigs.len() {
                    if self.driver[k] == Some(v) {
                        renamed[k] = Some(Signal::Fb(self.d.cells[v].name.clone(), true));
                        turned[k] |= inverted;
                    }
                }
            }
        }
        let literal =
            |s: u32, val: bool| (renamed[s as usize].clone().unwrap_or_else(|| self.sigs[s as usize].clone()), val ^ turned[s as usize]);
        let sop = |c: &[Cube], leaves: &[u32]| -> Sop {
            let mut s = Sop::zero();
            for q in c {
                s.push((0..leaves.len()).filter(|&i| q.care >> i & 1 == 1).map(|i| literal(leaves[i], q.val >> i & 1 == 1)).collect());
            }
            s
        };
        for (v, node) in self.nodes.iter().enumerate() {
            if !used[v] {
                continue;
            }
            let c = self.chosen(v, sel);
            area += self.own_area(v, sel, prices);
            let cell = &mut d.cells[v];
            if let (Style::Retimed, Some((source, _))) = (sel.style[v], c.retime) {
                // a register with the clock and reset of the registers it reads the data of
                cells += 1;
                retimed += 1;
                if let Some((terms, _)) = c.factored {
                    // its sum factored, as a factored cell's
                    helpers += self.arch.helpers(terms);
                    factored += 1;
                    let (mine, other, low) = factor_choice(Mode::Data, c.pos.as_deref(), c.neg.as_deref(), None, None, self.arch.invert)
                        .expect("a factored cut has its cover");
                    let free = self.arch.cell_terms.saturating_sub(self.nodes[source].special).max(1);
                    let (sum, made, flipped) = self.factored_sum(mine, other, &c.leaves, free, &turned, &renamed);
                    cell.data = sum;
                    cell.active_low = low ^ flipped;
                    new_folds.extend(made);
                } else {
                    flat.push(cell.name.clone());
                    helpers += self.arch.helpers(c.terms.min(self.arch.max_terms()));
                    let low = match (&c.pos, &c.neg) {
                        (Some(p), Some(ng)) => self.arch.invert && ng.len() < p.len(),
                        (p, _) => p.is_none(),
                    };
                    cell.data = sop(if low { &c.neg } else { &c.pos }.as_ref().expect("a retimed cut's cover"), &c.leaves);
                    cell.active_low = low;
                }
                cell.storage = Storage::Dff;
                cell.clk = self.d.cells[source].clk.clone();
                cell.ar = self.d.cells[source].ar.clone();
                (cell.ce, cell.ap) = (None, None);
                continue;
            }
            if sel.style[v] == Style::Fold {
                // a foldback: the node as the complement of one product (its own, or, turned,
                // its complement's); the passes behind the mapper make the hinted nodes foldbacks
                let product = if c.fold == Some(FoldKind::And) { &c.pos } else { &c.neg };
                cell.data = sop(product.as_ref().expect("a foldback's product"), &c.leaves);
                cell.active_low = true;
                folds.push(cell.name.clone());
                continue;
            }
            cells += 1;
            match (sel.style[v], c.factored) {
                (Style::Factored, Some((terms, _))) => {
                    // the factored sum itself, and its foldbacks as foldbacks of the netlist:
                    // the planner finds a sum that fits its cell and leaves it
                    helpers += self.arch.helpers(terms);
                    factored += 1;
                    let (mine, other, low) = factor_choice(
                        c.mode,
                        c.pos.as_deref(),
                        c.neg.as_deref(),
                        c.tog.as_ref().map(|t| &*t.0),
                        c.enable.as_ref(),
                        self.arch.invert,
                    )
                    .expect("a factored cut has its cover");
                    let extra = node.special + usize::from(c.mode == Mode::Enable);
                    let free = self.arch.cell_terms.saturating_sub(extra).max(1);
                    let (sum, made, flipped) = self.factored_sum(mine, other, &c.leaves, free, &turned, &renamed);
                    cell.data = sum;
                    cell.active_low = low ^ flipped;
                    match (c.mode, &c.enable) {
                        (Mode::Toggle, _) => {
                            cell.storage = Storage::Tff;
                            toggles += 1;
                        }
                        (Mode::Enable, Some(e)) => {
                            cell.ce = Some(sop(&[e.ce], &c.leaves));
                            enables += 1;
                        }
                        _ => {}
                    }
                    new_folds.extend(made);
                    continue;
                }
                _ => {
                    let h = self.arch.helpers(c.terms.min(self.arch.max_terms()));
                    helpers += h;
                    if h > 0 {
                        flat.push(cell.name.clone());
                    }
                }
            }
            if let (Mode::Enable, Some(e)) = (c.mode, &c.enable) {
                cell.ce = Some(sop(&[e.ce], &c.leaves));
                cell.data = sop(&e.cover, &c.leaves);
                cell.active_low = e.low;
                if e.toggle {
                    cell.storage = Storage::Tff;
                    toggles += 1;
                }
                enables += 1;
                continue;
            }
            if let (Mode::Xor, Some((i, g)), Some(p)) = (c.mode, &c.xor, &c.pos) {
                // the function as it is, and its split for the fitter (spec F4.6b): the
                // cheaper of g ⊕ x and !g ⊕ !x
                let low = matches!((&g.0, &g.1), (Some(a), Some(b)) if b.len() < a.len()) || g.0.is_none();
                let (a, b) = if low { (&g.1, &g.0) } else { (&g.0, &g.1) };
                let a = sop(a.as_ref().expect("the cheaper cover"), &c.leaves);
                let b = b.as_ref().map_or_else(|| a.complement(), |b| sop(b, &c.leaves));
                cell.data = sop(p, &c.leaves);
                cell.active_low = false;
                let split = crate::netlist::XorSplit { p: vec![literal(c.leaves[*i as usize], !low)], g: a, gbar: b };
                xors.push((cell.name.clone(), (cell.data.clone(), split)));
                continue;
            }
            match (c.mode, &c.tog, &c.pos, &c.neg) {
                (Mode::Toggle, Some((t, _)), _, _) => {
                    cell.storage = Storage::Tff;
                    cell.data = sop(t, &c.leaves);
                    cell.active_low = false;
                    toggles += 1;
                }
                // the polarity the cell had, unless the other is cheaper (or the only one)
                (_, _, Some(p), Some(ng)) => {
                    // the polarity the cell had; the other cover goes along, so that the
                    // planner, which takes the cheaper, does not have to compute it
                    let low = node.low;
                    cell.data = sop(if low { ng } else { p }, &c.leaves);
                    cell.active_low = low;
                    given.push((cell.name.clone(), (cell.data.clone(), sop(if low { p } else { ng }, &c.leaves))));
                }
                (_, _, Some(p), None) if self.arch.invert || !node.low => {
                    cell.data = sop(p, &c.leaves);
                    cell.active_low = false;
                }
                (_, _, None, Some(ng)) if self.arch.invert || node.low => {
                    cell.data = sop(ng, &c.leaves);
                    cell.active_low = true;
                }
                // no cover within the caps: the node's own function as it came, its literals as
                // every other reader's (a node it reads may be turned or retimed)
                _ => {
                    let mut data = Sop::zero();
                    for p in &node.local {
                        data.push(p.iter().map(|&(s, val)| literal(s, val)).collect());
                    }
                    cell.data = data;
                    kept_as_is += 1;
                }
            }
        }
        if kept_as_is > 0 && std::env::var_os("ATF15XX_FLOW_DEBUG").is_some() {
            eprintln!("mapper: {kept_as_is} cells with their own function as it came");
        }
        let dropped = (0..used.len()).filter(|&v| !used[v] && !self.nodes[v].comb).count();
        let absorbed = used.iter().filter(|u| !**u).count() - dropped;
        let mut k = 0;
        d.cells.retain(|_| {
            k += 1;
            used[k - 1]
        });
        if prices.fold.is_some() {
            d.fold_hints = folds.clone();
        }
        d.xor_given.extend(xors);
        d.flat_sums.extend(flat);
        d.complements.extend(given);
        // (the structural choices are the mapper's: the alternatives it did not take are gone)
        d.choices.clear();
        d.opaque.clear();
        // the special functions and the netlist's foldbacks read the turned and the retimed
        // nodes as the cells do
        if turned.iter().any(|t| *t) || renamed.iter().any(|r| r.is_some()) {
            let changed: Vec<(&Signal, Signal, bool)> = (0..turned.len())
                .filter(|&k| turned[k] || renamed[k].is_some())
                .map(|k| (&self.sigs[k], renamed[k].clone().unwrap_or_else(|| self.sigs[k].clone()), turned[k]))
                .collect();
            let turn = |p: &mut Vec<(Signal, bool)>| {
                for (s, v) in p.iter_mut() {
                    if let Some((_, name, turned)) = changed.iter().find(|(old, _, _)| *old == s) {
                        *v ^= *turned;
                        *s = name.clone();
                    }
                }
                p.sort();
            };
            for c in d.cells.iter_mut() {
                for f in [&mut c.clk, &mut c.ce, &mut c.ar, &mut c.ap, &mut c.oe].into_iter().flatten() {
                    f.0.iter_mut().for_each(turn);
                }
            }
            d.folds.values_mut().for_each(turn);
        }
        // (the foldbacks of the factored sums come with their literals as they must be: they
        // join the netlist's after those were rewritten. Rewriting them too turned every
        // literal of a turned node back, 2026-12-03: `nco12` failed its proof)
        d.folds.extend(new_folds);
        Mapping {
            design: d,
            cells,
            helpers,
            folds: folds.len(),
            factored,
            area,
            delay: self.delay(sel),
            toggles,
            enables,
            retimed,
            dropped,
            absorbed,
        }
    }

    /// A cover factored by foldbacks for a cell with `free` terms ([`factored_cover`]), as the
    /// netlist takes it: the sum, reading the foldbacks as foldback signals, the foldbacks
    /// (name, product; named by their products, as the planner names its own, so that equal
    /// products are one foldback), and whether it is the other polarity's cover.
    fn factored_sum(
        &self,
        mine: &Cover,
        other: Option<&Cover>,
        leaves: &[u32],
        free: usize,
        turned: &[bool],
        renamed: &[Option<Signal>],
    ) -> (Sop, Vec<(String, Vec<(Signal, bool)>)>, bool) {
        let n = leaves.len();
        let (sum, folds, flipped) = factored_cover(mine, other, n, free).expect("costed before");
        let literal = |i: usize, val: bool| {
            let s = leaves[i] as usize;
            (renamed.get(s).cloned().flatten().unwrap_or_else(|| self.sigs[s].clone()), val ^ turned.get(s).copied().unwrap_or(false))
        };
        let made: Vec<(String, Vec<(Signal, bool)>)> = folds
            .iter()
            .map(|f| {
                let mut p: Vec<(Signal, bool)> =
                    (0..n).filter(|&i| f.care >> i & 1 == 1).map(|i| literal(i, f.val >> i & 1 == 1)).collect();
                p.sort();
                let key = p.iter().map(|(s, v)| format!("{}{}", if *v { "" } else { "!" }, s)).collect::<Vec<_>>().join("&");
                (key, p)
            })
            .collect();
        let mut out = Sop::zero();
        for q in &sum {
            let mut p: Vec<(Signal, bool)> = (0..n).filter(|&i| q.care >> i & 1 == 1).map(|i| literal(i, q.val >> i & 1 == 1)).collect();
            p.extend((0..made.len()).filter(|&k| q.care >> (n + k) & 1 == 1).map(|k| (Signal::Fold(made[k].0.clone()), true)));
            out.push(p);
        }
        (out, made, flipped)
    }

    /// A cut as a cell, to rank the cuts by while they are enumerated: its delay and area with
    /// the sum as it is, or factored where no cell holds it as it is.
    fn as_cell(&self, c: &Cut) -> Option<(f64, f64)> {
        if c.terms != usize::MAX {
            return Some((self.cell_delay(c.terms.min(self.arch.max_terms())), self.cut_area(c, 1.0)));
        }
        let (terms, folds) = c.factored?;
        Some((self.cell_delay(terms) + self.arch.delays.foldback, self.arch.area(terms, 1.0)? + folds as f64 * 0.25))
    }

    /// The cuts of node `name`, one line each (`ATF15XX_MAP_TRACE=NAME`, for studying a mapping):
    /// leaves, the covers' sizes, the terms and mode as a cell, the factored terms and
    /// foldbacks, whether it can be a foldback.
    pub fn describe(&self, name: &str) -> String {
        let Some(v) = self.d.cell_index(name) else { return format!("no cell {name}") };
        let node = &self.nodes[v];
        let mut out = format!(
            "{name}: comb {} free {} through {} may_fold {} special {} fanins {}\n",
            node.comb,
            node.free,
            node.through,
            node.may_fold,
            node.special,
            node.fanins.len()
        );
        for c in node.cuts.iter().chain(&node.retimed) {
            let len = |x: &Option<Arc<Cover>>| x.as_ref().map_or("-".to_string(), |x| x.len().to_string());
            let leaves: Vec<String> = c.leaves.iter().map(|&l| self.sigs[l as usize].to_string()).collect();
            out += &format!(
                "  {}{} leaves, covers {}/{}, terms {} {:?}, factored {:?}, fold {:?}: {}\n",
                if c.retime.is_some() { "retimed, " } else { "" },
                c.leaves.len(),
                len(&c.pos),
                len(&c.neg),
                if c.terms == usize::MAX { "-".to_string() } else { c.terms.to_string() },
                c.mode,
                c.factored,
                c.fold,
                leaves.join(" ")
            );
        }
        out
    }

    /// Cuts in all, for the log.
    pub fn cut_count(&self) -> usize {
        self.nodes.iter().map(|n| n.cuts.len()).sum()
    }
}

#[cfg(test)]
mod tests;
