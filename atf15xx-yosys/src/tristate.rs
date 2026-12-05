//! Tri-state drivers made regular (spec F7.4.2a): after this pass every tri-state port bit has one
//! `$_TBUF_` on it and no other tri-state driver is left, whatever shape the Verilog had.
//!
//! The device has one tri-state buffer per pin and none inside, so a tri-state value is a pair
//! (data, enable) that has to reach a pin. Yosys's `tribuf` turns `en ? d : 'z` into a
//! `$tribuf` and stops there; what the pass adds:
//!
//! * **several drivers on one net** (`assign d = rd0 ? r0 : 'z; assign d = rd1 ? r1 : 'z;`): the
//!   net is enabled when any driver is, and carries the OR of the enabled drivers' data (the
//!   value of the one driver that is on; two that are on at once and disagree are a conflict in
//!   the source, which simulates as X);
//! * **a multiplexer of tri-state values** (`s0 ? a : s1 ? b : 'z`, or `always @*` with a `'z`
//!   branch behind another branch): data and enable are each selected by the multiplexer, a
//!   plain input counting as always enabled;
//! * **a tri-state net without a pin** (an internal bus): the device has no such thing; its
//!   readers get the data (`'z` reads as a don't-care, as in synthesis elsewhere);
//! * **a tri-state port read by the design**, `inout` or `output`: its readers keep reading
//!   the pin (the importer's rule for a tri-state port, spec F7.4.2 item 3);
//! * **a plain assignment** (`assign y = x;`, kept by the flow as a cell [`BUF`]: Yosys makes
//!   one net of its two sides): a driver of `y` that hands on `x`'s data and enable. Where `x`
//!   is a pin, it drives `y` always, with the pin's level: `assign y = io;` puts the level of
//!   the pin `io` on the pin `y`, which is not released with `io` (a buffer of its own on
//!   `y`, always enabled, that reads `io`).
//!
//! Works on the netlist as Yosys writes it, before the word-level lowering and the importer:
//! `$_TBUF_` and `$tribuf` drivers, `$_MUX_` and `$mux` multiplexers (bit by bit), [`BUF`]
//! cells. The logic it adds is fine cells (`$_AND_`, `$_OR_`, `$_MUX_`); no [`BUF`] is left.

use crate::ynet::{Bit, Cell, Module, Netlist};
use std::collections::{BTreeMap, BTreeSet};

/// The cell the flow keeps of a plain assignment onto an output port (`insbuf -buf` in the
/// flow's first Yosys step): `Y` is driven with `A`.
pub const BUF: &str = "atf15xx_buf";

/// A multiplexer bit: `Y = S ? B : A`, and the cell it is part of.
#[derive(Clone)]
struct MuxBit {
    a: Bit,
    b: Bit,
    s: Bit,
}

struct Pass<'m> {
    m: &'m mut Module,
    next_net: u64,
    next_cell: usize,
    /// net -> its tri-state drivers `(data, enable)`
    tbufs: BTreeMap<Bit, Vec<(Bit, Bit)>>,
    /// net -> the right-hand sides of the plain assignments onto it
    bufs: BTreeMap<Bit, Vec<Bit>>,
    muxes: BTreeMap<Bit, MuxBit>,
    /// net -> (data, enable) once built; `None` while being built (a loop)
    pairs: BTreeMap<Bit, Option<(Bit, Bit)>>,
    tri: BTreeMap<Bit, bool>,
    /// the output and inout port bits
    ports: BTreeSet<Bit>,
}

fn one() -> Bit {
    Bit::Const('1')
}

impl Pass<'_> {
    fn net(&mut self) -> Bit {
        self.next_net += 1;
        Bit::Net(self.next_net)
    }

    fn gate(&mut self, ty: &str, ins: &[(&str, Bit)]) -> Bit {
        let y = self.net();
        let mut c = Cell { ty: ty.to_string(), ..Default::default() };
        let mut dirs = BTreeMap::new();
        for (p, b) in ins {
            c.connections.insert(p.to_string(), vec![b.clone()]);
            dirs.insert(p.to_string(), "input".to_string());
        }
        c.connections.insert("Y".into(), vec![y.clone()]);
        dirs.insert("Y".into(), "output".into());
        c.port_directions = Some(dirs);
        self.next_cell += 1;
        self.m.cells.insert(format!("$atf15xx$tristate${}", self.next_cell), c);
        y
    }

    fn or(&mut self, a: Bit, b: Bit) -> Bit {
        match (&a, &b) {
            (Bit::Const('1'), _) | (_, Bit::Const('1')) => one(),
            (Bit::Const('0'), _) => b,
            (_, Bit::Const('0')) => a,
            _ if a == b => a,
            _ => self.gate("$_OR_", &[("A", a), ("B", b)]),
        }
    }

    fn and(&mut self, a: Bit, b: Bit) -> Bit {
        match (&a, &b) {
            (Bit::Const('0'), _) | (_, Bit::Const('0')) => Bit::Const('0'),
            (Bit::Const('1'), _) => b,
            (_, Bit::Const('1')) => a,
            _ if a == b => a,
            _ => self.gate("$_AND_", &[("A", a), ("B", b)]),
        }
    }

    fn mux(&mut self, a: Bit, b: Bit, s: Bit) -> Bit {
        if a == b {
            return a;
        }
        match &s {
            Bit::Const('1') => b,
            Bit::Const(_) => a,
            _ => self.gate("$_MUX_", &[("A", a), ("B", b), ("S", s)]),
        }
    }

    /// Does the net carry a tri-state value (a tri-state driver, or a multiplexer of one)?
    fn is_tri(&mut self, n: &Bit) -> bool {
        if let Some(&t) = self.tri.get(n) {
            return t;
        }
        // (a loop through multiplexers is not tri-state by itself)
        self.tri.insert(n.clone(), false);
        let assigned = self.bufs.get(n).cloned().unwrap_or_default();
        let t = self.tbufs.contains_key(n)
            || assigned.iter().any(|a| self.carries(a))
            || match self.muxes.get(n).cloned() {
                Some(x) => self.carries(&x.a) || self.carries(&x.b),
                None => false,
            };
        self.tri.insert(n.clone(), t);
        t
    }

    /// Does the net hand a tri-state value on to what reads it? A tri-state net does, unless
    /// it is a port: what reads a pin reads its level.
    fn carries(&mut self, n: &Bit) -> bool {
        !self.ports.contains(n) && self.is_tri(n)
    }

    /// The data of a net as an input: its own value (a port's: the pin), or a tri-state net's data.
    fn data(&mut self, n: &Bit) -> Result<Bit, String> {
        if self.carries(n) {
            Ok(self.pair(n)?.0)
        } else {
            Ok(n.clone())
        }
    }

    /// (data, enable) of a tri-state net.
    fn pair(&mut self, n: &Bit) -> Result<(Bit, Bit), String> {
        match self.pairs.get(n) {
            Some(Some(p)) => return Ok(p.clone()),
            Some(None) => return Err("a tri-state value that depends on itself".into()),
            None => {}
        }
        self.pairs.insert(n.clone(), None);
        let mut drivers: Vec<(Bit, Bit)> = vec![];
        for (a, e) in self.tbufs.get(n).cloned().unwrap_or_default() {
            drivers.push((self.data(&a)?, e));
        }
        for a in self.bufs.get(n).cloned().unwrap_or_default() {
            // an assignment hands a tri-state value on; a pin's level (or a plain value) it
            // drives always
            drivers.push(if self.carries(&a) { self.pair(&a)? } else { (a, one()) });
        }
        let p = if drivers.len() == 1 {
            drivers.remove(0)
        } else if !drivers.is_empty() {
            if drivers.iter().any(|(_, e)| *e == one()) {
                return Err(format!("net {n:?} has a tri-state driver and a driver that is always on"));
            }
            let (mut d, mut en) = (Bit::Const('0'), Bit::Const('0'));
            for (a, e) in drivers {
                let term = self.and(e.clone(), a);
                d = self.or(d, term);
                en = self.or(en, e);
            }
            (d, en)
        } else if let Some(x) = self.muxes.get(n).cloned() {
            let (da, db) = (self.data(&x.a)?, self.data(&x.b)?);
            let ea = if self.carries(&x.a) { self.pair(&x.a)?.1 } else { one() };
            let eb = if self.carries(&x.b) { self.pair(&x.b)?.1 } else { one() };
            (self.mux(da, db, x.s.clone()), self.mux(ea, eb, x.s))
        } else {
            (n.clone(), one())
        };
        self.pairs.insert(n.clone(), Some(p.clone()));
        Ok(p)
    }
}

/// Make the tri-state drivers of every module regular (see the module's text). Returns the
/// number of port bits whose driver was rebuilt and of internal tri-state nets turned to logic.
pub fn normalize(n: &mut Netlist) -> Result<(usize, usize), String> {
    let mut total = (0, 0);
    for (name, m) in n.modules.iter_mut() {
        let (p, i) = normalize_module(m).map_err(|e| format!("module {name}: {e}"))?;
        total = (total.0 + p, total.1 + i);
    }
    Ok(total)
}

fn bits_of<'c>(c: &'c Cell, p: &str) -> &'c [Bit] {
    c.port(p)
}

pub fn normalize_module(m: &mut Module) -> Result<(usize, usize), String> {
    // the drivers and multiplexers as they are
    let mut tbufs: BTreeMap<Bit, Vec<(Bit, Bit)>> = BTreeMap::new();
    let mut bufs: BTreeMap<Bit, Vec<Bit>> = BTreeMap::new();
    let mut muxes: BTreeMap<Bit, MuxBit> = BTreeMap::new();
    let mut other_driver: BTreeSet<Bit> = BTreeSet::new();
    // how many cell inputs read each net
    let mut readers: BTreeMap<Bit, usize> = BTreeMap::new();
    let mut max_net = 0u64;
    for c in m.cells.values() {
        for (p, bs) in &c.connections {
            let output = match &c.port_directions {
                Some(d) => d.get(p).is_some_and(|d| d == "output"),
                None => p == "Y",
            };
            for b in bs {
                if let Bit::Net(k) = b {
                    max_net = max_net.max(*k);
                    if !output {
                        *readers.entry(b.clone()).or_default() += 1;
                    }
                }
            }
        }
        match c.ty.as_str() {
            BUF => {
                let (Some(a), Some(y)) = (bits_of(c, "A").first(), bits_of(c, "Y").first()) else {
                    return Err("an assignment cell without its two ends".into());
                };
                bufs.entry(y.clone()).or_default().push(a.clone());
            }
            "$_TBUF_" | "$tribuf" => {
                let en_port = if c.ty == "$tribuf" { "EN" } else { "E" };
                let (a, e, y) = (bits_of(c, "A"), bits_of(c, en_port), bits_of(c, "Y"));
                let Some(e) = e.first() else { return Err("a tri-state buffer without an enable".into()) };
                for (a, y) in a.iter().zip(y) {
                    tbufs.entry(y.clone()).or_default().push((a.clone(), e.clone()));
                }
            }
            "$_MUX_" | "$mux" => {
                let (a, b, s, y) = (bits_of(c, "A"), bits_of(c, "B"), bits_of(c, "S"), bits_of(c, "Y"));
                let Some(s) = s.first() else { continue };
                for ((a, b), y) in a.iter().zip(b).zip(y) {
                    muxes.insert(y.clone(), MuxBit { a: a.clone(), b: b.clone(), s: s.clone() });
                }
            }
            _ => {
                if let Some(dirs) = &c.port_directions {
                    for (p, d) in dirs {
                        if d == "output" {
                            other_driver.extend(c.port(p).iter().filter(|b| matches!(b, Bit::Net(_))).cloned());
                        }
                    }
                }
            }
        }
    }
    for b in m.netnames.values().flat_map(|n| &n.bits).chain(m.ports.iter().flatten().flat_map(|(_, p)| &p.bits)) {
        if let Bit::Net(k) = b {
            max_net = max_net.max(*k);
        }
    }
    if tbufs.is_empty() {
        return Ok((0, 0));
    }
    for n in tbufs.keys() {
        if other_driver.contains(n) || muxes.contains_key(n) {
            return Err(format!("net {n:?} has a tri-state driver and another driver"));
        }
    }
    for (n, a) in &bufs {
        if a.len() > 1 && !a.iter().any(|a| tbufs.contains_key(a) || bufs.contains_key(a) || muxes.contains_key(a)) {
            return Err(format!("net {n:?} is assigned more than once"));
        }
        if other_driver.contains(n) || muxes.contains_key(n) {
            return Err(format!("net {n:?} is assigned and has another driver"));
        }
    }
    let ports: Vec<(Bit, String)> =
        m.ports.iter().flatten().flat_map(|(_, p)| p.bits.iter().map(|b| (b.clone(), p.direction.clone()))).collect();
    let input_ports: BTreeSet<Bit> = ports.iter().filter(|(_, d)| d == "input").map(|(b, _)| b.clone()).collect();
    if let Some(n) = tbufs.keys().find(|n| input_ports.contains(n)) {
        return Err(format!("the input port bit {n:?} has a tri-state driver"));
    }
    let driven_ports: Vec<Bit> = ports.iter().filter(|(_, d)| d != "input").map(|(b, _)| b.clone()).collect();
    let on_port: BTreeSet<Bit> = driven_ports.iter().cloned().collect();
    let mut pass = Pass {
        m,
        next_net: max_net,
        next_cell: 0,
        tbufs,
        bufs,
        muxes,
        pairs: BTreeMap::new(),
        tri: BTreeMap::new(),
        ports: on_port.clone(),
    };
    // every tri-state net: the drivers' nets, and the multiplexer outputs and assigned nets
    // that hand them on
    let mut nets: Vec<Bit> = pass.tbufs.keys().cloned().collect();
    for y in pass.muxes.keys().chain(pass.bufs.keys()).cloned().collect::<Vec<_>>() {
        if !pass.tbufs.contains_key(&y) && pass.is_tri(&y) {
            nets.push(y);
        }
    }
    // a port already regular stays as it is, and so does everything when no other tri-state
    // net exists. Regular: one buffer whose data is no tri-state value, right on the port, or
    // (`assign io = en ? d : 'z;` as the flow's first step leaves it) on a net of its own that
    // one assignment hands to the port and nothing else reads
    let one_buffer = |p: &mut Pass, n: &Bit| {
        p.tbufs.get(n).is_some_and(|d| d.len() == 1) && !p.bufs.contains_key(n) && {
            let a = p.tbufs[n][0].0.clone();
            !p.carries(&a)
        }
    };
    let mut handed: BTreeSet<Bit> = BTreeSet::new();
    let mut work = false;
    for n in &nets {
        if !on_port.contains(n) {
            continue;
        }
        let direct = one_buffer(&mut pass, n) || {
            let through = match pass.bufs.get(n).map(|a| &a[..]) {
                Some([a]) if !pass.tbufs.contains_key(n) => Some(a.clone()),
                _ => None,
            };
            through.is_some_and(|a| {
                let ok = !on_port.contains(&a) && readers.get(&a) == Some(&1) && one_buffer(&mut pass, &a);
                if ok {
                    handed.insert(a);
                }
                ok
            })
        };
        work |= !direct;
    }
    work |= nets.iter().any(|n| !on_port.contains(n) && !handed.contains(n));
    // a pin whose level an assignment puts on another pin
    let copies: Vec<(Bit, Bit)> = pass
        .bufs
        .iter()
        .filter(|(y, a)| on_port.contains(*y) && !nets.contains(y) && a.len() == 1 && on_port.contains(&a[0]) && nets.contains(&a[0]))
        .map(|(y, a)| (y.clone(), a[0].clone()))
        .collect();
    work |= !copies.is_empty();
    if !work {
        return Ok((0, 0));
    }
    // the pairs of every tri-state net (new logic), before the old drivers go
    let mut built: BTreeMap<Bit, (Bit, Bit)> = BTreeMap::new();
    for n in &nets {
        built.insert(n.clone(), pass.pair(n)?);
    }
    let tri: BTreeSet<Bit> = nets.iter().cloned().collect();
    // the old drivers off their nets: tri-state buffers removed, multiplexer bits given a net
    // of their own that nothing reads
    let names: Vec<String> = pass.m.cells.keys().filter(|k| !k.starts_with("$atf15xx$tristate$")).cloned().collect();
    for name in names {
        let ty = pass.m.cells[&name].ty.clone();
        match ty.as_str() {
            "$_TBUF_" | "$tribuf" => {
                pass.m.cells.remove(&name);
            }
            BUF if tri.contains(&pass.m.cells[&name].port("Y")[0]) => {
                pass.m.cells.remove(&name);
            }
            "$_MUX_" | "$mux" => {
                let ys: Vec<Bit> = pass.m.cells[&name].port("Y").to_vec();
                if ys.iter().any(|y| tri.contains(y)) {
                    let fresh: Vec<Bit> = ys.iter().map(|y| if tri.contains(y) { pass.net() } else { y.clone() }).collect();
                    pass.m.cells.get_mut(&name).expect("the cell").connections.insert("Y".into(), fresh);
                }
            }
            _ => {}
        }
    }
    // readers: a tri-state net's data, except a port's (its readers read the pin)
    let names: Vec<String> = pass.m.cells.keys().cloned().collect();
    for name in names {
        let c = pass.m.cells.get_mut(&name).expect("the cell");
        let dirs = c.port_directions.clone().unwrap_or_default();
        for (p, bs) in c.connections.iter_mut() {
            if dirs.get(p).is_some_and(|d| d == "output") {
                continue;
            }
            for b in bs.iter_mut() {
                if tri.contains(b) && !on_port.contains(b) {
                    *b = built[b].0.clone();
                }
            }
        }
    }
    // one tri-state buffer on each tri-state port bit, and on each pin that copies another's level
    let (mut on_pins, mut inside) = (0, 0);
    let buffer = |pass: &mut Pass, d: Bit, e: Bit, y: Bit| {
        let mut c = Cell { ty: "$_TBUF_".into(), ..Default::default() };
        c.connections.insert("A".into(), vec![d]);
        c.connections.insert("E".into(), vec![e]);
        c.connections.insert("Y".into(), vec![y]);
        c.port_directions =
            Some([("A", "input"), ("E", "input"), ("Y", "output")].into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        pass.next_cell += 1;
        pass.m.cells.insert(format!("$atf15xx$tristate${}", pass.next_cell), c);
    };
    for n in &nets {
        if on_port.contains(n) {
            let (d, e) = built[n].clone();
            buffer(&mut pass, d, e, n.clone());
            on_pins += 1;
        } else {
            inside += 1;
        }
    }
    for (y, a) in &copies {
        buffer(&mut pass, a.clone(), one(), y.clone());
        on_pins += 1;
    }
    // the other assignments are what Yosys makes of them: one net
    let copied: BTreeSet<&Bit> = copies.iter().map(|(y, _)| y).collect();
    let mut same: BTreeMap<Bit, Bit> = BTreeMap::new();
    let names: Vec<String> = pass.m.cells.iter().filter(|(_, c)| c.ty == BUF).map(|(k, _)| k.clone()).collect();
    for name in names {
        let c = pass.m.cells.remove(&name).expect("the cell");
        let (a, y) = (c.port("A")[0].clone(), c.port("Y")[0].clone());
        if !copied.contains(&y) {
            same.insert(y, a);
        }
    }
    let of = |b: &Bit| {
        let mut b = b.clone();
        for _ in 0..=same.len() {
            match same.get(&b) {
                Some(a) => b = a.clone(),
                None => break,
            }
        }
        b
    };
    for c in pass.m.cells.values_mut() {
        for bs in c.connections.values_mut() {
            for b in bs.iter_mut() {
                *b = of(b);
            }
        }
    }
    for p in pass.m.ports.iter_mut().flatten().map(|(_, p)| p) {
        for b in p.bits.iter_mut() {
            *b = of(b);
        }
    }
    for n in pass.m.netnames.values_mut() {
        for b in n.bits.iter_mut() {
            *b = of(b);
        }
    }
    Ok((on_pins, inside))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(json: &str) -> Module {
        Netlist::from_json(json).unwrap().modules.into_values().next().unwrap()
    }

    fn cell(ty: &str, conns: &[(&str, &str, &str)]) -> String {
        let dirs: Vec<String> = conns.iter().map(|(p, d, _)| format!("\"{p}\": \"{d}\"")).collect();
        let cs: Vec<String> = conns.iter().map(|(p, _, b)| format!("\"{p}\": [{b}]")).collect();
        format!("{{\"type\": \"{ty}\", \"port_directions\": {{{}}}, \"connections\": {{{}}}}}", dirs.join(", "), cs.join(", "))
    }

    /// Evaluate a net of a module of fine cells: `None` = not driven (Z).
    fn eval(m: &Module, n: &Bit, ins: &BTreeMap<u64, bool>) -> Option<bool> {
        let k = match n {
            Bit::Const('1') => return Some(true),
            Bit::Const(_) => return Some(false),
            Bit::Net(k) => *k,
        };
        if let Some(v) = ins.get(&k) {
            return Some(*v);
        }
        let mut drive = None;
        for c in m.cells.values() {
            if !c.port("Y").contains(n) {
                continue;
            }
            let i = |p: &str| eval(m, &c.port(p)[0], ins).unwrap_or(false);
            let v = match c.ty.as_str() {
                "$_AND_" => Some(i("A") && i("B")),
                "$_OR_" => Some(i("A") || i("B")),
                "$_MUX_" => eval(m, &c.port(if i("S") { "B" } else { "A" })[0], ins),
                "$_TBUF_" => i("E").then(|| i("A")),
                BUF => eval(m, &c.port("A")[0], ins),
                t => panic!("cell {t}"),
            };
            if v.is_some() {
                assert!(drive.is_none() || drive == v, "conflict");
                drive = v;
            }
        }
        drive
    }

    /// Two drivers on an inout bit and a nested multiplexer with a Z on an output: after the
    /// pass each port has one buffer, and every input combination without a conflict gives
    /// the pin the value and the drive it had.
    #[test]
    fn several_drivers_and_a_multiplexer_of_tri_states() {
        // inputs 2..=7; d (inout) = 10; y (output) = 11; w = 12 (the inner tri-state)
        let text = format!(
            "{{\"modules\": {{\"t\": {{\"ports\": {{\
             \"i\": {{\"direction\": \"input\", \"bits\": [2, 3, 4, 5, 6, 7]}}, \
             \"d\": {{\"direction\": \"inout\", \"bits\": [10]}}, \"y\": {{\"direction\": \"output\", \"bits\": [11]}}}}, \
             \"cells\": {{\"t0\": {}, \"t1\": {}, \"t2\": {}, \"m\": {}}}}}}}}}",
            cell("$_TBUF_", &[("A", "input", "2"), ("E", "input", "3"), ("Y", "output", "10")]),
            cell("$_TBUF_", &[("A", "input", "4"), ("E", "input", "5"), ("Y", "output", "10")]),
            cell("$_TBUF_", &[("A", "input", "6"), ("E", "input", "7"), ("Y", "output", "12")]),
            cell("$_MUX_", &[("A", "input", "12"), ("B", "input", "2"), ("S", "input", "3"), ("Y", "output", "11")]),
        );
        let before = module(&text);
        let mut after = before.clone();
        assert_eq!(normalize_module(&mut after).unwrap(), (2, 1));
        for port in [10u64, 11] {
            let on: Vec<&Cell> = after.cells.values().filter(|c| c.port("Y").contains(&Bit::Net(port))).collect();
            assert_eq!(on.len(), 1);
            assert_eq!(on[0].ty, "$_TBUF_");
        }
        assert_eq!(after.cells.values().filter(|c| c.ty == "$_TBUF_").count(), 2);
        for x in 0..64u32 {
            let ins: BTreeMap<u64, bool> = (0..6).map(|k| (2 + k as u64, x >> k & 1 == 1)).collect();
            // (two drivers of d on with different data: a conflict in the source)
            if ins[&3] && ins[&5] && ins[&2] != ins[&4] {
                continue;
            }
            for port in [10u64, 11] {
                assert_eq!(eval(&after, &Bit::Net(port), &ins), eval(&before, &Bit::Net(port), &ins), "port {port}, inputs {x:06b}");
            }
        }
    }

    fn assigned(a: &str, y: &str) -> String {
        format!("{{\"type\": \"{BUF}\", \"connections\": {{\"A\": [{a}], \"Y\": [{y}]}}}}")
    }

    /// `assign io = en ? d : 'z;` as the flow's first step leaves it (the buffer on a net of
    /// its own, an assignment to the port) is regular: nothing changes.
    #[test]
    fn a_buffer_handed_to_its_port_by_one_assignment_is_regular() {
        let text = format!(
            "{{\"modules\": {{\"t\": {{\"ports\": {{\"i\": {{\"direction\": \"input\", \"bits\": [2, 3]}}, \
             \"io\": {{\"direction\": \"inout\", \"bits\": [4]}}}}, \"cells\": {{\"t0\": {}, \"b0\": {}}}}}}}}}",
            cell("$tribuf", &[("A", "input", "2"), ("EN", "input", "3"), ("Y", "output", "5")]),
            assigned("5", "4"),
        );
        let before = module(&text);
        let mut after = before.clone();
        assert_eq!(normalize_module(&mut after).unwrap(), (0, 0));
        assert_eq!(after, before);
    }

    /// `assign y = io;` with io a tri-state pin: y gets a buffer of its own that is always on
    /// and reads the pin; io keeps its one buffer; no assignment cell is left. Two assignments
    /// of tri-state nets onto one port are two drivers of it.
    #[test]
    fn an_assignment_from_a_pin_drives_always() {
        // inputs 2..=5; io (inout) = 6; y (output) = 7; d (inout) = 8; t = 10, 11, 12
        let text = format!(
            "{{\"modules\": {{\"t\": {{\"ports\": {{\"i\": {{\"direction\": \"input\", \"bits\": [2, 3, 4, 5]}}, \
             \"io\": {{\"direction\": \"inout\", \"bits\": [6]}}, \"y\": {{\"direction\": \"output\", \"bits\": [7]}}, \
             \"d\": {{\"direction\": \"inout\", \"bits\": [8]}}}}, \
             \"cells\": {{\"t0\": {}, \"b0\": {}, \"b1\": {}, \"t1\": {}, \"t2\": {}, \"b2\": {}, \"b3\": {}}}}}}}}}",
            cell("$tribuf", &[("A", "input", "2"), ("EN", "input", "3"), ("Y", "output", "10")]),
            assigned("10", "6"),
            assigned("6", "7"),
            cell("$tribuf", &[("A", "input", "2"), ("EN", "input", "4"), ("Y", "output", "11")]),
            cell("$tribuf", &[("A", "input", "3"), ("EN", "input", "5"), ("Y", "output", "12")]),
            assigned("11", "8"),
            assigned("12", "8"),
        );
        let mut after = module(&text);
        assert_eq!(normalize_module(&mut after).unwrap(), (3, 3));
        assert!(after.cells.values().all(|c| c.ty != BUF));
        let on = |port: u64| -> Vec<&Cell> { after.cells.values().filter(|c| c.port("Y").contains(&Bit::Net(port))).collect() };
        for port in [6u64, 7, 8] {
            assert_eq!(on(port).len(), 1, "port {port}");
            assert_eq!(on(port)[0].ty, "$_TBUF_");
        }
        // io: data 2, enable 3; y: the pin io, always
        assert_eq!((on(6)[0].port("A"), on(6)[0].port("E")), (&[Bit::Net(2)][..], &[Bit::Net(3)][..]));
        assert_eq!((on(7)[0].port("A"), on(7)[0].port("E")), (&[Bit::Net(6)][..], &[Bit::Const('1')][..]));
        // d: enabled by either driver, the OR of the enabled data
        for x in 0..16u32 {
            let ins: BTreeMap<u64, bool> = (0..4).map(|k| (2 + k as u64, x >> k & 1 == 1)).collect();
            let want = match (ins[&4], ins[&5]) {
                (false, false) => None,
                (e1, e2) => Some(e1 && ins[&2] || e2 && ins[&3]),
            };
            assert_eq!(eval(&after, &Bit::Net(8), &ins), want, "inputs {x:04b}");
        }
    }

    /// Where the flow looks for a `'z` before it adds the `case` rule to its script.
    #[test]
    fn z_literals() {
        use crate::flow::has_z_literal;
        for yes in ["assign y = e ? d : 1'bz;", "d = 8'hZZ;", "x = 'z;", "casez (s) 4'b1??0: y = a;", "q <= 4 'b zz01;"] {
            assert!(has_z_literal(yes), "{yes}");
        }
        for no in ["assign y = e ? d : 1'b0; // not 1'bz", "/* 8'hzz */ wire z = a ? b : c;", "x = 8'hf0 + 4'd3;", "wire zero = 1'b0;"] {
            assert!(!has_z_literal(no), "{no}");
        }
    }

    /// A port with one buffer straight on it is left alone, cell names and all.
    #[test]
    fn a_regular_port_is_untouched() {
        let text = format!(
            "{{\"modules\": {{\"t\": {{\"ports\": {{\"i\": {{\"direction\": \"input\", \"bits\": [2, 3]}}, \
             \"y\": {{\"direction\": \"output\", \"bits\": [4]}}}}, \"cells\": {{\"t0\": {}}}}}}}}}",
            cell("$_TBUF_", &[("A", "input", "2"), ("E", "input", "3"), ("Y", "output", "4")]),
        );
        let before = module(&text);
        let mut after = before.clone();
        assert_eq!(normalize_module(&mut after).unwrap(), (0, 0));
        assert_eq!(after, before);
    }
}
