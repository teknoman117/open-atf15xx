//! `.tt2` writer for a netlist, so the same design can be given to the vendor fitter (oracle) or
//! to our `fit150x` binaries. The format is the inverse of `Design::from_pla` (spec F3).

use crate::logic::{Signal, Sop};
use crate::netlist::{Design, Storage};
use atf15xx_tt2::{Label, Suffix, Tt2};
use std::collections::BTreeSet;

fn col(s: &Signal, d: &Design) -> Label {
    match s {
        Signal::Pad(n) if d.cell_index(n).is_some() => Label::new(n, Some(Suffix::Pin), false),
        Signal::Pad(n) => Label::new(n, None, false),
        Signal::Fb(n, true) => Label::new(n, Some(Suffix::Q), false),
        Signal::Fb(n, false) => Label::new(n, None, false),
        Signal::Fold(n) => Label::new(&format!("FOLD_{n}"), None, false),
    }
}

/// Render `d` as a CUPL-style `.tt2` for the CUPL device name `tt2_device` (e.g. `f1504plcc44`),
/// in the canonical layout (`atf15xx_tt2`, spec F3.6).
pub fn write(d: &Design, tt2_device: &str) -> Result<String, String> {
    Ok(build(d, tt2_device)?.to_string())
}

/// The `.tt2` of `d` (see [`write`]).
pub fn build(d: &Design, tt2_device: &str) -> Result<Tt2, String> {
    // CUPL has no name for the internal (macrocell) feedback of a combinatorial *output*: the
    // output's name in `.ilb` is rejected ("can not be in .ilb and .olb"). Such readers get a
    // buried copy `<name>_fb` of the output's function.
    let d = &with_output_copies(d);
    let mut outs: Vec<(Label, &Sop)> = vec![];
    for c in &d.cells {
        if c.name.contains('$') {
            return Err(format!("internal node {} cannot be written to .tt2", c.name));
        }
        let data = match c.storage {
            Storage::Comb => None,
            Storage::Dff => Some(Suffix::D),
            Storage::Tff => Some(Suffix::T),
            Storage::Latch => Some(Suffix::L),
        };
        outs.push((Label::new(&c.name, data, c.active_low), &c.data));
        let ck = if c.storage == Storage::Latch { Suffix::Le } else { Suffix::C };
        for (suf, slot) in [(ck, &c.clk), (Suffix::Ce, &c.ce), (Suffix::Ar, &c.ar), (Suffix::Ap, &c.ap), (Suffix::Oe, &c.oe)] {
            if let Some(f) = slot {
                outs.push((Label::new(&c.name, Some(suf), false), f));
            }
        }
    }
    // input columns in the order of their text (as before the canonical writer)
    let mut cols: std::collections::BTreeMap<String, Label> = std::collections::BTreeMap::new();
    for (_, f) in &outs {
        for s in f.signals() {
            let l = col(&s, d);
            cols.insert(l.to_string(), l);
        }
    }
    let mut t = Tt2::new(tt2_device, &d.name);
    for (n, p) in
        d.inputs.iter().map(|(n, p)| (n.clone(), *p)).chain(d.cells.iter().filter(|c| c.is_output).map(|c| (c.name.clone(), c.pin)))
    {
        t.add_pin(&n, p);
    }
    for c in d.cells.iter().filter(|c| !c.is_output) {
        t.add_node(&c.name, None);
    }
    let mut idx = std::collections::BTreeMap::new();
    for l in cols.into_values() {
        let i = t.add_input(l.clone());
        idx.insert(l, i);
    }
    let oi: Vec<usize> = outs.iter().map(|(l, _)| t.add_output(l.clone())).collect();
    for (k, (_, f)) in outs.iter().enumerate() {
        for p in &f.0 {
            let lits: Vec<(usize, bool)> = p.iter().map(|(s, pos)| (idx[&col(s, d)], *pos)).collect();
            t.add_product(&lits, &[oi[k]]);
        }
    }
    Ok(t)
}

fn with_output_copies(d: &Design) -> Design {
    let mut d = d.clone();
    let read: BTreeSet<String> = d
        .cells
        .iter()
        .flat_map(|c| c.inputs())
        .filter_map(|s| match s {
            Signal::Fb(n, false) => Some(n),
            _ => None,
        })
        .collect();
    let mut extra = vec![];
    for c in &d.cells {
        if c.is_output && c.storage == Storage::Comb && read.contains(&c.name) {
            let mut n = c.clone();
            n.name = format!("{}_fb", c.name);
            n.is_output = false;
            n.pin = None;
            n.node = Some(0);
            n.oe = None;
            extra.push(n);
        }
    }
    let names: Vec<String> = extra.iter().map(|e| e.name.clone()).collect();
    d.cells.extend(extra);
    for e in &names {
        let orig = e.trim_end_matches("_fb").to_string();
        let s = Signal::Fb(orig, false);
        let lit = Sop(vec![vec![(Signal::Fb(e.clone(), false), true)]]);
        let nlit = Sop(vec![vec![(Signal::Fb(e.clone(), false), false)]]);
        for c in d.cells.iter_mut() {
            c.data = c.data.substitute(&s, &lit, &nlit);
            for slot in [&mut c.clk, &mut c.ce, &mut c.ar, &mut c.ap, &mut c.oe] {
                if let Some(x) = slot.as_mut() {
                    *x = x.substitute(&s, &lit, &nlit);
                }
            }
        }
    }
    d
}
