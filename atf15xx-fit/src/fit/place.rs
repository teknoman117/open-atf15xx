//! Placement (spec F4.5, F4.6): pins, pinned cells, node constraints, cascade helpers, logic
//! doubling, input registers and the floating cells, with the fan-in and PT-demand estimates.

use super::*;

/// Placement (spec F4.4–F4.6): inputs and dedicated pins, pinned cells, outputs, logic doubling
/// hosts, fast input registers, buried nodes, and (partitioning placer) their positions. The
/// phases run in the vendor's order; each is a method of [`PlaceState`].
pub(super) fn place_cells(
    dev: &'static Device,
    design: &mut Design,
    demand: &[usize],
    opts: &Options,
    fanin_limit: usize,
    extra_pairs: usize,
    avoid: &BTreeSet<(String, u16)>,
    placer: Placer,
) -> Result<Placed, FitError> {
    let mut st = PlaceState::new(dev, design, opts, fanin_limit, avoid);
    // (the greedy placement keeps the vendor's fits byte for byte; what follows it when it
    // fails need not)
    st.helpers_under_inputs = placer != Placer::Greedy && std::env::var_os("ATF_FIT_NO_HELPERS_UNDER_INPUTS").is_none();
    let (want_clk, want_clr, want_oe) = st.global_net_candidates(design);
    st.place_pinned_inputs(design)?;
    st.place_pinned_outputs(design)?;
    st.apply_node_constraints(design);
    st.estimate_demand(design, demand)?;
    for n in &want_clk {
        st.grab_dedicated(n, &[Dedicated::Gclk1, Dedicated::Gclk2Oe2]);
    }
    for n in &want_clr {
        st.grab_dedicated(n, &[Dedicated::Gclr]);
    }
    for n in &want_oe {
        st.grab_dedicated(n, &[Dedicated::Oe1, Dedicated::Gclk2Oe2]);
    }
    st.mark_pseudo_inputs();
    st.place_floating_outputs(design)?;
    st.mark_pin_feedback(design);
    st.pair_for_doubling(design, extra_pairs);
    if opts.share_helpers {
        st.plan_shared_helpers(design);
    }
    // block assignment for the floating buried cells (spec F9.4), only when the greedy placement
    // alone has failed
    if placer == Placer::Partition || placer == Placer::WideFirst {
        st.assigned = partition_blocks(design, &st.place_of, &st.reserved_mcs, &st.demand, (st.nmc / 16) as u16, avoid, fanin_limit);
    }
    #[cfg(feature = "exact")]
    if placer == Placer::Exact {
        let time = std::env::var("ATF_EXACT_TIME").ok().and_then(|v| v.parse().ok()).unwrap_or(5.0);
        let e = super::exact::exact_blocks(design, &st.place_of, &st.reserved_mcs, &st.demand, (st.nmc / 16) as u16, avoid, time);
        if let Some(path) = std::env::var_os("ATF_EXACT_LOG") {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ =
                    writeln!(f, "solve fan_max={} optimal={}", e.as_ref().map_or(0, |e| e.fan_max), e.as_ref().is_some_and(|e| e.optimal));
            }
        }
        st.assigned = e.map(|e| e.assigned).unwrap_or_default();
    }
    // input registers: a D flip-flop or latch whose D is an input pin goes into that pin's
    // macrocell with D from the pad, before the buried-cell phases hand that macrocell out
    st.pack_input_registers(design);
    st.place_buried_on_unusable_pins(design);
    st.place_floating_inputs(design)?;
    // input registers whose pin was placed only now
    st.pack_input_registers(design);
    if std::env::var_os("ATF_FIT_DEBUG").is_some() && opts.share_helpers {
        let regs = design
            .cells
            .iter()
            .filter(|c| pt_free_input_register(c) && matches!(c.data.single_literal(), Some((Signal::Pad(_), true))))
            .count();
        eprintln!("share helpers: {} of {regs} input registers packed, {} shared macrocells", st.fast_in.len(), st.share.len());
    }
    st.place_buried_cells(design, placer == Placer::WideFirst)?;
    if placer != Placer::Greedy {
        st.optimize_positions(design);
    }
    if opts.lend {
        st.compact_lenders(design);
    }
    st.finish(design)
}

/// The state the placement phases share: what is placed where, and what is reserved.
struct PlaceState<'a> {
    dev: &'static Device,
    opts: &'a Options,
    fanin_limit: usize,
    avoid: &'a BTreeSet<(String, u16)>,
    nmc: usize,
    keep: bool,
    uses: Vec<McUse>,
    place_of: BTreeMap<String, Place>,
    jtag_pins: Vec<u16>,
    /// JTAG and power-down pins: never user pins.
    reserved_pins: BTreeSet<u16>,
    free_dedicated: Vec<(u16, Dedicated)>,
    taken_pins: BTreeSet<u16>,
    /// Product-term demand per cell (estimate, crate::capacity::pt_demand).
    demand: Vec<usize>,
    /// Macrocells held for cascade helpers.
    reserved_mcs: BTreeSet<u16>,
    /// Macrocells holding a PT-free input register (filled by pack_input_registers).
    share: BTreeSet<u16>,
    /// Cascade helper macrocells that also hold a lender cell (`lender_slot`).
    lenders: BTreeSet<u16>,
    /// Logic doubling: register cell -> host output cell.
    host_of: BTreeMap<usize, usize>,
    /// Block assignment of the floating buried cells (partitioning placer only).
    assigned: BTreeMap<String, u16>,
    fast_in: BTreeSet<String>,
    /// `plan_shared_helpers`: the pins below the planned wide cells, for the inputs of PT-free
    /// input registers, and those inputs.
    helper_pins: BTreeSet<u16>,
    helper_inputs: BTreeSet<String>,
    /// A buried cell's cascade helpers may take macrocells that hold nothing but an input pin
    /// (spec F4.5 rule 6: an input's pad and a helper's PTs share a macrocell).
    helpers_under_inputs: bool,
}

impl<'a> PlaceState<'a> {
    fn new(dev: &'static Device, design: &Design, opts: &'a Options, fanin_limit: usize, avoid: &'a BTreeSet<(String, u16)>) -> Self {
        let nmc = dev.family.macrocells();
        let jtag_pins: Vec<u16> = if opts.jtag { vec![dev.jtag.tdi, dev.jtag.tms, dev.jtag.tck, dev.jtag.tdo] } else { vec![] };
        let mut reserved_pins: BTreeSet<u16> = jtag_pins.iter().copied().collect();
        if opts.pd1 {
            reserved_pins.insert(dev.pd1);
        }
        if opts.pd2 {
            reserved_pins.insert(dev.pd2);
        }
        PlaceState {
            dev,
            opts,
            fanin_limit,
            avoid,
            nmc,
            keep: opts.preassign != Preassign::Ignore,
            uses: vec![McUse::default(); nmc + 1],
            place_of: BTreeMap::new(),
            jtag_pins,
            reserved_pins,
            free_dedicated: vec![
                (dev.gclk1, Dedicated::Gclk1),
                (dev.oe1, Dedicated::Oe1),
                (dev.gclr, Dedicated::Gclr),
                (dev.gclk2_oe2, Dedicated::Gclk2Oe2),
            ],
            taken_pins: BTreeSet::new(),
            demand: vec![0; design.cells.len()],
            reserved_mcs: BTreeSet::new(),
            share: BTreeSet::new(),
            lenders: BTreeSet::new(),
            host_of: BTreeMap::new(),
            assigned: BTreeMap::new(),
            fast_in: BTreeSet::new(),
            helper_pins: BTreeSet::new(),
            helper_inputs: BTreeSet::new(),
            helpers_under_inputs: false,
        }
    }

    /// Input signals that want a dedicated pin: single-literal clocks, resets and output enables.
    fn global_net_candidates(&self, design: &Design) -> (Vec<String>, Vec<String>, Vec<String>) {
        let mut want_clk: Vec<String> = vec![];
        let mut want_clr: Vec<String> = vec![];
        let mut want_oe: Vec<String> = vec![];
        for c in &design.cells {
            if let Some((Signal::Pad(n), _)) = c.clk.as_ref().and_then(|s| s.single_literal()) {
                if design.inputs.contains_key(n) && !want_clk.contains(n) {
                    want_clk.push(n.clone());
                }
            }
            if let Some(ar) = &c.ar {
                for p in &ar.0 {
                    if let [(Signal::Pad(n), _)] = p.as_slice() {
                        if design.inputs.contains_key(n) && !want_clr.contains(n) {
                            want_clr.push(n.clone());
                        }
                    }
                }
            }
            if let Some((Signal::Pad(n), _)) = c.oe.as_ref().and_then(|s| s.single_literal()) {
                if design.inputs.contains_key(n) && !want_oe.contains(n) {
                    want_oe.push(n.clone());
                }
            }
        }
        (want_clk, want_clr, want_oe)
    }

    fn place_pinned_inputs(&mut self, design: &Design) -> Result<(), FitError> {
        let dev = self.dev;
        for name in &design.input_order {
            let Some(pin) = design.inputs[name].filter(|_| self.keep) else { continue };
            let pl = if let Some(func) = dev.dedicated(pin) {
                self.free_dedicated.retain(|x| x.0 != pin);
                Place::Dedicated { pin, func }
            } else if let Some(mc) = dev.pin_mc(pin).or_else(|| dev.input_only_mc(pin)) {
                if self.reserved_pins.contains(&pin) {
                    return err(FitErrorKind::Other, format!("{name}: pin {pin} is reserved (JTAG/power-down)"));
                }
                self.uses[mc as usize].pad_used = true;
                Place::Pin { pin, mc }
            } else {
                return err(FitErrorKind::Other, format!("{name}: pin {pin} is not a user pin of {}", dev.name));
            };
            self.taken_pins.insert(pin);
            self.place_of.insert(name.clone(), pl);
        }
        Ok(())
    }

    fn place_pinned_outputs(&mut self, design: &Design) -> Result<(), FitError> {
        for c in &design.cells {
            if c.is_output {
                if let Some(pin) = c.pin.filter(|_| self.keep) {
                    let Some(mc) = self.dev.pin_mc(pin) else {
                        return err(FitErrorKind::Other, format!("{}: pin {pin} cannot be an output on {}", c.name, self.dev.name));
                    };
                    if self.reserved_pins.contains(&pin) {
                        return err(FitErrorKind::Other, format!("{}: pin {pin} is reserved (JTAG/power-down)", c.name));
                    }
                    self.taken_pins.insert(pin);
                    self.place_of.insert(c.name.clone(), Place::Pin { pin, mc });
                }
            }
        }
        Ok(())
    }

    /// Node constraints, unless the macrocell already drives a pinned output (the vendor then
    /// ignores the constraint).
    fn apply_node_constraints(&mut self, design: &Design) {
        for c in &design.cells {
            if let Some(n) = c.node.filter(|_| self.keep && !c.is_output) {
                if (601..=600 + self.nmc as u16).contains(&n) {
                    let mc = n - 600;
                    if !self.place_of.values().any(|p| matches!(p, Place::Pin { mc: m, .. } | Place::Node { mc: m } if *m == mc)) {
                        self.place_of.insert(c.name.clone(), Place::Node { mc });
                    }
                }
            }
        }
    }

    /// Product-term demand per cell (the estimate `fit_design` computed), and cascade helper
    /// reservations below the cells placed so far.
    fn estimate_demand(&mut self, design: &Design, demand: &[usize]) -> Result<(), FitError> {
        self.demand = demand.to_vec();
        // a cell borrows cascade helpers only within its block, at most a chain of MAX_CHAIN_MCS
        // (crate::capacity): placement uses the same estimate, so a larger demand can never be
        // placed (spec F4.3)
        if let Some((i, &n)) = self.demand.iter().enumerate().max_by_key(|(_, &n)| n).filter(|(_, &n)| n > MAX_CHAIN_PTS) {
            return err_r(
                FitErrorKind::Capacity,
                Reason::ChainTooLong(design.cells[i].name.clone()),
                format!(
                    "{}: needs {n} product terms, more than a cascade chain in one block holds ({MAX_CHAIN_PTS})",
                    design.cells[i].name
                ),
            );
        }
        for (i, c) in design.cells.iter().enumerate() {
            if let Some(&Place::Pin { mc, .. } | &Place::Node { mc }) = self.place_of.get(&c.name) {
                for k in 1..=helpers_for(self.demand[i]) as u16 {
                    if mc > k && (mc - k - 1) / 16 == (mc - 1) / 16 {
                        self.reserved_mcs.insert(mc - k);
                    }
                }
            }
        }
        Ok(())
    }

    /// A floating input wanting a global net takes a free dedicated pin of one of `kinds`.
    fn grab_dedicated(&mut self, name: &str, kinds: &[Dedicated]) {
        if self.place_of.contains_key(name) {
            return;
        }
        if let Some(i) = self.free_dedicated.iter().position(|(_, d)| kinds.contains(d)) {
            let (pin, func) = self.free_dedicated.remove(i);
            self.taken_pins.insert(pin);
            self.place_of.insert(name.to_string(), Place::Dedicated { pin, func });
        }
    }

    /// JTAG / power-down pins occupy their macrocells' pads (the vendor lists them as placed
    /// inputs).
    fn mark_pseudo_inputs(&mut self) {
        let dev = self.dev;
        let mut pseudo_inputs: Vec<u16> = self.jtag_pins.clone();
        if self.opts.pd1 {
            pseudo_inputs.push(dev.pd1);
        }
        if self.opts.pd2 {
            pseudo_inputs.push(dev.pd2);
        }
        for &p in &pseudo_inputs {
            if let Some(mc) = dev.pin_mc(p) {
                self.uses[mc as usize].pad_used = true;
            }
        }
    }

    fn mc_taken(&self, mc: u16) -> bool {
        self.uses[mc as usize].pad_used
            || self.place_of.values().any(|p| matches!(p, Place::Pin { mc: m, .. } | Place::Node { mc: m } if *m == mc))
    }

    /// Floating outputs: lowest block first, highest macrocell of the block first (vendor order).
    fn place_floating_outputs(&mut self, design: &Design) -> Result<(), FitError> {
        let mut order: Vec<&Cell> = design.cells.iter().filter(|c| c.is_output).collect();
        if self.opts.spread_outputs {
            // the longest cascade chains first (their helpers' macrocells can then hold the
            // one-product outputs as lender cells), then the widest: they decide the blocks' fan-in
            let demand = &self.demand;
            order.sort_by_key(|c| {
                let d = demand[design.cell_index(&c.name).unwrap()];
                (std::cmp::Reverse(helpers_for(d)), std::cmp::Reverse(c.inputs().len()))
            });
        }
        for c in order {
            if c.is_output && !self.place_of.contains_key(&c.name) {
                let d = self.demand[design.cell_index(&c.name).unwrap()];
                let occ = occupied_mcs(&self.place_of);
                let free = |m: u16, p: u16| {
                    !self.reserved_pins.contains(&p)
                        && !self.taken_pins.contains(&p)
                        && !self.mc_taken(m)
                        && !self.reserved_mcs.contains(&m)
                        && helpers_free(m, d, &occ, &self.reserved_mcs, &self.share)
                };
                // a block takes the output only while its foldbacks still find hosts (rule 9a)
                let folds = BlockFolds::new(design, &self.demand, c);
                // block order: the vendor's lowest block first, or (spread_outputs) the block
                // whose distinct UIM inputs stay fewest with this output added
                let blocks: Vec<u16> = if self.opts.spread_outputs {
                    let mut b: Vec<(usize, u16)> =
                        (0..self.dev.family.blocks() as u16).map(|b| (fanin_count(design, &self.place_of, b, c), b)).collect();
                    b.sort();
                    b.into_iter().map(|(_, b)| b).collect()
                } else {
                    (0..self.dev.family.blocks() as u16).collect()
                };
                // the UIM repair's blocks this output may not take (unless it would have none)
                let (kept, avoided): (Vec<u16>, Vec<u16>) = blocks.into_iter().partition(|&b| !self.avoid.contains(&(c.name.clone(), b)));
                let blocks: Vec<u16> = kept.into_iter().chain(avoided).collect();
                let slot = blocks.iter().find_map(|&b| {
                    self.dev
                        .io_pins()
                        .filter(|&(_, m)| (m - 1) / 16 == b)
                        .map(|(p, m)| (std::cmp::Reverse(m), p))
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .map(|(std::cmp::Reverse(m), p)| (m, p))
                        .find(|&(m, p)| free(m, p) && folds.ok(&self.place_of, b))
                });
                // (no block has the room: as before, and the hosting decides)
                let slot = slot.or_else(|| {
                    blocks.iter().find_map(|&b| {
                        self.dev
                            .io_pins()
                            .filter(|&(_, m)| (m - 1) / 16 == b)
                            .map(|(p, m)| (std::cmp::Reverse(m), p))
                            .collect::<BTreeSet<_>>()
                            .into_iter()
                            .map(|(std::cmp::Reverse(m), p)| (m, p))
                            .find(|&(m, p)| free(m, p))
                    })
                });
                // no free pin left: a one-product output can still take the pin of a cascade
                // helper's macrocell (a lender cell, spec F4.3)
                let slot = slot.map(|s| (s, false)).or_else(|| {
                    let cell_mcs = self.cell_mcs(design);
                    self.lender_slot(design, c, &cell_mcs).and_then(|m| self.dev.mc_pin(m).map(|p| ((m, p), true)))
                });
                let Some(((mc, pin), lend)) = slot else {
                    return err_r(
                        FitErrorKind::Capacity,
                        Reason::NoOutputPin(c.name.clone()),
                        format!("no free output pin for {}", c.name),
                    );
                };
                self.taken_pins.insert(pin);
                if lend {
                    self.lenders.insert(mc);
                } else {
                    reserve_helpers(mc, d, &mut self.reserved_mcs);
                }
                self.place_of.insert(c.name.clone(), Place::Pin { pin, mc });
            }
        }
        Ok(())
    }

    /// `.PIN` feedback marks output pads used.
    fn mark_pin_feedback(&mut self, design: &Design) {
        for c in &design.cells {
            for s in c.inputs() {
                if let Signal::Pad(n) = &s {
                    if let Some(Place::Pin { mc, .. }) = design.cell(n).and(self.place_of.get(n)) {
                        self.uses[*mc as usize].pad_used = true;
                    }
                }
            }
        }
    }

    /// Logic doubling: pair buried registers with combinatorial outputs when macrocells run short.
    fn pair_for_doubling(&mut self, design: &mut Design, extra_pairs: usize) {
        let dev = self.dev;
        let nmc = self.nmc;
        let helpers: usize = self.demand.iter().map(|&d| helpers_for(d)).sum();
        let mut need = (design.cells.len() + helpers + extra_pairs).saturating_sub(nmc);
        if self.opts.logic_doubling && (need > 0 || self.opts.density) {
            // dense design (or the density goal) with doubling allowed: pair every eligible register
            need = usize::MAX;
        }
        if need > 0 && (self.opts.logic_doubling || extra_pairs > 0) {
            let mut hosts_used: BTreeSet<usize> = BTreeSet::new();
            // registers with the most inputs first: they are the hardest to place elsewhere
            let mut order: Vec<usize> = (0..design.cells.len()).collect();
            order.sort_by_key(|&i| std::cmp::Reverse(design.cells[i].inputs().len()));
            for ri in order {
                let r = &design.cells[ri];
                if self.host_of.len() >= need {
                    break;
                }
                if !doubling_register_ok(r) || self.place_of.contains_key(&r.name) && r.node.is_some() {
                    continue;
                }
                // a hosted register is clocked by a global network: its clock must be a clock pin
                let global_clk = match r.clk.as_ref().and_then(|k| k.single_literal()) {
                    Some((Signal::Pad(n), _)) => match self.place_of.get(n) {
                        Some(Place::Dedicated { pin, .. }) | Some(Place::Pin { pin, .. }) => {
                            [dev.gclk1, dev.gclk2_oe2, dev.gclk3].contains(pin)
                        }
                        _ => false,
                    },
                    _ => false,
                };
                if !global_clk {
                    continue;
                }
                let extra = 1
                    + usize::from(r.ar.as_ref().map_or(false, |a| a.0.iter().any(|p| p.len() != 1)))
                    + usize::from(r.ce.is_some() || r.storage == Storage::Tff);
                let (place_of, demand) = (&self.place_of, &self.demand);
                let host = design.cells.iter().enumerate().find(|(yi, y)| {
                    !hosts_used.contains(yi)
                        && y.is_output
                        && y.storage == Storage::Comb
                        && demand[*yi] + extra <= PTS_PER_MC
                        && (y.oe.is_none() || !design.cells.iter().any(|o| o.inputs().contains(&Signal::Fb(y.name.clone(), false))))
                        && place_of.contains_key(&y.name)
                        && fanin_ok(design, place_of, (mc_of(place_of, &y.name) - 1) / 16, r, self.fanin_limit)
                        && !self.avoid.contains(&(r.name.clone(), (mc_of(place_of, &y.name) - 1) / 16))
                });
                if let Some((yi, _)) = host {
                    hosts_used.insert(yi);
                    self.host_of.insert(ri, yi);
                    let mc = mc_of(&self.place_of, &design.cells[yi].name);
                    self.place_of.insert(r.name.clone(), Place::Node { mc });
                }
            }
            // a hosted T flip-flop becomes D = !Q with CE = T (the vendor's conversion), so its D
            // fits the single PT2 of a doubled macrocell
            for &ri in self.host_of.keys() {
                let r = &mut design.cells[ri];
                if r.storage == Storage::Tff {
                    let q = Signal::Fb(r.name.clone(), true);
                    r.ce = Some(std::mem::replace(&mut r.data, Sop(vec![vec![(q, false)]])));
                    r.storage = Storage::Dff;
                }
            }
            // the converted cells' inputs changed: the UIM input lists are rebuilt from here
            uim_memo_clear();
        }
        if std::env::var_os("ATF_FIT_DEBUG").is_some() {
            for (i, c) in design.cells.iter().enumerate() {
                if self.demand[i] > PTS_PER_MC {
                    eprintln!("fit: {} needs {} PTs ({} products)", c.name, self.demand[i], c.data.0.len());
                }
            }
            eprintln!(
                "fit: {} cells, {} cascade helpers, {} MCs, need {} doubled, got {} (fan-in limit {}, extra {extra_pairs})",
                design.cells.len(),
                helpers,
                nmc,
                need,
                self.host_of.len(),
                self.fanin_limit
            );
        }
        for (&ri, &yi) in self.host_of.iter() {
            let mc = mc_of(&self.place_of, &design.cells[yi].name);
            self.place_of.insert(design.cells[ri].name.clone(), Place::Node { mc });
        }
    }

    /// Wide buried cells above the pins of PT-free input registers (`Options::share_helpers`):
    /// widest first, each takes the highest free macrocell (lowest block first) whose cascade
    /// helpers below it are free macrocells with free, usable pins, while inputs of such
    /// registers remain for those pins. The cell is placed there now, its helpers reserved (a
    /// reserved helper still takes a PT-free input register, `pack_input_registers`), and the
    /// pins noted for `place_floating_inputs`.
    fn plan_shared_helpers(&mut self, design: &Design) {
        let dev = self.dev;
        let inputs: BTreeSet<String> = design
            .cells
            .iter()
            .filter(|c| !c.is_output && matches!(c.storage, Storage::Dff | Storage::Latch) && !c.active_low && pt_free_input_register(c))
            .filter_map(|c| match c.data.single_literal() {
                Some((Signal::Pad(p), true)) if design.inputs.contains_key(p) && !self.place_of.contains_key(p) => Some(p.clone()),
                _ => None,
            })
            .collect();
        let mut left = inputs.len();
        // and the macrocells of such registers' inputs that already have their pin (a pin
        // constraint): a chain can sit on them as well, they are where they are (2026-12-02:
        // without this a design bound to the pins of its own best fit came out worse, 10 of
        // 140 runs, e.g. a 16-bit compare 42 macrocells at 66.7 MHz for 41 at 100)
        let placed: BTreeSet<u16> = design
            .cells
            .iter()
            .filter(|c| !c.is_output && matches!(c.storage, Storage::Dff | Storage::Latch) && !c.active_low && pt_free_input_register(c))
            .filter(|c| !self.place_of.contains_key(&c.name))
            .filter_map(|c| match c.data.single_literal() {
                Some((Signal::Pad(p), true)) if design.inputs.contains_key(p) => match self.place_of.get(p) {
                    Some(&Place::Pin { mc, .. }) => Some(mc),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        let mut wide: Vec<(usize, usize)> = design
            .cells
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.is_output && !self.place_of.contains_key(&c.name))
            .map(|(i, _)| (helpers_for(self.demand[i]), i))
            .filter(|&(k, _)| k > 0)
            .collect();
        wide.sort_by(|a, b| b.cmp(a));
        let pin_free = |s: &Self, m: u16| {
            dev.mc_pin(m).is_some_and(|p| !s.reserved_pins.contains(&p) && !s.taken_pins.contains(&p)) && !s.uses[m as usize].pad_used
        };
        for (k, i) in wide {
            if left == 0 && placed.is_empty() {
                break;
            }
            let occ = occupied_mcs(&self.place_of);
            let free_mc = |s: &Self, m: u16| !occ.contains(&m) && !s.reserved_mcs.contains(&m);
            // a helper position: a free macrocell, or a placed input's whose register will be
            // packed there (and no other cell is)
            let cell_mcs = self.cell_mcs(design);
            let on_placed = |s: &Self, m: u16| placed.contains(&m) && !s.reserved_mcs.contains(&m) && !cell_mcs.contains(&m);
            // the position whose chain has the most helpers on free pins' macrocells (the first
            // in the vendor's order on a tie): all of them where the package has a pin on every
            // macrocell; on others (the ATF1508AS-TQFP100: 10 pins per block, never more than
            // two in a row) a chain is shared in part, the rest are plain helpers (2026-12-02)
            let mut pick: Option<(usize, u16)> = None;
            for m in self.mcs_in_vendor_order() {
                let fits = free_mc(self, m)
                    && m as usize > k
                    && (1..=k as u16).all(|j| (m - j - 1) / 16 == (m - 1) / 16 && (free_mc(self, m - j) || on_placed(self, m - j)))
                    && !self.avoid.contains(&(design.cells[i].name.clone(), (m - 1) / 16));
                if !fits {
                    continue;
                }
                let shared = (1..=k as u16).filter(|&j| pin_free(self, m - j)).count().min(left)
                    + (1..=k as u16).filter(|&j| on_placed(self, m - j)).count();
                if shared > 0 && pick.map_or(true, |(s, _)| shared > s) {
                    pick = Some((shared, m));
                    if shared == k {
                        break;
                    }
                }
            }
            let Some((_, m)) = pick else { continue };
            let on_pins: Vec<u16> = (1..=k as u16).filter(|&j| pin_free(self, m - j)).take(left).collect();
            let shared = on_pins.len();
            for j in on_pins {
                self.helper_pins.insert(dev.mc_pin(m - j).unwrap());
            }
            reserve_helpers(m, self.demand[i], &mut self.reserved_mcs);
            self.place_of.insert(design.cells[i].name.clone(), Place::Node { mc: m });
            left -= shared;
        }
        if std::env::var_os("ATF_FIT_DEBUG").is_some() {
            eprintln!(
                "share helpers: {} PT-free input registers, {} helper pins planned, {} inputs left over",
                inputs.len(),
                self.helper_pins.len(),
                left
            );
        }
        if !self.helper_pins.is_empty() {
            self.helper_inputs = inputs;
        }
    }

    fn pack_input_registers(&mut self, design: &Design) {
        if self.opts.pack_input_registers {
            pack_input_registers(
                design,
                &mut self.place_of,
                &self.reserved_mcs,
                self.fanin_limit,
                self.avoid,
                &mut self.fast_in,
                &mut self.share,
                self.opts.share_helpers,
            );
        }
    }

    /// The partitioner's block for a cell (any block without one).
    fn in_assigned(&self, n: &str, m: u16) -> bool {
        self.assigned.get(n).map_or(true, |&b| b == (m - 1) / 16)
    }

    /// The macrocells holding a cell now.
    fn cell_mcs(&self, design: &Design) -> BTreeSet<u16> {
        design
            .cells
            .iter()
            .filter_map(|x| match self.place_of.get(&x.name) {
                Some(Place::Pin { mc, .. }) | Some(Place::Node { mc }) => Some(*mc),
                _ => None,
            })
            .collect()
    }

    /// Every macrocell, lowest block first, highest macrocell of the block first.
    fn mcs_in_vendor_order(&self) -> Vec<u16> {
        (1..=self.nmc as u16)
            .map(|m| ((m - 1) / 16, std::cmp::Reverse(m)))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|(_, std::cmp::Reverse(m))| m)
            .collect()
    }

    /// Is `c` a register that `pack_input_registers` could put into the macrocell of its input
    /// pin once that pin is placed (D or latch data = an input pin not yet placed)?
    fn awaits_input_pin(&self, design: &Design, c: &Cell) -> bool {
        matches!(c.storage, Storage::Dff | Storage::Latch)
            && !c.active_low
            && matches!(c.data.single_literal(), Some((Signal::Pad(p), true)) if design.inputs.contains_key(p) && !self.place_of.contains_key(p))
    }

    /// Floating buried cells, phase 1: lowest block first, highest macrocell whose pin is not
    /// usable (unbonded, or reserved for JTAG / power-down).
    fn place_buried_on_unusable_pins(&mut self, design: &Design) {
        let dev = self.dev;
        let order = self.mcs_in_vendor_order();
        for c in &design.cells {
            if c.is_output || self.place_of.contains_key(&c.name) {
                continue;
            }
            // with input-register packing: a register fed by an input pin still to be placed
            // waits for that pin (it is packed into the pin's macrocell after the inputs are
            // placed, or placed with the other buried cells). Placed here, on a macrocell
            // without a usable pin, it could never be packed: on packages with such macrocells
            // in every block (ATF1508AS-TQFP100: 6 of 16) no input register was, so none could
            // lend its product terms to a cascade (rule 7) (2026-12-02)
            if self.opts.pack_input_registers && self.awaits_input_pin(design, c) {
                continue;
            }
            let cell_mcs = self.cell_mcs(design);
            let d = self.demand[design.cell_index(&c.name).unwrap()];
            let occ = if self.helpers_under_inputs { cell_mcs.clone() } else { occupied_mcs(&self.place_of) };
            let fan = BlockFanin::new(design, c);
            let folds = BlockFolds::new(design, &self.demand, c);
            let avoided: Vec<bool> = (0..8u16).map(|b| self.avoid.contains(&(c.name.clone(), b))).collect();
            let pick = order.iter().copied().find(|&m| {
                dev.mc_pin(m).map_or(true, |p| self.reserved_pins.contains(&p))
                    && !cell_mcs.contains(&m)
                    && !self.reserved_mcs.contains(&m)
                    && helpers_free(m, d, &occ, &self.reserved_mcs, &self.share)
                    && fan.count(&self.place_of, (m - 1) / 16) <= self.fanin_limit
                    && folds.ok(&self.place_of, (m - 1) / 16)
                    && !avoided[((m - 1) / 16) as usize]
                    && self.in_assigned(&c.name, m)
            });
            if let Some(mc) = pick {
                reserve_helpers(mc, d, &mut self.reserved_mcs);
                self.place_of.insert(c.name.clone(), Place::Node { mc });
            }
        }
    }

    /// Floating inputs: visit cells block by block (outputs before nodes), place each unplaced
    /// input at the lowest free bonded macrocell, in order of first use (vendor order).
    fn place_floating_inputs(&mut self, design: &Design) -> Result<(), FitError> {
        let dev = self.dev;
        let mut visit: Vec<(u16, bool, usize)> = design
            .cells
            .iter()
            .enumerate()
            .map(|(i, c)| (self.place_of.get(&c.name).map_or(99, |_| (mc_of(&self.place_of, &c.name) - 1) / 16), !c.is_output, i))
            .collect();
        visit.sort();
        let column: BTreeMap<&str, usize> = design.input_order.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
        let mut order: Vec<String> = vec![];
        for (_, _, i) in visit {
            let c = &design.cells[i];
            let mut sigs: Vec<&Signal> = vec![];
            // the data products in the order of the macrocells that will hold them: a cascade
            // chain's helpers (from the deepest) before the cell's own PTs, as the vendor
            // visits them (`tools/fuzzers/fitter-cascade`)
            for p in chain_order(c, self.demand[i]) {
                // within a product, the inputs in the order of the source's columns (the vendor
                // reads its cubes column by column)
                let mut ps: Vec<&Signal> = p.iter().map(|(sig, _)| sig).collect();
                ps.sort_by_key(|s| match s {
                    Signal::Pad(n) => column.get(n.as_str()).copied().unwrap_or(usize::MAX),
                    _ => usize::MAX,
                });
                sigs.extend(ps);
            }
            for s in [c.clk.as_ref(), c.ce.as_ref(), c.ar.as_ref(), c.ap.as_ref(), c.oe.as_ref()].into_iter().flatten() {
                for p in &s.0 {
                    for (sig, _) in p {
                        sigs.push(sig);
                    }
                }
            }
            for sig in sigs {
                if let Signal::Pad(n) = sig {
                    if design.inputs.contains_key(n) && !order.contains(n) {
                        order.push(n.clone());
                    }
                }
            }
        }
        // UIM routability (spec F4.5): the blocks of the placed cells that read each input pin,
        // and the input pads each block reads so far. A pad has no alternative route into a
        // block, so when these pads cannot be matched onto the block's muxes the fit fails
        // however the rest is routed: an input that would make them unmatchable takes the next
        // free macrocell instead (designs that route keep the vendor's lowest-first order)
        let f = dev.family;
        let mut readers: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
        for c in &design.cells {
            let Some(Place::Pin { mc, .. } | Place::Node { mc }) = self.place_of.get(&c.name) else { continue };
            for s in c.inputs() {
                if let Signal::Pad(n) = s {
                    if let Some((k, _)) = design.inputs.get_key_value(&n) {
                        readers.entry(k.as_str()).or_default().insert((*mc as usize - 1) / 16);
                    }
                }
            }
        }
        let mut block_pads: Vec<Vec<Source>> = vec![vec![]; f.blocks()];
        for (n, bs) in &readers {
            if let Some(Place::Pin { mc, .. }) = self.place_of.get(*n) {
                for &b in bs {
                    block_pads[b].push(Source::Pad(*mc));
                }
            }
        }
        let mut floats: Vec<(String, u16, u16)> = vec![];
        for name in order.iter().chain(design.input_order.iter()) {
            if self.place_of.contains_key(name) {
                continue;
            }
            let cell_mcs = self.cell_mcs(design);
            let free: Vec<(u16, u16)> = dev
                .io_pins()
                .map(|(p, m)| (m, p))
                .collect::<BTreeMap<_, _>>()
                .into_iter()
                .filter(|&(m, p)| {
                    !self.reserved_pins.contains(&p)
                        && !self.taken_pins.contains(&p)
                        && !self.uses[m as usize].pad_used
                        && !cell_mcs.contains(&m)
                })
                .collect();
            let reads: Vec<usize> = readers.get(name.as_str()).map_or(vec![], |b| b.iter().copied().collect());
            let routable = |m: u16| {
                reads.iter().all(|&b| {
                    let mut need = block_pads[b].clone();
                    need.push(Source::Pad(m));
                    super::uim::route_block(f, &need).is_some()
                })
            };
            // `plan_shared_helpers`: the inputs of PT-free input registers to the pins below the
            // planned wide cells first, the others elsewhere while there is room
            let wants = self.helper_inputs.contains(name);
            let prefer: Vec<(u16, u16)> =
                if wants { free.iter().copied().filter(|(_, p)| self.helper_pins.contains(p)).collect() } else { vec![] };
            let others: Vec<(u16, u16)> = free.iter().copied().filter(|(_, p)| wants || !self.helper_pins.contains(p)).collect();
            let others = if others.is_empty() { free.clone() } else { others };
            let slot = prefer
                .iter()
                .copied()
                .find(|&(m, _)| routable(m))
                .or_else(|| prefer.first().copied())
                .or_else(|| others.iter().copied().find(|&(m, _)| routable(m)))
                .or_else(|| others.first().copied());
            if let Some((m, _)) = slot {
                for &b in &reads {
                    block_pads[b].push(Source::Pad(m));
                }
            }
            let Some((mc, pin)) = slot else {
                // all I/O pins taken: an unused dedicated input pin also reaches every UIM
                let ded = [dev.gclk1, dev.oe1, dev.gclr, dev.gclk2_oe2].into_iter().find(|p| {
                    !self.taken_pins.contains(p)
                        && !self.reserved_pins.contains(p)
                        && !self.place_of.values().any(|x| matches!(x, Place::Dedicated { pin, .. } if pin == p))
                });
                match ded.and_then(|p| dev.dedicated(p).map(|f| (p, f))) {
                    Some((p, func)) => {
                        self.taken_pins.insert(p);
                        self.place_of.insert(name.clone(), Place::Dedicated { pin: p, func });
                        continue;
                    }
                    None => return err(FitErrorKind::InputPins, format!("no free input pin for {name}")),
                }
            };
            self.taken_pins.insert(pin);
            self.uses[mc as usize].pad_used = true;
            self.place_of.insert(name.clone(), Place::Pin { pin, mc });
            floats.push((name.clone(), mc, pin));
        }
        self.repin_inputs(design, &floats);
        Ok(())
    }

    /// UIM repair of the pins (spec F4.5 "pin search"): an input pad reaches 2 of a block's 40
    /// UIM multiplexers on the ATF1502 and ATF1504 (4 on the ATF1508), the same ones in every
    /// block, and a dedicated input pin 3 (5), so whether a block's input pads can be matched onto
    /// its multiplexers depends on the pins taken together, and the one-at-a-time orders of
    /// [`Self::place_floating_outputs`] and [`Self::place_floating_inputs`] can leave a block
    /// unmatchable although another assignment routes. Only then, a seeded local search
    /// (simulated annealing, a fixed number of moves) moves a floating input to a free I/O or
    /// dedicated input pin, swaps two floating inputs, or swaps a floating output with an input
    /// (or a free pin) of another block, which changes the inputs the blocks read; it minimises
    /// the input pads left unmatched summed over the blocks, and keeps the best assignment
    /// found. Fits whose pads match are not changed.
    fn repin_inputs(&mut self, design: &Design, floats: &[(String, u16, u16)]) {
        use rand::{Rng, SeedableRng};
        let dev = self.dev;
        let f = dev.family;
        let nblk = f.blocks();
        let blk = |m: u16| ((m - 1) / 16) as usize;
        // a slot: the UIM source, the pin, and the macrocell (0 for a dedicated input pin)
        type Slot = (Source, u16, u16);
        let ded_source = |d: Dedicated| match d {
            Dedicated::Gclk1 => Source::Gclk1,
            Dedicated::Gclr => Source::Gclr,
            Dedicated::Oe1 => Source::Oe1,
            Dedicated::Gclk2Oe2 => Source::Oe2,
        };
        let mut mux_of: BTreeMap<Source, Vec<usize>> = BTreeMap::new();
        for m in 0..40 {
            for s in f.uim_choices(m) {
                if !matches!(s, Source::Gnd | Source::None | Source::Fb(_)) {
                    mux_of.entry(*s).or_default().push(m);
                }
            }
        }
        // the inputs that placed cells read: a fixed source, or a floating input's slot
        let float_ix: BTreeMap<&str, usize> = floats.iter().enumerate().map(|(i, x)| (x.0.as_str(), i)).collect();
        let mut inps: Vec<&str> = vec![];
        let mut fixed_src: Vec<Option<Source>> = vec![];
        let mut inp_ix: BTreeMap<&str, usize> = BTreeMap::new();
        // the placed cells: block, macrocell and the inputs they read
        let mut cells: Vec<(usize, u16, Vec<usize>)> = vec![];
        let mut cell_of: Vec<usize> = vec![];
        for (ci, c) in design.cells.iter().enumerate() {
            let Some(Place::Pin { mc, .. } | Place::Node { mc }) = self.place_of.get(&c.name) else { continue };
            let mut ins = vec![];
            for s in c.inputs() {
                let Signal::Pad(n) = s else { continue };
                let Some((k, _)) = design.inputs.get_key_value(&n) else { continue };
                let src = if float_ix.contains_key(k.as_str()) {
                    None
                } else {
                    match self.place_of.get(k) {
                        Some(Place::Pin { mc, .. }) => Some(Source::Pad(*mc)),
                        Some(Place::Dedicated { func, .. }) => Some(ded_source(*func)),
                        _ => continue,
                    }
                };
                let i = *inp_ix.entry(k.as_str()).or_insert_with(|| {
                    inps.push(k.as_str());
                    fixed_src.push(src);
                    inps.len() - 1
                });
                if !ins.contains(&i) {
                    ins.push(i);
                }
            }
            if !ins.is_empty() {
                cells.push((blk(*mc), *mc, ins));
                cell_of.push(ci);
            }
        }
        // slot[k]: floating input k's slot
        let start: Vec<Slot> = floats.iter().map(|x| (Source::Pad(x.1), x.2, x.1)).collect();
        let mut slot = start.clone();
        let float_of: Vec<Option<usize>> = inps.iter().map(|n| float_ix.get(n).copied()).collect();
        let src_of = |i: usize, slot: &[Slot]| fixed_src[i].unwrap_or_else(|| slot[float_of[i].unwrap()].0);
        let mut cnt: Vec<Vec<u16>> = vec![vec![0; inps.len()]; nblk];
        for (b, _, ins) in &cells {
            for &i in ins {
                cnt[*b][i] += 1;
            }
        }
        let unmatched = |b: usize, slot: &[Slot], cnt: &[Vec<u16>]| -> usize {
            let srcs: Vec<Source> = (0..inps.len()).filter(|&i| cnt[b][i] > 0).map(|i| src_of(i, slot)).collect();
            let mut owner = [usize::MAX; 40];
            fn augment(
                i: usize,
                srcs: &[Source],
                mux_of: &BTreeMap<Source, Vec<usize>>,
                owner: &mut [usize; 40],
                seen: &mut [bool; 40],
            ) -> bool {
                for &m in mux_of.get(&srcs[i]).map_or(&[][..], |v| v.as_slice()) {
                    if !seen[m] {
                        seen[m] = true;
                        if owner[m] == usize::MAX || augment(owner[m], srcs, mux_of, owner, seen) {
                            owner[m] = i;
                            return true;
                        }
                    }
                }
                false
            }
            (0..srcs.len()).filter(|&i| !augment(i, &srcs, &mux_of, &mut owner, &mut [false; 40])).count()
        };
        let mut cost: Vec<usize> = (0..nblk).map(|b| unmatched(b, &slot, &cnt)).collect();
        if cost.iter().all(|&c| c == 0) {
            return;
        }
        // the moving inputs: floating, read by a placed cell, not planned below a shared cascade
        // helper
        let movers: Vec<usize> = (0..inps.len()).filter(|&i| float_of[i].is_some() && !self.helper_inputs.contains(inps[i])).collect();
        // the moving outputs: floating, on a pin of their own (not a lender, not hosting a doubled
        // register, no pin feedback, read by no cell, no shared helper)
        let read_back: BTreeSet<&str> = design
            .cells
            .iter()
            .flat_map(|c| c.inputs())
            .filter_map(|s| match s {
                Signal::Fb(n, _) | Signal::Pad(n) => design.cell_index(&n).map(|i| design.cells[i].name.as_str()),
                _ => None,
            })
            .collect();
        let hosts: BTreeSet<usize> = self.host_of.values().copied().collect();
        let mut at_mc: BTreeMap<u16, usize> = BTreeMap::new();
        for c in &design.cells {
            if let Some(Place::Pin { mc, .. } | Place::Node { mc }) = self.place_of.get(&c.name) {
                *at_mc.entry(*mc).or_default() += 1;
            }
        }
        let out_movers: Vec<usize> = (0..cells.len())
            .filter(|&k| {
                let ci = cell_of[k];
                let c = &design.cells[ci];
                let mc = cells[k].1;
                let h = helpers_for(self.demand[ci]) as u16;
                c.is_output
                    && c.pin.is_none()
                    && matches!(self.place_of.get(&c.name), Some(Place::Pin { .. }))
                    && !self.lenders.contains(&mc)
                    && !hosts.contains(&ci)
                    && !self.uses[mc as usize].pad_used
                    && !read_back.contains(c.name.as_str())
                    && (1..=h).all(|j| !self.share.contains(&(mc - j)))
                    && at_mc.get(&mc) == Some(&1)
            })
            .collect();
        let cell_mcs = self.cell_mcs(design);
        let mut pool: Vec<Slot> = dev
            .io_pins()
            .filter(|&(p, m)| {
                !self.reserved_pins.contains(&p)
                    && !self.taken_pins.contains(&p)
                    && !self.uses[m as usize].pad_used
                    && !cell_mcs.contains(&m)
                    && !self.helper_pins.contains(&p)
            })
            .map(|(p, m)| (Source::Pad(m), p, m))
            .collect();
        pool.extend(
            self.free_dedicated
                .iter()
                .filter(|(p, _)| !self.taken_pins.contains(p) && !self.reserved_pins.contains(p))
                .map(|&(p, d)| (ded_source(d), p, 0)),
        );
        pool.sort();
        // where an output may go: macrocell `m` and its helpers below it in `m`'s block, none a
        // cell's macrocell (the moving outputs' where they are now) or reserved (the output's own
        // helpers excepted)
        let still: BTreeSet<u16> = {
            let moving: BTreeSet<u16> = out_movers.iter().map(|&k| cells[k].1).collect();
            cell_mcs.difference(&moving).copied().collect()
        };
        let fits_at = |m: u16, h: u16, own: &[u16], reserved: &BTreeSet<u16>, others: &BTreeSet<u16>| {
            m != 0
                && !self.lenders.contains(&m)
                && !others.contains(&m)
                && !(reserved.contains(&m) && !own.contains(&m))
                && (1..=h).all(|j| {
                    m > j
                        && blk(m - j) == blk(m)
                        && !others.contains(&(m - j))
                        && !(reserved.contains(&(m - j)) && !own.contains(&(m - j)))
                        && !self.share.contains(&(m - j))
                })
        };
        let mut reserved = self.reserved_mcs.clone();
        // outputs' (macrocell, pin), changed by output moves
        let mut out_at: BTreeMap<usize, (u16, u16)> = out_movers
            .iter()
            .map(|&k| {
                let Some(Place::Pin { mc, pin }) = self.place_of.get(&design.cells[cell_of[k]].name) else {
                    unreachable!("filtered above")
                };
                (k, (*mc, *pin))
            })
            .collect();
        let blocks_reading = |i: usize, cnt: &[Vec<u16>]| (0..nblk).filter(|&b| cnt[b][i] > 0).collect::<Vec<_>>();
        let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(0x0153);
        let mut best = cost.iter().sum::<usize>();
        let mut best_state = (slot.clone(), out_at.clone(), reserved.clone());
        // at most MOVES moves, and none after STALE moves without a new best
        const MOVES: usize = 20_000;
        const STALE: usize = 4_000;
        let mut since_best = 0;
        for step in 0..MOVES {
            if cost.iter().all(|&c| c == 0) || since_best >= STALE {
                break;
            }
            since_best += 1;
            let bad: Vec<usize> = (0..nblk).filter(|&b| cost[b] > 0).collect();
            let b = bad[rng.random_range(0..bad.len())];
            let outs_here: Vec<usize> = out_movers.iter().copied().filter(|k| cells[*k].0 == b).collect();
            let ins_here: Vec<usize> = movers.iter().copied().filter(|&i| cnt[b][i] > 0).collect();
            let saved = (slot.clone(), pool.clone(), out_at.clone(), reserved.clone(), cnt.clone());
            let mut touched: BTreeSet<usize> = BTreeSet::new();
            let mut moved_out: Option<(usize, usize)> = None;
            if !outs_here.is_empty() && (ins_here.is_empty() || rng.random_bool(0.25)) {
                // an output of block `b` to another block: onto a floating input's pin (which
                // takes the output's) or a free I/O pin
                let k = outs_here[rng.random_range(0..outs_here.len())];
                let (mc, pin) = out_at[&k];
                let h = helpers_for(self.demand[cell_of[k]]) as u16;
                let own: Vec<u16> = (1..=h).map(|j| mc - j).collect();
                let n_in = movers.len();
                let pick = rng.random_range(0..n_in + pool.len());
                let (tm, tp) = if pick < n_in {
                    let s = slot[float_of[movers[pick]].unwrap()];
                    (s.2, s.1)
                } else {
                    let s = pool[pick - n_in];
                    (s.2, s.1)
                };
                let others: BTreeSet<u16> =
                    still.iter().copied().chain(out_at.iter().filter(|(o, _)| **o != k).map(|(_, at)| at.0)).collect();
                if tm == 0 || blk(tm) == b || !fits_at(tm, h, &own, &reserved, &others) {
                    continue;
                }
                for m in &own {
                    reserved.remove(m);
                }
                reserve_helpers(tm, self.demand[cell_of[k]], &mut reserved);
                if pick < n_in {
                    let i = movers[pick];
                    slot[float_of[i].unwrap()] = (Source::Pad(mc), pin, mc);
                    touched.extend(blocks_reading(i, &cnt));
                } else {
                    pool[pick - n_in] = (Source::Pad(mc), pin, mc);
                }
                out_at.insert(k, (tm, tp));
                let nb = blk(tm);
                for &i in &cells[k].2 {
                    cnt[b][i] -= 1;
                    cnt[nb][i] += 1;
                }
                touched.insert(b);
                touched.insert(nb);
                moved_out = Some((k, nb));
            } else {
                if ins_here.is_empty() {
                    break;
                }
                // an input that block `b` reads to a free slot, or swapped with another input
                let i = ins_here[rng.random_range(0..ins_here.len())];
                let fi = float_of[i].unwrap();
                if !pool.is_empty() && (movers.len() < 2 || rng.random_bool(0.5)) {
                    let k = rng.random_range(0..pool.len());
                    std::mem::swap(&mut slot[fi], &mut pool[k]);
                } else {
                    let j = movers[rng.random_range(0..movers.len())];
                    if j == i {
                        continue;
                    }
                    slot.swap(fi, float_of[j].unwrap());
                    touched.extend(blocks_reading(j, &cnt));
                }
                touched.extend(blocks_reading(i, &cnt));
            }
            let new: Vec<(usize, usize)> = touched.iter().map(|&b| (b, unmatched(b, &slot, &cnt))).collect();
            let delta = new.iter().map(|&(b, c)| c as f64 - cost[b] as f64).sum::<f64>();
            let temp = 2.0 * (0.02f64 / 2.0).powf(step as f64 / MOVES as f64);
            if delta <= 0.0 || rng.random_bool((-delta / temp).exp().min(1.0)) {
                for (b, c) in new {
                    cost[b] = c;
                }
                if let Some((k, nb)) = moved_out {
                    cells[k].0 = nb;
                }
                let total: usize = cost.iter().sum();
                if total < best {
                    best = total;
                    best_state = (slot.clone(), out_at.clone(), reserved.clone());
                    since_best = 0;
                }
            } else {
                (slot, pool, out_at, reserved, cnt) = saved;
            }
        }
        if std::env::var_os("ATF_FIT_DEBUG").is_some() {
            let mut cnt0: Vec<Vec<u16>> = vec![vec![0; inps.len()]; nblk];
            for (_, mc, ins) in &cells {
                for &i in ins {
                    cnt0[blk(*mc)][i] += 1;
                }
            }
            eprintln!(
                "repin: {} floating inputs ({} moving), {} moving outputs, {} free slots: unmatched {:?} -> best {best}",
                floats.len(),
                movers.len(),
                out_movers.len(),
                pool.len(),
                (0..nblk).map(|b| unmatched(b, &start, &cnt0)).collect::<Vec<_>>()
            );
        }
        let (best_slot, best_out, best_reserved) = best_state;
        if best_slot == start && best_out.iter().all(|(k, at)| at.0 == cells[*k].1) {
            return;
        }
        for x in floats {
            self.taken_pins.remove(&x.2);
            self.uses[x.1 as usize].pad_used = false;
        }
        for (k, &(mc, pin)) in &best_out {
            let name = &design.cells[cell_of[*k]].name;
            let Some(&Place::Pin { pin: old, .. }) = self.place_of.get(name) else { unreachable!("an output on a pin") };
            self.taken_pins.remove(&old);
            self.taken_pins.insert(pin);
            self.place_of.insert(name.clone(), Place::Pin { pin, mc });
        }
        self.reserved_mcs = best_reserved;
        for (x, &(src, pin, mc)) in floats.iter().zip(&best_slot) {
            self.taken_pins.insert(pin);
            if mc == 0 {
                let func = dev.dedicated(pin).expect("a dedicated input pin");
                self.free_dedicated.retain(|(p, _)| *p != pin);
                self.place_of.insert(x.0.clone(), Place::Dedicated { pin, func });
            } else {
                debug_assert_eq!(src, Source::Pad(mc));
                self.uses[mc as usize].pad_used = true;
                self.place_of.insert(x.0.clone(), Place::Pin { pin, mc });
            }
        }
    }

    /// Floating buried cells, phase 2: macrocells whose pad is an input, then any free one.
    fn place_buried_cells(&mut self, design: &Design, wide_first: bool) -> Result<(), FitError> {
        let order = self.mcs_in_vendor_order();
        // first-fit decreasing (`Placer::WideFirst`): the cells with the longest cascade chains
        // first, while the blocks still have runs of free macrocells for their helpers
        let mut cells: Vec<&Cell> = design.cells.iter().collect();
        if wide_first {
            cells.sort_by_key(|c| std::cmp::Reverse(helpers_for(self.demand[design.cell_index(&c.name).unwrap()])));
        }
        for c in cells {
            if c.is_output || self.place_of.contains_key(&c.name) {
                continue;
            }
            let cell_mcs = self.cell_mcs(design);
            let d = self.demand[design.cell_index(&c.name).unwrap()];
            let occ = if self.helpers_under_inputs { cell_mcs.clone() } else { occupied_mcs(&self.place_of) };
            let fan = BlockFanin::new(design, c);
            let folds = BlockFolds::new(design, &self.demand, c);
            let avoided: Vec<bool> = (0..8u16).map(|b| self.avoid.contains(&(c.name.clone(), b))).collect();
            let ok = |m: u16| {
                !avoided[((m - 1) / 16) as usize]
                    && !cell_mcs.contains(&m)
                    && !self.reserved_mcs.contains(&m)
                    && helpers_free(m, d, &occ, &self.reserved_mcs, &self.share)
                    && fan.count(&self.place_of, (m - 1) / 16) <= self.fanin_limit
                    && folds.ok(&self.place_of, (m - 1) / 16)
            };
            let pad_used = |m: u16| self.uses[m as usize].pad_used;
            let pick = order
                .iter()
                .copied()
                .find(|&m| pad_used(m) && ok(m) && self.in_assigned(&c.name, m))
                .or_else(|| order.iter().copied().find(|&m| ok(m) && self.in_assigned(&c.name, m)))
                .or_else(|| order.iter().copied().find(|&m| pad_used(m) && ok(m)))
                .or_else(|| order.iter().copied().find(|&m| ok(m)))
                .or_else(|| {
                    // over budget everywhere: the free macrocell whose block grows least
                    let mut best: Option<(usize, u16)> = None;
                    // (the avoid list from UIM repairs is a preference: a full device ignores it)
                    for &m in &order {
                        if cell_mcs.contains(&m)
                            || self.reserved_mcs.contains(&m)
                            || !helpers_free(m, d, &occ, &self.reserved_mcs, &self.share)
                        {
                            continue;
                        }
                        let lim = fan.count(&self.place_of, (m - 1) / 16);
                        if best.map_or(true, |(l, _)| lim < l) {
                            best = Some((lim, m));
                        }
                    }
                    best.map(|x| x.1)
                });
            if pick.is_none() && std::env::var_os("ATF_FIT_DEBUG").is_some() {
                for &m in &order {
                    eprintln!(
                        "node {}: mc {m}: cell {} reserved {} helpers_free {} avoid {} pad_used {}",
                        c.name,
                        cell_mcs.contains(&m),
                        self.reserved_mcs.contains(&m),
                        helpers_free(m, d, &occ, &self.reserved_mcs, &self.share),
                        self.avoid.contains(&(c.name.clone(), (m - 1) / 16)),
                        pad_used(m)
                    );
                }
            }
            // no free macrocell left: a one-product cell can still share a cascade helper's
            // macrocell (a lender cell, spec F4.3)
            let pick = pick.map(|m| (m, false)).or_else(|| self.lender_slot(design, c, &cell_mcs).map(|m| (m, true)));
            let Some((mc, lend)) = pick else {
                return err_r(
                    FitErrorKind::Capacity,
                    Reason::NoMacrocellForNode(c.name.clone()),
                    format!("no free macrocell for node {}", c.name),
                );
            };
            if lend {
                self.lenders.insert(mc);
            } else {
                reserve_helpers(mc, d, &mut self.reserved_mcs);
            }
            self.place_of.insert(c.name.clone(), Place::Node { mc });
        }
        Ok(())
    }

    /// A cascade helper macrocell that can also hold buried cell `c` as a lender cell (spec F4.3):
    /// `c` needs one product and no special PT (`lender_cell_ok`), and the chain the helper
    /// belongs to has a product term to spare for each lender cell on it (each takes its helper's
    /// PT2). The block with the fewest UIM inputs with `c` added, within the fan-in limit.
    fn lender_slot(&self, design: &Design, c: &Cell, cell_mcs: &BTreeSet<u16>) -> Option<u16> {
        let i = design.cell_index(&c.name)?;
        if !lender_cell_ok(c, self.demand[i]) || self.host_of.contains_key(&i) {
            return None;
        }
        // a clock must come from a global network (no PT is left for one)
        if let Some(k) = &c.clk {
            let dev = self.dev;
            let global = match k.single_literal() {
                Some((Signal::Pad(n), _)) => match self.place_of.get(n) {
                    Some(Place::Dedicated { pin, .. }) | Some(Place::Pin { pin, .. }) => {
                        [dev.gclk1, dev.gclk2_oe2, dev.gclk3].contains(pin)
                    }
                    _ => false,
                },
                _ => false,
            };
            if !global {
                return None;
            }
        }
        // the cell at the top of each chain, its demand and its helpers
        let mut tops: Vec<(u16, usize)> = vec![];
        for (j, o) in design.cells.iter().enumerate() {
            if let Some(Place::Pin { mc, .. } | Place::Node { mc }) = self.place_of.get(&o.name) {
                if helpers_for(self.demand[j]) > 0 && !self.host_of.contains_key(&j) {
                    tops.push((*mc, self.demand[j]));
                }
            }
        }
        let fan = BlockFanin::new(design, c);
        let mut best: Option<(usize, u16)> = None;
        for &(t, d) in &tops {
            let k = helpers_for(d) as u16;
            let chain: Vec<u16> = (1..=k).filter(|&j| t > j && (t - j - 1) / 16 == (t - 1) / 16).map(|j| t - j).collect();
            let lent = chain.iter().filter(|m| self.lenders.contains(m)).count();
            if (k as usize + 1) * PTS_PER_MC < d + lent + 1 {
                continue;
            }
            let b = (t - 1) / 16;
            if self.avoid.contains(&(c.name.clone(), b)) {
                continue;
            }
            let n = fan.count(&self.place_of, b);
            if n > self.fanin_limit {
                continue;
            }
            // an output needs the macrocell's pin, free and bonded
            let pin_ok = |m: u16| {
                !c.is_output
                    || self.dev.mc_pin(m).is_some_and(|p| !self.reserved_pins.contains(&p) && !self.taken_pins.contains(&p))
                        && !self.uses[m as usize].pad_used
            };
            for &m in &chain {
                if self.reserved_mcs.contains(&m)
                    && !self.lenders.contains(&m)
                    && !cell_mcs.contains(&m)
                    && !self.share.contains(&m)
                    && pin_ok(m)
                {
                    if best.map_or(true, |(bn, _)| n < bn) {
                        best = Some((n, m));
                    }
                    break;
                }
            }
        }
        best.map(|x| x.1)
    }

    /// Lender compaction (`Options::lend`, spec F4.3): every buried one-product cell that has a
    /// macrocell of its own moves into a cascade helper's macrocell where one can take it
    /// ([`Self::lender_slot`]: a product term to spare in the chain, the block's fan-in within the
    /// limit), freeing its macrocell.
    fn compact_lenders(&mut self, design: &Design) {
        for (i, c) in design.cells.iter().enumerate() {
            let Some(&Place::Node { mc: x }) = self.place_of.get(&c.name) else { continue };
            if c.is_output
                || self.fast_in.contains(&c.name)
                || self.host_of.contains_key(&i)
                || self.host_of.values().any(|h| *h == i)
                || self.lenders.contains(&x)
                || self.reserved_mcs.contains(&x)
                || c.node.is_some_and(|n| n != 0)
            {
                continue;
            }
            // (looked up without the cell: its macrocell and its inputs do not count)
            self.place_of.remove(&c.name);
            let cell_mcs = self.cell_mcs(design);
            match self.lender_slot(design, c, &cell_mcs) {
                Some(m) => {
                    self.lenders.insert(m);
                    self.place_of.insert(c.name.clone(), Place::Node { mc: m });
                }
                None => {
                    self.place_of.insert(c.name.clone(), Place::Node { mc: x });
                }
            }
        }
    }

    /// UIM-aware positions (failure path only): which muxes can select a buried cell's feedback
    /// depends on its macrocell, so move/swap buried cells within their blocks until every
    /// block's sources can be matched onto its 40 muxes.
    fn optimize_positions(&mut self, design: &Design) {
        let movable: Vec<String> = design
            .cells
            .iter()
            .enumerate()
            .filter(|(i, c)| {
                matches!(self.place_of.get(&c.name), Some(Place::Node { .. }))
                    && !self.host_of.contains_key(i)
                    && !self.fast_in.contains(&c.name)
                    && !self.lenders.contains(&mc_of(&self.place_of, &c.name))
                    && self.demand[*i] <= PTS_PER_MC
                    && c.node.map_or(true, |n| n == 0)
            })
            .map(|(_, c)| c.name.clone())
            .collect();
        optimize_positions(design, &mut self.place_of, &movable, &self.reserved_mcs, self.dev.family);
    }

    /// The macrocell uses from the placement.
    fn finish(mut self, design: &Design) -> Result<Placed, FitError> {
        for (i, c) in design.cells.iter().enumerate() {
            let mc = match self.place_of[&c.name] {
                Place::Pin { mc, .. } | Place::Node { mc } => mc,
                Place::Dedicated { .. } => unreachable!(),
            };
            if self.host_of.contains_key(&i) {
                self.uses[mc as usize].hosted = Some(i);
                continue;
            }
            if let Some(j) = self.uses[mc as usize].cell {
                return err(FitErrorKind::Other, format!("{} and {} both placed on MC{mc}", design.cells[j].name, c.name));
            }
            self.uses[mc as usize].cell = Some(i);
        }
        Ok(Placed { uses: self.uses, lenders: self.lenders, place_of: self.place_of, host_of: self.host_of, fast_in: self.fast_in })
    }
}

/// A cell's data products in the order the macrocells holding them come: for a sum that becomes
/// a cascade chain (the estimate needs helpers, and foldback factoring does not shrink it), the
/// order `pts::Planner::plan_sum` fills the chain in, 1, 2, ..., n-1, 0 (from the deepest helper
/// up to the cell's own PTs); else as given.
fn chain_order<'c>(c: &'c Cell, demand: usize) -> Vec<&'c Vec<(Signal, bool)>> {
    let mut order: Vec<&Vec<(Signal, bool)>> = c.data.0.iter().collect();
    if !c.active_low && helpers_for(demand) > 0 && factored_len(&c.data) == c.data.0.len() {
        order.rotate_left(1);
    }
    order
}

/// Place every eligible register into the macrocell of the input pin that is its D (see
/// `Options::pack_input_registers`); records them in `fast_in`.
pub(super) fn pack_input_registers(
    design: &Design,
    place_of: &mut BTreeMap<String, Place>,
    reserved: &BTreeSet<u16>,
    fanin_limit: usize,
    avoid: &BTreeSet<(String, u16)>,
    fast_in: &mut BTreeSet<String>,
    share: &mut BTreeSet<u16>,
    share_helpers: bool,
) {
    for c in &design.cells {
        if c.is_output || place_of.contains_key(&c.name) || !matches!(c.storage, Storage::Dff | Storage::Latch) || c.active_low {
            continue;
        }
        let Some((Signal::Pad(p), true)) = c.data.single_literal() else { continue };
        let Some(&Place::Pin { mc, .. }) = place_of.get(p) else { continue };
        let taken = design
            .cells
            .iter()
            .any(|o| matches!(place_of.get(&o.name), Some(Place::Pin { mc: m, .. } | Place::Node { mc: m }) if *m == mc));
        // a macrocell reserved as a cascade helper still takes a PT-free input register
        if !design.inputs.contains_key(p) || taken || (reserved.contains(&mc) && !pt_free_input_register(c)) {
            continue;
        }
        // a PT-free input register takes D from its pad over the fast path and its clock (and
        // reset) from global nets: it adds no UIM input to its block, so with
        // `Options::share_helpers` the fan-in check does not apply (without, packing stays as it
        // was: it decides fits that succeed today)
        let no_uim = share_helpers && pt_free_input_register(c);
        if !no_uim && !fanin_ok(design, place_of, (mc - 1) / 16, c, fanin_limit) || avoid.contains(&(c.name.clone(), (mc - 1) / 16)) {
            continue;
        }
        place_of.insert(c.name.clone(), Place::Node { mc });
        fast_in.insert(c.name.clone());
        if pt_free_input_register(c) {
            share.insert(mc);
        }
    }
}

/// `occupied`: the macrocells of everything placed ([`occupied_mcs`]).
pub(super) fn helpers_free(mc: u16, demand: usize, occupied: &BTreeSet<u16>, reserved: &BTreeSet<u16>, share: &BTreeSet<u16>) -> bool {
    let k = helpers_for(demand) as u16;
    (1..=k).all(|j| {
        mc > j
            && (mc - j - 1) / 16 == (mc - 1) / 16
            && !reserved.contains(&(mc - j))
            && (share.contains(&(mc - j)) || !occupied.contains(&(mc - j)))
    })
}

/// The macrocells of everything placed (cells and pins), for [`helpers_free`].
pub(super) fn occupied_mcs(place_of: &BTreeMap<String, Place>) -> BTreeSet<u16> {
    place_of
        .values()
        .filter_map(|p| match p {
            Place::Pin { mc, .. } | Place::Node { mc } => Some(*mc),
            _ => None,
        })
        .collect()
}

/// A cell's fan-in per block ([`fanin_count`]), computed once per block while the placement
/// does not change (the placement loops ask for every candidate macrocell).
pub(super) struct BlockFanin<'a> {
    design: &'a Design,
    cell: &'a Cell,
    counts: std::cell::RefCell<Vec<Option<usize>>>,
}

impl<'a> BlockFanin<'a> {
    pub(super) fn new(design: &'a Design, cell: &'a Cell) -> Self {
        BlockFanin { design, cell, counts: std::cell::RefCell::new(vec![None; 8]) }
    }
    pub(super) fn count(&self, place_of: &BTreeMap<String, Place>, b: u16) -> usize {
        let mut c = self.counts.borrow_mut();
        *c[b as usize].get_or_insert_with(|| fanin_count(self.design, place_of, b, self.cell))
    }
}

/// Whether a block still has hosts for its foldbacks with one more cell (spec F4.6a rule 9a,
/// 2026-12-02), computed once per block like [`BlockFanin`]. Every foldback a block's cells
/// read (also through other foldbacks) needs the PT1 of a macrocell of that block; a cascade
/// helper and a macrocell whose own five product terms are in the sum have none to give. So a
/// block of 16 macrocells takes a cell while `foldbacks + helpers + full cells <= 16`. Without
/// it the placement filled a block with cells of several foldback groups and the hosting
/// failed (a 16-bit accumulator's four spans, 7 foldbacks each: 13 wanted in block A).
/// Designs without netlist foldbacks are not affected.
pub(super) struct BlockFolds<'a> {
    design: &'a Design,
    demand: &'a [usize],
    cell: &'a Cell,
    ok: std::cell::RefCell<Vec<Option<bool>>>,
}

impl<'a> BlockFolds<'a> {
    pub(super) fn new(design: &'a Design, demand: &'a [usize], cell: &'a Cell) -> Self {
        BlockFolds { design, demand, cell, ok: std::cell::RefCell::new(vec![None; 8]) }
    }
    pub(super) fn ok(&self, place_of: &BTreeMap<String, Place>, b: u16) -> bool {
        if self.design.folds.is_empty() {
            return true;
        }
        let mut ok = self.ok.borrow_mut();
        *ok[b as usize].get_or_insert_with(|| {
            let mut folds: BTreeSet<&str> = BTreeSet::new();
            let mut no_host = 0;
            for (i, o) in self.design.cells.iter().enumerate() {
                let here = std::ptr::eq(o, self.cell)
                    || matches!(place_of.get(&o.name), Some(Place::Pin { mc, .. } | Place::Node { mc }) if (mc - 1) / 16 == b);
                if !here {
                    continue;
                }
                let mut todo: Vec<&str> = vec![];
                let fs = [Some(&o.data), o.clk.as_ref(), o.ce.as_ref(), o.ar.as_ref(), o.ap.as_ref(), o.oe.as_ref()];
                for (s, _) in fs.into_iter().flatten().flat_map(|f| f.0.iter().flatten()) {
                    if let Signal::Fold(k) = s {
                        todo.push(k);
                    }
                }
                while let Some(k) = todo.pop() {
                    if folds.insert(k) {
                        if let Some(p) = self.design.folds.get(k) {
                            todo.extend(p.iter().filter_map(|(s, _)| if let Signal::Fold(k) = s { Some(k.as_str()) } else { None }));
                        }
                    }
                }
                let h = helpers_for(self.demand[i]);
                no_host += h + usize::from(self.demand[i] - PTS_PER_MC * h >= PTS_PER_MC);
            }
            folds.len() + no_host <= 16
        })
    }
}

/// An input register that will need no product term: D from the pad (fast path), clocked by a
/// clock pin, no clock enable or preset, reset at most from a pin (GCLR). Its macrocell's PTs,
/// sum and cascade output stay free for a cascade helper or a foldback.
pub(super) fn pt_free_input_register(c: &Cell) -> bool {
    let pin_literal = |s: &Option<Sop>| s.as_ref().map_or(true, |s| matches!(s.single_literal(), Some((Signal::Pad(_), _))));
    c.clk.is_some() && pin_literal(&c.clk) && pin_literal(&c.ar) && c.ce.is_none() && c.ap.is_none()
}

pub(super) fn reserve_helpers(mc: u16, demand: usize, reserved: &mut BTreeSet<u16>) {
    for j in 1..=helpers_for(demand) as u16 {
        reserved.insert(mc - j);
    }
}

/// Would placing `c` in block `b` keep the block's distinct inputs within `limit`?
pub(super) fn fanin_ok(design: &Design, place_of: &BTreeMap<String, Place>, b: u16, c: &Cell, limit: usize) -> bool {
    fanin_count(design, place_of, b, c) <= limit
}

/// Distinct UIM inputs block `b` would need with `c` added to the cells placed there.
pub(super) fn fanin_count(design: &Design, place_of: &BTreeMap<String, Place>, b: u16, c: &Cell) -> usize {
    // the union of interned input ids in a reusable bitset (spec F9.11: this check runs for
    // every candidate macrocell, and rebuilding string sets dominated the fitter's profile)
    let mut ids: Vec<std::rc::Rc<[u32]>> = vec![uim_ids(design, c)];
    for o in &design.cells {
        if let Some(Place::Pin { mc, .. } | Place::Node { mc }) = place_of.get(&o.name) {
            if (mc - 1) / 16 == b {
                ids.push(uim_ids(design, o));
            }
        }
    }
    UIM_MEMO.with(|m| {
        let mut m = m.borrow_mut();
        let n = m.intern.len();
        let bits = &mut m.bits;
        bits.clear();
        bits.resize(n / 64 + 1, 0);
        let mut count = 0;
        for l in &ids {
            for &x in l.iter() {
                let (w, k) = (x as usize / 64, x % 64);
                if bits[w] >> k & 1 == 0 {
                    bits[w] |= 1 << k;
                    count += 1;
                }
            }
        }
        count
    })
}

// Memoised UIM inputs as interned ids (spec F9.11), per cell name, cleared at every fit attempt
// (the netlist's foldbacks can change between designs) and after a hosted T flip-flop becomes
// D + CE during placement (the only change to cells within an attempt).
#[derive(Default)]
pub(super) struct UimMemo {
    /// per cell name; valid while the cells do not change (cleared at every attempt and after
    /// placement's one change to cells, the hosted T flip-flops' conversion)
    lists: rustc_hash::FxHashMap<String, std::rc::Rc<[u32]>>,
    intern: rustc_hash::FxHashMap<Signal, u32>,
    bits: Vec<u64>,
}
thread_local! {
    pub(super) static UIM_MEMO: std::cell::RefCell<UimMemo> = std::cell::RefCell::new(UimMemo::default());
}

pub(super) fn uim_memo_clear() {
    UIM_MEMO.with(|m| {
        let mut m = m.borrow_mut();
        m.lists.clear();
        m.intern.clear();
    });
}

pub(super) fn uim_ids(design: &Design, c: &Cell) -> std::rc::Rc<[u32]> {
    if let Some(l) = UIM_MEMO.with(|m| m.borrow().lists.get(c.name.as_str()).cloned()) {
        return l;
    }
    let sigs = uim_inputs(design, c);
    UIM_MEMO.with(|m| {
        let mut m = m.borrow_mut();
        let ids: Vec<u32> = sigs
            .into_iter()
            .map(|s| {
                let n = m.intern.len() as u32;
                *m.intern.entry(s).or_insert(n)
            })
            .collect();
        let l: std::rc::Rc<[u32]> = ids.into();
        m.lists.insert(c.name.clone(), l.clone());
        l
    })
}

/// Signals a cell needs on its block's UIM: its inputs, with netlist-level foldbacks replaced by
/// the signals of their products (a foldback is hosted in the reading block, its product reads
/// the UIM there).
pub(super) fn uim_inputs(design: &Design, c: &Cell) -> Vec<Signal> {
    let mut out: BTreeSet<Signal> = BTreeSet::new();
    let mut stack: Vec<Signal> = c.inputs();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    while let Some(s) = stack.pop() {
        match &s {
            Signal::Fold(k) => {
                if seen.insert(k.clone()) {
                    if let Some(p) = design.folds.get(k) {
                        stack.extend(p.iter().map(|(x, _)| x.clone()));
                    }
                }
            }
            _ => {
                out.insert(s);
            }
        }
    }
    out.into_iter().collect()
}
