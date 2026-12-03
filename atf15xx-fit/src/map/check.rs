//! A netlist against a netlist by simulation (the mapper's self-check, `ATF15XX_MAP_CHECK`, and
//! its tests): both from all registers at 0, the same random inputs in every cycle, every output
//! compared in every cycle. Not a proof (the proofs are `tools/sim/equiv.py`'s, of the fit
//! against the Verilog): a quick answer to "which pass broke it".
//!
//! The model: every register is clocked in every cycle (one clock); an asynchronous reset or
//! preset acts when its function is 1 in the cycle; a T flip-flop toggles on its data, a clock
//! enable holds; a cell with `active_low` has the complement of its data; a foldback signal is
//! the complement of its product.

use crate::logic::{Signal, Sop};
use crate::netlist::{Design, Storage};
use rand::{Rng, SeedableRng};
use std::collections::BTreeMap;

/// The value of every cell of `d` (a register's: its next state) under an assignment of the
/// pads and the registers' outputs.
pub fn evaluate(d: &Design, env: &BTreeMap<Signal, bool>) -> BTreeMap<String, bool> {
    fn lit(d: &Design, s: &Signal, env: &BTreeMap<Signal, bool>, memo: &mut BTreeMap<String, bool>) -> bool {
        match s {
            Signal::Fb(n, false) if d.cell(n).is_some_and(|c| c.storage == Storage::Comb) => value(d, n, env, memo),
            // a foldback: the complement of its product
            Signal::Fold(k) => !d.folds[k].iter().all(|(s, val)| lit(d, s, env, memo) == *val),
            s => *env.get(s).unwrap_or_else(|| panic!("no value for {s}")),
        }
    }
    fn sum_of(d: &Design, f: &Sop, env: &BTreeMap<Signal, bool>, memo: &mut BTreeMap<String, bool>) -> bool {
        let mut sum = false;
        for p in &f.0 {
            let mut all = true;
            for (s, val) in p {
                all &= lit(d, s, env, memo) == *val;
            }
            sum |= all;
        }
        sum
    }
    fn value(d: &Design, name: &str, env: &BTreeMap<Signal, bool>, memo: &mut BTreeMap<String, bool>) -> bool {
        if let Some(v) = memo.get(name) {
            return *v;
        }
        let c = d.cell(name).unwrap_or_else(|| panic!("cell {name} is read but not in the netlist"));
        // (a combinatorial loop: the value before, 0, breaks it)
        memo.insert(name.to_string(), false);
        let q = Signal::Fb(name.to_string(), true);
        let mut v = sum_of(d, &c.data, env, memo) ^ c.active_low;
        if c.storage == Storage::Tff {
            v ^= env[&q];
        }
        if c.ce.as_ref().is_some_and(|ce| !sum_of(d, ce, env, memo)) {
            v = env[&q];
        }
        if c.storage != Storage::Comb {
            if c.ar.as_ref().is_some_and(|f| sum_of(d, f, env, memo)) {
                v = false;
            }
            if c.ap.as_ref().is_some_and(|f| sum_of(d, f, env, memo)) {
                v = true;
            }
        }
        memo.insert(name.to_string(), v);
        v
    }
    let mut memo = BTreeMap::new();
    d.cells.iter().map(|c| (c.name.clone(), value(d, &c.name, env, &mut memo))).collect()
}

/// Run `a` and `b` side by side for `steps` cycles of random inputs (the inputs of `a`) from
/// all registers at 0. The first difference between their outputs, if any: the cycle, the
/// output, the two values.
pub fn first_difference(a: &Design, b: &Design, steps: usize, seed: u64) -> Option<String> {
    let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(seed);
    let q = |n: &str| Signal::Fb(n.to_string(), true);
    let regs = |x: &Design| -> BTreeMap<Signal, bool> {
        x.cells.iter().filter(|c| c.storage != Storage::Comb).map(|c| (q(&c.name), false)).collect()
    };
    let (mut sa, mut sb) = (regs(a), regs(b));
    // every signal either netlist reads that no cell drives is an input
    let pads = |x: &Design| -> Vec<Signal> {
        let mut v: Vec<Signal> = x
            .cells
            .iter()
            .flat_map(|c| c.inputs())
            .chain(x.folds.values().flatten().map(|(s, _)| s.clone()))
            .filter(|s| {
                matches!(s, Signal::Pad(_)) || matches!(s, Signal::Fb(n, false) if x.cell(n).is_some_and(|c| c.storage != Storage::Comb))
            })
            .collect();
        v.sort();
        v.dedup();
        v
    };
    let mut ins = pads(a);
    ins.extend(pads(b));
    ins.sort();
    ins.dedup();
    for round in 0..steps {
        let inputs: BTreeMap<Signal, bool> = ins.iter().map(|s| (s.clone(), rng.random::<bool>())).collect();
        let step = |x: &Design, state: &mut BTreeMap<Signal, bool>| -> BTreeMap<String, bool> {
            let env: BTreeMap<Signal, bool> = inputs.iter().chain(state.iter()).map(|(s, v)| (s.clone(), *v)).collect();
            let now = evaluate(x, &env);
            // the outputs as the pins show them in this cycle: a register's is its state
            let seen = x
                .cells
                .iter()
                .filter(|c| c.is_output)
                .map(|c| (c.name.clone(), if c.storage == Storage::Comb { now[&c.name] } else { env[&q(&c.name)] }))
                .collect();
            for c in x.cells.iter().filter(|c| c.storage != Storage::Comb) {
                state.insert(q(&c.name), now[&c.name]);
            }
            seen
        };
        let (oa, ob) = (step(a, &mut sa), step(b, &mut sb));
        // a register the two share holds the same in both (a mapping changes how a register is
        // built, not what it holds): the first to differ is nearer the cause than an output
        for (s, va) in &sa {
            if sb.get(s).is_some_and(|vb| vb != va) {
                return Some(format!(
                    "cycle {round}: output {} (the register's next state) is {va} in the first netlist and {} in the second",
                    s.name(),
                    !va
                ));
            }
        }
        for (name, va) in &oa {
            match ob.get(name) {
                Some(vb) if vb == va => {}
                Some(vb) => return Some(format!("cycle {round}: output {name} is {va} in the first netlist and {vb} in the second")),
                None => return Some(format!("output {name} is not in the second netlist")),
            }
        }
    }
    None
}
