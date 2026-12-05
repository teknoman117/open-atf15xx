//! Retiming of state-only nodes (spec F4.2b): a buried combinatorial node whose value depends
//! only on registers of one clock and reset becomes a register that computes the same value one
//! clock earlier, from those registers' own next-state functions. Every path through the node
//! loses a logic level (a pass through the interconnect and a sum), and the node's macrocell is
//! the register's: a terminal count, an "all ones" group signal of a wide counter, a decode of a
//! state register, or the first level of logic behind input registers (which then reads the
//! pins).
//!
//! Sound because the registers of the device power up at 0 and an asynchronous reset clears
//! them: with `N = f(R)` and `N' = f(next(R, inputs))` registered on the same clock and reset,
//! `N'` equals `f(R)` after every clock edge, and before the first one if `f(0…0) = 0`. Where
//! `f(0…0) = 1` the register stores the complement and the readers read it inverted.

use crate::logic::{Product, Signal, Sop};
use crate::netlist::{Cell, Design, Storage};

/// Products a composition may reach before it is given up.
const RAW_PRODUCTS: usize = 512;
/// Intermediate cubes spent on a complement.
const COMPLEMENT_CUBES: usize = 1 << 14;

/// The register's plan: its D function, whether it stores the complement, clock and reset.
type Plan = (Sop, bool, Sop, Option<Sop>);

/// Retime every eligible node of `d` whose register needs at most `max_products` products and
/// `max_support` signals (`keep`: nodes the design asks to keep, never touched). A retimed node
/// can make its readers eligible; repeated until nothing changes. Returns the number retimed.
pub fn retime_state_nodes(d: &mut Design, keep: &[String], max_products: usize, max_support: usize) -> usize {
    let mut made = 0;
    loop {
        let mut progress = false;
        for i in 0..d.cells.len() {
            if let Some(plan) = plan(d, i, keep, max_products, max_support) {
                if std::env::var_os("ATF15XX_RETIME_TRACE").is_some() {
                    let reads: Vec<String> = d.cells[i].data.signal_refs().iter().map(|s| s.name().to_string()).collect();
                    let mut to: Vec<String> = plan.0.signal_refs().iter().map(|s| format!("{s:?}")).collect();
                    to.sort();
                    to.dedup();
                    eprintln!(
                        "late retime {}: {} products over {} signals (reads {} registers: {}) -> {}",
                        d.cells[i].name,
                        plan.0 .0.len(),
                        plan.0.support(),
                        reads.len(),
                        reads.join(" "),
                        to.join(" ")
                    );
                }
                apply(d, i, plan);
                made += 1;
                progress = true;
            }
        }
        if !progress {
            return made;
        }
    }
}

fn lit(s: Signal, pos: bool) -> Sop {
    Sop(vec![vec![(s, pos)]])
}

/// A register's next value as a function of the present signals.
fn next_state(r: &Cell) -> Option<Sop> {
    let q = Signal::Fb(r.name.clone(), true);
    let base = match r.storage {
        Storage::Dff if r.active_low => r.data.complement_within(COMPLEMENT_CUBES)?,
        Storage::Dff => r.data.clone(),
        Storage::Tff if !r.active_low => {
            let tn = r.data.complement_within(COMPLEMENT_CUBES)?;
            lit(q.clone(), true).and(&tn).or(&lit(q.clone(), false).and(&r.data))
        }
        _ => return None,
    };
    let next = match &r.ce {
        None => base,
        Some(ce) => {
            let cen = ce.complement_within(COMPLEMENT_CUBES)?;
            ce.and(&base).or(&cen.and(&lit(q, true)))
        }
    };
    (next.0.len() <= RAW_PRODUCTS).then(|| next.minimize())
}

fn plan(d: &Design, i: usize, keep: &[String], max_products: usize, max_support: usize) -> Option<Plan> {
    let c = &d.cells[i];
    if c.is_output
        || c.storage != Storage::Comb
        || c.pin.is_some()
        || c.oe.is_some()
        || c.node.is_some_and(|n| n != 0)
        || keep.contains(&c.name)
        || c.data.is_zero()
        || c.data.is_one()
    {
        return None;
    }
    // only registers of one clock and reset, without a preset
    let mut regs: Vec<&Cell> = vec![];
    for s in c.data.signal_refs() {
        let Signal::Fb(n, true) = s else { return None };
        let r = d.cell(n)?;
        if !matches!(r.storage, Storage::Dff | Storage::Tff) || r.ap.is_some() {
            return None;
        }
        regs.push(r);
    }
    let clk = regs.first()?.clk.clone()?;
    let ar = regs[0].ar.clone();
    if regs.iter().any(|r| r.clk.as_ref() != Some(&clk) || r.ar != ar) {
        return None;
    }
    let f = if c.active_low { c.data.complement_within(COMPLEMENT_CUBES)? } else { c.data.clone() };
    // the node's value with every register at 0 (power-up and reset)
    let at_zero = f.0.iter().any(|p| p.iter().all(|(_, pos)| !pos));
    // f over the registers' next values: every register renamed first, so that a next-state
    // function's own registers are not substituted again
    let tmp = |n: &str| Signal::Fold(format!("\u{1}next:{n}"));
    let mut g = Sop::zero();
    for p in &f.0 {
        g.push(p.iter().map(|(s, pos)| (tmp(s.name()), *pos)).collect::<Product>());
    }
    for r in &regs {
        let t = tmp(&r.name);
        let next = next_state(r)?;
        let negative = g.0.iter().any(|p| p.iter().any(|(s, pos)| *s == t && !pos));
        let nextn = if negative { next.complement_within(COMPLEMENT_CUBES)? } else { Sop::zero() };
        g = g.substitute(&t, &next, &nextn);
        if g.0.len() > RAW_PRODUCTS {
            return None;
        }
        g = g.minimize();
    }
    if at_zero {
        g = g.complement_within(COMPLEMENT_CUBES)?;
    }
    if g.is_zero() || g.is_one() || g.0.len() > max_products || g.support() > max_support {
        return None;
    }
    Some((g, at_zero, clk, ar))
}

fn apply(d: &mut Design, i: usize, (data, inverted, clk, ar): Plan) {
    let name = d.cells[i].name.clone();
    let c = &mut d.cells[i];
    c.storage = Storage::Dff;
    c.data = data;
    c.active_low = false;
    c.clk = Some(clk);
    c.ar = ar;
    c.ce = None;
    c.ap = None;
    c.node = None;
    // the readers read the register (inverted if it stores the complement)
    let old = Signal::Fb(name.clone(), false);
    let new = Signal::Fb(name, true);
    let fix = |p: &Product| -> Product {
        p.iter().map(|(s, pos)| if *s == old { (new.clone(), *pos != inverted) } else { (s.clone(), *pos) }).collect()
    };
    let reads = |f: &Sop| f.0.iter().any(|p| p.iter().any(|(s, _)| *s == old));
    for c in d.cells.iter_mut() {
        for f in [Some(&mut c.data), c.clk.as_mut(), c.ce.as_mut(), c.ar.as_mut(), c.ap.as_mut(), c.oe.as_mut()].into_iter().flatten() {
            if reads(f) {
                let mut s = Sop::zero();
                for p in &f.0 {
                    s.push(fix(p));
                }
                *f = s;
            }
        }
    }
    for p in d.folds.values_mut() {
        if p.iter().any(|(s, _)| *s == old) {
            let mut q = fix(p);
            q.sort();
            *p = q;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(n: &str, pos: bool) -> (Signal, bool) {
        (Signal::Fb(n.into(), true), pos)
    }
    fn reg(name: &str, storage: Storage, data: Sop) -> Cell {
        Cell {
            name: name.into(),
            is_output: true,
            pin: None,
            node: None,
            storage,
            data,
            active_low: false,
            clk: Some(lit(Signal::Pad("clk".into()), true)),
            ce: None,
            ar: None,
            ap: None,
            oe: None,
        }
    }
    fn node(name: &str, data: Sop) -> Cell {
        Cell { is_output: false, clk: None, node: Some(0), ..reg(name, Storage::Comb, data) }
    }
    /// The value of `f` under an assignment of signals.
    fn eval(f: &Sop, v: &dyn Fn(&Signal) -> bool) -> bool {
        f.0.iter().any(|p| p.iter().all(|(s, pos)| v(s) == *pos))
    }

    /// A 3-bit counter with enable (T flip-flops) and its terminal count `tc = q0·q1·q2`, read
    /// by a register `z`. Retimed, `tc` is a register, and simulated against the original it
    /// has the same value in every cycle of a random enable sequence.
    #[test]
    fn terminal_count_of_a_counter() {
        let en = (Signal::Pad("en".into()), true);
        let mut d = Design::default();
        d.inputs.insert("clk".into(), None);
        d.inputs.insert("en".into(), None);
        d.cells.push(reg("q0", Storage::Tff, Sop(vec![vec![en.clone()]])));
        d.cells.push(reg("q1", Storage::Tff, Sop(vec![vec![en.clone(), q("q0", true)]])));
        d.cells.push(reg("q2", Storage::Tff, Sop(vec![vec![en.clone(), q("q0", true), q("q1", true)]])));
        d.cells.push(node("tc", Sop(vec![vec![q("q0", true), q("q1", true), q("q2", true)]])));
        d.cells.push(reg("z", Storage::Dff, Sop(vec![vec![(Signal::Fb("tc".into(), false), true)]])));
        let before = d.clone();
        assert_eq!(retime_state_nodes(&mut d, &[], 5, 32), 1);
        let tc = d.cell("tc").unwrap();
        assert_eq!(tc.storage, Storage::Dff);
        // all ones next: (not enabled and all ones) or (enabled and 110)
        assert_eq!(tc.data.0.len(), 2);
        assert_eq!(d.cell("z").unwrap().data, Sop(vec![vec![q("tc", true)]]));
        // cycle by cycle: the old node's value from the counter against the new register
        let mut state: std::collections::BTreeMap<String, bool> = d.cells.iter().map(|c| (c.name.clone(), false)).collect();
        let mut seed = 0x9e37_79b9u32;
        for step in 0..200 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let en_v = seed & 3 != 0;
            let st = state.clone();
            let val = |s: &Signal| match s {
                Signal::Pad(n) if n == "en" => en_v,
                Signal::Fb(n, true) => st[n],
                _ => panic!("{s}"),
            };
            let want = eval(&before.cell("tc").unwrap().data, &val);
            assert_eq!(st["tc"], want, "step {step}");
            for c in &d.cells {
                let x = eval(&c.data, &val);
                state.insert(c.name.clone(), if c.storage == Storage::Tff { st[&c.name] ^ x } else { x });
            }
        }
    }

    /// A node that is 1 with every register at 0 is stored inverted; a node that reads an input
    /// is left alone.
    #[test]
    fn inverted_and_ineligible() {
        let mut d = Design::default();
        d.cells.push(reg("a", Storage::Dff, lit(Signal::Pad("x".into()), true)));
        d.cells.push(reg("b", Storage::Dff, lit(Signal::Pad("y".into()), true)));
        d.cells.push(node("nor", Sop(vec![vec![q("a", false), q("b", false)]])));
        d.cells.push(node("mixed", Sop(vec![vec![q("a", true), (Signal::Pad("y".into()), true)]])));
        d.cells.push(reg(
            "z",
            Storage::Dff,
            Sop(vec![vec![(Signal::Fb("nor".into(), false), true), (Signal::Fb("mixed".into(), false), true)]]),
        ));
        assert_eq!(retime_state_nodes(&mut d, &[], 5, 32), 1);
        // nor' stores x + y (the complement), and z reads it inverted
        let n = d.cell("nor").unwrap();
        assert_eq!(n.storage, Storage::Dff);
        assert_eq!(n.data.0.len(), 2);
        assert!(d.cell("z").unwrap().data.0[0].contains(&q("nor", false)));
        assert_eq!(d.cell("mixed").unwrap().storage, Storage::Comb);
    }
}
