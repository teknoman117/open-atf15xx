//! The fitting-strategy search (spec F7.4, F8.7, F9.9, F9.11): the netlist passes of
//! [`crate::opt`] and the fitter's own collapse in several combinations, each fitted with
//! [`fit_design`], the best fit kept by [`fit_key`] against the timing targets. Front ends
//! (`atf15xx-yosys`) hand it a [`Design`] and get the chosen [`FitResult`] back.

use crate::capacity::MAX_CHAIN_PTS;
use crate::fit::{fit_design, FitResult, Options, Place};
use crate::netlist::Design;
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
/// `macrocells × delay^e`. Density: 1 % fewer macrocells is worth up to 15 % more delay; area
/// (the default): 2 %; speed: 1 % less delay is worth up to 2 % more macrocells.
pub fn delay_exponent(goal: Goal) -> f64 {
    match goal {
        // (0.1 until 2026-12-03: with the mapper's faster fits it took 58 macrocells at 100 MHz
        // for 52 at 25.6 on a 16-bit adder on the ATF1504AS, one more than the vendor's 57,
        // where a density build must use no more than the vendor; 0.07 keeps every RTL run at
        // or under the vendor's count, worklog 10)
        Goal::Density => 0.07,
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

/// One fitting strategy of the flow (spec F11.9): a mapping (the prices and limits the mapper
/// maps with, and which of its delay bounds), late passes on it, and how it is placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Strategy {
    /// Product terms a cell may have, its macrocell's and its cascade helpers' (the mapper's
    /// `max_terms`; what is still over it is split).
    mp: usize,
    /// The mapper's price of a cascade helper, in tenths of a cell (`map::Prices::helper`).
    cut_lambda: u8,
    /// The mapper's price of a foldback, in hundredths of a cell (0: no foldbacks).
    fold_price: u8,
    /// The leaves a cut of the mapper may have (0: the mapper's own limit, `MapOptions`).
    max_in: u8,
    /// The mapper's price of a cut's leaves beyond half a block's inputs, in hundredths of a
    /// cell per leaf (`map::Prices::input`; 0: none).
    input: u8,
    /// The mapper's cover for the delay bound `map` − 1 cell levels above the fastest; the last
    /// ([`MAP_POINTS`]) without a bound (`passes::map_points`).
    map: u8,
    /// The XOR term also on the mapper's wide cuts (`map::MapOptions::wide_xor`).
    wide_xor: bool,
    /// State-only nodes retimed into registers (`retime::retime_state_nodes`, spec F4.2b).
    retime: bool,
    /// Levels taken off the longest paths (`opt::flatten_critical`, spec F4.2c; 0 = none).
    flat: u8,
    /// Spread output pins over the blocks.
    spread: bool,
    /// Output pins chosen by the blocks' inputs: outputs that read the same signals together
    /// ([`cluster_pins`]).
    cluster: bool,
    /// The pins of a fit slower than mapped, its outputs moved to macrocells whose feedbacks
    /// the blocks route (`fit::routable_pins`; the pins are kept beside the queue).
    repin: bool,
    /// Shuffle the cell order (0 = the order's own).
    seed: u64,
    /// Input registers packed into their pins' macrocells (`Options::pack_input_registers`):
    /// saves a macrocell where one is short, but their clock enable is slower.
    pack_inputs: bool,
    /// The fitter's rescue (`Options::rescue`): the widest chains placed first, over-long sums
    /// split off.
    rescue: bool,
    /// Wide cells above PT-free input registers, whose macrocells lend their PTs to the chain
    /// (`Options::share_helpers`).
    share: bool,
    /// The cell order the fitter places in (spec F9.13): 0 the structural chain, 1 the natural
    /// order of the names, 2 the chain reversed; each independent of the netlist's order.
    order: u8,
}

/// Mapper points per netlist: the fastest cover, three looser bounds, and no bound.
const MAP_POINTS: u8 = 5;

/// The mapper's cut widths after a block of a fit could not be routed (spec F11.9): a block
/// reads 40 signals for its 16 cells, and cells that each read up to 36 need not share them.
const NARROWER: [u8; 3] = [30, 24, 16];

/// The prices of a wide cut's leaves after such a failure, in hundredths of a cell per leaf
/// (two: `counter64` routes at 100 MHz with 67 macrocells at 0.02 and with `jtag off` at 0.05
/// only, with 69; 2026-12-03).
const INPUT_PRICES: [u8; 2] = [2, 5];

/// A foldback's price for the mapper (spec F11.5): a quarter of a cell (one of a cell's five
/// terms, and a little for the block it ties its readers to); a tenth where macrocells are
/// short.
const FOLD_PRICE: u8 = 25;
const FOLD_PRICE_SHORT: u8 = 10;
/// Macrocells are short when the best fit takes more than this share of the device's (%).
const SHORT_OF_MACROCELLS: usize = 85;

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

type MapSlot = std::sync::Arc<std::sync::OnceLock<Vec<(crate::netlist::Design, Vec<String>, f64, bool)>>>;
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
    /// The mapper's netlists (`passes::map_points`) by the knobs they depend on.
    map_cache: std::sync::Mutex<std::collections::HashMap<(usize, u8, u8, u8, u8, bool), MapSlot>>,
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
    // every goal fits every strategy (within the fit time): the goals differ in how they rank
    // the fits ([`fit_key`]), not in which fits they see (spec F8.7, F10.2)
    let mut warnings: Vec<String> = vec![];
    let mp = so.max_products;
    let base = Strategy {
        mp,
        cut_lambda: 10,
        fold_price: 0,
        max_in: 0,
        input: 0,
        map: 1,
        wide_xor: false,
        retime: false,
        flat: 0,
        spread: false,
        cluster: false,
        repin: false,
        seed: 0,
        pack_inputs: opts.pack_input_registers,
        rescue: false,
        share: false,
        order,
    };
    // registers whose D is an input pin: only then does packing make a difference
    let packable = opts.pack_input_registers
        && d.cells.iter().any(|c| {
            c.storage != crate::netlist::Storage::Comb
                && matches!(c.data.single_literal(), Some((crate::logic::Signal::Pad(n), _)) if d.inputs.contains_key(n))
        });
    // The queue: the mapper's strategies (spec F11.9). Per price of a helper (at its cost; cheap,
    // with the wide cells over input registers) and of a foldback (none; a quarter of a cell)
    // the covers of the mapper's delay bounds.
    let mapped = |lambda: u8, share: bool, fold_price: u8, k: u8| Strategy {
        map: k,
        fold_price,
        mp: if so.max_products_given { mp } else { MAX_CHAIN_PTS },
        cut_lambda: lambda,
        share,
        pack_inputs: packable,
        ..base
    };
    let points = |l: u8, sh: bool, f: u8| (1..=MAP_POINTS).map(move |k| mapped(l, sh, f, k));
    let fold_first =
        std::env::var("ATF15XX_MAP_FOLD").ok().and_then(|v| v.parse::<f64>().ok()).map_or(FOLD_PRICE, |p| (p * 100.0).round() as u8);
    let mut queue: std::collections::VecDeque<Strategy> = [(10, false, 0), (10, false, fold_first), (3, true, 0), (3, true, fold_first)]
        .iter()
        .flat_map(|&(l, sh, f)| points(l, sh, f))
        .collect();
    // the same with the XOR term on wide cuts (spec F11.4): other netlists only where a
    // cut of more leaves than a truth table has takes it; better for some designs and worse
    // for others (2026-12-03: 4 and 6 of the RTL tests), so candidates beside the others.
    // Queued when a family without foldbacks (every gain measured came from those) has run
    // its first cover and some cover of the family has cells past a macrocell's terms (the
    // mode takes nothing else; each family is a mapping more)
    let wide_xor_too = std::env::var_os("ATF15XX_NO_WIDE_XOR").is_none();
    // with cheaper foldbacks where macrocells are short (queued when the best fit is nearly
    // full or nothing fits)
    let mut short: Vec<Strategy> = [(10, false), (3, true)].iter().flat_map(|&(l, sh)| points(l, sh, FOLD_PRICE_SHORT)).collect();
    // nothing fits: the smallest covers again with shorter cascade chains (a chain needs its
    // cells in a row), with the cells in other orders and outputs spread, and with the
    // fitter's rescue (the widest chains placed first, over-long sums split off)
    let smallest = |f: u8| [mapped(10, false, f, MAP_POINTS), mapped(3, true, f, MAP_POINTS)];
    let mut last: Vec<Strategy> = smallest(FOLD_PRICE_SHORT)
        .into_iter()
        .chain(smallest(0))
        .flat_map(|b| {
            let chains = [15, 10].into_iter().filter(|_| !so.max_products_given).map(move |m| Strategy { mp: m, ..b });
            let orders = (1..=3).map(move |seed| Strategy { seed, spread: seed % 2 == 1, ..b }).chain([Strategy { cluster: true, ..b }]);
            chains.chain(orders).chain([Strategy { rescue: true, ..b }])
        })
        .collect();
    // the level-saving passes on the best strategy (spec F4.2b, F4.2c): state-only nodes
    // retimed; the longest paths flattened by one level and as far as they go
    let no_refine = std::env::var_os("ATF15XX_NO_REFINE").is_some();
    let refinements = |b: Strategy| -> Vec<Strategy> {
        // (ATF15XX_NO_REFINE, a test hook: what do the refinements still add to the mapper?)
        if !so.retime || no_refine {
            return vec![];
        }
        vec![Strategy { retime: true, ..b }, Strategy { retime: true, flat: 1, ..b }, Strategy { retime: true, flat: 9, ..b }]
    };
    let mut refined = false;
    let mut points: Vec<Point> = vec![];
    let mut best_st: Option<Strategy> = None;
    let mut tried: Vec<Strategy> = vec![];
    // the pins of the `repin` strategies, by the strategy without its refinements
    let mut repin_pins: Vec<(Strategy, std::collections::BTreeMap<String, u16>)> = vec![];
    let repin_key = |s: Strategy| Strategy { retime: false, flat: 0, ..s };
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
        /// Some cover of the strategy's family has cells past a macrocell's terms.
        expands: bool,
        /// Cells and cascade helpers (computed for the trace only).
        n_need: usize,
    }
    let base = d;
    let Shared { map_cache, fit_cache, fit_scope, id: search_id } = shared;
    // `pins`: the netlist's floating inputs and outputs bound to these pins (the pins of a fit,
    // for the refits below)
    let run = |st: Strategy, si: usize, pins: Option<&std::collections::BTreeMap<String, u16>>| -> Result<Outcome, String> {
        let t_pass = std::time::Instant::now();
        let Strategy {
            mp,
            spread,
            cluster,
            repin: _,
            wide_xor,
            seed,
            pack_inputs,
            rescue,
            cut_lambda,
            share,
            order,
            retime,
            flat,
            map,
            fold_price,
            max_in,
            input,
        } = st;
        let special_foldback = fold_price > 0;
        // the mapper's netlists for these prices and limits, every delay bound at once: computed
        // once per key and shared by the strategies that need them (spec F9.11)
        let slot = map_cache.lock().expect("map cache").entry((mp, cut_lambda, fold_price, max_in, input, wide_xor)).or_default().clone();
        let points = slot.get_or_init(|| {
            // (the output buffer the fit will have: slow slew unless every output is fast)
            let fast = matches!(opts.output_fast, crate::fit::Select::All);
            let arch = crate::map::arch::PlaArch::atf15xx_outputs(dev.family, &so.grade, fast).expect("the grade was checked");
            crate::passes::map_points(
                base,
                &arch,
                so.toggles,
                so.retime,
                mp,
                cut_lambda,
                (fold_price > 0).then_some(fold_price as f64 / 100.0),
                (max_in > 0).then_some(max_in as usize),
                input as f64 / 100.0,
                wide_xor,
                MAP_POINTS as usize,
                &opts.keep_nodes,
            )
        });
        let (pd, plog, delay, _) = &points[(map as usize - 1).min(points.len() - 1)];
        let expect = Some(*delay);
        let expands = points.iter().any(|p| p.3);
        let (mut d, mut log) = (pd.clone(), plog.clone());
        let s_prep = t_pass.elapsed().as_secs_f64();
        let t = if so.emit_tt2 { Some(crate::tt2out::write(&d, &dev.tt2_device)?) } else { None };
        let s_tt2 = t_pass.elapsed().as_secs_f64() - s_prep;
        let flat_products = if so.max_products_given { mp } else { MAX_CHAIN_PTS };
        let late = crate::passes::Late { retime, mp, flat, flat_products, keep: &opts.keep_nodes, toggles: so.toggles };
        log.extend(crate::passes::finish(&mut d, special_foldback, late));
        // the placement order from the netlist the fitter gets (the passes add and merge cells)
        order_cells(&mut d, order);
        if seed > 0 {
            shuffle(&mut d.cells, seed);
        }
        if cluster {
            cluster_pins(&mut d, dev, opts);
        } else if spread {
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
            eprintln!("strategy {si}: {st:?}");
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
        // (for the trace: the macrocells the netlist asks for, cells and cascade helpers, as
        // the fitter counts them before it places)
        let n_need = if tracing() { crate::fit::macrocell_demand(&d, opts) } else { 0 };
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
        Ok(Outcome { log, t, name, n_cells, n_buried, n_pins_in, fit, trace, expect, expands, n_need })
    };
    let delay_floor = atf15xx_arch::timing::grade_index(&so.grade).map_or(0.0, |gi| {
        let v = |n: &str| atf15xx_arch::timing::value(dev.family, n, gi).unwrap_or(0.0);
        v("tCNT").min(v("tPD1"))
    });
    let mut unpacked_best_tried = false;
    // other placements of a fit slower than mapped, at most this often per order
    const PLACEMENT_RETRIES: usize = 3;
    let mut placement_retries = 0;
    // with a fit time: the search goes on without a fit up to this (a design that only a late
    // strategy fits)
    const NO_FIT_TIME: u64 = 60;
    let mut refining: Vec<Strategy> = vec![];
    let only_strategy: Option<usize> = std::env::var("ATF15XX_ONLY_STRATEGY").ok().and_then(|v| v.parse().ok());
    while let Some(st) = queue.pop_front().or_else(|| {
        // macrocells are short: the mapper's strategies with cheaper foldbacks
        if !short.is_empty() {
            let full = best.as_ref().is_none_or(|b| b.0 * 100 > SHORT_OF_MACROCELLS * dev.family.macrocells());
            let more: Vec<Strategy> = short.drain(..).filter(|_| full).collect();
            if !more.is_empty() {
                queue.extend(more);
                return queue.pop_front();
            }
        }
        // nothing fits: the last resorts
        if best.is_none() && !last.is_empty() {
            queue.extend(last.drain(..));
            return queue.pop_front();
        }
        // when everything is fitted, the best strategy with its input registers unpacked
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
        let Strategy { spread, seed, order, .. } = st;
        // the fit time ends the scan once there is a fit; without one the search goes on, up to
        // NO_FIT_TIME (a design that only a late strategy fits)
        let elapsed = t0.elapsed().as_secs();
        let out_of_time =
            so.fit_time.is_some_and(|limit| si > 0 && elapsed >= limit && (best.is_some() || elapsed >= limit.max(NO_FIT_TIME)));
        if out_of_time && !refining.contains(&st) {
            {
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
                    unpacked_best_tried = true;
                    short.clear();
                    last.clear();
                    tried.pop();
                    continue;
                }
            }
            break;
        }
        // strategies run one after the other: fitting them side by side was measured to win
        // nothing (each thread starts with cold memos; 29-design benchmark, 2026-11-27)
        let pins = st.repin.then(|| repin_pins.iter().find(|(k, _)| *k == repin_key(st)).map(|x| &x.1)).flatten();
        if st.repin && pins.is_none() {
            continue;
        }
        let Outcome { log, t, name, n_cells, n_buried, n_pins_in, fit, trace, expect, expands, n_need } = run(st, si, pins)?;
        if wide_xor_too && expands && st == mapped(st.cut_lambda, st.share, 0, 1) {
            queue.extend((1..=MAP_POINTS).map(|k| Strategy { wide_xor: true, ..mapped(st.cut_lambda, st.share, 0, k) }));
        }
        let trace_line = |result: String| {
            if tracing() {
                let ([prep, tt2, late, key, fit], hit, net) = trace;
                eprintln!(
                    "trace: search {search_id} order {order} si {si} t {:.3} prep {prep:.4} tt2 {tt2:.4} late {late:.4} key {key:.4} fit {fit:.4} hit {hit} net {net:016x} cells {n_cells} need {n_need} expect {:.1} {result} | {st:?}",
                    t0.elapsed().as_secs_f64(),
                    expect.unwrap_or(0.0)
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
                let used = macrocells_used(&r);
                if std::env::var_os("ATF15XX_FLOW_DEBUG").is_some() {
                    let f = timing_of(&r, &so.grade)?.fmax_mhz.unwrap_or(f64::INFINITY);
                    eprintln!("strategy {si}: fits, {used} macrocells, fmax {f:.1} MHz ({st:?})");
                }
                let desc = format!(
                    "strategy {si} ({}, {}{}{}{}{}{}{}{}{}): {}",
                    if st.cut_lambda < 10 { "helpers cheap" } else { "helpers at cost" },
                    if st.fold_price > 0 {
                        format!("foldbacks at {:.2}", st.fold_price as f64 / 100.0)
                    } else {
                        "no foldbacks".to_string()
                    },
                    if st.max_in > 0 { format!(", cuts of {}", st.max_in) } else { String::new() },
                    if st.wide_xor { ", XOR terms on wide cuts" } else { "" },
                    if spread { ", outputs spread" } else { "" },
                    if st.cluster { ", outputs by their inputs" } else { "" },
                    if st.repin { ", outputs where their feedbacks route" } else { "" },
                    if seed > 0 { format!(", cell order {seed}") } else { String::new() },
                    ["", ", names' order", ", reversed order"][order as usize],
                    if st.pack_inputs || !packable { "" } else { ", input registers unpacked" },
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
                // (the mapper's delay has no floors: a fit at the datasheet's pin-to-pin or
                // register-to-register minimum of its grade is as fast as it gets, F8.2.1)
                if let Some(e) = expect.filter(|e| {
                    m.delay_ns > e.max(delay_floor) + 0.5 && !st.spread && st.seed == 0 && !st.retime && st.flat == 0 && !st.repin
                }) {
                    let hoped = fit_key(so.targets.goal, m.rank.0, -m.rank.1, m.macrocells, e);
                    // (at most `PLACEMENT_RETRIES` times per order: on random logic the mapper's
                    // delays are often short of the fit's, and every such fit asked for three
                    // more: 315 of a routing-stress design's 884 strategy runs, 2026-12-03)
                    if hoped > m.rank && best_key.is_none_or(|b| hoped > b) && placement_retries < PLACEMENT_RETRIES {
                        placement_retries += 1;
                        // first the same pins with the outputs moved within their blocks to
                        // macrocells whose feedbacks the blocks' multiplexers take
                        let v = Strategy { repin: true, ..st };
                        if !tried.contains(&v) && !queue.contains(&v) {
                            if let Some(p) = crate::fit::routable_pins(d, &r, &taken_pins(d, dev, opts)) {
                                repin_pins.push((repin_key(v), p));
                                queue.push_front(v);
                            }
                        }
                        for v in [
                            Strategy { spread: true, seed: 1, ..st },
                            Strategy { seed: 1, ..st },
                            Strategy { spread: true, ..st },
                            Strategy { cluster: true, ..st },
                        ] {
                            if !tried.contains(&v) && !queue.contains(&v) {
                                queue.push_front(v);
                            }
                        }
                    }
                }
                let k = m.rank;
                if best_key.map_or(true, |b| k > b) {
                    best_key = Some(k);
                    best = Some((used, r, t, desc));
                    best_st = Some(st);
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
                // a block that cannot be routed, or a cell that reads more than a block gets:
                // the mapper's cells of this netlist read too much. The same mapping with
                // narrower cuts (cells then share nodes in place of reading everything)
                // (for the fastest point of a price's mappings only, as it was queued: each such
                // variant is a mapping and up to three fits more, and a routing-stress design
                // fails routing in most of its strategies: 1461 strategy runs for one build when
                // every failure queued them, 2026-12-03)
                let first =
                    st.map == 1 && st.seed == 0 && !st.spread && !st.cluster && !st.repin && !st.rescue && !st.retime && st.flat == 0;
                if first && matches!(e.kind(), crate::fit::FitErrorKind::Routing | crate::fit::FitErrorKind::Netlist) {
                    // first a price for wide cuts (cells that share structure, such as the
                    // block-sized groups of the choices, become cheaper than cells that each
                    // read everything), then narrower cuts
                    let priced =
                        INPUT_PRICES.iter().rev().filter(|_| st.input == 0 && st.max_in == 0).map(|&p| Strategy { input: p, ..st });
                    let narrower = NARROWER.iter().find(|&&n| st.max_in == 0 || n < st.max_in).map(|&n| Strategy { max_in: n, ..st });
                    // (first the same mapping with its outputs placed by their inputs)
                    let clustered = (!st.cluster && !st.spread).then_some(Strategy { cluster: true, ..st });
                    for v in narrower.into_iter().chain(priced).chain(clustered) {
                        if !tried.contains(&v) && !queue.contains(&v) {
                            queue.push_front(v);
                        }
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
        let base = Strategy { retime: false, flat: 0, ..b };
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
                    "strategy {si} ({}, {}{}, refitted from the best fit's pins): {}",
                    if st.cut_lambda < 10 { "helpers cheap" } else { "helpers at cost" },
                    if st.fold_price > 0 {
                        format!("foldbacks at {:.2}", st.fold_price as f64 / 100.0)
                    } else {
                        "no foldbacks".to_string()
                    },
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

/// Pre-assign pins to unconstrained outputs by the signals they read (spec F11.9): outputs
/// that read the same signals go into the same block, so that no block reads more than its
/// 40 inputs where that can be avoided. Greedy (the widest output first, into the block whose
/// inputs grow least, of equals the one with fewer), then swaps of two outputs between blocks
/// while they lower the inputs over 40 summed over the blocks, then the largest block's. The
/// fitter's own placement puts outputs on pins in order and its partitioner moves only buried
/// cells: a design that is all outputs (a counter) ended with one block reading 60 signals.
/// The pins the design or the options give away: the user's pins, the JTAG pins (JTAG on),
/// the power-down pins in use.
fn taken_pins(d: &Design, dev: &atf15xx_arch::Device, opts: &Options) -> std::collections::BTreeSet<u16> {
    let mut taken: std::collections::BTreeSet<u16> = d.inputs.values().flatten().copied().collect();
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
    taken
}

fn cluster_pins(d: &mut Design, dev: &atf15xx_arch::Device, opts: &Options) {
    use std::collections::{BTreeMap, BTreeSet};
    let taken: BTreeSet<u16> = taken_pins(d, dev, opts);
    let nblk = dev.family.macrocells() / 16;
    let block_of = |p: u16| dev.io_pins().find(|&(q, _)| q == p).map(|(_, m)| (m as usize - 1) / 16);
    let mut free: Vec<Vec<u16>> = vec![vec![]; nblk];
    for (p, m) in dev.io_pins() {
        if !taken.contains(&p) {
            free[(m as usize - 1) / 16].push(p);
        }
    }
    // signal ids, and each cell's UIM inputs (foldbacks are the block's own)
    let mut ids: BTreeMap<crate::logic::Signal, usize> = BTreeMap::new();
    let ins: Vec<Vec<usize>> = d
        .cells
        .iter()
        .map(|c| {
            c.inputs()
                .into_iter()
                .filter(|s| !matches!(s, crate::logic::Signal::Fold(_)))
                .map(|s| {
                    let n = ids.len();
                    *ids.entry(s).or_insert(n)
                })
                .collect()
        })
        .collect();
    // per block: how many of its cells read each signal
    let mut count: Vec<Vec<u32>> = vec![vec![0; ids.len()]; nblk];
    let mut size: Vec<usize> = vec![0; nblk];
    let add = |b: usize, i: usize, count: &mut Vec<Vec<u32>>, size: &mut Vec<usize>, sign: i32| {
        for &s in &ins[i] {
            let c = &mut count[b][s];
            if sign > 0 {
                *c += 1;
                if *c == 1 {
                    size[b] += 1;
                }
            } else {
                *c -= 1;
                if *c == 0 {
                    size[b] -= 1;
                }
            }
        }
    };
    for (i, c) in d.cells.iter().enumerate() {
        if let Some(b) = c.pin.and_then(block_of) {
            add(b, i, &mut count, &mut size, 1);
        }
    }
    let mut order: Vec<usize> = (0..d.cells.len()).filter(|&i| d.cells[i].is_output && d.cells[i].pin.is_none()).collect();
    order.sort_by(|&a, &b| ins[b].len().cmp(&ins[a].len()).then(d.cells[a].name.cmp(&d.cells[b].name)));
    let mut at: BTreeMap<usize, usize> = BTreeMap::new();
    let mut left: Vec<usize> = free.iter().map(|f| f.len()).collect();
    for &i in &order {
        let grow = |b: usize| ins[i].iter().filter(|&&s| count[b][s] == 0).count();
        let best = (0..nblk).filter(|&b| left[b] > 0).min_by_key(|&b| {
            let after = size[b] + grow(b);
            (after > crate::fit::UIM_INPUTS_PER_BLOCK, grow(b), after, b)
        });
        let Some(b) = best else { return };
        left[b] -= 1;
        add(b, i, &mut count, &mut size, 1);
        at.insert(i, b);
    }
    // swaps of two outputs between blocks while the cost falls
    let cost = |size: &[usize]| -> (usize, usize, usize) {
        let over: usize = size.iter().map(|&s| s.saturating_sub(crate::fit::UIM_INPUTS_PER_BLOCK)).sum();
        (over, size.iter().copied().max().unwrap_or(0), size.iter().sum())
    };
    let outs: Vec<usize> = order.clone();
    for _ in 0..4 {
        let mut improved = false;
        for x in 0..outs.len() {
            for y in x + 1..outs.len() {
                let (i, j) = (outs[x], outs[y]);
                let (bi, bj) = (at[&i], at[&j]);
                if bi == bj {
                    continue;
                }
                let before = cost(&size);
                add(bi, i, &mut count, &mut size, -1);
                add(bj, j, &mut count, &mut size, -1);
                add(bj, i, &mut count, &mut size, 1);
                add(bi, j, &mut count, &mut size, 1);
                if cost(&size) < before {
                    at.insert(i, bj);
                    at.insert(j, bi);
                    improved = true;
                } else {
                    add(bj, i, &mut count, &mut size, -1);
                    add(bi, j, &mut count, &mut size, -1);
                    add(bi, i, &mut count, &mut size, 1);
                    add(bj, j, &mut count, &mut size, 1);
                }
            }
        }
        if !improved {
            break;
        }
    }
    // pins: per block in order, the outputs in their own order
    let mut next = vec![0usize; nblk];
    for &i in &order {
        let b = at[&i];
        d.cells[i].pin = Some(free[b][next[b]]);
        next[b] += 1;
    }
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
