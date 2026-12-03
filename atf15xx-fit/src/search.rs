//! The fitting-strategy search (spec F7.4, F8.7, F9.9, F9.11): the netlist passes of
//! [`crate::opt`] and the fitter's own collapse in several combinations, each fitted with
//! [`fit_design`], the best fit kept by [`fit_key`] against the timing targets. Front ends
//! (`atf15xx-yosys`) hand it a [`Design`] and get the chosen [`FitResult`] back.

use crate::capacity::MAX_CHAIN_PTS;
use crate::fit::{fit_design, FitResult, Options, Place};
use crate::netlist::Design;
use crate::opt;
use atf15xx_arch::Device;
use std::path::PathBuf;

/// Timing targets (spec F8.7): what the flow must meet before it optimises area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimingTargets {
    /// Register-to-register frequency for every clock, MHz.
    pub fmax: Option<f64>,
    /// Per clock port (Verilog name): MHz.
    pub clocks: Vec<(String, f64)>,
    /// Maximum pin-to-pin (tPD), clock-to-output (tCO) and input setup (tSU) delays, ns.
    pub tpd: Option<f64>,
    pub tco: Option<f64>,
    pub tsu: Option<f64>,
    pub goal: Goal,
}

impl TimingTargets {
    pub fn any(&self) -> bool {
        self.fmax.is_some() || !self.clocks.is_empty() || self.tpd.is_some() || self.tco.is_some() || self.tsu.is_some()
    }
}

/// What the flow optimises once the timing targets are met (or when there are none): how much
/// delay a macrocell is worth (spec F8.7, [`delay_exponent`]). Every goal fits the same
/// strategies; they differ in which fit they keep.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Goal {
    /// Balanced (default): few macrocells, but a faster fit is taken when it costs few (1 % of
    /// the macrocells for 2 % of the delay).
    #[default]
    Area,
    /// The fastest fit that is worth its macrocells (up to 2 % more for 1 % less delay).
    Speed,
    /// The fewest macrocells, unless one more buys much speed (1 % for 10 % of the delay).
    Density,
}

/// What the search is asked for, besides the fitter options.
#[derive(Clone, Debug)]
pub struct SearchOptions {
    /// Product terms per cell (its macrocell and cascade helpers) for inlining and splitting.
    pub max_products: usize,
    /// `max_products` was given explicitly (fewer strategies are tried).
    pub max_products_given: bool,
    /// A limit in seconds after which no further fitting strategy is started, or none (the
    /// default). **Without it a search is a function of its inputs**: the same netlist, part and
    /// options give the same fuses on every machine and in every run, however busy the machine
    /// is. With it the clock decides which strategies are reached, so the result can differ
    /// from run to run; a search that reaches the limit says so. (Until 2026-12-02 there was
    /// always a limit, 25 s, and the largest designs of the RTL tests came out different from
    /// one run of the test suite to the next: `alu8_pinned` 62 or 65 macrocells. A scan of every
    /// strategy takes at most 27 s on those designs.)
    pub fit_time: Option<u64>,
    /// Toggle (T flip-flop) recovery.
    pub toggles: bool,
    /// Retiming (spec F4.2b, F11.5): logic behind registers may be computed in front of them,
    /// and registers nothing reads any more are left out. It lengthens the input setup time of
    /// the pins those registers sampled.
    pub retime: bool,
    /// Also render the netlist as `.tt2` (the first strategy's, or the chosen one's).
    pub emit_tt2: bool,
    /// Directory for the pre-fit `.tt2` and the vendor command line (with `emit_tt2`), written
    /// before fitting so that a failed fit can be inspected.
    pub debug_dir: Option<PathBuf>,
    /// Speed grade for timing (`-7` … `-25`).
    pub grade: String,
    pub targets: TimingTargets,
    /// Per-clock targets resolved to netlist names: (Verilog name, netlist name, MHz).
    pub clocks: Vec<(String, String, f64)>,
}

/// The chosen fit.
#[derive(Clone)]
pub struct Found {
    pub result: FitResult,
    /// The `.tt2` of the chosen strategy's netlist (with `emit_tt2`).
    pub tt2: Option<String>,
    /// The chosen strategy and its netlist-pass log, for the summary.
    pub strategy: String,
    pub warnings: Vec<String>,
    /// Its [`rank`], macrocells ([`macrocells_used`]) and fmax (MHz; none without a
    /// register-to-register path).
    pub rank: Rank,
    pub macrocells: usize,
    pub fmax_mhz: Option<f64>,
    /// The trade-offs the search saw (spec F8.7): the fits no other fit beats in both
    /// macrocells and delay, as [`Point`]s, fewest macrocells first.
    pub front: Vec<Point>,
}

/// A fit in the trade-off list: (macrocells, delay in ns, longest input setup in ns or 0). The
/// setup time is reported, not ranked (unless a `tsu` target is given): retiming in front of
/// input registers buys fmax with it.
pub type Point = (usize, f64, f64);

/// The fits of `points` that no other beats in both macrocells and delay, fewest macrocells
/// first (of equal ones the shorter setup).
pub fn pareto(mut points: Vec<Point>) -> Vec<Point> {
    points.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2)));
    let mut out: Vec<Point> = vec![];
    for p in points {
        if out.last().map_or(true, |l| p.1 < l.1) {
            out.push(p);
        }
    }
    out
}

/// A fit's rank, larger is better ([`rank`]).
pub type Rank = (bool, f64, f64, f64);

/// The rank of a fit (spec F8.7), larger is better: meeting the timing targets first; of fits
/// that all miss them, the one that misses by less; then the goal's cost of macrocells and delay
/// ([`fit_key`]). Every choice between fits uses it: the strategies of a search, the cell orders
/// (spec F9.13) and the front end's candidates (spec F9.9, [`best`]).
pub fn rank(r: &FitResult, so: &SearchOptions) -> Result<Rank, String> {
    measure(r, so).map(|m| m.rank)
}

/// A fit measured: its [`rank`], macrocells ([`macrocells_used`]), fmax (MHz, none without a
/// register-to-register path) and the delay the rank uses ([`delay_ns`]).
#[derive(Clone, Copy, Debug)]
pub struct Measure {
    pub rank: Rank,
    pub macrocells: usize,
    pub fmax_mhz: Option<f64>,
    pub delay_ns: f64,
    /// The longest input setup time (ns), 0 without a registered input path.
    pub tsu_ns: f64,
}

/// [`Measure`] of a fit.
pub fn measure(r: &FitResult, so: &SearchOptions) -> Result<Measure, String> {
    let macrocells = macrocells_used(r);
    let rep = timing_of(r, &so.grade)?;
    let delay = delay_ns(&rep);
    let (met, short) =
        if so.targets.any() { judge_report(&rep, r, &so.targets, &so.clocks).map(|(ok, _, _, s)| (ok, s))? } else { (true, 0.0) };
    let tsu_ns = rep.tsu.first().map_or(0.0, |p| p.ns);
    Ok(Measure {
        rank: fit_key(so.targets.goal, met, short, macrocells, delay),
        macrocells,
        fmax_mhz: rep.fmax_mhz,
        delay_ns: delay,
        tsu_ns,
    })
}

/// The delay a fit is ranked by (spec F8.7): the longer of its register-to-register period and
/// its longest pin-to-pin delay (tPD); for a design with neither, its longest input setup path
/// (tSU); 1 ns if it has no timed path at all.
pub fn delay_ns(rep: &atf15xx_sim::timing::Report) -> f64 {
    let period = rep.fmax_mhz.filter(|f| *f > 0.0).map(|f| 1000.0 / f);
    let tpd = rep.tpd.first().map(|p| p.ns);
    match (period, tpd) {
        (Some(a), Some(b)) => a.max(b),
        (Some(a), None) | (None, Some(a)) => a,
        (None, None) => rep.tsu.first().map_or(1.0, |p| p.ns.max(1.0)),
    }
}

/// How much delay a goal gives for macrocells (spec F8.7): the cost of a fit is
/// `macrocells × delay^e`. Density: 1 % fewer macrocells is worth up to 10 % more delay; area
/// (the default): 2 %; speed: 1 % less delay is worth up to 2 % more macrocells.
pub fn delay_exponent(goal: Goal) -> f64 {
    match goal {
        Goal::Density => 0.1,
        Goal::Area => 0.5,
        Goal::Speed => 2.0,
    }
}

/// One of a front end's alternative netlists for a design (spec F9.9: the Yosys mappings, the
/// ways of building wide compares), with what to fit it with; `part` names the part in messages.
pub struct Candidate {
    pub design: Design,
    pub opts: Options,
    pub so: SearchOptions,
    pub part: String,
}

/// [`search`] for every candidate, side by side (rayon): each one's outcome, in order. A
/// candidate that cannot fit by [`check_bounds`] fails without a search. Candidates that are
/// the same netlist with the same options (two mappings or piece forms that came out alike) are
/// searched once and share the outcome (2026-12-02: 43 of the searches of the 143 RTL runs, 15 %
/// of the work).
pub fn search_all(dev: &'static Device, candidates: Vec<Candidate>) -> Vec<Result<Found, String>> {
    use rayon::prelude::*;
    let keys: Vec<u64> = candidates.iter().map(|c| hash_of(&format!("{:?}|{:?}|{:?}|{}", c.design, c.opts, c.so, c.part))).collect();
    let first: Vec<usize> = (0..keys.len()).map(|i| keys.iter().position(|k| *k == keys[i]).expect("its own key")).collect();
    let fits = FitCache::default();
    let found: Vec<Option<Result<Found, String>>> = candidates
        .into_par_iter()
        .enumerate()
        .map(|(i, c)| {
            (first[i] == i).then(|| {
                check_bounds(&c.design, dev, &c.opts, &c.part)?;
                search_sharing(dev, c.design, &c.opts, &c.so, &fits)
            })
        })
        .collect();
    (0..found.len()).map(|i| found[first[i]].clone().expect("the first of its kind was searched")).collect()
}

/// The index of the best of `found` by [`rank`] (the first on a tie), if any fitted.
pub fn best(found: &[Result<Found, String>]) -> Option<usize> {
    let mut b: Option<(usize, Rank)> = None;
    for (k, f) in found.iter().enumerate() {
        if let Ok(f) = f {
            if b.map_or(true, |(_, r)| f.rank > r) {
                b = Some((k, f.rank));
            }
        }
    }
    b.map(|(k, _)| k)
}

/// Bounds that no strategy can beat, checked before the (possibly long) netlist passes: one
/// macrocell flip-flop per register, and enough pins. `label` names the part in the messages.
pub fn check_bounds(d: &Design, dev: &Device, opts: &Options, label: &str) -> Result<(), String> {
    // every register or latch needs a macrocell's flip-flop (logic doubling only pairs a buried
    // register with combinatorial logic): more than the device has can never fit, whatever the
    // strategies do, so say so before the (possibly long) mapping passes
    let regs = d.cells.iter().filter(|c| c.storage != crate::netlist::Storage::Comb).count();
    let mcs = dev.family.macrocells();
    if regs > mcs {
        return Err(format!("fit failed: {regs} registers need at least {regs} macrocells (one flip-flop each), the {label} has {mcs}"));
    }
    // likewise pins: outputs need I/O pins, inputs any pin
    let (outs, ins) = (d.cells.iter().filter(|c| c.is_output).count(), d.inputs.len());
    let dedicated = [dev.gclk1, dev.gclk2_oe2, dev.oe1, dev.gclr].iter().collect::<std::collections::BTreeSet<_>>().len();
    // inputs may also use the input-only and the dedicated (GCLK/OE/GCLR) pins
    // with JTAG enabled its four pins are reserved
    let jtag_io = if opts.jtag { dev.io_pins().filter(|(p, _)| dev.is_jtag_pin(*p)).count() } else { 0 };
    let (io, input_only) = (dev.io_pins().count() - jtag_io, dev.input_only_pins().count() + dedicated);
    if outs > io || outs + ins > io + input_only {
        return Err(format!(
            "fit failed: {outs} outputs and {ins} inputs need {} pins ({outs} of them I/O pins), the {label} has {} ({io} I/O)",
            outs + ins,
            io + input_only
        ));
    }
    Ok(())
}

/// The ranking of fits, larger is better, shared by the strategy search, the cell orders, the
/// piece forms and the mappings (spec F8.7): meeting the timing targets; then missing them by
/// less (`shortfall`, 0 when met or without targets); then the lower cost `macrocells ×
/// delay^e` with the goal's exponent ([`delay_exponent`]; compared as its logarithm); then fewer
/// macrocells.
pub fn fit_key(goal: Goal, met: bool, shortfall: f64, macrocells: usize, delay_ns: f64) -> Rank {
    let cost = (macrocells.max(1) as f64).ln() + delay_exponent(goal) * delay_ns.max(1e-3).ln();
    (met, -shortfall, -cost, -(macrocells as f64))
}

/// A fit against the timing targets (spec F8.7): all met?, its fmax (MHz, infinite without
/// register paths), the violations as text, and the worst relative shortfall over all targets
/// (0 when all are met; `(want - got) / want` for a frequency, `(got - want) / want` for a
/// delay; 1 for a clock target that cannot be measured), which ranks fits that all miss.
/// `clocks`: (Verilog name, netlist name, MHz).
pub fn judge(
    r: &FitResult,
    t: &TimingTargets,
    grade: &str,
    clocks: &[(String, String, f64)],
) -> Result<(bool, f64, Vec<String>, f64), String> {
    judge_report(&timing_of(r, grade)?, r, t, clocks)
}

/// [`judge`] from the fit's timing report.
pub fn judge_report(
    rep: &atf15xx_sim::timing::Report,
    r: &FitResult,
    t: &TimingTargets,
    clocks: &[(String, String, f64)],
) -> Result<(bool, f64, Vec<String>, f64), String> {
    let fmax = rep.fmax_mhz.unwrap_or(f64::INFINITY);
    let mut v = vec![];
    let mut short = 0f64;
    if let Some(want) = t.fmax {
        if fmax < want {
            v.push(format!("fmax {fmax:.1} MHz < {want:.1} MHz"));
            short = short.max((want - fmax) / want);
        }
    }
    for (vname, nname, want) in clocks {
        let pin = r.placement.iter().find(|(n, _)| n == nname).and_then(|(_, p)| match p {
            Place::Pin { pin, .. } | Place::Dedicated { pin, .. } => Some(*pin),
            _ => None,
        });
        match pin.map(|p| rep.period_for_clock(p)) {
            None => {
                v.push(format!("clock {vname}: not on a pin"));
                short = short.max(1.0);
            }
            Some(None) => {}
            Some(Some(per)) => {
                let f = 1000.0 / per;
                if f < *want {
                    v.push(format!("clock {vname}: {f:.1} MHz < {want:.1} MHz"));
                    short = short.max((want - f) / want);
                }
            }
        }
    }
    for (what, worst, want) in [
        ("tPD", rep.tpd.first().map(|p| p.ns), t.tpd),
        ("tCO", rep.tco.first().map(|p| p.ns), t.tco),
        ("tSU", rep.tsu.first().map(|p| p.ns), t.tsu),
    ] {
        if let (Some(w), Some(want)) = (worst, want) {
            if w > want {
                v.push(format!("{what} {w:.1} ns > {want:.1} ns"));
                short = short.max((w - want) / want);
            }
        }
    }
    Ok((v.is_empty(), fmax, v, short))
}

/// One fitting strategy of the flow (spec F7.4, F9.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Strategy {
    /// Product terms per cell (its macrocell and cascade helpers) for inlining and splitting.
    mp: usize,
    /// Inline nodes when the macrocell balance is a tie.
    ties: bool,
    /// Clock-enable recovery.
    enables: bool,
    /// Spread output pins over the blocks.
    spread: bool,
    /// Shuffle the cell order (0 = netlist order).
    seed: u64,
    /// The fitter's vendor-style node collapse (dense designs).
    vcollapse: bool,
    /// Toggle (T flip-flop) recovery.
    toggles: bool,
    /// Shared nodes feeding control functions as foldback signals.
    special_foldback: bool,
    /// Foldback signals limited to one foldback level (spec F8.7): faster, may cost macrocells.
    fold_one_level: bool,
    /// Input registers packed into their pins' macrocells (`Options::pack_input_registers`):
    /// saves a macrocell where one is short, but their clock enable is slower (SELFPROGRAMBOARD:
    /// 60 macrocells either way, 52.6 MHz packed, 55.6 MHz not).
    pack_inputs: bool,
    /// The fitter's rescue (`Options::rescue`): the scanning goals' second pass over the
    /// strategies that ran out of macrocells or product terms.
    rescue: bool,
    /// The E5 cut mapper (`cuts::map_cuts`, macrocell cost, area flow) instead of
    /// `opt::collapse_limited`'s greedy inlining.
    cuts: bool,
    /// Its cascade-helper weight in tenths (`CutOptions::helper_weight`).
    cut_lambda: u8,
    /// Wide cells above PT-free input registers, whose macrocells lend their PTs to the chain
    /// (`Options::share_helpers`).
    share: bool,
    /// The cell order the fitter places in (spec F9.13): 0 the structural chain, 1 the natural
    /// order of the names, 2 the chain reversed; each independent of the netlist's order.
    order: u8,
    /// State-only nodes retimed into registers (`retime::retime_state_nodes`, spec F4.2b).
    retime: bool,
    /// Levels taken off the longest paths (`opt::flatten_critical`, spec F4.2c; 0 = none).
    flat: u8,
    /// Block-sized groups for wide cells (`opt::factor_groups`, spec F9.8a).
    groups: bool,
    /// The mapper (spec F11, `crate::map`) in place of the inlining passes: 0 = not; k = its
    /// cover for the delay bound k − 1 cell levels above the fastest (`passes::map_points`).
    map: u8,
    /// The mapper's price of a foldback, in hundredths of a cell (0: no foldbacks).
    fold_price: u8,
    /// The leaves a cut of the mapper may have (0: the mapper's own limit, `MapOptions`).
    max_in: u8,
}

/// The mapper's cut widths after a block of a fit could not be routed (spec F11.9): a block
/// reads 40 signals for its 16 cells, and cells that each read up to 36 need not share them.
const NARROWER: [u8; 3] = [30, 24, 16];

/// A foldback's price for the mapper (spec F11.5): a quarter of a cell (one of a cell's five
/// terms, and a little for the block it ties its readers to); a tenth where macrocells are
/// short.
const FOLD_PRICE: u8 = 25;
const FOLD_PRICE_SHORT: u8 = 10;
/// Macrocells are short when the best fit takes more than this share of the device's (%).
const SHORT_OF_MACROCELLS: usize = 85;

/// Mapper points per netlist: the fastest cover, three looser bounds, and no bound.
const MAP_POINTS: u8 = 5;

/// Static timing of a fit (spec F8.5) at `grade`, 5 V outputs.
pub fn timing_of(r: &FitResult, grade: &str) -> Result<atf15xx_sim::timing::Report, String> {
    let m = atf15xx_sim::model::Model::new(r.device, &r.fuses.bits, atf15xx_sim::model::Options::default());
    let p = atf15xx_sim::timing::Params::for_model(&m, grade)?;
    Ok(atf15xx_sim::timing::analyse(&m, &p, atf15xx_sim::timing::Vccio::V5))
}

/// Fit `d` with the strategies of spec F7.4/F9.9 in each of the flow's cell orders (spec F9.13)
/// and keep the best (spec F8.7).
pub fn search(dev: &'static Device, d: Design, opts: &Options, so: &SearchOptions) -> Result<Found, String> {
    search_sharing(dev, d, opts, so, &FitCache::default())
}

/// [`search`] with the fit cache of the build (`fits`).
pub fn search_sharing(dev: &'static Device, mut d: Design, opts: &Options, so: &SearchOptions, fits: &FitCache) -> Result<Found, String> {
    // test hook: the cells in another order, as another Yosys run might number them; with it
    // set, a fit should change nothing (spec F9.13)
    if let Some(seed) = std::env::var("ATF15XX_SHUFFLE_CELLS").ok().and_then(|v| v.parse().ok()) {
        shuffle(&mut d.cells, seed);
    }
    // the netlist passes and the fitter see the cells in an order of the netlist's own making
    order_cells(&mut d, 0);
    let t0 = std::time::Instant::now();
    let mut best: Option<Found> = None;
    let mut first_err = None;
    let mut front: Vec<Point> = vec![];
    static SEARCHES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let shared = Shared {
        id: SEARCHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        fit_cache: fits.clone(),
        // what else a fit depends on: the part and the options every strategy starts from
        fit_scope: hash_of(&format!("{}|{opts:?}", dev.name)),
        ..Default::default()
    };
    // a test hook keeping the netlist's order has only that one order; ATF15XX_ORDERS (test
    // hook) lists the orders to run, e.g. `0,2`
    let orders: Vec<u8> = if std::env::var("ATF15XX_CELL_ORDER").as_deref() == Ok("netlist") {
        vec![0]
    } else if let Ok(v) = std::env::var("ATF15XX_ORDERS") {
        v.split(',').filter_map(|x| x.trim().parse().ok()).filter(|&x: &u8| x < 3).collect()
    } else {
        vec![0, 1, 2]
    };
    // the orders' searches run side by side (each a pure function of the netlist and its order;
    // the netlist passes run once, on the structural order, and the orders share them: passes
    // per order cost ×2.5–3 build time for little gain, log 05)
    use rayon::prelude::*;
    let found: Vec<Result<Found, String>> =
        orders.into_par_iter().map(|order| search_in_order(dev, &d, opts, so, order, t0, &shared)).collect();
    for f in found {
        match f {
            Ok(f) => {
                front.extend(f.front.iter().copied());
                if best.as_ref().map_or(true, |b| f.rank > b.rank) {
                    best = Some(f);
                }
            }
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
    }
    let mut best = best.ok_or_else(|| first_err.unwrap_or_else(|| "no fit".into()))?;
    best.front = pareto(front);
    Ok(best)
}

type Prefix = std::sync::Arc<std::sync::OnceLock<(crate::netlist::Design, Vec<String>)>>;
type MapSlot = std::sync::Arc<std::sync::OnceLock<Vec<(crate::netlist::Design, Vec<String>, f64)>>>;
type FitSlot = std::sync::Arc<std::sync::OnceLock<Result<FitResult, crate::fit::FitError>>>;

/// The fits of a build by netlist and options ([`Shared::fit_cache`]), shared by the cell
/// orders of a search and, in [`search_all`], by the candidates: two mappings of a design often
/// come out of the netlist passes as the same netlist under every strategy (2026-12-02: for the
/// routing-stress designs all 45 netlists of a scan, half their work; 10 % of the work of the
/// 143 RTL runs).
pub type FitCache = std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, FitSlot>>>;

/// What the cell orders' searches share (spec F9.11, F9.13): every order starts from the same
/// netlist, so the netlist passes and the fits of equal netlists are computed once.
#[derive(Default)]
struct Shared {
    /// Toggle recovery's analysis does not depend on max_products: once per search, on the
    /// netlist every pass starts from.
    toggle_analysis: std::sync::OnceLock<Vec<Option<opt::ToggleCand>>>,
    /// The netlist passes up to the split, by the knobs they depend on.
    prefix_cache: std::sync::Mutex<std::collections::HashMap<(usize, bool, bool, bool, bool, u8, bool), Prefix>>,
    /// The mapper's netlists (`passes::map_points`) by the knobs they depend on.
    map_cache: std::sync::Mutex<std::collections::HashMap<(usize, bool, bool, u8, u8, u8), MapSlot>>,
    /// Different strategies often hand the fitter the same netlist (their knobs change nothing
    /// on it): the fit of each distinct netlist (the full netlist and the one option that varies,
    /// as the key) is computed once and reused; the fitter is deterministic and all strategies
    /// share one deadline.
    fit_cache: FitCache,
    /// The part and the base options, in every key of `fit_cache`.
    fit_scope: u64,
    /// The search's number in this process (for `ATF15XX_SEARCH_TRACE`).
    id: usize,
}

/// `ATF15XX_SEARCH_TRACE`: one line per strategy run on stderr (`trace: search … order … si …`):
/// where its time went, whether its fit came from the cache, and the result. For studies of the
/// search's cost (`tools/flow/search_trace.py`).
fn tracing() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("ATF15XX_SEARCH_TRACE").is_some())
}

fn hash_of<T: std::hash::Hash + ?Sized>(x: &T) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}

/// One cell order's search (`order`, [`Strategy::order`]): the strategies of spec F7.4/F9.9, the
/// best kept (spec F8.7); `t0` starts the fit time.
fn search_in_order(
    dev: &'static Device,
    d: &Design,
    opts: &Options,
    so: &SearchOptions,
    order: u8,
    t0: std::time::Instant,
    shared: &Shared,
) -> Result<Found, String> {
    let targets = &so.targets;
    // every goal fits every strategy (within the fit time): the goals differ in how they rank
    // the fits ([`fit_key`]), not in which fits they see (spec F8.7, F10.2)
    let wants_timing = targets.any() || targets.goal == Goal::Speed;
    let mut warnings: Vec<String> = vec![];
    let mp = so.max_products;
    let base = Strategy {
        mp,
        ties: true,
        enables: true,
        spread: false,
        seed: 0,
        vcollapse: false,
        toggles: so.toggles,
        special_foldback: opts.special_foldback,
        fold_one_level: false,
        pack_inputs: opts.pack_input_registers,
        rescue: false,
        cuts: std::env::var_os("ATF_CUTS").is_some(),
        cut_lambda: std::env::var("ATF_CUTS_LAMBDA").ok().and_then(|v| v.parse::<f64>().ok()).map_or(10, |l| (l * 10.0).round() as u8),
        share: std::env::var_os("ATF_SHARE_HELPERS").is_some(),
        order,
        retime: false,
        flat: 0,
        groups: false,
        map: 0,
        fold_price: 0,
        max_in: 0,
    };
    // registers whose D is an input pin: only then does packing make a difference
    let packable = opts.pack_input_registers
        && d.cells.iter().any(|c| {
            c.storage != crate::netlist::Storage::Comb
                && matches!(c.data.single_literal(), Some((crate::logic::Signal::Pad(n), _)) if d.inputs.contains_key(n))
        });
    let s = |mp: usize, ties: bool, enables: bool, spread: bool| Strategy { mp, ties, enables, spread, ..base };
    // the plain strategy. (Until 2026-12-03 seven of them: this one, and variants without
    // enable recovery, with spread outputs, with other inlining ties and without cascades. In a
    // trace of full scans of the 163 RTL runs, 16,569 strategy runs and 5 % of the work, no run
    // under any goal ended worse without them: the cut mapper's and the refined strategies
    // reach every result they did. They remain as what the search falls back on while nothing
    // fits, below.)
    let plain: Vec<Strategy> = vec![s(mp, true, true, false)];
    let plain_fallback: Vec<Strategy> = vec![
        s(mp, true, false, false),
        s(mp, true, true, true),
        s(mp, false, true, true),
        s(mp, false, false, false),
        // no cascades at all: wide covers become buried OR nodes, which can go anywhere
        s(5, true, true, true),
        s(5, false, true, true),
    ];
    // then the same with the cells in shuffled orders (the fitter places in netlist order)
    let seeds: u64 = std::env::var("ATF15XX_FLOW_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(8);
    let shuffled: Vec<Strategy> = (1..=seeds)
        .flat_map(|k| {
            [
                Strategy { seed: k, ..s(mp, true, true, true) },
                Strategy { seed: k, ..s(mp, true, true, false) },
                Strategy { seed: k, ..s(5, true, true, true) },
            ]
        })
        .collect();
    // dense designs: when there are more cells than macrocells, also try the fitter's vendor-style
    // collapse of combinatorial nodes into their readers (what makes the .tt2 path fit such
    // designs: the wider sums are then factored with foldbacks, De Morgan, spec F4.6a)
    let n_mc = dev.family.macrocells();
    let dense = d.cells.len() > n_mc;
    let vc = |enables: bool, spread: bool| Strategy { vcollapse: true, ..s(mp, true, enables, spread) };
    let dense_first: Vec<Strategy> = if dense { vec![vc(true, false), vc(false, false), vc(true, true)] } else { vec![] };
    // capacity strategies (F9.9): put first as soon as a fit fails for lack of macrocells, pins
    // or product terms: shared nodes as foldback signals, and D instead of T flip-flops (a T
    // conversion can cost a node), the combination the dense SELFPROGRAMBOARD needs
    // with a timing target, each foldback variant also comes limited to one foldback level
    // (no foldback signals and no toggles: macrocell nodes for the shared control functions and
    // D flip-flops, which logic doubling can pair, as WinCUPL's netlists do: fast, if it fits)
    let capacity: Vec<Strategy> = [(true, true), (true, false), (false, true), (false, false)]
        .iter()
        .flat_map(|&(sf, tg)| {
            let st = Strategy { special_foldback: sf || opts.special_foldback, toggles: tg && so.toggles, ..vc(true, false) };
            if wants_timing && sf {
                vec![Strategy { fold_one_level: true, ..st }, st]
            } else {
                vec![st]
            }
        })
        .collect();
    // the E5 cut mapper (spec F4.2a): the macrocell-cost cover with cheap cascade helpers and
    // wide cells over the input registers' macrocells (the 22-bit compare on the ATF1504AS), and
    // with helpers at full cost; after a capacity failure (with the capacity strategies) and in
    // the scanning goals' scan
    // (with the rescue, Options::rescue: widest chains placed first and over-long sums split off,
    // what the shared helpers' chains need; these strategies run only after a capacity failure or
    // in the scans, so they cannot replace an earlier fit of the quick area search)
    let cut = |lambda: u8, m: usize, spread: bool| Strategy {
        cuts: true,
        cut_lambda: lambda,
        share: true,
        rescue: true,
        ..s(m, true, true, spread)
    };
    // (and the cover with the vendor-style collapse after it, as the vendor fits the netlist the
    // cover leaves: `mux16` 13 → 12 macrocells)
    let vcut = Strategy { vcollapse: true, ..cut(10, mp, false) };
    let cut_strategies: Vec<Strategy> = if so.max_products_given {
        vec![cut(3, mp, false), cut(10, mp, false), vcut]
    } else {
        // (chains of one and two helpers too: on packages without a pin on every macrocell no
        // more than two helpers in a row can sit on input registers, e.g. the ATF1508AS-TQFP100)
        vec![cut(3, MAX_CHAIN_PTS, true), cut(3, MAX_CHAIN_PTS, false), cut(10, mp, false), vcut, cut(3, 15, false), cut(3, 10, false)]
    };
    let capacity: Vec<Strategy> = capacity.into_iter().chain(cut_strategies.iter().copied()).collect();
    // with a timing target: also wider sums (fewer logic levels, longer cascades: tPEXP per
    // stage instead of tUIM + tLAD + tCOMB per level), tried only if the others miss it
    // (also for the density goal: a wider sum needs no split nodes)
    let wider: Vec<Strategy> = if !so.max_products_given {
        [15, 20, 25, MAX_CHAIN_PTS].iter().flat_map(|&m| [s(m, true, true, false), s(m, true, true, true)]).collect()
    } else {
        vec![]
    };
    // (the plain strategies with input registers left unpacked were in the scan until
    // 2026-12-03: 7,827 strategy runs of the same trace, no run worse without them; the best
    // strategy is still fitted unpacked once at the end)
    let mut queue: std::collections::VecDeque<Strategy> = dense_first
        .into_iter()
        .chain(plain)
        // the first SHUFFLE_SEEDS shuffled cell orders; the others only while nothing fits
        // (`shuffled_tried` below). All 8 were in every scan until 2026-12-02: 36 % of the
        // strategy runs of the 143 RTL runs and 27 % of the work, for the best fit of 2 runs;
        // two seeds keep one of the two (the other is 2.5 % worse by the area goal's cost)
        .chain(shuffled.iter().copied().filter(|st| st.seed <= SHUFFLE_SEEDS))
        // an explicit --max-products is used as given
        .filter(|st| !so.max_products_given || st.mp == mp)
        .chain(wider)
        .chain(cut_strategies.clone())
        // the capacity strategies in every scan too (2026-12-02): shared control terms as
        // foldback signals save macrocells and a logic level where nothing fails for capacity
        // (`crc16`: the vendor's 48 macrocells at 55.6 MHz with `rst | en` as a foldback)
        .chain(capacity.clone())
        // and the first plain strategies with control functions through foldbacks instead of
        // helper nodes (a shared enable or reset term: one product term per block instead of a
        // macrocell and a logic level), with and without the cut mapper
        .chain([
            Strategy { special_foldback: true, ..s(mp, true, true, false) },
            Strategy { special_foldback: true, ..s(mp, true, true, true) },
            Strategy { special_foldback: true, ..cut(10, mp, false) },
        ])
        .collect();
    // the level-saving passes (spec F4.2b, F4.2c, F9.8a), right after the first strategy so
    // that large designs reach them within the fit time: state-only nodes retimed; with
    // block-sized groups for wide cells; and the longest paths flattened by one level and as
    // far as they go. The best strategy gets the same at the end (`refine`).
    let no_refine = std::env::var_os("ATF15XX_NO_REFINE").is_some();
    let refinements = |b: Strategy| -> Vec<Strategy> {
        // (ATF15XX_NO_REFINE, a test hook: are the refinements still needed behind the mapper?)
        if !so.retime || (no_refine && b.map > 0) {
            return vec![];
        }
        vec![
            Strategy { retime: true, ..b },
            Strategy { retime: true, groups: true, ..b },
            Strategy { retime: true, flat: 1, ..b },
            Strategy { retime: true, flat: 9, ..b },
        ]
    };
    for (k, r) in refinements(s(mp, true, true, false)).into_iter().chain(refinements(cut(10, mp, false))).enumerate() {
        queue.insert((1 + k).min(queue.len()), r);
    }
    // the mapper's strategies (spec F11): per weight of the helpers (at their cost; cheap, with
    // the wide cells over input registers) the covers of its delay bounds. `ATF15XX_MAPPER`
    // (a test hook while the mapper is measured against the scan): `only` runs these alone,
    // `first` puts them in front of the queue
    let mapped = |lambda: u8, share: bool, fold_price: u8, k: u8| Strategy {
        map: k,
        special_foldback: fold_price > 0,
        fold_price,
        mp: if so.max_products_given { mp } else { MAX_CHAIN_PTS },
        cut_lambda: lambda,
        share,
        pack_inputs: packable,
        ..base
    };
    let fold_first =
        std::env::var("ATF15XX_MAP_FOLD").ok().and_then(|v| v.parse::<f64>().ok()).map_or(FOLD_PRICE, |p| (p * 100.0).round() as u8);
    let mapper: Vec<Strategy> = [(10, false, 0), (10, false, fold_first), (3, true, 0), (3, true, fold_first)]
        .iter()
        .flat_map(|&(l, sh, f)| (1..=MAP_POINTS).map(move |k| mapped(l, sh, f, k)))
        .collect();
    // with cheaper foldbacks where macrocells are short (queued when the best fit is nearly
    // full or nothing fits)
    let mut short: Vec<Strategy> =
        [(10, false), (3, true)].iter().flat_map(|&(l, sh)| (1..=MAP_POINTS).map(move |k| mapped(l, sh, FOLD_PRICE_SHORT, k))).collect();
    // The queue is the mapper's strategies (2026-12-03). The scan's strategies above follow
    // only while none of them fits (`scan`); `ATF15XX_MAPPER=off` (a test hook) runs the scan
    // as it was, `only` the mapper's strategies without the scan behind them.
    let mut scan: Vec<Strategy> = vec![];
    let mut scanning = false;
    match std::env::var("ATF15XX_MAPPER").as_deref() {
        Ok("off") => scanning = true,
        Ok("only") => queue = mapper.into_iter().collect(),
        _ => scan = std::mem::replace(&mut queue, mapper.into_iter().collect()).into_iter().collect(),
    }
    let mut refined = false;
    let mut capacity_queued = false;
    let mut points: Vec<Point> = vec![];
    let mut best_st: Option<Strategy> = None;
    let mut tried: Vec<Strategy> = vec![];
    let mut best: Option<(usize, FitResult, Option<String>, String)> = None;
    let mut first_err = None;
    let mut tt2 = None;
    let mut best_key: Option<Rank> = None;
    // one strategy's netlist passes and fit, as a pure function of the strategy (spec F9.11):
    // the driver below keeps the sequential decisions and fits the next strategies of the queue
    // speculatively in parallel (rayon), caching their outcomes
    struct Outcome {
        log: Vec<String>,
        t: Option<String>,
        name: String,
        n_cells: usize,
        n_buried: usize,
        n_pins_in: usize,
        fit: Result<FitResult, crate::fit::FitError>,
        /// For `ATF15XX_SEARCH_TRACE`: seconds in the cached passes, the `.tt2`, the late passes,
        /// the cache key and the fit; the fit came from the cache; the netlist's hash.
        trace: ([f64; 5], bool, u64),
        /// The delay the mapper expects of the netlist (ns; the mapper's strategies).
        expect: Option<f64>,
    }
    let base = d;
    let Shared { toggle_analysis, prefix_cache, map_cache, fit_cache, fit_scope, id: search_id } = shared;
    // `pins`: the netlist's floating inputs and outputs bound to these pins (the pins of a fit,
    // for the refits below)
    let run = |st: Strategy, si: usize, pins: Option<&std::collections::BTreeMap<String, u16>>| -> Result<Outcome, String> {
        let t_pass = std::time::Instant::now();
        let Strategy {
            mp,
            ties,
            enables,
            spread,
            seed,
            vcollapse,
            toggles,
            special_foldback,
            fold_one_level,
            pack_inputs,
            rescue,
            cuts,
            cut_lambda,
            share,
            order,
            retime,
            flat,
            groups,
            map,
            fold_price,
            max_in,
        } = st;
        // the netlist passes up to the split depend only on these knobs: computed once per
        // key and shared by the strategies that need them (spec F9.11)
        let key = (mp, toggles, enables, ties, cuts, cut_lambda, groups);
        let slot = prefix_cache
            .lock()
            .expect("prefix cache")
            .entry(key)
            .or_insert_with(|| std::sync::Arc::new(std::sync::OnceLock::new()))
            .clone();
        let mut expect = None;
        let (mut d, mut log) = if map > 0 {
            // the mapper's netlists for these knobs, every delay bound at once
            let slot =
                map_cache.lock().expect("map cache").entry((mp, toggles, enables, cut_lambda, fold_price, max_in)).or_default().clone();
            let points = slot.get_or_init(|| {
                let arch = crate::map::arch::PlaArch::atf15xx(dev.family, &so.grade).expect("the grade was checked");
                crate::passes::map_points(
                    base,
                    &arch,
                    enables,
                    toggles,
                    so.retime,
                    mp,
                    cut_lambda,
                    (fold_price > 0).then_some(fold_price as f64 / 100.0),
                    (max_in > 0).then_some(max_in as usize),
                    MAP_POINTS as usize,
                    &opts.keep_nodes,
                )
            });
            let (pd, plog, delay) = &points[(map as usize - 1).min(points.len() - 1)];
            expect = Some(*delay);
            (pd.clone(), plog.clone())
        } else {
            let (pd, plog) = slot.get_or_init(|| {
                crate::passes::prepare(base, crate::passes::Knobs { mp, toggles, enables, ties, cuts, cut_lambda, groups }, toggle_analysis)
            });
            (pd.clone(), plog.clone())
        };
        let s_prep = t_pass.elapsed().as_secs_f64();
        let t = if so.emit_tt2 { Some(crate::tt2out::write(&d, &dev.tt2_device)?) } else { None };
        let s_tt2 = t_pass.elapsed().as_secs_f64() - s_prep;
        let flat_products = if so.max_products_given { mp } else { MAX_CHAIN_PTS };
        let late = crate::passes::Late { retime, mp, flat, flat_products, keep: &opts.keep_nodes, toggles };
        log.extend(crate::passes::finish(&mut d, vcollapse, special_foldback, fold_one_level, late, si));
        // the placement order from the netlist the fitter gets (the passes add and merge cells)
        order_cells(&mut d, order);
        if seed > 0 {
            shuffle(&mut d.cells, seed);
        }
        if spread {
            spread_pins(&mut d, dev, opts);
        }
        if let Some(pins) = pins {
            for (name, pin) in d.inputs.iter_mut() {
                *pin = pin.or_else(|| pins.get(name).copied());
            }
            for c in d.cells.iter_mut().filter(|c| c.is_output) {
                c.pin = c.pin.or_else(|| pins.get(&c.name).copied());
            }
        }
        if std::env::var_os("ATF15XX_FLOW_DEBUG").is_some() {
            eprintln!("strategy {si}: max_products {mp}, ties {ties}, enables {enables}, spread {spread} ({st:?})");
            for c in &d.cells {
                eprintln!(
                    "cell {:24} {:?} out={} products={} (complement {}) inputs={} ce={} ar={} ap={} oe={}",
                    c.name,
                    c.storage,
                    c.is_output,
                    c.data.0.len(),
                    // (bounded: an unbounded complement of a wide XOR network took minutes here)
                    c.data.complement_within(4096).map_or("?".to_string(), |x| x.0.len().to_string()),
                    c.inputs().len(),
                    c.ce.is_some(),
                    c.ar.is_some(),
                    c.ap.is_some(),
                    c.oe.is_some()
                );
            }
        }
        let (n_cells, n_buried) = (d.cells.len(), d.cells.iter().filter(|c| !c.is_output).count());
        let n_pins_in = d.inputs.len();
        let mut sopts = opts.clone();
        sopts.special_foldback = special_foldback;
        sopts.pack_input_registers = pack_inputs;
        sopts.rescue = rescue;
        // the goals that rank by macrocells first (area, the default, and density): the fewest
        // macrocells in each fit too (Options::density); speed keeps the vendor's order
        sopts.density = true;
        // and the internal feedback of outputs instead of their pads (spec F8.5: faster)
        sopts.feedback_first = true;
        sopts.share_helpers |= share;
        // a strategy may not run past the budget (the first one gets at least the whole budget)
        sopts.deadline = so.fit_time.map(|s| t0 + std::time::Duration::from_secs(s));
        let name = d.name.clone();
        let passes_s = t_pass.elapsed().as_secs_f64();
        let t_fit = std::time::Instant::now();
        let key = format!("{fit_scope:x}|{special_foldback}|{pack_inputs}|{rescue}|{share}|{d:?}");
        let net = if tracing() { hash_of(&key) } else { 0 };
        let s_key = t_fit.elapsed().as_secs_f64();
        let slot = fit_cache.lock().expect("fit cache").entry(key).or_default().clone();
        let hit = slot.get().is_some();
        let fit = slot.get_or_init(|| fit_design(dev, d, &sopts)).clone();
        let trace = ([s_prep, s_tt2, passes_s - s_prep - s_tt2, s_key, t_fit.elapsed().as_secs_f64() - s_key], hit, net);
        if std::env::var_os("ATF15XX_FLOW_TIMING").is_some() {
            let ((mh, mm), (ch, cm)) = crate::logic::memo_stats();
            eprintln!(
                "timing: order {order} strategy {si}: passes {passes_s:.2} s, fit {:.2} s ({}); memo minimize {mh}/{} complement {ch}/{} (hits/calls, this thread)",
                t_fit.elapsed().as_secs_f64(),
                if fit.is_ok() { "ok" } else { "failed" },
                mh + mm,
                ch + cm
            );
        }
        Ok(Outcome { log, t, name, n_cells, n_buried, n_pins_in, fit, trace, expect })
    };
    let mut unpacked_best_tried = false;
    // the scanning goals' second pass (Options::rescue): the strategies whose failure it addresses,
    // fitted again with the rescue, after every strategy had its usual fit (so that the rescue's
    // slower failures never use up the budget before a usual fit is found)
    // (those whose node found no macrocell first: the wide-first placement's fragmentation cases
    // gave the larger gains, e.g. a 38-bit compare 127 -> 104 macrocells)
    let mut capacity_failed: Vec<(bool, Strategy)> = vec![];
    let mut rescue_started = false;
    // (given up after this many rescues in a row that fit nothing: each costs a whole failing
    // fit, six of them 13 s on a 60-bit accumulator for no result; `docs/plan/structural.md` E4b)
    const RESCUE_MISSES: usize = 3;
    // seconds a search without any fit may run (see the fit-time check below)
    const NO_FIT_TIME: u64 = 60;
    // shuffled cell orders in every scan (the rest of the seeds while nothing fits)
    const SHUFFLE_SEEDS: u64 = 2;
    let mut rescue_misses = 0;
    let mut refining: Vec<Strategy> = vec![];
    let shuffled: Vec<Strategy> =
        shuffled.into_iter().filter(|st| st.seed > SHUFFLE_SEEDS && (!so.max_products_given || st.mp == mp)).collect();
    let mut shuffled_tried = false;
    // early stop, off (spec F10.2; `ATF15XX_EARLY_STOP=N`, a test hook, turns it on): the scan
    // ended after N strategies in a row without a better fit, the best strategy's refinements
    // still run. Measured 2026-12-02 on the 143 RTL runs with N = 24: a sixth to a fifth of the
    // remaining time saved, 10 runs worse under the area goal and 13 under speed (the registered
    // compares at 66.7 instead of 100 MHz: their best fit is a late cut-mapper strategy, retimed).
    let early_stop: usize = std::env::var("ATF15XX_EARLY_STOP").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut since_better = 0usize;
    // identical-fuses stop, off (spec F10.2; `ATF15XX_SAME_FUSES=N`, a test hook): an order's
    // scan ended when its first N fits all gave the same fuses (the strategies change nothing).
    let same_fuses: usize = std::env::var("ATF15XX_SAME_FUSES").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut first_fuses: std::collections::BTreeSet<u64> = Default::default();
    let only_strategy: Option<usize> = std::env::var("ATF15XX_ONLY_STRATEGY").ok().and_then(|v| v.parse().ok());
    let mut fits_seen = 0usize;
    while let Some(st) = queue.pop_front().or_else(|| {
        // macrocells are short: the mapper's strategies with cheaper foldbacks
        if !short.is_empty() && !scanning {
            let full = best.as_ref().is_none_or(|b| b.0 * 100 > SHORT_OF_MACROCELLS * dev.family.macrocells());
            let more: Vec<Strategy> = short.drain(..).filter(|_| full).collect();
            if !more.is_empty() {
                queue.extend(more);
                return queue.pop_front();
            }
        }
        // none of the mapper's strategies fits: the scan's
        if best.is_none() && !scan.is_empty() {
            scanning = true;
            queue.extend(scan.drain(..));
            return queue.pop_front();
        }
        // when everything is fitted, the best strategy unpacked once more (the plain strategies
        // were, but the best may be a capacity or dense-design one)
        if !unpacked_best_tried {
            unpacked_best_tried = true;
            let u =
                best_st.filter(|b| packable && b.pack_inputs).map(|b| Strategy { pack_inputs: false, ..b }).filter(|a| !tried.contains(a));
            if u.is_some() {
                return u;
            }
        }
        // the best strategy with the level-saving passes (also past the fit time: four fits)
        if !refined {
            refined = true;
            if let Some(b) = best_st.filter(|b| !b.retime && b.flat == 0) {
                refining = refinements(b).into_iter().filter(|a| !tried.contains(a)).collect();
                let mut it = refining.clone().into_iter();
                let first = it.next();
                for r in it.rev() {
                    queue.push_front(r);
                }
                if first.is_some() {
                    return first;
                }
            }
        }
        // nothing fits: the other plain strategies, and all of them with the cells in
        // shuffled orders
        if best.is_none() && !shuffled_tried {
            shuffled_tried = true;
            queue.extend(plain_fallback.iter().copied().filter(|st| !so.max_products_given || st.mp == mp));
            queue.extend(shuffled.iter().copied());
            if let Some(first) = queue.pop_front() {
                return Some(first);
            }
        }
        // the strategies that failed for capacity again with the rescue: while nothing fits.
        // (Until 2026-12-03 also for the density goal, where on 2026-12-02 two of 143 runs were
        // a macrocell smaller by it; in the trace of full scans of the 163 runs of 2026-12-03 it
        // is 8 % of the density goal's work, 63 % of its fits fail, and no run ends worse
        // without it.)
        if !rescue_started {
            rescue_started = true;
            if best.is_none() {
                capacity_failed.sort_by_key(|(order, _)| !order);
                let mut again = capacity_failed.iter().map(|(_, s)| Strategy { rescue: true, ..*s });
                let first = again.next();
                queue.extend(again);
                return first;
            }
        }
        None
    }) {
        if tried.contains(&st) {
            continue;
        }
        let si = tried.len();
        tried.push(st);
        // (a test hook, `ATF15XX_ONLY_STRATEGY=N`: only the scan's strategy N is fitted)
        if only_strategy.is_some_and(|k| k != si) {
            continue;
        }
        let Strategy { ties, enables, spread, seed, toggles, special_foldback, fold_one_level, order, .. } = st;
        // the fit time ends the scan once there is a fit; without one the search goes on, up to
        // NO_FIT_TIME (a design that only a late strategy fits)
        let elapsed = t0.elapsed().as_secs();
        let out_of_time =
            so.fit_time.is_some_and(|limit| si > 0 && elapsed >= limit && (best.is_some() || elapsed >= limit.max(NO_FIT_TIME)));
        let settled = early_stop > 0 && since_better >= early_stop && best_key.is_some_and(|k| k.0);
        if same_fuses > 0 && fits_seen == same_fuses && first_fuses.len() == 1 && best_key.is_some_and(|k| k.0) {
            break;
        }
        if (out_of_time || settled) && !refining.contains(&st) {
            if out_of_time {
                warnings.push(format!(
                    "fit time of {} s used up after {si} strategies: the result may differ on another machine or run (without --fit-time every strategy is fitted and the result is the same everywhere)",
                    so.fit_time.unwrap_or(0)
                ));
            }
            // (the best strategy's refinements still run: put them first and go on)
            if !refined {
                refined = true;
                if let Some(b) = best_st.filter(|b| !b.retime && b.flat == 0) {
                    refining = refinements(b).into_iter().filter(|a| !tried.contains(a)).collect();
                    queue.clear();
                    queue.extend(refining.iter().copied());
                    rescue_started = true;
                    unpacked_best_tried = true;
                    shuffled_tried = true;
                    tried.pop();
                    continue;
                }
            }
            break;
        }
        // strategies run one after the other: fitting them side by side was measured to win
        // nothing (each thread starts with cold memos; 29-design benchmark, 2026-11-27)
        let Outcome { log, t, name, n_cells, n_buried, n_pins_in, fit, trace, expect } = run(st, si, None)?;
        let trace_line = |result: String| {
            if tracing() {
                let ([prep, tt2, late, key, fit], hit, net) = trace;
                eprintln!(
                    "trace: search {search_id} order {order} si {si} t {:.3} prep {prep:.4} tt2 {tt2:.4} late {late:.4} key {key:.4} fit {fit:.4} hit {hit} net {net:016x} cells {n_cells} {result} | {st:?}",
                    t0.elapsed().as_secs_f64()
                );
            }
        };
        if si == 0 {
            tt2 = t.clone();
            if let (Some(t), Some(dir), 0) = (&t, &so.debug_dir, order) {
                // written before fitting, so that a failed fit can be inspected (and given to the
                // vendor fitter: <top>.vendor-cmd is its command line)
                let _ = std::fs::create_dir_all(dir);
                let _ = std::fs::write(dir.join(format!("{name}.tt2")), t);
                let _ = std::fs::write(dir.join(format!("{name}.vendor-cmd")), vendor_cmd(&name, dev, opts));
            }
        }
        match fit {
            Ok(r) => {
                rescue_misses = 0;
                let used = macrocells_used(&r);
                if std::env::var_os("ATF15XX_FLOW_DEBUG").is_some() {
                    let f = timing_of(&r, &so.grade)?.fmax_mhz.unwrap_or(f64::INFINITY);
                    eprintln!("strategy {si}: fits, {used} macrocells, fmax {f:.1} MHz ({st:?})");
                }
                let desc = format!(
                    "strategy {si} (ties {ties}, enables {enables}, spread {spread}, seed {seed}{}{}{}{}): {}",
                    ["", ", names' order", ", reversed order"][order as usize],
                    if toggles { "" } else { ", no toggles" },
                    if special_foldback { ", foldback signals" } else { "" },
                    if fold_one_level { " (one level)" } else { "" },
                    log.join(", ")
                );
                // timing first (F8.7): a fit that meets the targets beats one that does not, even
                // with more macrocells (e.g. one logic level wider instead of two); of fits that
                // all miss, the one that misses by less; then the goal's order ([`rank`])
                let tm = std::time::Instant::now();
                let m = measure(&r, so)?;
                trace_line(format!(
                    "ok mcs {} delay {:.1} met {} measure {:.4} fuses {:016x}",
                    m.macrocells,
                    m.delay_ns,
                    m.rank.0,
                    tm.elapsed().as_secs_f64(),
                    hash_of(&r.fuses.bits)
                ));
                points.push((m.macrocells, m.delay_ns, m.tsu_ns));
                // a fit slower than the mapper mapped it (spec F11.9): the placement put
                // something on a path that the mapping does not have there (a register read
                // through its pad where the block has no route for its feedback, F8.5).
                // Other placements of the same netlist, if at the mapped delay it would be
                // the best fit: outputs spread, another cell order, both
                if let Some(e) = expect.filter(|e| m.delay_ns > e + 0.5 && !st.spread && st.seed == 0 && !st.retime && st.flat == 0) {
                    let hoped = fit_key(so.targets.goal, m.rank.0, -m.rank.1, m.macrocells, e);
                    if hoped > m.rank && best_key.is_none_or(|b| hoped > b) {
                        for v in [Strategy { spread: true, seed: 1, ..st }, Strategy { seed: 1, ..st }, Strategy { spread: true, ..st }] {
                            if !tried.contains(&v) && !queue.contains(&v) {
                                queue.push_front(v);
                            }
                        }
                    }
                }
                if same_fuses > 0 && fits_seen < same_fuses {
                    fits_seen += 1;
                    first_fuses.insert(hash_of(&r.fuses.bits));
                }
                let k = m.rank;
                if best_key.map_or(true, |b| k > b) {
                    best_key = Some(k);
                    best = Some((used, r, t, desc));
                    best_st = Some(st);
                    since_better = 0;
                } else {
                    since_better += 1;
                }
            }
            Err(e) => {
                if std::env::var_os("ATF15XX_FLOW_DEBUG").is_some() {
                    eprintln!("strategy {si}: {e} ({n_cells} cells)");
                }
                // (the kind, and the reason's name behind it: `fail Capacity_ChainTooLong`)
                let reason = format!("{:?}", e.reason);
                let reason: String = reason.chars().take_while(|c| c.is_alphanumeric()).collect();
                trace_line(format!("fail {:?}_{reason}", e.kind()));
                since_better += usize::from(best.is_some());
                if e.rescuable() && !st.rescue {
                    capacity_failed.push((e.rescuable_by_order(), st));
                }
                // a block that cannot be routed, or a cell that reads more than a block gets:
                // the mapper's cells of this netlist read too much. The same mapping with
                // narrower cuts (cells then share nodes in place of reading everything)
                if st.map > 0 && matches!(e.kind(), crate::fit::FitErrorKind::Routing | crate::fit::FitErrorKind::Netlist) {
                    if let Some(&narrower) = NARROWER.iter().find(|&&n| st.max_in == 0 || n < st.max_in) {
                        let v = Strategy { max_in: narrower, ..st };
                        if !tried.contains(&v) && !queue.contains(&v) {
                            queue.push_front(v);
                        }
                    }
                }
                if st.rescue {
                    rescue_misses += 1;
                    if rescue_misses >= RESCUE_MISSES {
                        queue.retain(|s| !s.rescue);
                    }
                }
                // the fitter says why: out of macrocells, pins or PTs -> cell-reducing strategies next
                if scanning && !capacity_queued && e.kind() == crate::fit::FitErrorKind::Capacity {
                    capacity_queued = true;
                    for c in capacity.iter().rev() {
                        queue.push_front(*c);
                    }
                }
                first_err.get_or_insert(format!(
                    "fit failed: {e} ({n_cells} cells, {n_buried} of them buried, {n_pins_in} inputs; {} macrocells)",
                    dev.family.macrocells()
                ));
            }
        }
    }
    // refits from the best fit's pinout (spec F10.2, 2026-12-02): the best strategy and its
    // refinements once more with every pin where the best fit has it. The greedy placement
    // takes other decisions when the pins are there before the cells (inputs are no longer
    // placed after the buried cells that read them), and from a good pinout they are often
    // better ones; repeated while it improves, at most twice. Not with pins given by the user
    // for every port (nothing to bind), and not when the best strategy shuffles the cells.
    let bind_rounds: usize = std::env::var("ATF15XX_BIND_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    for _ in 0..bind_rounds {
        let (Some((_, r, _, _)), Some(b)) = (&best, best_st) else { break };
        let pins: std::collections::BTreeMap<String, u16> = r
            .placement
            .iter()
            .filter_map(|(n, p)| match p {
                Place::Pin { pin, .. } | Place::Dedicated { pin, .. } => Some((n.clone(), *pin)),
                _ => None,
            })
            .collect();
        let floating = d.inputs.values().any(|p| p.is_none()) || d.cells.iter().any(|c| c.is_output && c.pin.is_none());
        if !floating {
            break;
        }
        let base = Strategy { retime: false, flat: 0, groups: false, ..b };
        let mut improved = false;
        for st in std::iter::once(b).chain(refinements(base)) {
            let si = tried.len();
            tried.push(st);
            let Outcome { log, t, fit, trace, n_cells, .. } = run(st, si, Some(&pins))?;
            let Ok(r2) = fit else { continue };
            let m = measure(&r2, so)?;
            if tracing() {
                let ([prep, tt2, late, key, fit], hit, net) = trace;
                eprintln!(
                    "trace: search {search_id} order {order} si {si} t {:.3} prep {prep:.4} tt2 {tt2:.4} late {late:.4} key {key:.4} fit {fit:.4} hit {hit} net {net:016x} cells {n_cells} ok mcs {} delay {:.1} met {} measure 0.0000 fuses {:016x} | {st:?}",
                    t0.elapsed().as_secs_f64(),
                    m.macrocells,
                    m.delay_ns,
                    m.rank.0,
                    hash_of(&r2.fuses.bits)
                );
            }
            points.push((m.macrocells, m.delay_ns, m.tsu_ns));
            if best_key.map_or(true, |k| m.rank > k) {
                best_key = Some(m.rank);
                let desc = format!(
                    "strategy {si} (ties {}, enables {}, spread {}, seed {}{}, refitted from the best fit's pins): {}",
                    st.ties,
                    st.enables,
                    st.spread,
                    st.seed,
                    ["", ", names' order", ", reversed order"][order as usize],
                    log.join(", ")
                );
                best = Some((m.macrocells, r2, t, desc));
                best_st = Some(st);
                improved = true;
            }
        }
        if !improved {
            break;
        }
    }
    let Some((macrocells, result, best_tt2, strategy)) = best else { return Err(first_err.unwrap()) };
    if best_tt2.is_some() {
        tt2 = best_tt2;
    }
    let fmax_mhz = timing_of(&result, &so.grade)?.fmax_mhz;
    Ok(Found { result, tt2, strategy, warnings, rank: best_key.expect("ranked with the fit"), macrocells, fmax_mhz, front: pareto(points) })
}

/// The vendor fitter command line equivalent to `opts` for `<top>.tt2` (oracle runs).
pub fn vendor_cmd(top: &str, dev: &atf15xx_arch::Device, opts: &Options) -> String {
    use crate::fit::Select;
    let onoff = |b: bool| if b { "on" } else { "off" };
    let sel = |s: &Select| match s {
        Select::All => Some("on".to_string()),
        Select::Off => None,
        Select::Only(v) => Some(v.join(",")),
    };
    let mut a = vec![
        format!("fit{}", dev.family.number()),
        format!("{top}.tt2"),
        format!("-device {}", dev.name),
        "-preassign keep".into(),
        format!("-JTAG {}", onoff(opts.jtag)),
        format!("-pin_keep {}", onoff(opts.pin_keep)),
        format!("-cascade_logic {}", onoff(opts.cascade)),
        format!("-foldback_logic {}", onoff(opts.foldback)),
        format!("-logic_doubling {}", onoff(opts.logic_doubling)),
    ];
    for (k, s) in [("output_fast", &opts.output_fast), ("open_collector", &opts.open_collector), ("mc_power", &opts.mc_power)] {
        if let Some(v) = sel(s) {
            a.push(format!("-{k} {v}"));
        }
    }
    a.join(" ") + "\n"
}

/// The flow's cell order `variant` (spec F9.13, [`Strategy::order`]); test hook
/// `ATF15XX_CELL_ORDER=netlist` keeps the order as given (the flow before 2026-11-30).
fn order_cells(d: &mut Design, variant: u8) {
    if std::env::var("ATF15XX_CELL_ORDER").as_deref() == Ok("netlist") {
        return;
    }
    match variant {
        1 => crate::order::natural_order(d),
        2 => {
            crate::order::structural_order(d);
            d.cells.reverse();
        }
        _ => crate::order::structural_order(d),
    }
}

/// Deterministic shuffle for placement restarts (seeded ChaCha8: reproducible across versions).
fn shuffle<T>(v: &mut [T], seed: u64) {
    use rand::{seq::SliceRandom, SeedableRng};
    v.shuffle(&mut rand_chacha::ChaCha8Rng::seed_from_u64(seed));
}

/// Pre-assign pins to unconstrained outputs, spreading them over the blocks by fan-in (largest
/// first, into the block with the least fan-in so far), so that no block's UIM gets all the wide
/// outputs (the fitter otherwise fills block A first).
fn spread_pins(d: &mut Design, dev: &atf15xx_arch::Device, opts: &Options) {
    use std::collections::BTreeSet;
    let mut taken: BTreeSet<u16> = d.inputs.values().flatten().copied().collect();
    taken.extend(d.cells.iter().filter_map(|c| c.pin));
    if opts.jtag {
        taken.extend([dev.jtag.tdi, dev.jtag.tms, dev.jtag.tck, dev.jtag.tdo]);
    }
    if opts.pd1 {
        taken.insert(dev.pd1);
    }
    if opts.pd2 {
        taken.insert(dev.pd2);
    }
    let nblk = (dev.family.macrocells() / 16) as u16;
    let mut load = vec![0usize; nblk as usize];
    let mut order: Vec<usize> = (0..d.cells.len()).filter(|&i| d.cells[i].is_output && d.cells[i].pin.is_none()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(d.cells[i].inputs().len()));
    for i in order {
        let mut blocks: Vec<u16> = (0..nblk).collect();
        blocks.sort_by_key(|&b| load[b as usize]);
        for b in blocks {
            let pin = dev.io_pins().filter(|&(p, m)| (m - 1) / 16 == b && !taken.contains(&p)).map(|(p, _)| p).min();
            if let Some(p) = pin {
                taken.insert(p);
                d.cells[i].pin = Some(p);
                load[b as usize] += d.cells[i].inputs().len().max(1);
                break;
            }
        }
    }
}

/// Macrocells used: those holding a cell, and those whose product terms serve others (cascade
/// helpers, foldback expanders on otherwise free macrocells). Pins used only as inputs are not
/// counted. This is the vendor's "Total Logic cells used": on all 56 designs of the cascade
/// corpus (`tools/fuzzers/fitter-cascade`) it equals the macrocells with a product term on
/// (*oracle-verified*, 2026-11-29); before, the helpers were left out.
pub fn macrocells_used(r: &FitResult) -> usize {
    let cells: std::collections::BTreeSet<&str> = r.design.cells.iter().map(|c| c.name.as_str()).collect();
    let mut mcs: std::collections::BTreeSet<u16> = Default::default();
    for (n, p) in &r.placement {
        if let (true, Place::Pin { mc, .. } | Place::Node { mc }) = (cells.contains(n.as_str()), p) {
            mcs.insert(*mc);
        }
    }
    let dec = atf15xx_arch::decode::decode(r.device.family, &r.fuses.bits);
    for m in &dec.macrocells {
        if m.pts.iter().any(Option::is_some) {
            mcs.insert(m.mc);
        }
    }
    mcs.len()
}

#[cfg(test)]
mod ranking_tests {
    use super::*;

    fn key(goal: Goal, met: bool, short: f64, mcs: usize, mhz: f64) -> Rank {
        fit_key(goal, met, short, mcs, 1000.0 / mhz)
    }

    /// A missed target ranks fits by how close they come (2026-11-26): the 10-bit registered
    /// compare's candidates on the ATF1502AS, asked for 55 MHz (all miss).
    #[test]
    fn missed_targets_rank_by_shortfall() {
        let short = |f: f64| (55.0 - f) / 55.0;
        assert!(key(Goal::Area, false, short(52.6), 31, 52.6) > key(Goal::Area, false, short(41.7), 26, 41.7));
        // met beats missed, whatever the size
        assert!(key(Goal::Area, true, 0.0, 31, 52.6) > key(Goal::Area, false, 0.01, 10, 54.0));
    }

    /// The goals' exchange rates (2026-12-02, spec F8.7), on fits the RTL tests produced.
    #[test]
    fn goals_trade_macrocells_and_delay() {
        // a 16-bit accumulator: 40 macrocells at 12.7 MHz or 41 at 21.3: one macrocell is not
        // worth 40 % of the speed, even for density
        for g in [Goal::Density, Goal::Area, Goal::Speed] {
            assert!(key(g, true, 0.0, 41, 21.3) > key(g, true, 0.0, 40, 12.7), "{g:?}");
        }
        // a 16-bit compare: 41 at 38.5 MHz or 43 at 55.6: density keeps the smaller, area and
        // speed take the faster
        assert!(key(Goal::Density, true, 0.0, 41, 38.5) > key(Goal::Density, true, 0.0, 43, 55.6));
        assert!(key(Goal::Area, true, 0.0, 43, 55.6) > key(Goal::Area, true, 0.0, 41, 38.5));
        assert!(key(Goal::Speed, true, 0.0, 43, 55.6) > key(Goal::Speed, true, 0.0, 41, 38.5));
        // an 8-bit accumulator: 19 at 32.3 MHz or 33 at 43.5: only speed pays 74 % for 35 %
        assert!(key(Goal::Area, true, 0.0, 19, 32.3) > key(Goal::Area, true, 0.0, 33, 43.5));
        assert!(key(Goal::Speed, true, 0.0, 33, 43.5) > key(Goal::Speed, true, 0.0, 19, 32.3));
        // equal delay: fewer macrocells, for every goal
        for g in [Goal::Density, Goal::Area, Goal::Speed] {
            assert!(key(g, true, 0.0, 16, 100.0) > key(g, true, 0.0, 17, 100.0), "{g:?}");
        }
    }

    #[test]
    fn pareto_front() {
        assert_eq!(
            pareto(vec![(41, 47.0, 9.0), (40, 78.7, 0.0), (44, 47.0, 1.0), (52, 30.0, 12.0), (45, 50.0, 0.0), (41, 47.0, 7.5)]),
            vec![(40, 78.7, 0.0), (41, 47.0, 7.5), (52, 30.0, 12.0)]
        );
    }
}
