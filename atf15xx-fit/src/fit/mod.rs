//! The fitter (spec F4): placement, global-net assignment, product-term allocation, UIM routing
//! and fuse assembly. This module holds the options, results and errors, the attempt driver
//! ([`fit_design`], [`fit_attempt`]) and the state passed between the passes; each pass has its
//! own module, in pipeline order:
//!
//! | pass | module | state out |
//! |---|---|---|
//! | placement | [`place`] (with [`partition`], [`positions`]) | `Placed` |
//! | global networks | [`nets`] | `Nets` |
//! | product-term plans | [`pts`] | `Vec<PtPlan>` |
//! | foldback expanders | [`fold`] | `Folds` |
//! | UIM routing | [`uim`] | `Routing` |
//! | fuse assembly | [`encode`] | [`FitResult`] |
//!
//! [`bound`] exports a fit's block-assignment problem for the exact bound (F4.6c). The capacity
//! numbers all passes share are in [`crate::capacity`].

use crate::jed::Fuses;
use crate::logic::{Signal, Sop};
use crate::netlist::{Cell, Design, Storage};
use atf15xx_arch::{ConfigBit, Dedicated, Device, Family, McBit, Source};
use atf15xx_tt2::Tt2;
use std::collections::{BTreeMap, BTreeSet};

mod bound;
mod encode;
#[cfg(feature = "exact")]
mod exact;
mod fold;
mod nets;
mod partition;
mod place;
mod positions;
mod pts;
mod uim;
pub use self::bound::{block_problem, BlockItem, BlockProblem};
pub(crate) use self::pts::factor_with_foldback;
pub use self::uim::{routable_pins, route_block, route_block_alt};
use self::{encode::*, fold::*, nets::*, partition::*, place::*, positions::*, pts::*, uim::*};

/// A per-signal option: off, on for everything, or on for the listed names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Select {
    #[default]
    Off,
    All,
    Only(Vec<String>),
}

impl Select {
    pub fn contains(&self, name: &str) -> bool {
        match self {
            Select::Off => false,
            Select::All => true,
            Select::Only(v) => v.iter().any(|x| x.eq_ignore_ascii_case(name)),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preassign {
    #[default]
    Try,
    Keep,
    Ignore,
}

/// Fitter options; defaults are the vendor fitter's defaults.
#[derive(Clone, Debug)]
pub struct Options {
    pub device: Option<String>,
    pub preassign: Preassign,
    pub jtag: bool,
    pub pin_keep: bool,
    pub output_fast: Select,
    pub open_collector: Select,
    pub mc_power: Select,
    pub security: bool,
    pub pd1: bool,
    pub pd2: bool,
    pub power_reset: bool,
    pub tdi_pullup: bool,
    pub tms_pullup: bool,
    /// Input transition detection on GCLK1..3 pins.
    pub itd: [bool; 3],
    pub cascade: bool,
    /// Allow a combinatorial pin output and a buried register in one macrocell (`logic_doubling`).
    pub logic_doubling: bool,
    pub foldback: bool,
    /// Drive a free GCLK network from an already-used clock pin with the opposite polarity instead
    /// of giving the minority-polarity cells a PT clock (each network has its own source mux and
    /// invert bit, silicon-verified on the ATF1508AS). Off by default: the vendor never does this,
    /// so the vendor-compatible fit150x binaries keep byte identity.
    pub share_clock_networks: bool,
    /// Implement multi-product special functions (clock, CE, AR, AP, OE) with two foldback levels
    /// (OR of products = NAND of the products' NANDs) instead of a buried node: saves the node's
    /// macrocell and UIM input, costs k + 1 foldback PTs in the block and 2·tSEXP.
    pub special_foldback: bool,
    /// Pack a register whose D is an input pin into that pin's own macrocell, D taken straight
    /// from the pad (D/Q group: d_mux fast, dfast pad; spec F2.3): no PT and no UIM input for D,
    /// fast setup (tFSU), and the macrocell's PTs stay free for its cascade/foldback.
    pub pack_input_registers: bool,
    /// Buried registers drive their macrocell's output mux from the register (`OMux` = 0; the OE
    /// is off, so the pin is unaffected): the boundary-scan output cell then captures Q, and
    /// JTAG SAMPLE reads every register's state (`atf15xx-tool sample`). Off by default
    /// (the vendor writes `OMux` = 1 there).
    pub observable_registers: bool,
    /// The vendor's `-XOR_Synthesis on`: a combinatorial function that is the XOR/XNOR of two
    /// literals uses the macrocell XOR (PT1 = A, PT2 = B). Off by default, as in the vendor.
    pub xor_synthesis: bool,
    /// Ours: general XOR synthesis (spec F4.6b): a function becomes `g ⊕ p` with `p` in PT2
    /// when that needs fewer PTs. Off by default; the flow enables it.
    pub xor_split: bool,
    /// Text for the JEDEC `Created:` line (default: current local time in ctime format).
    pub created: Option<String>,
    /// Give up (with the last error) once this instant has passed (no limit by default).
    pub deadline: Option<std::time::Instant>,
    /// Try harder before failing: a cell over the longest cascade chain has its sum split into
    /// a buried node, and a fit out of macrocells is tried once more with the buried cells
    /// placed widest cascade chain first (first-fit decreasing). Off by default; the strategy
    /// search turns it on for the scanning goals, where an extra fit can only help (a quick
    /// search stops at its first fit, which this can make an earlier, larger one).
    pub rescue: bool,
    /// Fewest macrocells (spec F4.6a; the strategy search sets it for `--optimize area`, the
    /// default, and `density`, which rank fits by macrocells first):
    /// foldback expanders go on a free PT of a macrocell with logic before a free macrocell, and
    /// with `logic_doubling` every eligible register is paired with a host, not only when
    /// macrocells run short. Off by default: the vendor's order (free macrocells first unless
    /// logic doubling is on; pairs only when short). The vendor's own fits do both: `counter16`'s
    /// foldback on a register's macrocell (16 macrocells, ours 17 before), `spi` on the ATF1504AS
    /// with 8 doubled macrocells (32, ours 36 before).
    pub density: bool,
    /// Wide buried cells placed above the pins of PT-free input registers, whose macrocells then
    /// lend their PTs to the cascade (`PlaceState::plan_shared_helpers`, spec F4.5): chains
    /// without macrocells of their own. Off by default (it moves the input pins); a retry after
    /// a node found no macrocell, and the E5 mapper's cheap-helper strategies (spec F4.2a).
    pub share_helpers: bool,
    /// Lender compaction (spec F4.3, `PlaceState::compact_lenders`): after placement, buried
    /// one-product cells move into cascade helpers' macrocells where the chain has a product
    /// term to spare. Set by `fit_design` itself for a second attempt after a fit under
    /// [`Options::density`]; the smaller fit is kept.
    pub lend: bool,
    /// Route an always-enabled output's macrocell feedback instead of its pad wherever the block's
    /// multiplexers allow (spec F4.6, routing alternatives): the same value without the output
    /// buffer's delay and the pin's load in the path (spec F8.5). Off by default (the vendor
    /// routes the pad); the strategy search turns it on; `feedback_first on` as an option.
    pub feedback_first: bool,
    /// Combinatorial nodes the design asks to keep (`soft_buffer NAME…`, the `.tt2` property
    /// `SOFT_BUFFER = …`): never collapsed into their readers, each in its own macrocell.
    /// Designers use them as delay ("follow") nodes that keep latches built from logic free of
    /// hazards (WinCUPL sample `latchsyn`); collapsing them changes behaviour.
    pub keep_nodes: Vec<String>,
    /// Combinatorial nodes to build as foldback expanders (`-strategy global_fold NAME…`, the
    /// `.tt2` property `FOLD = …`), as the vendor does: not collapsed, and a foldback where the
    /// node's complement is one product (`Design::node_to_foldback`), else a macrocell node.
    pub fold_nodes: Vec<String>,
    /// Floating outputs are placed widest first, each into the block where the distinct UIM
    /// inputs stay fewest, instead of the vendor's lowest-block-first order. Off by default (it
    /// changes placements); the `.tt2` path turns it on only after a fit failed on UIM routing.
    pub spread_outputs: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            device: None,
            preassign: Preassign::Try,
            jtag: true,
            pin_keep: true,
            output_fast: Select::Off,
            open_collector: Select::Off,
            mc_power: Select::Off,
            security: false,
            pd1: false,
            pd2: false,
            power_reset: false,
            tdi_pullup: false,
            tms_pullup: false,
            itd: [true; 3],
            cascade: true,
            logic_doubling: false,
            foldback: true,
            xor_synthesis: false,
            xor_split: false,
            observable_registers: false,
            pack_input_registers: false,
            special_foldback: false,
            share_clock_networks: false,
            created: None,
            deadline: None,
            rescue: false,
            density: false,
            share_helpers: false,
            lend: false,
            feedback_first: false,
            keep_nodes: vec![],
            fold_nodes: vec![],
            spread_outputs: false,
        }
    }
}

#[derive(Clone, Debug, thiserror::Error)]
#[error("{msg}")]
pub struct FitError {
    /// What the failure is about, set where it is raised (spec F9.11).
    pub kind: FitErrorKind,
    /// Which failure exactly, with what it is about, for the fitter's retries (they match on
    /// this, never on the message text).
    pub reason: Reason,
    /// The message for the user.
    pub msg: String,
}

/// The failures the fitter's retries tell apart (spec F4.3, F9.11), with the cell or block they
/// are about; [`Reason::Other`] for the rest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// A buried node found no free macrocell.
    NoMacrocellForNode(String),
    /// The cells cannot fit the device's macrocells at all (the fail-fast bound).
    TooManyCells,
    /// No free macrocell for a foldback expander that cell reads, in that block.
    NoFoldbackHost(String, usize),
    /// No free output pin for that cell.
    NoOutputPin(String),
    /// That cell needs more product terms than the longest cascade chain holds.
    ChainTooLong(String),
    /// That cell's functions read more signals than a block's UIM delivers.
    TooManySignals(String),
    /// That cell's cascade chain runs into a macrocell that is not free.
    CascadeBlocked(String),
    /// A block's UIM inputs could not be routed: how many distinct inputs it needs, and the
    /// floating nodes that may move out of it.
    Uim {
        block: usize,
        need: usize,
        movable: Vec<String>,
    },
    Other,
}

impl Reason {
    /// A "no free macrocell" failure of any kind (a node, a foldback host, the whole device).
    pub fn no_macrocell(&self) -> bool {
        matches!(self, Reason::NoMacrocellForNode(_) | Reason::TooManyCells | Reason::NoFoldbackHost(..))
    }
    /// The cell a failure is about, if it is about one.
    pub fn cell(&self) -> Option<&str> {
        match self {
            Reason::NoMacrocellForNode(c)
            | Reason::NoFoldbackHost(c, _)
            | Reason::NoOutputPin(c)
            | Reason::ChainTooLong(c)
            | Reason::TooManySignals(c)
            | Reason::CascadeBlocked(c) => Some(c),
            _ => None,
        }
    }
}

/// What a fit failure is about (spec F9.11): lets callers prune their search instead of
/// matching message text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FitErrorKind {
    /// Out of macrocells, output pins, foldback hosts or product terms: only fewer cells
    /// (packing, logic doubling, other netlist transforms) can help, not another placement.
    Capacity,
    /// Out of input pins (more pins than the package has): no placement or packing helps.
    InputPins,
    /// A block's UIM inputs could not be matched onto its 40 multiplexers.
    Routing,
    /// A wide cell's cascade neighbour is taken.
    Cascade,
    /// A cell reads more signals than a block can deliver, or another netlist limit.
    Netlist,
    Other,
}

impl FitError {
    /// A buried node found no macrocell (`no free macrocell for node ...`), while the device as
    /// a whole has enough: the placement order may be at fault (the rescue's wide-first pass).
    pub fn rescuable_by_order(&self) -> bool {
        matches!(self.reason, Reason::NoMacrocellForNode(_))
    }

    /// A failure the fitter's rescue (`Options::rescue`) addresses: a node without a macrocell,
    /// or a cell over the longest cascade chain.
    pub fn rescuable(&self) -> bool {
        self.rescuable_by_order() || matches!(self.reason, Reason::ChainTooLong(_))
    }

    pub fn new(kind: FitErrorKind, msg: impl Into<String>) -> FitError {
        FitError { kind, reason: Reason::Other, msg: msg.into() }
    }
    /// An error the retries tell apart (see [`Reason`]).
    pub fn with(kind: FitErrorKind, reason: Reason, msg: impl Into<String>) -> FitError {
        FitError { kind, reason, msg: msg.into() }
    }
    pub fn kind(&self) -> FitErrorKind {
        self.kind
    }
    /// Capacity of any kind (macrocells, pins, product terms): another placement of the same
    /// cells cannot help.
    pub fn is_capacity(&self) -> bool {
        matches!(self.kind, FitErrorKind::Capacity | FitErrorKind::InputPins)
    }
}

fn err<T>(kind: FitErrorKind, m: impl Into<String>) -> Result<T, FitError> {
    Err(FitError::new(kind, m))
}

fn err_r<T>(kind: FitErrorKind, reason: Reason, m: impl Into<String>) -> Result<T, FitError> {
    Err(FitError::with(kind, reason, m))
}

/// Where a signal ended up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// I/O pin `pin` on macrocell `mc`.
    Pin { pin: u16, mc: u16 },
    /// Dedicated input pin.
    Dedicated { pin: u16, func: Dedicated },
    /// Buried macrocell (feedback node `600 + mc`).
    Node { mc: u16 },
}

#[derive(Clone, Debug)]
pub struct FitResult {
    pub device: &'static Device,
    pub fuses: Fuses,
    pub placement: Vec<(String, Place)>,
    /// Per block: `(mux, source name, vendor source reference)`.
    pub routing: BTreeMap<usize, Vec<(usize, String, String)>>,
    pub design: Design,
}

/// How each macrocell is used after placement.
#[derive(Clone, Debug, Default)]
struct McUse {
    cell: Option<usize>,
    /// Buried register sharing this macrocell with its combinatorial output (logic doubling).
    hosted: Option<usize>,
    /// The pad is read (input pin, JTAG pin, or `.PIN` of an output).
    pad_used: bool,
    /// Lends its product terms to the next macrocell (cascade).
    helper_for: Option<u16>,
}

/// Mapped product-term plan of one cell.
#[derive(Clone, Debug, Default)]
struct PtPlan {
    sum: Vec<Vec<(Signal, bool)>>,
    invert: bool,
    /// PT index (1..=5) -> product, for this MC; cascaded products go to the helper.
    pts: BTreeMap<usize, Vec<(Signal, bool)>>,
    helper_pts: BTreeMap<usize, Vec<(Signal, bool)>>,
    in_sum: BTreeSet<usize>,
    clk: ClkUse,
    ce_pt: bool,
    ar_pt: bool,
    ar_global: bool,
    ap_pt: bool,
    oe: OeUse,
    constant: Option<bool>,
    /// PT1 of this macrocell hosts a foldback expander for its block.
    fold_host: bool,
    /// Buried register sharing the macrocell (logic doubling).
    hosted: Option<Hosted>,
    /// Input register: D straight from this macrocell's own pad (no D product).
    fast_in: bool,
    /// XOR mode: PT2 (this product) goes to the XOR, `x = sum ⊕ pt2` (`Pt2Mux` = `Invert` = 1).
    xor: bool,
    /// The cell shares a cascade helper's macrocell (spec F4.3, "lender cells"): its one product
    /// is PT2 to the XOR (`Pt2Mux` = 1), the sum of PTs 1, 3, 4, 5 goes to the cascade
    /// (`CasMux` = 1), and the macrocell outputs `x = PT2 ⊕ Invert` (F2.8 row 6, silicon).
    lender: bool,
}

#[derive(Clone, Debug)]
struct Hosted {
    clk: ClkUse,
    ar_pt: bool,
    ar_global: bool,
    ce_pt: bool,
}

impl From<PtPlan> for Hosted {
    fn from(p: PtPlan) -> Hosted {
        Hosted { clk: p.clk, ar_pt: p.ar_pt, ar_global: p.ar_global, ce_pt: p.ce_pt }
    }
}

/// Can this cell be the buried register of a doubled macrocell (D from PT2)?
fn doubling_register_ok(c: &Cell) -> bool {
    let single = |s: &Option<Sop>| s.as_ref().map_or(true, |x| x.0.len() <= 1);
    let t_ok = c.storage == Storage::Tff && c.ce.is_none();
    !c.is_output
        && (matches!(c.storage, Storage::Dff | Storage::Latch) || t_ok)
        && c.oe.is_none()
        && c.ap.is_none()
        && c.data.0.len() == 1
        && !c.active_low
        && !c.data.is_one()
        && c.clk.as_ref().map_or(false, |k| matches!(k.single_literal(), Some((Signal::Pad(_), true))))
        && c.ar.as_ref().map_or(true, |a| a.0.len() <= 2) // global clear + one PT
        && single(&c.ce)
}

/// A PT slot (2..=5) to which a cell's PT1 product can move, freeing PT1 for a foldback expander.
fn fold_movable(pl: &PtPlan) -> Option<usize> {
    if pl.fold_host
        || pl.lender
        || pl.hosted.is_some()
        || !pl.helper_pts.is_empty()
        || pl.pts.get(&1).map_or(false, |p| p.iter().any(|(s, _)| matches!(s, Signal::Fold(_))))
    {
        return None;
    }
    if pl.pts.contains_key(&1) && !pl.in_sum.contains(&1) {
        return None;
    }
    (2..=5).find(|k| !pl.pts.contains_key(k))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ClkUse {
    #[default]
    None,
    Global(u8),
    Pt,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum OeUse {
    /// Buried macrocell.
    #[default]
    Off,
    Always,
    Pt,
    Global(u8),
}

pub fn fit(family: Family, pla: &Tt2, opts: &Options) -> Result<FitResult, FitError> {
    let dev_name = opts.device.clone().unwrap_or_else(|| pla.device().unwrap_or("").to_string());
    let dev = Device::by_name(&dev_name).ok_or_else(|| FitError::new(FitErrorKind::Other, format!("unknown device {dev_name}")))?;
    if dev.family != family {
        return err(FitErrorKind::Other, format!("device {} is not an ATF{}AS", dev.name, family.number()));
    }
    // the netlist as the vendor reads a `.tt2`; `keep`: the nodes the design names for keeping
    // (global_fold / FOLD) stay nodes (a buried node with a node number is never collapsed,
    // `Design::collapse_comb_nodes`), which leaves the function the same
    // `fold_as_nodes`: FOLD nodes as macrocell nodes instead of foldbacks (a retry, below)
    let prepare = |fold_as_nodes: bool| -> Result<Design, FitError> {
        let mut design = Design::from_pla(pla).map_err(|m| FitError::new(FitErrorKind::Other, m))?;
        for n in opts.keep_nodes.iter().chain(&opts.fold_nodes) {
            if let Some(c) = design.cells.iter_mut().find(|c| c.name == *n && !c.is_output && c.node.is_none()) {
                c.node = Some(0);
            }
        }
        design.collapse_comb_nodes();
        design.absorb_output_registers();
        design.legalize_special_functions_with(opts.special_foldback);
        // readers first: a FOLD node that reads another (`fbWrPwmC = !WrPwmCN` in the WinCUPL
        // sample `pwm8x4`) becomes a foldback of that node before the node itself is converted,
        // so the chain stays a chain of foldbacks, as the vendor builds it. Converting the read
        // node first would inline its product into the reader and drop the delay the designer
        // built the chain for (a latch then loses its value)
        let mut todo: Vec<String> = if fold_as_nodes { vec![] } else { opts.fold_nodes.clone() };
        while !todo.is_empty() {
            let reads =
                |a: &str, b: &str| design.cell(a).is_some_and(|c| c.inputs().iter().any(|s| matches!(s, Signal::Fb(n, _) if n == b)));
            let pick = (0..todo.len()).find(|&i| !todo.iter().any(|r| *r != todo[i] && reads(r, &todo[i]))).unwrap_or(0);
            let n = todo.remove(pick);
            design.node_to_foldback(&n);
        }
        Ok(design)
    };
    let mut design = prepare(false)?;
    let mut fold_as_nodes = false;
    // a sum too wide for one macrocell's block (over 40 inputs) or too long for a cascade chain
    // (over 30 product terms) can never fit as one cell: build it from buried nodes of one
    // macrocell each, ORed by the cell, as the vendor does (spec F4.3, `tools/fuzzers/fitter-cascade`).
    // Only on those two errors, so every design that fits as given is fitted as before.
    let mut opts = opts.clone();
    for _ in 0..64 {
        match fit_design(dev, design.clone(), &opts) {
            // foldback factoring saved product terms but left no macrocell for an expander: the
            // sums then go to cascade chains instead, as the vendor fits such designs (WinCUPL
            // sample `lookup`: 9 cascades, no foldbacks); only a failing fit is retried
            Err(e) if opts.foldback && matches!(e.reason, Reason::NoFoldbackHost(..)) => opts.foldback = false,
            // still no macrocell for a foldback: the FOLD nodes as macrocell nodes (the same chain
            // of delays, in macrocells instead of foldback PTs; WinCUPL sample `pwm8x4` on the
            // ATF1504AS-TQFP100)
            Err(e) if !fold_as_nodes && !opts.fold_nodes.is_empty() && matches!(e.reason, Reason::NoFoldbackHost(..)) => {
                fold_as_nodes = true;
                design = prepare(true)?;
            }
            // out of macrocells with logic doubling off: the vendor then pairs a combinational pin
            // with a buried register in one macrocell anyway (WinCUPL sample `led32ser` on the
            // ATF1502AS: 64 cells in 32 macrocells with no `logic_doubling` option); only a failing
            // fit is retried
            Err(e) if !opts.logic_doubling && e.reason.no_macrocell() => opts.logic_doubling = true,
            // UIM routing failed: floating outputs spread over the blocks by fan-in (WinCUPL sample
            // `pwm8x4`: lowest-block-first put 48 distinct inputs into block A; the vendor's blocks
            // need at most 28); only a failing fit is retried
            Err(e) if !opts.spread_outputs && e.kind() == FitErrorKind::Routing => opts.spread_outputs = true,
            // out of output pins: the same order, the outputs with cascade chains first, so that
            // their helpers' pins can take one-product outputs (lender cells, spec F4.3)
            Err(e) if !opts.spread_outputs && matches!(e.reason, Reason::NoOutputPin(_)) => opts.spread_outputs = true,
            Err(e) if is_too_wide(&e) => {
                let name = e.reason.cell().unwrap_or_default().to_string();
                if design.split_wide_sum(&name, PTS_PER_MC).is_none() {
                    return Err(e);
                }
            }
            r => return r,
        }
    }
    fit_design(dev, design, &opts)
}

/// A cell that can never fit as one cell: more inputs than a block's UIM delivers, or more product
/// terms than the longest cascade chain.
fn is_too_wide(e: &FitError) -> bool {
    matches!(e.reason, Reason::TooManySignals(_) | Reason::ChainTooLong(_))
}

/// Distinct UIM inputs a block can route to its product terms (all families).
pub const UIM_INPUTS_PER_BLOCK: usize = 40;

/// UIM repairs (`fit_design`): a failing block that needs this many inputs or more is not
/// repaired at all; one that needs more than [`REPAIR_TIGHT`] gets at most
/// [`REPAIR_TIGHT_STALE`] repairs without improving (spec F4.6, evidence in the work log).
const REPAIR_HOPELESS: usize = 60;
const REPAIR_TIGHT: usize = 44;
const REPAIR_TIGHT_STALE: usize = 8;

pub use crate::capacity::MAX_CHAIN_PTS;
use crate::capacity::{
    factored_len, helper_slot, helpers_for, lender_cell_ok, pt_demand, COMPLEMENT_CHOICE_CUBES, MAX_CHAIN_MCS, PTS_PER_MC,
};

/// Cells whose product terms would need more signals than a block's UIM delivers can never fit:
/// report them instead of trying (and instead of complementing huge functions).
pub fn check_support(design: &Design) -> Result<(), FitError> {
    for c in &design.cells {
        let n = c.inputs().iter().filter(|s| !matches!(s, Signal::Fold(_))).count();
        if n > UIM_INPUTS_PER_BLOCK {
            return Err(FitError::with(FitErrorKind::Netlist, Reason::TooManySignals(c.name.clone()), format!(
                "{}: its functions depend on {n} distinct signals, but a macrocell's product terms see at most the {UIM_INPUTS_PER_BLOCK} UIM inputs of its block (split the logic into buried nodes)",
                c.name
            )));
        }
    }
    Ok(())
}

/// Fit a netlist. Placement is retried with tighter per-block fan-in budgets when routing fails.
pub fn fit_design(dev: &'static Device, design: Design, opts: &Options) -> Result<FitResult, FitError> {
    // with shared cascade helpers (Options::share_helpers) a chain costs no macrocell, a foldback
    // expander one: when foldbacks find no macrocell, the sums go to cascades instead (as the
    // `.tt2` path's retry does, `fit`)
    match fit_design_rescue(dev, design.clone(), opts) {
        Err(e) if opts.share_helpers && opts.foldback && matches!(e.reason, Reason::NoFoldbackHost(..)) => {
            fit_design_rescue(dev, design, &Options { foldback: false, ..opts.clone() }).map_err(|e2| {
                if std::env::var_os("ATF_FIT_DEBUG").is_some() {
                    eprintln!("share helpers: without foldbacks: {e2}");
                }
                e
            })
        }
        // and when the fit with foldbacks succeeds, the one without is fitted too and kept if
        // it is no larger and has fewer foldbacks (2026-12-02): over shared helpers a cascade
        // costs no macrocell and no delay, a foldback tSEXP. Before, the better fit came about
        // only when the first failed: free, a 16-bit compare had it (41 macrocells at 100 MHz);
        // bound to that fit's pins, its foldbacks found hosts and it ran at 66.7 MHz.
        Ok(r)
            if opts.share_helpers
                && opts.foldback
                && foldback_terms(&r) > 0
                && opts.deadline.map_or(true, |t| std::time::Instant::now() < t) =>
        {
            let key = |r: &FitResult| (crate::search::macrocells_used(r), foldback_terms(r));
            match fit_design_rescue(dev, design, &Options { foldback: false, ..opts.clone() }) {
                Ok(r2) if key(&r2) < key(&r) => Ok(r2),
                _ => Ok(r),
            }
        }
        r => r,
    }
}

/// The macrocells a netlist asks for before placement: its cells and their cascade helpers,
/// by the product-term demand the fitter places with (for the search's trace; pairs sharing a
/// macrocell by logic doubling, lender cells and shared helpers can bring a fit below it).
pub fn macrocell_demand(design: &Design, opts: &Options) -> usize {
    let mut d = design.clone();
    d.find_xor_splits(opts.xor_synthesis || opts.xor_split, opts.xor_split);
    d.cells
        .iter()
        .map(|c| {
            let xor = d.xor.get(&c.name);
            let (flat, given) = (d.flat_sums.contains(&c.name), d.given_complement(c));
            let pts = if flat || given.is_some() || c.active_low {
                crate::capacity::pt_demand_mapped(c, xor, flat, given)
            } else {
                pt_demand(c, xor)
            };
            1 + helpers_for(pts)
        })
        .sum()
}

/// The product terms of a fit that are foldback expanders.
fn foldback_terms(r: &FitResult) -> usize {
    let dec = atf15xx_arch::decode::decode(r.device.family, &r.fuses.bits);
    dec.macrocells.iter().filter(|m| m.pt_use[0] == atf15xx_arch::decode::PtUse::Foldback).count()
}

fn fit_design_rescue(dev: &'static Device, design: Design, opts: &Options) -> Result<FitResult, FitError> {
    if !opts.rescue {
        return fit_design_with(dev, design, opts, Placer::Partition);
    }
    // the rescue (Options::rescue): only after the usual placement has failed for every fan-in
    // limit, so that a fit it finds never replaces one the usual order would have found
    match fit_design_with(dev, design.clone(), opts, Placer::Partition) {
        // (not past the search's deadline: the second pass costs as much as the first)
        // (only when a node found no macrocell: a fragmentation the order can change, not a
        // shortage of macrocells or pins)
        Err(e) if e.rescuable_by_order() && opts.deadline.map_or(true, |t| std::time::Instant::now() < t) => {
            fit_design_with(dev, design, opts, Placer::WideFirst).map_err(|_| e)
        }
        r => r,
    }
}

/// [`fit_design`] with the placer that follows a failed greedy placement (`Partition`, or
/// `WideFirst` for the rescue).
fn fit_design_with(dev: &'static Device, design: Design, opts: &Options, second: Placer) -> Result<FitResult, FitError> {
    check_support(&design)?;
    let mut design = design;
    design.find_xor_splits(opts.xor_synthesis || opts.xor_split, opts.xor_split);
    // fail fast (spec F9.11): inside the fitter only logic doubling makes cells share a
    // macrocell, and it needs an eligible register and a combinatorial output to host it, so
    // cells - min(eligible registers, hosts) macrocells are needed at least
    {
        let nmc = dev.family.macrocells();
        let regs = design.cells.iter().filter(|c| doubling_register_ok(c)).count();
        let hosts = design.cells.iter().filter(|c| c.is_output && c.storage == Storage::Comb).count();
        let need = design.cells.len().saturating_sub(regs.min(hosts));
        if need > nmc {
            return err_r(
                FitErrorKind::Capacity,
                Reason::TooManyCells,
                format!(
                    "no free macrocell: {} cells need at least {need} macrocells (at most {} pairs can share one), the device has {nmc}",
                    design.cells.len(),
                    regs.min(hosts)
                ),
            );
        }
    }
    let mut last = None;
    let mut avoid: BTreeSet<(String, u16)> = BTreeSet::new();
    let mut repairs = 0;
    // cells moved out of a block that had no host for their foldbacks, at most this often
    const FOLD_REPAIRS: usize = 48;
    let mut fold_repairs = 0;
    // repair progress (ATF_FIT_REPAIR_LOG=FILE records it per fit): the fewest distinct inputs a
    // failing block needed so far, and the longest run of repairs without improving on it
    let (mut best_need, mut stale, mut max_stale) = (usize::MAX, 0usize, 0usize);
    let t_fit = std::time::Instant::now();
    // and the distinct inputs of the first failing block (the overflow the repairs start from)
    let mut first_need: Option<usize> = None;
    let log_repairs = |ok: bool, repairs: usize, max_stale: usize, first: Option<usize>, best: usize| {
        if let Some(path) = std::env::var_os("ATF_FIT_REPAIR_LOG") {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ = writeln!(
                    f,
                    "{} repairs={repairs} max_stale={max_stale} first_need={} best_need={} s={:.2}",
                    if ok { "ok" } else { "fail" },
                    first.map_or("-".into(), |n| n.to_string()),
                    if best == usize::MAX { "-".into() } else { best.to_string() },
                    t_fit.elapsed().as_secs_f64()
                );
            }
        }
    };
    for _split_round in 0..200 {
        // the product-term demand per cell (crate::capacity::pt_demand): fixed while the netlist
        // is, so computed once per round instead of in every attempt's placement
        let demand: Vec<usize> = design
            .cells
            .iter()
            .map(|c| {
                let xor = design.xor.get(&c.name);
                let (flat, given) = (design.flat_sums.contains(&c.name), design.given_complement(c));
                if flat || given.is_some() || c.active_low {
                    crate::capacity::pt_demand_mapped(c, xor, flat, given)
                } else {
                    pt_demand(c, xor)
                }
            })
            .collect();
        let mut cascade_victim = None;
        let mut retry = false;
        // the register/output pairs an attempt with `extra` makes share a macrocell (logic
        // doubling, `PlaceState::pair_for_doubling`): only when macrocells run short, and no
        // more than there are eligible pairs
        let pairs = {
            let nmc = dev.family.macrocells();
            let helpers: usize = demand.iter().map(|&d| helpers_for(d)).sum();
            let regs = design.cells.iter().filter(|c| doubling_register_ok(c)).count();
            let hosts = design.cells.iter().filter(|c| c.is_output && c.storage == Storage::Comb).count();
            let most = regs.min(hosts);
            let cells = design.cells.len();
            let (doubling, density) = (opts.logic_doubling, opts.density);
            move |extra: usize| {
                let short = (cells + helpers + extra).saturating_sub(nmc);
                if doubling && (short > 0 || density) {
                    most
                } else {
                    short.min(most)
                }
            }
        };
        // after a failure for lack of macrocells: only attempts that pair more cells are worth
        // making (a tighter fan-in limit cannot create macrocells, and neither can an `extra`
        // that pairs nothing more: on a device that is not full, every further attempt was the
        // same placement failing the same way, 0.70 s instead of 0.39 s per such failed fit of
        // the largest designs)
        let mut more_pairs_than: Option<usize> = None;
        for (limit, extra) in [(40usize, 0usize), (36, 0), (32, 0), (40, 4), (36, 8), (32, 12), (28, 16), (24, 24), (20, 32)] {
            if more_pairs_than.is_some_and(|p| pairs(extra) <= p) {
                continue;
            }
            if let (Some(t), Some(_)) = (opts.deadline, &last) {
                if std::time::Instant::now() >= t {
                    return Err(last.unwrap());
                }
            }
            let ta = std::time::Instant::now();
            // first the vendor-like greedy placement (keeps byte identity where it works); if
            // that runs out of macrocells or UIM inputs, the same budget with the partitioner
            // then the partitioner (with the UIM position search), only if the greedy placement
            // failed: keeps the vendor's placements byte-identical
            let mut attempt = fit_attempt(dev, design.clone(), &demand, opts, limit, extra, &avoid, Placer::Greedy);
            if matches!(&attempt, Err(e) if (e.kind() == FitErrorKind::Routing || e.is_capacity()) && !matches!(e.reason, Reason::ChainTooLong(_)))
            {
                match fit_attempt(dev, design.clone(), &demand, opts, limit, extra, &avoid, second) {
                    Ok(r) => attempt = Ok(r),
                    // exploration: the exact block assignment, once per round (ATF_EXACT=1)
                    Err(_) if cfg!(feature = "exact") && std::env::var_os("ATF_EXACT").is_some() && limit == 40 && extra == 0 => {
                        let te = std::time::Instant::now();
                        let r = fit_attempt(dev, design.clone(), &demand, opts, limit, extra, &avoid, Placer::Exact);
                        if let Some(path) = std::env::var_os("ATF_EXACT_LOG") {
                            use std::io::Write;
                            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                                let _ = writeln!(
                                    f,
                                    "{} s={:.2} {}",
                                    if r.is_ok() { "ok" } else { "fail" },
                                    te.elapsed().as_secs_f64(),
                                    r.as_ref().err().map_or(String::new(), |e| e.msg.chars().take(70).collect())
                                );
                            }
                        }
                        if let Ok(r) = r {
                            attempt = Ok(r);
                        }
                    }
                    Err(e2) => {
                        if std::env::var_os("ATF_FIT_DEBUG").is_some() {
                            eprintln!(
                                "fit attempt (limit {limit}, extra {extra}), second placer: {}",
                                e2.msg.chars().take(100).collect::<String>()
                            );
                        }
                        // the second placer got further than the first (it placed every cell
                        // and failed in routing, where the first found no macrocell): its
                        // failure is the one the UIM repair below can work on
                        if matches!(e2.reason, Reason::Uim { .. }) && matches!(&attempt, Err(e) if !matches!(e.reason, Reason::Uim { .. }))
                        {
                            attempt = Err(e2);
                        }
                    }
                }
            }
            if std::env::var_os("ATF_FIT_DEBUG").is_some() {
                eprintln!(
                    "fit attempt (limit {limit}, extra {extra}): {:.2} s: {}",
                    ta.elapsed().as_secs_f64(),
                    attempt.as_ref().err().map_or("ok".into(), |e| e.msg.chars().take(80).collect::<String>())
                );
            }
            match attempt {
                Ok(r) => {
                    log_repairs(true, repairs, max_stale, first_need, best_need);
                    // the fewest macrocells: the fit again with one-product cells moved into
                    // cascade helpers (lender compaction, spec F4.3), kept if smaller; then
                    // foldbacks the fit had to host on macrocells of their own are worth a few
                    // more attempts (spec F4.6a)
                    let r = if opts.density {
                        let again = |o: &Options, av: &BTreeSet<(String, u16)>| {
                            let a = fit_attempt(dev, design.clone(), &demand, o, limit, extra, av, Placer::Greedy);
                            match a {
                                Err(e) if e.kind() == FitErrorKind::Routing || e.is_capacity() => {
                                    fit_attempt(dev, design.clone(), &demand, o, limit, extra, av, second)
                                }
                                a => a,
                            }
                        };
                        let lending = Options { lend: true, ..opts.clone() };
                        let has_chain = demand.iter().any(|&d| helpers_for(d) > 0);
                        let (r, o) = match (!opts.lend && has_chain).then(|| again(&lending, &avoid)) {
                            Some(Ok(r2)) if crate::search::macrocells_used(&r2) < crate::search::macrocells_used(&r) => (r2, &lending),
                            _ => (r, opts),
                        };
                        repair_fold_hosting(r, &avoid, |av| again(o, av), opts.deadline)
                    } else {
                        r
                    };
                    return Ok(r);
                }
                Err(e) if matches!(e.reason, Reason::Uim { .. }) && repairs < 96 => {
                    let Reason::Uim { need, .. } = e.reason else { unreachable!("matched above") };
                    first_need.get_or_insert(need);
                    if need < best_need {
                        best_need = need;
                        stale = 0;
                    } else {
                        stale += 1;
                        max_stale = max_stale.max(stale);
                    }
                    // a block far over its 40 inputs is not rescued one node at a time
                    // (measured over the 404 edge-sweep fits, 2026-11-27: of 21 fits whose first
                    // failing block needed 60 or more, none fitted after repairs; above 44, the
                    // one rescue took a single repair; at most 38 repairs without progress
                    // preceded a rescue at 43 or fewer)
                    if best_need >= REPAIR_HOPELESS {
                        // nor by another fan-in limit or more logic doubling: none of those 21
                        // fits fitted with any of them either
                        log_repairs(false, repairs, max_stale, first_need, best_need);
                        return Err(e);
                    }
                    if best_need > REPAIR_TIGHT && stale >= REPAIR_TIGHT_STALE {
                        last = Some(e);
                        continue;
                    }
                    // move one floating node out of the congested block and try again
                    let Reason::Uim { block, movable, .. } = &e.reason else { unreachable!("matched above") };
                    let b = *block as u16;
                    // never push a cell out of every block but one (it would have nowhere left
                    // when that block fills up)
                    let nblk = (dev.family.macrocells() / 16) as usize;
                    let avoided = |n: &str| avoid.iter().filter(|(m, _)| m == n).count();
                    if let Some(n) =
                        movable.iter().find(|n| !n.is_empty() && !avoid.contains(&(n.to_string(), b)) && avoided(n) + 3 <= nblk).cloned()
                    {
                        avoid.insert((n, b));
                        repairs += 1;
                        last = Some(e);
                        retry = true;
                        break;
                    }
                    last = Some(e);
                }
                // a block without a macrocell for a foldback its cell reads: that cell out of
                // the block, and again (spec F4.6a; as the UIM repair does for a block's
                // inputs). Hosting is decided after placement, whose own bound on a block's
                // hosts (`BlockFolds`) counts by the cells' demand estimates.
                Err(e) if matches!(e.reason, Reason::NoFoldbackHost(..)) && fold_repairs < FOLD_REPAIRS => {
                    let Reason::NoFoldbackHost(n, b) = &e.reason else { unreachable!("matched above") };
                    let (n, b) = (n.clone(), *b as u16);
                    let nblk = dev.family.macrocells() / 16;
                    let avoided = avoid.iter().filter(|(m, _)| *m == n).count();
                    if !avoid.contains(&(n.clone(), b)) && avoided + 2 <= nblk {
                        avoid.insert((n, b));
                        fold_repairs += 1;
                        last = Some(e);
                        retry = true;
                        break;
                    }
                    more_pairs_than = Some(pairs(extra));
                    last = Some(e);
                }
                Err(e) if e.kind() == FitErrorKind::Cascade => {
                    cascade_victim = e.reason.cell().map(String::from);
                    last = Some(e);
                    break;
                }
                // the rescue: a cell over the longest chain gives the rest of its sum to a node
                // (the next round splits that node again if it is still too long)
                Err(e) if opts.rescue && matches!(e.reason, Reason::ChainTooLong(_)) => {
                    let n = e.reason.cell().unwrap_or_default().to_string();
                    last = Some(e);
                    if design.split_sum_keeping(&n, crate::capacity::MAX_CHAIN_PTS - 1).is_some() {
                        retry = true;
                    }
                    break;
                }
                // a sum too long for any chain: no placement shortens it (the rescue above does)
                Err(e) if matches!(e.reason, Reason::ChainTooLong(_)) => {
                    log_repairs(false, repairs, max_stale, first_need, best_need);
                    return Err(e);
                }
                Err(e) if e.is_capacity() => {
                    // a tighter fan-in limit cannot create macrocells: skip to more doubling
                    more_pairs_than = Some(pairs(extra));
                    last = Some(e);
                }
                Err(e) if e.kind() == FitErrorKind::Routing => last = Some(e),
                Err(e) => return Err(e),
            }
        }
        if retry {
            continue;
        }
        // a cell whose cascade neighbour is taken: move part of its sum into a buried helper node
        match cascade_victim.and_then(|n| design.split_sum(&n)) {
            Some(()) => continue,
            None => break,
        }
    }
    log_repairs(false, repairs, max_stale, first_need, best_need);
    Err(last.unwrap())
}

/// Placement strategy of one fit attempt (spec F4.6a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Placer {
    /// The vendor-like greedy placement (keeps byte identity).
    Greedy,
    /// Block assignment by the partitioner, then greedy within the blocks, then the UIM-aware
    /// position search (kept only if it makes every block routable).
    Partition,
    /// As `Partition`, the buried cells placed widest cascade first (first-fit decreasing),
    /// tried when `Partition` runs out of macrocells.
    WideFirst,
    /// As `Partition`, with the block assignment from the exact solver (feature `exact`).
    #[cfg_attr(not(feature = "exact"), allow(dead_code))]
    Exact,
}

fn fit_attempt(
    dev: &'static Device,
    mut design: Design,
    demand: &[usize],
    opts: &Options,
    fanin_limit: usize,
    extra_pairs: usize,
    avoid: &BTreeSet<(String, u16)>,
    placer: Placer,
) -> Result<FitResult, FitError> {
    uim_memo_clear();
    // the passes of one attempt (spec F4): placement, global networks, product-term plans,
    // foldback expanders, UIM routing, fuse assembly
    let mut placed = place_cells(dev, &mut design, demand, opts, fanin_limit, extra_pairs, avoid, placer)?;
    let mut nets = global_nets(dev, &design, opts, &placed);
    let (mut plans, fold_products) = plan_pts(dev, &design, opts, &mut placed, &mut nets)?;
    let folds = host_foldbacks(&design, opts, &mut placed, &mut plans, &fold_products)?;
    let routing = route_uim(dev, &design, opts, &placed, &plans, &folds)?;
    assemble(dev, design, opts, placed, &nets, &plans, &folds, routing)
}

/// Foldback products by name (`Signal::Fold`): the netlist's own and those product-term
/// planning creates; foldback hosting places them.
type FoldTable = BTreeMap<String, Vec<(Signal, bool)>>;

/// What placement decided: every cell's and input's place, and the macrocell uses.
struct Placed {
    uses: Vec<McUse>,
    /// Cascade helper macrocells that also hold a lender cell (`PtPlan::lender`).
    lenders: BTreeSet<u16>,
    place_of: BTreeMap<String, Place>,
    host_of: BTreeMap<usize, usize>,
    fast_in: BTreeSet<String>,
}

/// The global networks: GCLK sources and polarities, and (filled while planning) the GCLR
/// polarity and the GOE assignments.
struct Nets {
    gclk_net: [Option<(u8, bool)>; 3],
    gclr_inv: Option<bool>,
    goe: BTreeMap<u8, (Source, bool)>,
}

/// Foldback expanders: the macrocell of every (foldback, block), and the product each hosts.
struct Folds {
    fold_mc: BTreeMap<(String, usize), u16>,
    fold_at: BTreeMap<u16, Vec<(Signal, bool)>>,
}

/// UIM routing: per block the muxes used, and the column / selection of every source.
struct Routing {
    routing: BTreeMap<usize, Vec<(usize, String, String)>>,
    col_of: BTreeMap<(usize, Source), usize>,
    sel_of: BTreeMap<(usize, usize), Source>,
}

/// Where a signal enters the UIM: its pad, a dedicated input, or a macrocell feedback.
fn signal_source(design: &Design, place_of: &BTreeMap<String, Place>, s: &Signal) -> Result<Source, FitError> {
    match s {
        Signal::Pad(n) => match place_of.get(n) {
            Some(Place::Pin { mc, .. }) => Ok(Source::Pad(*mc)),
            Some(Place::Dedicated { func, .. }) => Ok(match func {
                Dedicated::Gclk1 => Source::Gclk1,
                Dedicated::Gclr => Source::Gclr,
                Dedicated::Oe1 => Source::Oe1,
                Dedicated::Gclk2Oe2 => Source::Oe2,
            }),
            _ => err(FitErrorKind::Other, format!("signal {n} has no pad")),
        },
        Signal::Fold(k) => err(FitErrorKind::Other, format!("foldback {k} is not a UIM source")),
        Signal::Fb(n, _) => match place_of.get(n) {
            // an always-enabled output's feedback equals its pin: the vendor routes the pad
            Some(Place::Pin { mc, .. }) if design.cell(n).map_or(false, |c| c.oe.is_none()) => Ok(Source::Pad(*mc)),
            Some(Place::Pin { mc, .. }) | Some(Place::Node { mc }) => Ok(Source::Fb(*mc)),
            _ => err(FitErrorKind::Other, format!("signal {n} has no feedback")),
        },
    }
}

/// The GCLK network (1..=3) a dedicated clock pin drives directly, if it is one.
fn gclk_net_of_pin(dev: &Device, pin: u16) -> Option<u8> {
    if pin == dev.gclk1 {
        Some(1)
    } else if pin == dev.gclk2_oe2 {
        Some(2)
    } else if pin == dev.gclk3 {
        Some(3)
    } else {
        None
    }
}

/// The pin a placed input or output sits on.
fn placed_pin(place_of: &BTreeMap<String, Place>, n: &str) -> Option<u16> {
    match place_of.get(n)? {
        Place::Pin { pin, .. } | Place::Dedicated { pin, .. } => Some(*pin),
        Place::Node { .. } => None,
    }
}

/// Can the cascade helpers of a cell with `demand` PTs placed at `mc` go below it? `share`: MCs
/// whose only occupant is a PT-free input register (D from the pad): their whole PT array and
/// sum are free, so they can lend their sum (spec F4.6a, packing P2+).
/// The product terms of `plan` (the cell in macrocell `target`) that helper macrocell `m` holds,
/// with their PT slot in `m` (crate::capacity::helper_slot).
fn helper_pts_at(plan: &PtPlan, target: u16, m: u16) -> impl Iterator<Item = (usize, &Vec<(Signal, bool)>)> {
    let h = (target - m) as usize;
    plan.helper_pts.iter().filter(move |(&k, _)| helper_slot(k).0 == h).map(|(&k, p)| (helper_slot(k).1, p))
}

fn b_of(mc: usize) -> usize {
    (mc - 1) / 16
}

fn mc_of(place_of: &BTreeMap<String, Place>, n: &str) -> u16 {
    match place_of[n] {
        Place::Pin { mc, .. } | Place::Node { mc } => mc,
        Place::Dedicated { .. } => 0,
    }
}
