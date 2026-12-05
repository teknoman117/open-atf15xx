//! The netlist passes of the Verilog flow's search (spec F10.3): what turns an imported netlist
//! into the one the fitter places, in a fixed order. [`map_points`] runs the mapper (spec F11)
//! and the passes around it, once per set of prices and limits (cached by the search);
//! [`finish`] the late passes that depend on the rest of a strategy. Each pass is a function of
//! [`crate::map`], [`crate::opt`], [`crate::retime`] or a method of [`Design`]; this module only
//! orders them.

use crate::netlist::Design;
use crate::opt;

/// The mapper's netlists (spec F11, [`crate::map`]) for `base`, one per delay bound: the
/// fastest cover's delay, bounds a cell level apart above it and, last, no bound, with what
/// expansion takes weighed by `lambda` tenths, a foldback at `fold_price` cells (none: no
/// foldbacks) and cuts of at most `max_inputs` leaves (none: the mapper's own limit). Before the
/// mapper the registers' clock enables are merged into their data (the mapper finds them
/// again); behind it latch resets, dead cells removed and what is still over `mp` products
/// split. Each netlist with its log line and the delay the mapper expects of it (ns).
pub fn map_points(
    base: &Design,
    arch: &crate::map::arch::PlaArch,
    toggles: bool,
    retime: bool,
    mp: usize,
    lambda: u8,
    fold_price: Option<f64>,
    max_inputs: Option<usize>,
    input_price: f64,
    wide_xor: bool,
    points: usize,
    keep: &[String],
) -> Vec<(Design, Vec<String>, f64, bool)> {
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
    // special functions flattened into the nodes they read, where they then need no macrocell
    // (spec F11.4a; ATF15XX_MAP_OFF=specials, a test hook)
    if std::env::var("ATF15XX_MAP_OFF").map_or(true, |v| !v.contains("specials")) {
        let n = d.inline_special_nodes(keep);
        if n > 0 {
            log.push(format!("{n} special functions flattened"));
        }
    }
    let mut o = crate::map::MapOptions::for_arch(arch);
    o.max_terms = mp;
    o.toggles = toggles;
    o.retime = retime;
    o.keep = keep.to_vec();
    // (test hooks: the cuts kept per node, the leaves a cut may have)
    let env = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<usize>().ok());
    o.cuts = env("ATF15XX_MAP_CUTS").unwrap_or(o.cuts);
    o.max_inputs = max_inputs.or(env("ATF15XX_MAP_INPUTS")).unwrap_or(o.max_inputs);
    o.wide_xor = wide_xor || std::env::var_os("ATF15XX_MAP_WIDE_XOR").is_some();
    // the structural choices (spec F11.3a): wide ANDs as ANDs of block-sized groups
    if std::env::var("ATF15XX_MAP_OFF").map_or(true, |v| !v.contains("groups")) {
        let n = crate::map::choices::add_groups(&mut d, arch.block_cells, arch.block_cells);
        if n > 0 {
            log.push(format!("{n} wide ANDs with block-sized groups as choices"));
        }
    }
    // (test hook: the mapper's input as a .tt2, for a fixture of `tests/mapping.rs`; the first
    // mapping of a build only)
    if let Ok(path) = std::env::var("ATF15XX_MAP_DUMP") {
        if !std::path::Path::new(&path).exists() {
            if let Ok(text) = crate::tt2out::write(&d, "f1508tqfp100") {
                let _ = std::fs::write(&path, text);
            }
        }
    }
    let mut m = crate::map::Mapper::new(&d, arch, &o);
    let prices = crate::map::Prices { helper: lambda as f64 / 10.0, fold: fold_price, input: input_price };
    let folds = fold_price.is_some();
    // retimed cuts through the covers of the bounds that will be swept (spec F11.5a): they
    // can lower the fastest bound, so before it is taken (ATF15XX_MAP_OFF=through, a test hook)
    if std::env::var("ATF15XX_MAP_OFF").map_or(true, |v| !v.contains("through")) {
        let first = m.fastest_delay(&prices);
        let bounds: Vec<f64> =
            (0..points).map(|k| if k + 1 == points && points > 1 { f64::INFINITY } else { first + k as f64 * m.level() }).collect();
        let rounds = std::env::var("ATF15XX_MAP_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
        let n = m.refine(&bounds, &prices, rounds);
        if dbg {
            eprintln!("mapper: {n} retimed cuts through the covers, fastest {first:.1} -> {:.1} ns", m.fastest_delay(&prices));
            if std::env::var_os("ATF15XX_MAP_CRITICAL").is_some() {
                for c in m.critical(&prices) {
                    eprintln!("  critical: {c}");
                }
            }
        }
    }
    let fastest = m.fastest_delay(&prices);
    if let Ok(names) = std::env::var("ATF15XX_MAP_TRACE") {
        for n in names.split(',') {
            eprint!("map trace (helper {lambda}, foldbacks {folds}): {}", m.describe(n));
        }
    }
    if dbg {
        eprintln!(
            "mapper: {} cells ({} combinatorial, {} kept by number), {} cuts, fastest {fastest:.1} ns ({:.2} s)",
            d.cells.len(),
            d.cells.iter().filter(|c| c.storage == crate::netlist::Storage::Comb).count(),
            d.cells.iter().filter(|c| c.storage == crate::netlist::Storage::Comb && c.node.is_some()).count(),
            m.cut_count(),
            t0.elapsed().as_secs_f64()
        );
    }
    (0..points)
        .map(|k| {
            // (the last point without a bound: the smallest cover the mapper finds, however
            // slow. A dense design fits nowhere else)
            let bound = if k + 1 == points && points > 1 { f64::INFINITY } else { fastest + k as f64 * m.level() };
            let r = m.map(bound, &prices);
            let delay = r.delay;
            // (covers with cells past a macrocell's terms: where the XOR term on wide cuts
            // can make a difference, `search`)
            let expands = r.helpers > 0 || r.factored > 0;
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
            (d, log, delay, expands)
        })
        .collect()
}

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
    /// Toggle flip-flops allowed (`SearchOptions::toggles`).
    pub toggles: bool,
}

/// A strategy's passes after [`map_points`] (spec F10.3): the level-saving passes of the
/// strategy (retiming over feedback, flattening), output registers absorbed into their pins'
/// cells, the special functions legalised (with `special_foldback` shared control terms as
/// foldback signals), toggle flip-flops read off the covers and XOR operands absorbed, and
/// the nodes the mapper built as foldbacks made foldbacks.
pub fn finish(d: &mut Design, special_foldback: bool, late: Late) -> Vec<String> {
    let mut log = vec![];
    let timing = std::env::var_os("ATF15XX_FLOW_TIMING").is_some();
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
