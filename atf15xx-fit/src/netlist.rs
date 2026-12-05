//! Technology-level netlist IR: the interface between front ends (`.tt2` today, Yosys BLIF/JSON
//! later) and the placer/router/assembler.
//!
//! A design is a set of *input pins* and *cells*. Each cell is one macrocell's worth of logic:
//! a sum-of-products data function, an optional storage element with its controls, and an
//! optional output pin with output enable.

use crate::logic::{Signal, Sop};
use atf15xx_tt2::{Label, Role, Suffix, Tt2};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    Comb,
    Dff,
    Tff,
    Latch,
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub name: String,
    /// Drives a package pin (declared in `#$ PINS`); `pin` is its constraint if any.
    pub is_output: bool,
    pub pin: Option<u16>,
    /// Buried-node constraint (`600+mc` feedback node, `300+mc` foldback node).
    pub node: Option<u16>,
    pub storage: Storage,
    /// Data function (combinatorial value, D, T or latch data), before output inversion.
    pub data: Sop,
    /// Output / register sense is inverted (`Y-`, `Y.D-` in the `.tt2`).
    pub active_low: bool,
    /// Clock (or latch enable).
    pub clk: Option<Sop>,
    pub ce: Option<Sop>,
    pub ar: Option<Sop>,
    pub ap: Option<Sop>,
    pub oe: Option<Sop>,
}

impl Cell {
    pub(crate) fn new(name: &str) -> Cell {
        Cell {
            name: name.to_string(),
            is_output: false,
            pin: None,
            node: None,
            storage: Storage::Comb,
            data: Sop::zero(),
            active_low: false,
            clk: None,
            ce: None,
            ar: None,
            ap: None,
            oe: None,
        }
    }
    pub fn registered(&self) -> bool {
        self.storage != Storage::Comb
    }
    /// All signals this cell's product terms read.
    pub fn inputs(&self) -> Vec<Signal> {
        self.input_refs().into_iter().cloned().collect()
    }
    /// [`Cell::inputs`] without cloning: the distinct signals of all its functions, sorted.
    pub fn input_refs(&self) -> Vec<&Signal> {
        let mut v: Vec<&Signal> =
            [Some(&self.data), self.clk.as_ref(), self.ce.as_ref(), self.ar.as_ref(), self.ap.as_ref(), self.oe.as_ref()]
                .into_iter()
                .flatten()
                .flat_map(|f| f.0.iter().flatten().map(|(s, _)| s))
                .collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

#[derive(Clone, Debug, Default)]
pub struct Design {
    pub name: String,
    /// Input-only signals: name -> pin constraint.
    pub inputs: BTreeMap<String, Option<u16>>,
    /// Declaration order of input pins (placement order of floating ones).
    pub input_order: Vec<String>,
    pub cells: Vec<Cell>,
    /// Foldback signals introduced at netlist level ([`Design::nodes_to_foldbacks`]): key ->
    /// the product whose NAND it is (literals may be other foldbacks). The fitter hosts each in
    /// every block that reads it.
    pub folds: BTreeMap<String, Vec<(Signal, bool)>>,
    /// XOR decompositions found by [`Design::find_xor_splits`]: cell -> split. The cell's `data`
    /// stays the full function; the fitter implements it as `g ⊕ p` (PT2 to the XOR).
    pub xor: BTreeMap<String, XorSplit>,
    /// XOR decompositions the netlist passes give ([`Design::absorb_xor_nodes`], spec F4.6b):
    /// cell -> (the cell's `data` when the split was made, the split). [`Design::find_xor_splits`]
    /// takes one for a cell whose `data` still is that function's cover.
    pub xor_given: BTreeMap<String, (Sop, XorSplit)>,
    /// Nodes the front end suggests as foldbacks (spec F9.15): each a sum whose complement is one
    /// product. The strategies with foldback signals turn them into foldbacks
    /// ([`Design::node_to_foldback`]); elsewhere they are macrocell nodes.
    pub fold_hints: Vec<String>,
    /// Nodes the front end built flat on purpose (the group carries of spec F9.15): kept as
    /// nodes, their sums not split below what a cascade chain holds, and their foldback hints
    /// not counted as inputs.
    pub kept_wide: Vec<String>,
    /// Cells whose sum stays as it is (spec F11.5): the product-term planner gives them
    /// cascade helpers and does not factor the sum with foldbacks, which would put a foldback's
    /// delay on their paths. The mapper names the cells it chose to build that way.
    pub flat_sums: BTreeSet<String>,
    /// The complements of cells' data that the mapper knows (spec F11.7): cell -> (the cell's
    /// `data` when it was made, a cover of that data's complement). The product-term planner
    /// and the capacity estimate take one for a cell whose `data` still is that cover, in
    /// place of computing it (which, for a cover the mapper chose because the other polarity
    /// has none within its caps, does not end).
    pub complements: BTreeMap<String, (Sop, Sop)>,
    /// Structural choices for the mapper (spec F11.3a): node or register -> combinatorial
    /// nodes whose value is the node's (a register's: its next state, `data` ⊕ `active_low`,
    /// with its clock enable merged), each built another way. The mapper picks among their
    /// structures; the alternatives it does not use are dropped. Only the mapper reads it.
    pub choices: BTreeMap<String, Vec<String>>,
    /// Nodes of structural choices that their structure keeps as nodes (a lowering's kept
    /// carries, `node = Some(0)` in their own netlist): the mapper does not look through them,
    /// but leaves them out where nothing reads them.
    pub opaque: BTreeSet<String>,
}

impl Design {
    /// The complement the mapper gave for cell `c`'s data, if the data still is what it was.
    pub fn given_complement(&self, c: &Cell) -> Option<&Sop> {
        self.complements.get(&c.name).filter(|(d, _)| *d == c.data).map(|(_, n)| n)
    }
}

/// A cell's data function as `g ⊕ p`, with `p` one product (the macrocell's PT2 in XOR mode,
/// spec F2.8 row 6: `Pt2Mux` = `Invert` = 1 gives `x = sum ⊕ pt2`).
#[derive(Clone, Debug)]
pub struct XorSplit {
    pub p: Vec<(Signal, bool)>,
    /// Covers of `g` (for the function) and of `!g` (for an active-low cell: `!f = !g ⊕ p`).
    pub g: Sop,
    pub gbar: Sop,
}

impl Design {
    /// Find XOR decompositions (spec F4.6b). With `pattern`: the vendor's `-XOR_Synthesis`, a
    /// function that is the XOR/XNOR of two literals (`A&!B # !A&B` -> PT1 = A, PT2 = B). With `general`: for
    /// any cell of 3 or more products (support up to 12), the product `p` (a literal, or a
    /// product of the cover of the function or its complement) that minimises `1 + |g|`,
    /// `g = f ⊕ p`, kept when that beats the best plain cover. Constant, fast-input and
    /// foldback-reading cells are left alone, and so is every T flip-flop: its Q takes the XOR's
    /// second input, PT2 cannot be there too (spec F2.8 row 6a, silicon 2026-12-02; until then
    /// T flip-flops were split as well, and those fits were wrong on the chip).
    pub fn find_xor_splits(&mut self, pattern: bool, general: bool) {
        let mut out = BTreeMap::new();
        for c in &self.cells {
            if c.storage == Storage::Tff {
                continue;
            }
            // a split the netlist passes gave (also for cells that read foldbacks or many
            // signals), while the cell still is the function it was made for
            if let Some((full, x)) = self.xor_given.get(&c.name) {
                if general && *full == c.data {
                    out.insert(c.name.clone(), x.clone());
                    continue;
                }
            }
            if c.data.is_zero() || c.data.is_one() || c.data.0.iter().flatten().any(|(s, _)| matches!(s, Signal::Fold(_))) {
                continue;
            }
            if let Some(x) = two_literal_xor(&c.data).filter(|_| pattern) {
                if c.storage == Storage::Comb && !c.active_low {
                    out.insert(c.name.clone(), x);
                    continue;
                }
            }
            if !general || c.data.support() > 12 {
                continue;
            }
            if let Some(x) = general_xor_split(&c.data, c.active_low) {
                out.insert(c.name.clone(), x);
            }
        }
        self.xor = out;
    }

    pub fn cell(&self, name: &str) -> Option<&Cell> {
        self.cells.iter().find(|c| c.name == name)
    }
    pub fn cell_index(&self, name: &str) -> Option<usize> {
        self.cells.iter().position(|c| c.name == name)
    }

    /// Build the netlist from a `.tt2` file (spec F3); the file must pass the F3.5 rules
    /// ([`Tt2::check`]).
    pub fn from_pla(p: &Tt2) -> Result<Design, String> {
        if let Some(e) = p.check().into_iter().find(|e| e.is_error()) {
            return Err(e.message);
        }
        let mut d = Design { name: p.title().unwrap_or("").to_string(), ..Default::default() };
        let pin_of: BTreeMap<&str, Option<u16>> = p.pins().map(|x| (x.name.as_str(), x.number)).collect();
        let node_of: BTreeMap<&str, Option<u16>> = p.nodes().map(|x| (x.name.as_str(), x.number)).collect();
        // outputs: base name + suffix
        let mut cells: BTreeMap<String, Cell> = BTreeMap::new();
        let mut order: Vec<String> = vec![];
        for o in &p.outputs {
            let b = &o.name;
            if !cells.contains_key(b) {
                let mut c = Cell::new(b);
                if let Some(pin) = pin_of.get(b.as_str()) {
                    c.is_output = true;
                    c.pin = *pin;
                } else if let Some(n) = node_of.get(b.as_str()) {
                    c.node = *n;
                } else {
                    return Err(format!("output {b} is neither a pin nor a node"));
                }
                order.push(b.clone());
                cells.insert(b.clone(), c);
            }
        }
        // input literals
        let sig_of = |l: &Label| -> Signal {
            match l.suffix {
                Some(Suffix::Q | Suffix::Dfb | Suffix::Tfb | Suffix::Lfb) => Signal::Fb(l.name.clone(), true),
                Some(Suffix::Pin) => Signal::Pad(l.name.clone()),
                _ if cells.contains_key(&l.name) => Signal::Fb(l.name.clone(), false),
                _ => Signal::Pad(l.name.clone()),
            }
        };
        let ins: Vec<Signal> = p.inputs.iter().map(sig_of).collect();
        let mut sync_presets: Vec<(String, Sop)> = vec![];
        for (i, o) in p.outputs.iter().enumerate() {
            let c = cells.get_mut(&o.name).unwrap();
            let f = Sop(p.cover(i).into_iter().map(|prod| prod.into_iter().map(|(k, v)| (ins[k].clone(), v)).collect()).collect());
            match o.role() {
                Some(Role::Data(s)) => {
                    c.storage = match s {
                        atf15xx_tt2::Storage::Comb => Storage::Comb,
                        atf15xx_tt2::Storage::Dff => Storage::Dff,
                        atf15xx_tt2::Storage::Tff => Storage::Tff,
                        atf15xx_tt2::Storage::Latch => Storage::Latch,
                    };
                    c.data = f;
                    c.active_low = o.active_low;
                }
                Some(Role::Clock | Role::LatchEnable) => c.clk = Some(f),
                Some(Role::ClockEnable) => c.ce = Some(f),
                Some(Role::Reset) => c.ar = Some(f),
                Some(Role::Preset) => c.ap = Some(f),
                // the vendor treats an OE with an empty cover (CUPL `Y.OE = 'b'0`) as "always enabled"
                Some(Role::OutputEnable) => c.oe = if f.is_zero() { None } else { Some(f) },
                Some(Role::SyncPreset) => sync_presets.push((o.name.clone(), f)),
                None => return Err(format!("unsupported output suffix on {o}")),
            }
        }
        // a synchronous preset (`.P`, CUPL's `.SP`, spec F3.4) is logic in front of the D flip-flop:
        // at the edge the register becomes 1, i.e. D | P; with an active-low data label the register
        // holds the complement of the data, so the data becomes data & !P. Constant 0 is a no-op.
        for (name, f) in sync_presets {
            if f.is_zero() {
                continue;
            }
            let c = cells.get_mut(&name).unwrap();
            if c.storage != Storage::Dff {
                return Err(format!("{name}: a synchronous preset (.P) is supported on D flip-flops only"));
            }
            c.data = if c.active_low { c.data.and(&f.complement()) } else { c.data.or(&f) };
        }
        d.cells = order.into_iter().map(|n| cells.remove(&n).unwrap()).collect();
        // `X.PIN` of an always-enabled combinatorial output whose logic is a single literal is
        // replaced by that logic (the vendor fitter does this)
        let subst: Vec<(String, Sop)> = d
            .cells
            .iter()
            .filter(|c| {
                c.is_output
                    && c.storage == Storage::Comb
                    && c.oe.is_none()
                    && !c.active_low
                    && c.data.0.len() == 1
                    && c.data.0[0].len() == 1
            })
            .map(|c| (c.name.clone(), c.data.clone()))
            .collect();
        for (n, f) in subst {
            let s = Signal::Pad(n.clone());
            let fnot = f.complement();
            for c in d.cells.iter_mut().filter(|c| c.name != n) {
                if c.inputs().contains(&s) {
                    c.data = c.data.substitute(&s, &f, &fnot);
                }
            }
        }
        // input pins: declared pins that are not cells and are read by some product term
        let mut used: Vec<String> = vec![];
        for c in &d.cells {
            for sig in c.inputs() {
                if let Signal::Pad(n) = sig {
                    if d.cell_index(&n).is_none() && !used.contains(&n) {
                        used.push(n);
                    }
                }
            }
        }
        for x in p.pins() {
            if d.cell_index(&x.name).is_none() && used.contains(&x.name) {
                d.inputs.insert(x.name.clone(), x.number);
                d.input_order.push(x.name.clone());
            }
        }
        for n in used {
            if !d.inputs.contains_key(&n) {
                return Err(format!("signal {n} is read but neither a pin nor a node"));
            }
        }
        Ok(d)
    }

    /// Merge a buried register into the output pin that merely copies it (`Y = N.Q`), as the
    /// vendor fitter does.
    pub fn absorb_output_registers(&mut self) {
        loop {
            let mut found = None;
            for (yi, y) in self.cells.iter().enumerate() {
                if !y.is_output || y.registered() || y.active_low || y.oe.is_some() {
                    continue;
                }
                if let [p] = y.data.0.as_slice() {
                    if let [(Signal::Fb(n, true), true)] = p.as_slice() {
                        let Some(ni) = self.cell_index(n) else { continue };
                        let nc = &self.cells[ni];
                        let readers = self.cells.iter().filter(|c| c.inputs().iter().any(|s| s.name() == n)).count();
                        if !nc.is_output && nc.registered() && readers == 1 {
                            found = Some((yi, ni));
                            break;
                        }
                    }
                }
            }
            let Some((yi, ni)) = found else { return };
            let n = self.cells[ni].clone();
            let y = &mut self.cells[yi];
            let old = Signal::Fb(n.name.clone(), true);
            let new = Signal::Fb(y.name.clone(), true);
            y.storage = n.storage;
            y.data = n.data.clone();
            y.active_low = n.active_low;
            y.clk = n.clk.clone();
            y.ce = n.ce.clone();
            y.ar = n.ar.clone();
            y.ap = n.ap.clone();
            let yname = y.name.clone();
            self.cells.remove(ni);
            // self-references of the absorbed register now read the output's register
            for c in self.cells.iter_mut().filter(|c| c.name == yname) {
                let one = Sop(vec![vec![(new.clone(), true)]]);
                let zero = Sop(vec![vec![(new.clone(), false)]]);
                c.data = c.data.substitute(&old, &one, &zero);
            }
        }
    }

    /// Special functions (clock, CE, reset, preset, OE) get one product term (or a foldback
    /// expander). Move any that need more into a new buried combinatorial node and read its
    /// feedback instead.
    /// Replace shared combinatorial nodes of 2..=`max_products` products that feed special
    /// functions (clock, CE, AR, AP, OE) by foldback signals, as the vendor does (its `XXL_`
    /// nodes): `N = p1 + ... + pk = !(fold(p1) & ... & fold(pk))` is one outer foldback reading k
    /// inner ones, and `!N` is the product `fold(p1) & ... & fold(pk)`. A reader then keeps its
    /// remaining literals in one product (`CE = N & c0` -> one PT) instead of expanding N, and
    /// the node needs no macrocell and no UIM input (the fitter replicates the foldbacks in every
    /// reading block). Returns the number of nodes converted.
    pub fn nodes_to_foldbacks(&mut self, max_products: usize) -> usize {
        self.nodes_to_foldbacks_with(max_products, false)
    }

    /// [`Design::nodes_to_foldbacks`], optionally limited to one foldback level
    /// (`one_level`, spec F8.7): a node `N = p1 + … + pk` becomes inner foldbacks `fi = !pi`,
    /// and `!N = f1·…·fk` is one level, but `N` itself is the foldback of those foldbacks, two
    /// levels (2·tSEXP). With `one_level`, nodes that some reader uses positively, or whose
    /// products already read foldbacks, stay macrocell nodes (one UIM pass, tUIM + tLAD + tCOMB).
    pub fn nodes_to_foldbacks_with(&mut self, max_products: usize, one_level: bool) -> usize {
        let key_of =
            |p: &[(Signal, bool)]| p.iter().map(|(s, v)| format!("{}{}", if *v { "" } else { "!" }, s)).collect::<Vec<_>>().join("&");
        let mut n = 0;
        loop {
            let pick = self.cells.iter().position(|c| {
                if c.is_output || c.storage != Storage::Comb || c.oe.is_some() || c.active_low {
                    return false;
                }
                let m = c.data.minimize();
                if m.0.len() < 2
                    || m.0.len() > max_products
                    || m.0.iter().any(|p| p.iter().any(|(s, v)| !v && matches!(s, Signal::Fold(_))))
                {
                    return false;
                }
                let s = Signal::Fb(c.name.clone(), false);
                if one_level {
                    if m.0.iter().any(|p| p.iter().any(|(x, _)| matches!(x, Signal::Fold(_)))) {
                        return false;
                    }
                    let pos = (s.clone(), true);
                    let used_pos = self.cells.iter().any(|o| {
                        [Some(&o.data), o.clk.as_ref(), o.ce.as_ref(), o.ar.as_ref(), o.ap.as_ref(), o.oe.as_ref()]
                            .into_iter()
                            .flatten()
                            .any(|f| f.0.iter().any(|p| p.contains(&pos)))
                    }) || self.folds.values().any(|p| p.contains(&pos));
                    if used_pos {
                        return false;
                    }
                }
                self.cells.iter().any(|o| [&o.clk, &o.ce, &o.ar, &o.ap, &o.oe].into_iter().flatten().any(|f| f.signals().contains(&s)))
            });
            let Some(i) = pick else { return n };
            let c = self.cells.remove(i);
            let m = c.data.minimize();
            // !p for each product: a foldback, or for a single literal simply its complement
            // (both polarities of every signal come from the UIM)
            let inner: Vec<(Signal, bool)> =
                m.0.iter()
                    .map(|p| match p.as_slice() {
                        [(s, v)] if !matches!(s, Signal::Fold(_)) => (s.clone(), !v),
                        _ => {
                            let k = key_of(p);
                            self.folds.insert(k.clone(), p.clone());
                            (Signal::Fold(k), true)
                        }
                    })
                    .collect();
            let outer = format!("nand({})", inner.iter().map(|(s, _)| s.to_string()).collect::<Vec<_>>().join(","));
            self.folds.insert(outer.clone(), inner.clone());
            let s = Signal::Fb(c.name.clone(), false);
            // earlier foldback products may read this node: N -> the outer foldback, !N -> the
            // inner foldbacks (a product stays a product)
            for (k, p) in self.folds.iter_mut() {
                if k == &outer {
                    continue;
                }
                if p.iter().any(|(x, _)| x == &s) {
                    let mut q: Vec<(Signal, bool)> = vec![];
                    for (x, v) in p.iter() {
                        if x != &s {
                            q.push((x.clone(), *v));
                        } else if *v {
                            q.push((Signal::Fold(outer.clone()), true));
                        } else {
                            q.extend(inner.iter().cloned());
                        }
                    }
                    q.sort();
                    q.dedup();
                    *p = q;
                }
            }
            let pos = Sop(vec![vec![(Signal::Fold(outer), true)]]);
            let neg = Sop(vec![inner]);
            for o in self.cells.iter_mut() {
                for f in
                    [Some(&mut o.data), o.clk.as_mut(), o.ce.as_mut(), o.ar.as_mut(), o.ap.as_mut(), o.oe.as_mut()].into_iter().flatten()
                {
                    if f.signals().contains(&s) {
                        *f = f.substitute(&s, &pos, &neg).minimize();
                    }
                }
            }
            n += 1;
        }
    }

    /// Fold every register's clock enable into its data (spec F11.4): a D flip-flop's next state
    /// `ce·D + !ce·Q`, a T flip-flop's toggle function `ce·T`. The mapper then sees the whole
    /// next-state function and gives a register an enable again where that is its cheapest
    /// mode. Registers with inverted data keep their enable. Returns the number merged.
    pub fn merge_enables(&mut self) -> usize {
        let mut n = 0;
        for c in self.cells.iter_mut() {
            let Some(ce) = c.ce.clone().filter(|_| !c.active_low) else { continue };
            let q = Sop(vec![vec![(Signal::Fb(c.name.clone(), true), true)]]);
            c.data = match c.storage {
                Storage::Dff => ce.and(&c.data).or(&ce.complement().and(&q)).minimize(),
                Storage::Tff => ce.and(&c.data).minimize(),
                _ => continue,
            };
            c.ce = None;
            n += 1;
        }
        n
    }

    /// Build buried combinatorial node `name` as a foldback expander instead of a macrocell, as
    /// the vendor does for its `FOLD` / `global_fold` nodes (WinCUPL samples `led32ser`,
    /// `pwm8x4`: "placed at foldback expander node 3nn"): when the node's complement is one
    /// product q, the node is the foldback line !q. Readers' N becomes that foldback literal and
    /// !N becomes q's literals (a product stays a product); the fitter hosts the foldback in
    /// every block that reads it. Returns false, and leaves the node, otherwise (the vendor's
    /// "is not a foldback", e.g. a latch or a sum of several products).
    pub fn node_to_foldback(&mut self, name: &str) -> bool {
        let Some(i) = self.cell_index(name) else { return false };
        let c = &self.cells[i];
        if c.is_output || c.storage != Storage::Comb || c.oe.is_some() || c.inputs().contains(&Signal::Fb(name.to_string(), false)) {
            return false;
        }
        // the complement of the node's value (its data, or the data's complement when active low)
        let comp = if c.active_low { c.data.minimize() } else { c.data.complement() };
        let [q] = comp.0.as_slice() else { return false };
        if q.is_empty() || q.iter().any(|(s, v)| !v && matches!(s, Signal::Fold(_))) {
            return false;
        }
        let q = q.clone();
        let key = format!("fold({name})");
        self.cells.remove(i);
        self.folds.insert(key.clone(), q.clone());
        let s = Signal::Fb(name.to_string(), false);
        let pos = Sop(vec![vec![(Signal::Fold(key.clone()), true)]]);
        let neg = Sop(vec![q.clone()]);
        for (k, p) in self.folds.iter_mut() {
            if *k != key && p.iter().any(|(x, _)| x == &s) {
                let mut r: Vec<(Signal, bool)> = vec![];
                for (x, v) in p.iter() {
                    if x != &s {
                        r.push((x.clone(), *v));
                    } else if *v {
                        r.push((Signal::Fold(key.clone()), true));
                    } else {
                        r.extend(q.iter().cloned());
                    }
                }
                r.sort();
                r.dedup();
                *p = r;
            }
        }
        // the given XOR splits read the node as their cells do
        for (cell, (full, x)) in self.xor_given.iter_mut() {
            let reads = |f: &Sop| f.signals().contains(&s);
            if reads(full) || reads(&x.g) || reads(&x.gbar) || x.p.iter().any(|(y, _)| *y == s) {
                *full = full.substitute(&s, &pos, &neg).minimize();
                x.g = x.g.substitute(&s, &pos, &neg).minimize();
                x.gbar = x.gbar.substitute(&s, &pos, &neg).minimize();
                let ps = Sop(vec![x.p.clone()]).substitute(&s, &pos, &neg);
                match ps.0.as_slice() {
                    [one] => x.p = one.clone(),
                    // (the XOR's product no longer is one product: the split is dropped below)
                    _ => full.0.clear(),
                }
            }
            let _ = cell;
        }
        self.xor_given.retain(|_, (full, _)| !full.is_zero());
        for o in self.cells.iter_mut() {
            for f in [Some(&mut o.data), o.clk.as_mut(), o.ce.as_mut(), o.ar.as_mut(), o.ap.as_mut(), o.oe.as_mut()].into_iter().flatten() {
                if f.signals().contains(&s) {
                    *f = f.substitute(&s, &pos, &neg).minimize();
                }
            }
        }
        true
    }

    /// Toggle flip-flops read off the cover (spec F7.4, 2026-12-02): a D flip-flop whose data is
    /// `Q ⊕ T` as it stands (every product has `Q` or `!Q`, and the two halves are each other's
    /// complement), with `T` in fewer products than the data, becomes a T flip-flop with data
    /// `T`. Unlike the mapper's toggle mode (spec F11.4), which prices `T` on a cut's function,
    /// this keeps the nodes `T` reads: `D = Q ⊕ n` with `n` a node the late passes left (a
    /// carry) becomes `T = n`, one product. Returns the number converted.
    pub fn toggles_from_covers(&mut self) -> usize {
        const COMPLEMENT_CUBES: usize = 4096;
        let mut n = 0;
        for c in self.cells.iter_mut() {
            if c.storage != Storage::Dff || c.active_low || c.data.0.len() < 2 {
                continue;
            }
            let q = Signal::Fb(c.name.clone(), true);
            let mut t = Sop::zero();
            let mut h = Sop::zero();
            let mut all = true;
            for p in &c.data.0 {
                let rest: Vec<(Signal, bool)> = p.iter().filter(|(s, _)| *s != q).cloned().collect();
                match p.iter().find(|(s, _)| *s == q) {
                    Some((_, false)) => t.push(rest),
                    Some((_, true)) => h.push(rest),
                    None => all = false,
                }
            }
            if !all || t.0.is_empty() || h.0.is_empty() || t.0.len() >= c.data.0.len() {
                continue;
            }
            // h = !t: disjoint, and together everything
            if !t.and(&h).is_zero() || !t.or(&h).complement_within(COMPLEMENT_CUBES).is_some_and(|x| x.is_zero()) {
                continue;
            }
            c.storage = Storage::Tff;
            c.data = t.minimize();
            n += 1;
        }
        n
    }

    /// XOR operand absorption (spec F4.6b, ours, 2026-12-02): a cell whose data is the XOR (or
    /// XNOR) of a product `s` (one signal, or several: `s·!node + !s1·node + !s2·node + …`) with
    /// a buried combinatorial node that only this cell reads takes the node into its own
    /// macrocell: the node's products in the sum, the product on the XOR's product term
    /// (`f = node ⊕ s`). The node and its level of logic are gone; the cell needs one product
    /// term more than the node did. Not for T flip-flops (spec F2.8 row 6a).
    ///
    /// The cell's `data` becomes the full cover (`s·!node + !s·node`), which needs the node's
    /// complement (within 16,384 cubes and 1024 products; a node beyond that is left), and the split
    /// is recorded in [`Design::xor_given`] for the fitter. `keep`: nodes never absorbed. Returns
    /// the number of nodes absorbed.
    pub fn absorb_xor_nodes(&mut self, keep: &[String]) -> usize {
        // (a carry flat over 7 bits has 8 products and a complement of about 250: the cell's
        // cover is only the record of its function, the fitter builds the split)
        const COMPLEMENT_CUBES: usize = 1 << 14;
        const MAX_COVER: usize = 1024;
        let mut n = 0;
        while let Some((ci, ni, full, split)) = self.find_xor_absorption(keep, COMPLEMENT_CUBES, MAX_COVER) {
            let cname = self.cells[ci].name.clone();
            self.cells[ci].data = full.clone();
            self.xor_given.insert(cname, (full, split));
            self.cells.remove(ni);
            n += 1;
        }
        n
    }

    /// The next absorption of [`Design::absorb_xor_nodes`]: (cell, node, the cell's new cover, the split).
    fn find_xor_absorption(&self, keep: &[String], complement_cubes: usize, max_cover: usize) -> Option<(usize, usize, Sop, XorSplit)> {
        for (ci, c) in self.cells.iter().enumerate() {
            // (not a T flip-flop: no PT2 on its XOR, spec F2.8 row 6a)
            if c.storage == Storage::Tff || c.data.0.len() < 2 {
                continue;
            }
            // (candidates in the order of the cover's literals: with two nodes XOR-ed, which one
            // goes in decides the result; a 9-input parity 100 MHz or 90.9)
            let mut cands: Vec<Signal> = vec![];
            for (s, _) in c.data.0.iter().flatten() {
                if !cands.contains(s) {
                    cands.push(s.clone());
                }
            }
            for node_sig in cands {
                let Signal::Fb(name, false) = &node_sig else { continue };
                if keep.contains(name) || name == &c.name {
                    continue;
                }
                // f = P ⊕ N, P one product and N the node or its complement: the product
                // `P·!N` and one product `!l·N` for every literal l of P
                let Some((prod, negated)) = product_xor_signal(&c.data, &node_sig) else { continue };
                let Some(ni) = self.cell_index(name) else { continue };
                let node = &self.cells[ni];
                if node.is_output
                    || node.storage != Storage::Comb
                    || node.pin.is_some()
                    || node.oe.is_some()
                    || node.node.is_some_and(|k| k != 0)
                    || node.data.is_zero()
                    || node.data.is_one()
                    || node.inputs().contains(&node_sig)
                {
                    continue;
                }
                // only this cell reads the node, and only in its data
                let read_elsewhere = self.cells.iter().enumerate().any(|(j, o)| {
                    let fs = [o.clk.as_ref(), o.ce.as_ref(), o.ar.as_ref(), o.ap.as_ref(), o.oe.as_ref()];
                    fs.into_iter().flatten().any(|f| f.signals().contains(&node_sig)) || (j != ci && o.data.signals().contains(&node_sig))
                }) || self.folds.values().any(|p| p.iter().any(|(s, _)| *s == node_sig));
                if read_elsewhere {
                    continue;
                }
                let g = node.data.minimize();
                let Some(gbar) = g.complement_within(complement_cubes) else { continue };
                if g.0.len() + gbar.0.len() > max_cover {
                    continue;
                }
                // N = g ⊕ k with k = active_low ⊕ negated: f = P ⊕ g ⊕ k. A one-literal P takes
                // k as its polarity; a longer product cannot, there the sum is the complement
                let k = node.active_low ^ negated;
                let (prod, g, gbar) = match (k, prod.len()) {
                    (false, _) => (prod, g, gbar),
                    (true, 1) => (vec![(prod[0].0.clone(), !prod[0].1)], g, gbar),
                    (true, _) => (prod, gbar, g),
                };
                if g.0.len() + 1 > crate::capacity::MAX_CHAIN_PTS {
                    continue;
                }
                // P true -> !g, P false (one of its literals false) -> g
                let not_p = Sop(prod.iter().map(|(s, v)| vec![(s.clone(), !v)]).collect());
                let full = Sop(vec![prod.clone()]).and(&gbar).or(&not_p.and(&g));
                if full.signals().len() > 40 {
                    continue;
                }
                return Some((ci, ni, full, XorSplit { p: prod, g, gbar }));
            }
        }
        None
    }

    pub fn legalize_special_functions(&mut self) {
        self.legalize_special_functions_with(false)
    }

    /// Special functions flattened into the nodes they read (spec F11.4a): a clock enable,
    /// reset, preset or output enable that reads combinatorial nodes takes their functions
    /// into its own when it then stays in place without a macrocell: one product, or the
    /// complement of one (a foldback), or for a reset two products with a single literal (the
    /// places [`Self::legalize_special_functions_with`] accepts). Otherwise it is left as it is.
    /// A node read by nothing else then goes with the dead cells. `keep`: nodes not to look
    /// into (kept by the design or by number). Returns the number of functions flattened.
    ///
    /// The mapper covers the data functions; a special function's inputs are signals that have
    /// to exist. Without this a decoded condition (`sel == 2`, as Yosys writes a `case`) stays a
    /// macrocell for an enable that is one product of the select pins.
    pub fn inline_special_nodes(&mut self, keep: &[String]) -> usize {
        /// Products an expansion may reach before the function is left alone.
        const RAW: usize = 64;
        let node_of: BTreeMap<String, (Sop, bool)> = self
            .cells
            .iter()
            .filter(|c| c.storage == Storage::Comb && !c.is_output && c.node.is_none() && !keep.contains(&c.name))
            .map(|c| (c.name.clone(), (c.data.clone(), c.active_low)))
            .collect();
        if node_of.is_empty() {
            return 0;
        }
        let flat = |f: &Sop| -> Option<Sop> {
            let mut g = f.clone();
            // (nodes of nodes: until none is left, within a few rounds)
            for _ in 0..8 {
                let Some(n) = g.signals().into_iter().find_map(|s| match &s {
                    Signal::Fb(n, false) if node_of.contains_key(n) => Some((s.clone(), n.clone())),
                    _ => None,
                }) else {
                    return Some(g);
                };
                let (data, low) = &node_of[&n.1];
                let comp = data.complement_within(RAW * 4)?;
                let (pos, neg) = if *low { (&comp, data) } else { (data, &comp) };
                g = g.substitute(&n.0, pos, neg);
                if g.0.len() > RAW {
                    return None;
                }
                g = g.minimize();
            }
            None
        };
        let mut made = 0;
        for c in self.cells.iter_mut() {
            for (tag, slot) in [("CE", &mut c.ce), ("AR", &mut c.ar), ("AP", &mut c.ap), ("OE", &mut c.oe)] {
                let Some(f) = slot.as_ref() else { continue };
                if !f.signals().iter().any(|s| matches!(s, Signal::Fb(n, false) if node_of.contains_key(n))) {
                    continue;
                }
                let Some(g) = flat(f) else { continue };
                let lits = g.0.iter().filter(|p| p.len() == 1).count();
                let fits = g.0.len() <= 1
                    || g.complement_within(RAW).is_some_and(|k| k.0.len() == 1)
                    || (tag == "AR" && g.0.len() == 2 && lits >= 1);
                if fits {
                    *slot = Some(g);
                    made += 1;
                }
            }
        }
        made
    }

    /// As [`Self::legalize_special_functions`]; with `fold_ok`, functions of up to 15 products
    /// stay in place for the fitter's two-level foldback (NAND of NANDs, `fit::one_product`).
    pub fn legalize_special_functions_with(&mut self, fold_ok: bool) {
        let mut extra: Vec<Cell> = vec![];
        // identical functions share one node (e.g. the clock enable of every bit of a shift
        // register): key = the minimised cover
        let mut shared: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
        for c in self.cells.iter_mut() {
            let name = c.name.clone();
            for (tag, slot) in [("C", &mut c.clk), ("CE", &mut c.ce), ("AR", &mut c.ar), ("AP", &mut c.ap), ("OE", &mut c.oe)] {
                let Some(f) = slot.as_ref() else { continue };
                if f.0.len() <= 1 || f.is_one() {
                    continue;
                }
                let m = f.minimize();
                // AR may additionally use one single-literal product (global clear)
                let lits = m.0.iter().filter(|p| p.len() == 1).count();
                let comp = m.complement();
                let neg_fold = comp.0.iter().flatten().any(|(s, p)| !p && matches!(s, Signal::Fold(_)));
                let fits = m.0.len() == 1
                    || (comp.0.len() == 1 && !neg_fold)
                    || (tag == "AR" && m.0.len() == 2 && lits >= 1)
                    || (fold_ok && m.0.len() <= 15);
                if fits {
                    *slot = Some(m);
                    continue;
                }
                let key = format!("{m:?}");
                let n = match shared.get(&key) {
                    Some(n) => n.clone(),
                    None => {
                        let n = format!("{name}_{tag}$");
                        let mut node = Cell::new(&n);
                        node.data = m;
                        extra.push(node);
                        shared.insert(key, n.clone());
                        n
                    }
                };
                *slot = Some(Sop(vec![vec![(Signal::Fb(n, false), true)]]));
            }
        }
        // these helper nodes must not be collapsed again: give them a marker node number 0
        for mut n in extra {
            n.node = Some(0);
            self.cells.push(n);
        }
    }

    /// Move all but the first few products of a cell's sum into a new buried node `<cell>_SUM$n`
    /// and OR in its feedback (used when the cascade neighbour is not free). Returns None if the
    /// cell cannot be split.
    pub fn split_sum(&mut self, name: &str) -> Option<()> {
        self.split_sum_keeping(name, 5)
    }

    /// Build the sum of cell `name` from buried combinatorial nodes of at most `group` product terms
    /// each (`<name>_SUM$k`, in cover order), the cell ORing their feedbacks; its polarity and
    /// special functions stay. `None` if the sum has no more than `group` terms.
    pub fn split_wide_sum(&mut self, name: &str, group: usize) -> Option<()> {
        let i = self.cell_index(name)?;
        if self.cells[i].data.0.len() <= group.max(1) {
            return None;
        }
        let chunks: Vec<Vec<Vec<(Signal, bool)>>> = self.cells[i].data.0.chunks(group.max(1)).map(|c| c.to_vec()).collect();
        let mut fbs = vec![];
        let mut k = 0;
        for chunk in chunks {
            let n = loop {
                let n = format!("{name}_SUM${k}");
                k += 1;
                if self.cell_index(&n).is_none() {
                    break n;
                }
            };
            let mut node = Cell::new(&n);
            node.data = Sop(chunk);
            node.node = Some(0);
            fbs.push(vec![(Signal::Fb(n, false), true)]);
            self.cells.push(node);
        }
        self.cells[i].data = Sop(fbs);
        Some(())
    }

    /// [`Design::split_sum`], the cell keeping up to `room` PTs (its special functions and the
    /// node's feedback product included).
    pub fn split_sum_keeping(&mut self, name: &str, room: usize) -> Option<()> {
        let i = self.cell_index(name)?;
        let c = &self.cells[i];
        let specials = [&c.clk, &c.ce, &c.ar, &c.ap, &c.oe].iter().filter(|x| x.is_some()).count();
        let keep = room.saturating_sub(specials + 1).max(1);
        let target = if c.active_low { c.data.complement() } else { c.data.clone() };
        if target.0.len() <= keep {
            return None;
        }
        let n = (0..).map(|k| format!("{name}_SUM${k}")).find(|n| self.cell_index(n).is_none()).unwrap();
        let mut node = Cell::new(&n);
        node.data = Sop(target.0[keep..].to_vec());
        node.node = Some(0);
        let mut data = Sop(target.0[..keep].to_vec());
        data.push(vec![(Signal::Fb(n.clone(), false), true)]);
        let c = &mut self.cells[i];
        c.data = data;
        c.active_low = false;
        self.cells.push(node);
        Some(())
    }

    /// Collapse purely combinatorial buried nodes into their readers (what the vendor fitter does
    /// by default), unless they carry a node-number constraint.
    pub fn collapse_comb_nodes(&mut self) {
        // A node is kept (node number 0) when collapsing it would give a reader more distinct
        // inputs than a block's UIM delivers (40): that function could never be placed, and
        // complementing it explodes. Within that bound this is the vendor's full collapse.
        const MAX_SUPPORT: usize = 40;
        loop {
            // a node read by a foldback product can only be inlined there if each polarity the
            // products use is a single product (a product cannot absorb a sum)
            let fold_ok = |c: &Cell| {
                let refs: Vec<bool> = self
                    .folds
                    .values()
                    .flatten()
                    .filter_map(|(s, v)| match s {
                        Signal::Fb(m, false) if *m == c.name => Some(*v),
                        _ => None,
                    })
                    .collect();
                // (no foldback reads it: nothing to check, and its covers may be costly)
                if refs.is_empty() {
                    return true;
                }
                let (f, fnot) =
                    if c.active_low { (c.data.complement(), c.data.minimize()) } else { (c.data.minimize(), c.data.complement()) };
                refs.iter().all(|&v| if v { f.0.len() == 1 } else { fnot.0.len() == 1 })
            };
            let Some(i) = self
                .cells
                .iter()
                .position(|c| !c.is_output && c.storage == Storage::Comb && c.node.is_none() && c.oe.is_none() && fold_ok(c))
            else {
                return;
            };
            let s = Signal::Fb(self.cells[i].name.clone(), false);
            let node_in: Vec<Signal> = self.cells[i].inputs();
            let too_wide = self.cells.iter().enumerate().any(|(j, o)| {
                if j == i {
                    return false;
                }
                let ins = o.inputs();
                if !ins.contains(&s) {
                    return false;
                }
                let mut u: Vec<&Signal> = ins.iter().filter(|x| **x != s).chain(node_in.iter()).collect();
                u.sort();
                u.dedup();
                u.len() > MAX_SUPPORT
            });
            // a node that reads itself is a loop (an SR latch built from logic, `roll = START # roll &
            // !DONE` in the WinCUPL sample `roulette`): it has to stay a macrocell whose feedback
            // closes the loop, as the vendor keeps it; a loop through several nodes reaches this
            // case once the others are collapsed into one
            if too_wide || node_in.len() > MAX_SUPPORT || node_in.contains(&s) {
                self.cells[i].node = Some(0);
                continue;
            }
            // each polarity only where a reader (a cell or a foldback product) reads it, and the
            // complement within a bound: a node whose complement passes it could not be inlined
            // anyway (the readers' covers would explode, below), and computing it took a minute
            // on a 16-bit equality after an XOR network (`crc16`, 2026-12-02)
            const COMPLEMENT_CUBES: usize = 16_384;
            let reads = |pos: bool| {
                let hit = |x: &Sop| x.0.iter().any(|p| p.iter().any(|(g, v)| *g == s && *v == pos));
                self.cells.iter().enumerate().any(|(j, o)| {
                    j != i
                        && [Some(&o.data), o.clk.as_ref(), o.ce.as_ref(), o.ar.as_ref(), o.ap.as_ref(), o.oe.as_ref()]
                            .into_iter()
                            .flatten()
                            .any(hit)
                }) || self.folds.values().any(|p| p.iter().any(|(g, v)| *g == s && *v == pos))
            };
            let polarities = {
                let c = &self.cells[i];
                let other = |need: bool| if need { c.data.complement_within(COMPLEMENT_CUBES) } else { Some(Sop::zero()) };
                let given = |need: bool| if need { c.data.minimize() } else { Sop::zero() };
                if c.active_low {
                    other(reads(true)).map(|f| (f, given(reads(false))))
                } else {
                    other(reads(false)).map(|fnot| (given(reads(true)), fnot))
                }
            };
            let Some((f, fnot)) = polarities else {
                self.cells[i].node = Some(0);
                continue;
            };
            // nor when the readers' covers would explode (an XOR tree: 2^(n-1) products): no
            // macrocell with its cascades holds more than ~80 products, so such a collapse can
            // never be placed, and computing it hangs (16-input parity, 2026-11-25)
            const MAX_PRODUCTS: usize = 256;
            let explodes = self.cells.iter().enumerate().any(|(j, o)| {
                j != i
                    && [Some(&o.data), o.clk.as_ref(), o.ce.as_ref(), o.ar.as_ref(), o.ap.as_ref(), o.oe.as_ref()]
                        .into_iter()
                        .flatten()
                        .any(|x| {
                            let est: usize =
                                x.0.iter()
                                    .map(|p| match p.iter().find(|(y, _)| y == &s) {
                                        Some((_, true)) => f.0.len(),
                                        Some((_, false)) => fnot.0.len(),
                                        None => 1,
                                    })
                                    .sum();
                            est > MAX_PRODUCTS
                        })
            });
            if explodes {
                self.cells[i].node = Some(0);
                continue;
            }
            self.cells.remove(i);
            // inline into foldback products (single products, checked above)
            for p in self.folds.values_mut() {
                if p.iter().any(|(x, _)| x == &s) {
                    let mut q: Vec<(Signal, bool)> = vec![];
                    for (x, v) in p.iter() {
                        if x != &s {
                            q.push((x.clone(), *v));
                        } else {
                            q.extend((if *v { &f } else { &fnot }).0[0].iter().cloned());
                        }
                    }
                    q.sort();
                    q.dedup();
                    *p = q;
                }
            }
            for other in self.cells.iter_mut() {
                let sub = |x: &Sop| x.substitute(&s, &f, &fnot);
                other.data = sub(&other.data);
                for slot in [&mut other.clk, &mut other.ce, &mut other.ar, &mut other.ap, &mut other.oe] {
                    if let Some(x) = slot.as_mut() {
                        *x = sub(x);
                    }
                }
            }
        }
    }
}

/// The general XOR decomposition search of [`Design::find_xor_splits`] for one cover (spec F4.6b),
/// memoised per thread: it depends only on the cover and the cell's polarity, and every strategy's
/// `fit_design` runs it again on the same cells.
fn general_xor_split(data: &Sop, active_low: bool) -> Option<XorSplit> {
    thread_local! {
        static SPLITS: std::cell::RefCell<rustc_hash::FxHashMap<(Sop, bool), Option<XorSplit>>> = Default::default();
    }
    let key = (data.clone(), active_low);
    if let Some(r) = SPLITS.with(|m| m.borrow().get(&key).cloned()) {
        return r;
    }
    let r = (|| {
        let f = data;
        let fbar = f.complement();
        let target_len = |x: &XorSplit| if active_low { x.gbar.0.len() } else { x.g.0.len() };
        let plain = f.0.len().min(fbar.0.len().max(1));
        if plain < 3 {
            return None;
        }
        let mut cands: Vec<Vec<(Signal, bool)>> = vec![];
        for s in f.signals() {
            cands.push(vec![(s.clone(), true)]);
        }
        for p in f.0.iter().chain(fbar.0.iter()).take(24) {
            if p.len() > 1 && !cands.contains(p) {
                cands.push(p.clone());
            }
        }
        let mut best: Option<(usize, XorSplit)> = None;
        for p in cands {
            let ps = Sop(vec![p.clone()]);
            let pbar = ps.complement();
            let g = f.and(&pbar).or(&fbar.and(&ps)).minimize();
            if g.is_zero() || g.is_one() {
                continue;
            }
            let gbar = g.complement();
            let x = XorSplit { p, g, gbar };
            let cost = 1 + target_len(&x);
            if cost < plain && best.as_ref().map_or(true, |(b, _)| cost < *b) {
                best = Some((cost, x));
            }
        }
        best.map(|(_, x)| x)
    })();
    SPLITS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 1 << 14 {
            m.clear();
        }
        m.insert(key, r.clone());
    });
    r
}

/// `f` = XOR/XNOR of two literals (two products of the same two signals, both literals
/// complemented between them): `f = A ⊕ B ⊕ a ⊕ b ⊕ 1` for the first product `(A=a)(B=b)`,
/// split as `g = A`, `p = B` (positive unless the literals' polarities are equal).
fn two_literal_xor(f: &Sop) -> Option<XorSplit> {
    let [p, q] = f.0.as_slice() else { return None };
    let ([(a, pa), (b, pb)], [(a2, qa), (b2, qb)]) = (p.as_slice(), q.as_slice()) else { return None };
    if a != a2 || b != b2 || pa == qa || pb == qb {
        return None;
    }
    let g = Sop(vec![vec![(a.clone(), true)]]);
    let gbar = Sop(vec![vec![(a.clone(), false)]]);
    Some(XorSplit { p: vec![(b.clone(), pa != pb)], g, gbar })
}

/// `f = P ⊕ n` (returns `(P, false)`) or `f = P ⊕ !n` (`(P, true)`) for a signal `n` and one
/// product `P` that does not read it, as the cover stands: the product `P·!n` and one product
/// `!l·n` for every literal `l` of `P` (a two-literal XOR or XNOR when `P` is one literal).
fn product_xor_signal(f: &Sop, n: &Signal) -> Option<(Vec<(Signal, bool)>, bool)> {
    for negated in [false, true] {
        // with (n, negated): the product P; with (n, !negated): the single literals
        let mut big: Vec<Vec<(Signal, bool)>> = vec![];
        let mut small: Vec<(Signal, bool)> = vec![];
        let mut ok = true;
        for p in &f.0 {
            let rest: Vec<(Signal, bool)> = p.iter().filter(|(s, _)| s != n).cloned().collect();
            match p.iter().find(|(s, _)| s == n) {
                Some((_, v)) if *v == negated => big.push(rest),
                Some(_) if rest.len() == 1 => small.push(rest[0].clone()),
                _ => ok = false,
            }
        }
        let [prod] = big.as_slice() else { continue };
        if !ok || prod.is_empty() || small.len() != prod.len() || !prod.iter().all(|(s, v)| small.contains(&(s.clone(), !v))) {
            continue;
        }
        return Some((prod.clone(), negated));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(n: &str, v: bool) -> (Signal, bool) {
        (Signal::Pad(n.into()), v)
    }
    fn cell(name: &str, storage: Storage, data: Sop) -> Cell {
        Cell { storage, data, is_output: storage != Storage::Comb, ..Cell::new(name) }
    }
    fn eval(f: &Sop, v: &dyn Fn(&Signal) -> bool) -> bool {
        f.0.iter().any(|p| p.iter().all(|(s, pos)| v(s) == *pos))
    }

    /// XOR operand absorption (spec F4.6b): `t <= b ⊕ n` (a D flip-flop) with
    /// `n = a·c + d·e + !a·!d`, read by nobody else. The node goes into the cell: its three
    /// products as the sum, `b` on the XOR term; the cell's cover is the same function, for all
    /// 32 input values; an XNOR and an inverted node give the other polarity of `b`.
    #[test]
    fn xor_operand_absorbed() {
        let n_data =
            Sop(vec![vec![pad("a", true), pad("c", true)], vec![pad("d", true), pad("e", true)], vec![pad("a", false), pad("d", false)]]);
        let nlit = |v: bool| (Signal::Fb("n".into(), false), v);
        for (xnor, active_low) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut d = Design::default();
            d.cells.push(Cell { node: Some(0), active_low, ..cell("n", Storage::Comb, n_data.clone()) });
            let t = Sop(vec![vec![pad("b", true), nlit(xnor)], vec![pad("b", false), nlit(!xnor)]]);
            d.cells.push(cell("t", Storage::Dff, t.clone()));
            let before = d.clone();
            assert_eq!(d.absorb_xor_nodes(&[]), 1);
            assert_eq!(d.cells.len(), 1);
            let (full, x) = &d.xor_given["t"];
            assert_eq!(full, &d.cells[0].data);
            assert_eq!(x.g.0.len(), 3);
            assert_eq!(x.p, vec![pad("b", !(xnor ^ active_low))]);
            for m in 0u32..32 {
                let val = |s: &Signal| match s {
                    Signal::Pad(k) => m >> (k.as_bytes()[0] - b'a') & 1 == 1,
                    Signal::Fb(_, _) => {
                        eval(&before.cells[0].data, &|s| matches!(s, Signal::Pad(k) if m >> (k.as_bytes()[0] - b'a') & 1 == 1))
                            != active_low
                    }
                    _ => unreachable!(),
                };
                let want = eval(&t, &val);
                assert_eq!(eval(&d.cells[0].data, &val), want, "cover, inputs {m:05b}");
                // the split: g ⊕ p
                let p = x.p.iter().all(|(s, pos)| val(s) == *pos);
                assert_eq!(eval(&x.g, &val) != p, want, "split, inputs {m:05b}");
                assert_eq!(eval(&x.gbar, &val), !eval(&x.g, &val));
            }
            // found again by the fitter's pass, and dropped when the cell changes
            d.find_xor_splits(true, true);
            assert!(d.xor.contains_key("t"));
            d.cells[0].data = Sop(vec![vec![pad("b", true)]]);
            d.find_xor_splits(true, true);
            assert!(!d.xor.contains_key("t"));
        }
        // a D flip-flop that is Q ⊕ b ⊕ n as its cover stands becomes a T flip-flop with
        // T = b ⊕ n; and a T flip-flop takes nothing in: its Q has the XOR input PT2 would use
        // (spec F2.8 row 6a), so it is neither given an operand nor split
        let mut d = Design::default();
        d.cells.push(Cell { node: Some(0), ..cell("n", Storage::Comb, n_data.clone()) });
        let ql = |v: bool| (Signal::Fb("t".into(), true), v);
        let mut x3 = Sop::zero();
        for m in 0u32..8 {
            if m.count_ones() % 2 == 1 {
                x3.push(vec![ql(m & 1 == 1), pad("b", m & 2 == 2), nlit(m & 4 == 4)]);
            }
        }
        d.cells.push(cell("t", Storage::Dff, x3));
        assert_eq!(d.toggles_from_covers(), 1);
        assert_eq!((d.cells[1].storage, d.cells[1].data.0.len()), (Storage::Tff, 2));
        assert_eq!(d.absorb_xor_nodes(&[]), 0);
        let parity = |names: &str| {
            Sop((0u32..8)
                .filter(|m| m.count_ones() % 2 == 1)
                .map(|m| names.chars().enumerate().map(|(i, k)| pad(&k.to_string(), m >> i & 1 == 1)).collect())
                .collect())
        };
        d.cells[1].data = parity("abc");
        d.find_xor_splits(true, true);
        assert!(d.xor.is_empty());
        d.cells[1].storage = Storage::Dff;
        d.find_xor_splits(true, true);
        assert!(d.xor.contains_key("t"));
        // a product on the XOR term: u = (b·f) ⊕ n as b·f·!n + !b·n + !f·n
        let mut d = Design::default();
        d.cells.push(Cell { node: Some(0), ..cell("n", Storage::Comb, n_data.clone()) });
        let u = Sop(vec![
            vec![pad("b", true), pad("f", false), nlit(false)],
            vec![pad("b", false), nlit(true)],
            vec![pad("f", true), nlit(true)],
        ]);
        d.cells.push(cell("u", Storage::Dff, u.clone()));
        assert_eq!(d.absorb_xor_nodes(&[]), 1);
        let (full, x) = &d.xor_given["u"];
        assert_eq!((x.p.clone(), x.g.0.len()), (vec![pad("b", true), pad("f", false)], 3));
        for m in 0u32..64 {
            let val = |s: &Signal| matches!(s, Signal::Pad(k) if m >> (k.as_bytes()[0] - b'a') & 1 == 1);
            let n = eval(&n_data, &val);
            let want = (val(&Signal::Pad("b".into())) && !val(&Signal::Pad("f".into()))) != n;
            assert_eq!(eval(full, &val), want, "product on the XOR term, inputs {m:06b}");
            assert_eq!(eval(&x.g, &val), n);
            assert_eq!(eval(&x.gbar, &val), !n);
        }
        // a node with a second reader stays
        let mut d = Design::default();
        d.cells.push(Cell { node: Some(0), ..cell("n", Storage::Comb, n_data.clone()) });
        d.cells.push(cell("t", Storage::Dff, Sop(vec![vec![pad("b", true), nlit(false)], vec![pad("b", false), nlit(true)]])));
        d.cells.push(cell("u", Storage::Dff, Sop(vec![vec![nlit(true)]])));
        assert_eq!(d.absorb_xor_nodes(&[]), 0);
    }
}
