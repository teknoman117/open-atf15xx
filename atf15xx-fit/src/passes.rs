//! The netlist passes of the Verilog flow's strategy search (spec F10.3): what turns an imported
//! netlist into the one the fitter places, in a fixed order. [`prepare`] runs the passes that
//! depend only on a strategy's [`Knobs`] (cached per knobs by the search), [`finish`] the ones
//! that depend on the rest of the strategy. Each pass is a function of [`crate::opt`] or a
//! method of [`Design`]; this module only orders them.

use crate::netlist::Design;
use crate::opt;

/// What [`prepare`]'s passes depend on: the cache key of the search's netlist passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Knobs {
    /// Product terms per cell (its macrocell and cascade helpers) for inlining and splitting.
    pub mp: usize,
    /// Toggle (T flip-flop) recovery.
    pub toggles: bool,
    /// Clock-enable recovery.
    pub enables: bool,
    /// Inline nodes when the macrocell balance is a tie.
    pub ties: bool,
    /// The E5 cut mapper instead of the greedy inlining alone.
    pub cuts: bool,
    /// The cut mapper's cascade-helper weight, in tenths.
    pub cut_lambda: u8,
    /// Block-sized groups of register outputs for wide cells ([`opt::factor_groups`]).
    pub groups: bool,
}

/// The passes that depend only on [`Knobs`] (spec F10.3, passes 2–7), on a copy of `base`:
/// 2. toggle recovery (T flip-flops, `opt::apply_toggles`, from `toggle_analysis`, computed once
///    per search), dead cells removed, wide carries factored (`opt::factor_wide`);
/// 3. clock-enable recovery (`opt::recover_enables`), dead cells removed;
/// 4. the cut mapper (`crate::cuts::map_cuts`, with `cuts`);
/// 5. the greedy inlining (`opt::collapse_limited`);
/// 6. latch resets (`opt::recover_latch_resets`), dead cells removed;
/// 7. sums over the product limit split into buried OR nodes (`opt::split_large`).
///
/// Returns the netlist and the passes' log. With `ATF15XX_FLOW_DEBUG` or `ATF15XX_FLOW_TIMING`
/// each pass's time on stderr; `ATF15XX_FLOW_TRACE=CELL` follows one cell through the collapse.
pub fn prepare(base: &Design, k: Knobs, toggle_analysis: &std::sync::OnceLock<Vec<Option<opt::ToggleCand>>>) -> (Design, Vec<String>) {
    let Knobs { mp, toggles, enables, ties, cuts, cut_lambda, groups } = k;
    let mut d = base.clone();
    let mut log: Vec<String> = vec![];
    // with ATF15XX_FLOW_DEBUG or ATF15XX_FLOW_TIMING, the time of each netlist pass
    let dbg = std::env::var_os("ATF15XX_FLOW_DEBUG").is_some() || std::env::var_os("ATF15XX_FLOW_TIMING").is_some();
    let mut tp = std::time::Instant::now();
    let mut lap = |what: &str| {
        if dbg {
            eprintln!(
                "pass {what}: {:.2} s (max_products {mp}, toggles {toggles}, enables {enables}, ties {ties}, cuts {cuts})",
                tp.elapsed().as_secs_f64()
            );
        }
        tp = std::time::Instant::now();
    };
    if toggles {
        let a = toggle_analysis.get_or_init(|| opt::toggle_analysis(base));
        log.push(format!("{} T flip-flops", opt::apply_toggles(&mut d, mp, a)));
        opt::remove_dead(&mut d);
        if groups {
            // block-sized groups of register outputs first (spec F9.8a); the chain below then
            // only steps in for what is still too wide
            let n = opt::factor_groups(&mut d, GROUP_THRESHOLD, GROUP_SIZE);
            if n > 0 {
                log.push(format!("{n} group nodes"));
            }
        }
        let chains = opt::factor_wide(&mut d);
        if chains > 0 {
            log.push(format!("{chains} carry-chain nodes"));
        }
        lap("toggles");
    }
    if groups && !toggles {
        let n = opt::factor_groups(&mut d, GROUP_THRESHOLD, GROUP_SIZE);
        if n > 0 {
            log.push(format!("{n} group nodes"));
        }
        lap("groups");
    }
    if enables {
        log.push(format!("{} clock enables", opt::recover_enables(&mut d, mp)));
        opt::remove_dead(&mut d);
        lap("enables");
    }
    if let Ok(n) = std::env::var("ATF15XX_FLOW_TRACE") {
        if let Some(cell) = d.cell(&n) {
            eprintln!(
                "trace {n} before collapse: {} products over {} signals; data {:?} ce {:?}",
                cell.data.0.len(),
                cell.data.signals().len(),
                cell.data,
                cell.ce
            );
        }
    }
    if cuts {
        let env = |k: &str| std::env::var(k).ok();
        let co = crate::cuts::CutOptions {
            max_products: mp,
            k: env("ATF_CUTS_K").and_then(|v| v.parse().ok()).unwrap_or(12),
            helper_weight: cut_lambda as f64 / 10.0,
            recover: env("ATF_CUTS_RECOVER").and_then(|v| v.parse().ok()).unwrap_or(2),
            ..Default::default()
        };
        let tcut = std::time::Instant::now();
        let r = crate::cuts::map_cuts(&mut d, &co);
        if dbg {
            eprintln!("cuts: {r:?} ({:.2} s)", tcut.elapsed().as_secs_f64());
        }
        log.push(format!("cut mapping: {} of {} nodes kept", r.nodes_after, r.nodes_before));
        // what the cuts leave, the greedy inlining may still merge
        opt::collapse_limited(&mut d, mp, ties);
    } else {
        opt::collapse_limited(&mut d, mp, ties);
    }
    lap("collapse");
    if let Ok(n) = std::env::var("ATF15XX_FLOW_TRACE") {
        if let Some(cell) = d.cell(&n) {
            eprintln!(
                "trace {n} after collapse: {} products over {} signals; data {:?} ce {:?}",
                cell.data.0.len(),
                cell.data.signals().len(),
                cell.data,
                cell.ce
            );
        }
    }
    opt::recover_latch_resets(&mut d);
    opt::remove_dead(&mut d);
    let splits = opt::split_large(&mut d, mp);
    if splits > 0 {
        log.push(format!("{splits} OR nodes split off"));
    }
    lap("split");
    (d, log)
}

/// The mapper's netlists (spec F11, [`crate::map`]) for `base`, one per delay bound: the
/// fastest cover's delay, bounds a cell level apart above it and, last, no bound, with what
/// expansion takes weighed by `lambda` tenths. Before the mapper clock-enable recovery (with
/// `enables`); behind it latch resets, dead cells removed and what is still over `mp` products
/// split (as in [`prepare`]). Each netlist with its log line and the delay the mapper expects
/// of it (ns).
pub fn map_points(
    base: &Design,
    arch: &crate::map::arch::PlaArch,
    enables: bool,
    toggles: bool,
    retime: bool,
    mp: usize,
    lambda: u8,
    fold_price: Option<f64>,
    max_inputs: Option<usize>,
    points: usize,
    keep: &[String],
) -> Vec<(Design, Vec<String>, f64)> {
    let dbg = std::env::var_os("ATF15XX_FLOW_DEBUG").is_some() || std::env::var_os("ATF15XX_FLOW_TIMING").is_some();
    let t0 = std::time::Instant::now();
    let mut d = base.clone();
    let mut log: Vec<String> = vec![];
    // the registers' clock enables into their data: the mapper sees every register's whole
    // next-state function and chooses its mode (D or T, a clock enable, the XOR term) by cost
    let merged = d.merge_enables();
    if merged > 0 {
        log.push(format!("{merged} clock enables merged"));
    }
    let _ = enables;
    let mut o = crate::map::MapOptions::for_arch(arch);
    o.max_terms = mp;
    o.toggles = toggles;
    o.retime = retime;
    o.keep = keep.to_vec();
    // (test hooks: the cuts kept per node, the leaves a cut may have)
    let env = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<usize>().ok());
    o.cuts = env("ATF15XX_MAP_CUTS").unwrap_or(o.cuts);
    o.max_inputs = max_inputs.or(env("ATF15XX_MAP_INPUTS")).unwrap_or(o.max_inputs);
    let m = crate::map::Mapper::new(&d, arch, &o);
    let prices = crate::map::Prices { helper: lambda as f64 / 10.0, fold: fold_price };
    let folds = fold_price.is_some();
    let fastest = m.fastest_delay(&prices);
    if let Ok(names) = std::env::var("ATF15XX_MAP_TRACE") {
        for n in names.split(',') {
            eprint!("map trace (helper {lambda}, foldbacks {folds}): {}", m.describe(n));
        }
    }
    if dbg {
        eprintln!("mapper: {} cells, {} cuts, fastest {fastest:.1} ns ({:.2} s)", d.cells.len(), m.cut_count(), t0.elapsed().as_secs_f64());
    }
    (0..points)
        .map(|k| {
            // (the last point without a bound: the smallest cover the mapper finds, however
            // slow. A dense design fits nowhere else)
            let bound = if k + 1 == points && points > 1 { f64::INFINITY } else { fastest + k as f64 * m.level() };
            let r = m.map(bound, &prices);
            let delay = r.delay;
            // (a test hook: the mapped netlist against the mapper's input by simulation, as it
            // comes and with its hinted nodes made foldbacks)
            if std::env::var_os("ATF15XX_MAP_CHECK").is_some() {
                let mut folded = r.design.clone();
                for n in r.design.fold_hints.clone() {
                    folded.node_to_foldback(&n);
                }
                for (what, x) in [("mapped", &r.design), ("mapped, foldbacks made", &folded)] {
                    if let Some(diff) = crate::map::check::first_difference(&d, x, 400, 5) {
                        eprintln!("MAP CHECK (helper {lambda}, foldbacks {folds}, point {k}, {what}): {diff}");
                        // the output's cell in both netlists, and the nodes it reads
                        if let Some(name) = diff.split("output ").nth(1).and_then(|s| s.split(' ').next()) {
                            for (side, n) in [("in", &d), ("out", x)] {
                                let Some(c) = n.cell(name) else { continue };
                                eprintln!("  {side}: {name} {:?} low {} = {}", c.storage, c.active_low, c.data);
                                for s in c.data.signals() {
                                    if let Some(r) = n.cell(s.name()).filter(|r| r.storage == crate::netlist::Storage::Comb) {
                                        eprintln!("  {side}:   {} low {} = {}", r.name, r.active_low, r.data);
                                    }
                                    if let crate::logic::Signal::Fold(key) = &s {
                                        eprintln!("  {side}:   fold {key} = !({:?})", n.folds.get(key));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let mut log = log.clone();
            log.push(format!(
                "mapped for {:.0} ns: {} cells, {} helpers, {} foldbacks, {} factored sums, {} T flip-flops, {} clock enables, {} nodes retimed, {} registers dropped, {} nodes absorbed",
                r.delay, r.cells, r.helpers, r.folds, r.factored, r.toggles, r.enables, r.retimed, r.dropped, r.absorbed
            ));
            let mut d = r.design;
            opt::recover_latch_resets(&mut d);
            opt::remove_dead(&mut d);
            let splits = opt::split_large(&mut d, mp);
            if splits > 0 {
                log.push(format!("{splits} OR nodes split off"));
            }
            if dbg {
                eprintln!("mapper: point {k}: {} ({:.2} s)", log.last().expect("a line"), t0.elapsed().as_secs_f64());
            }
            (d, log, delay)
        })
        .collect()
}

/// A wide cell for [`opt::factor_groups`]: more signals than half a block's inputs.
const GROUP_THRESHOLD: usize = 20;
/// Registers per group: a logic block's macrocells.
const GROUP_SIZE: usize = 16;

/// The late passes' knobs ([`finish`]).
#[derive(Clone, Copy)]
pub struct Late<'a> {
    /// Retime state-only nodes ([`crate::retime::retime_state_nodes`]), each within `mp` products.
    pub retime: bool,
    pub mp: usize,
    /// Levels to take off the longest paths ([`opt::flatten_critical`]; 0 = none), each
    /// flattened cell within `flat_products` products.
    pub flat: u8,
    pub flat_products: usize,
    /// Nodes the design asks to keep (`Options::keep_nodes`).
    pub keep: &'a [String],
    /// Toggle recovery is on (the strategy's `toggles`).
    pub toggles: bool,
}

/// A strategy's passes after [`prepare`] (spec F10.3, passes 8–10): with `vcollapse` the
/// vendor-style collapse of combinatorial nodes into their readers (`Design::collapse_comb_nodes`,
/// the nodes that feed control functions kept and, with `special_foldback`, made foldback
/// signals first, at most one level with `fold_one_level`); then output registers absorbed into
/// their pins' cells and the special functions legalised. Returns the log's additions; `si`
/// labels the timing lines (`ATF15XX_FLOW_TIMING`).
pub fn finish(d: &mut Design, vcollapse: bool, special_foldback: bool, fold_one_level: bool, late: Late, si: usize) -> Vec<String> {
    let mut log = vec![];
    let tv = std::time::Instant::now();
    let timing = std::env::var_os("ATF15XX_FLOW_TIMING").is_some();
    if vcollapse {
        // shared nodes feeding control functions become foldback signals first (the vendor's
        // XXL_ nodes): they stay shared instead of being expanded into every reader.
        // 1. flatten the gate trees into those nodes (collapse everything else into them)
        use crate::{logic::Signal as Sg, netlist::Storage as St};
        let feeds_control: std::collections::BTreeSet<String> = d
            .cells
            .iter()
            .flat_map(|o| [&o.clk, &o.ce, &o.ar, &o.ap, &o.oe].into_iter().flatten().flat_map(|f| f.signals()))
            .filter_map(|s| if let Sg::Fb(n, false) = s { Some(n) } else { None })
            .collect();
        let mut held = vec![];
        for c in d.cells.iter_mut() {
            if !c.is_output && c.storage == St::Comb {
                if feeds_control.contains(&c.name) && c.node.is_none() {
                    c.node = Some(0);
                    held.push(c.name.clone());
                } else if !feeds_control.contains(&c.name) && c.node == Some(0) {
                    c.node = None;
                }
            }
        }
        d.collapse_comb_nodes();
        for c in d.cells.iter_mut() {
            if held.contains(&c.name) || (feeds_control.contains(&c.name) && c.node == Some(0)) {
                c.node = None;
            }
        }
        // 2. convert them
        // (only with foldback signals: otherwise they stay macrocell nodes, one UIM pass)
        let nf = if special_foldback { d.nodes_to_foldbacks_with(4, fold_one_level) } else { 0 };
        if nf > 0 {
            log.push(format!("{nf} nodes as foldback signals"));
        }
        // the flow's own collapse pinned the nodes it rejected (node marker 0); let the
        // fitter's vendor-style collapse (bounded by the 40 UIM inputs) decide instead
        for c in d.cells.iter_mut() {
            if !c.is_output && c.storage == crate::netlist::Storage::Comb && c.node == Some(0) {
                c.node = None;
            }
        }
        d.collapse_comb_nodes();
        if timing {
            eprintln!("strategy {si}: vendor-style collapse: {:.2} s", tv.elapsed().as_secs_f64());
        }
        log.push("vendor-style node collapse".into());
    } else if special_foldback {
        // without the collapse: the shared nodes that feed control functions (a common enable
        // or reset term) as foldback signals, where their complement is a product
        let nf = d.nodes_to_foldbacks_with(4, fold_one_level);
        if nf > 0 {
            log.push(format!("{nf} nodes as foldback signals"));
        }
    }
    // 8a. retiming of state-only nodes, 8b. the longest paths flattened (spec F4.2b, F4.2c)
    if late.retime {
        let n = crate::retime::retime_state_nodes(d, late.keep, late.mp.max(crate::capacity::PTS_PER_MC), opt::MAX_SUPPORT);
        if n > 0 {
            log.push(format!("{n} nodes retimed"));
        }
    }
    if late.flat > 0 {
        let n = opt::flatten_critical(d, late.flat_products, late.flat as usize);
        if n > 0 {
            log.push(format!("longest paths flattened by {n} level{}", if n == 1 { "" } else { "s" }));
        }
    }
    let tq = std::time::Instant::now();
    d.absorb_output_registers();
    let ta = tq.elapsed().as_secs_f64();
    d.legalize_special_functions_with(special_foldback);
    if timing {
        eprintln!("pass absorb: {ta:.2} s, legalize: {:.2} s", tq.elapsed().as_secs_f64() - ta);
    }
    // 10a. toggle flip-flops read off the covers (spec F7.4), then XOR operands absorbed (spec
    // F4.6b): a cell that is `product ⊕ node` takes the node's products into its sum, the
    // product onto the XOR's product term
    if late.toggles {
        let n = d.toggles_from_covers();
        if n > 0 {
            log.push(format!("{n} T flip-flops from their covers"));
        }
    }
    let n = d.absorb_xor_nodes(late.keep);
    if n > 0 {
        log.push(format!("{n} XOR operands absorbed"));
    }
    // 10b. the front end's foldback hints (spec F9.15), in the strategies with foldback signals:
    // readers first, so that a hinted node read by another stays a foldback of a foldback
    if special_foldback {
        let mut todo: Vec<String> = d.fold_hints.iter().filter(|n| d.cell(n).is_some()).cloned().collect();
        let mut made = 0;
        while !todo.is_empty() {
            let reads = |a: &str, b: &str| {
                d.cell(a).is_some_and(|c| c.inputs().iter().any(|s| matches!(s, crate::logic::Signal::Fb(n, _) if n == b)))
            };
            let pick = (0..todo.len()).find(|&i| !todo.iter().any(|r| *r != todo[i] && reads(r, &todo[i]))).unwrap_or(0);
            let name = todo.remove(pick);
            made += usize::from(d.node_to_foldback(&name));
        }
        if made > 0 {
            log.push(format!("{made} hinted nodes as foldbacks"));
        }
    }
    log
}
