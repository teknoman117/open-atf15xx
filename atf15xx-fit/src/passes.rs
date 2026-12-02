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
    let Knobs { mp, toggles, enables, ties, cuts, cut_lambda } = k;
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
        let chains = opt::factor_wide(&mut d);
        if chains > 0 {
            log.push(format!("{chains} carry-chain nodes"));
        }
        lap("toggles");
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

/// A strategy's passes after [`prepare`] (spec F10.3, passes 8–10): with `vcollapse` the
/// vendor-style collapse of combinatorial nodes into their readers (`Design::collapse_comb_nodes`,
/// the nodes that feed control functions kept and, with `special_foldback`, made foldback
/// signals first, at most one level with `fold_one_level`); then output registers absorbed into
/// their pins' cells and the special functions legalised. Returns the log's additions; `si`
/// labels the timing lines (`ATF15XX_FLOW_TIMING`).
pub fn finish(d: &mut Design, vcollapse: bool, special_foldback: bool, fold_one_level: bool, si: usize) -> Vec<String> {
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
    let tq = std::time::Instant::now();
    d.absorb_output_registers();
    let ta = tq.elapsed().as_secs_f64();
    d.legalize_special_functions_with(special_foldback);
    if timing {
        eprintln!("pass absorb: {ta:.2} s, legalize: {:.2} s", tq.elapsed().as_secs_f64() - ta);
    }
    log
}
