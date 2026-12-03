//! Structural choices for the mapper (spec F11.3a): other structures for nodes of a netlist,
//! given to the mapper as alternatives (`Design::choices`), among which its cuts choose.
//!
//! [`add_groups`]: a wide AND (a counter's carry, a compare's "all equal") as an AND of
//! block-sized groups of register outputs, shared by every wide AND that contains them whole.
//! A group reads registers only, so it can be retimed (F11.5a): the wide AND is then one
//! level behind registers, and the cells that read it read a few groups in place of dozens of
//! signals (a block's 40 inputs). The scan's strategy with `opt::factor_groups` (spec F9.8a)
//! made these groups a fixed pass; as choices the mapper takes them where they pay.

use crate::logic::Signal;
use crate::logic::Sop;
use crate::netlist::{Cell, Design, Storage};
use std::collections::{BTreeMap, BTreeSet};

/// A literal.
type Lit = (Signal, bool);

/// The value of combinatorial node `name` as one product of literals of signals that are not
/// combinatorial nodes, if it is one (through nodes whose values are products).
fn flat_product(d: &Design, index: &BTreeMap<&str, usize>, name: &str, memo: &mut BTreeMap<String, Option<Vec<Lit>>>) -> Option<Vec<Lit>> {
    if let Some(m) = memo.get(name) {
        return m.clone();
    }
    // (a loop of nodes: not a product)
    memo.insert(name.to_string(), None);
    let r = (|| {
        let c = &d.cells[*index.get(name)?];
        if c.storage != Storage::Comb || c.oe.is_some() {
            return None;
        }
        // the value, `data ⊕ active_low`: one product, or the complement of a sum of literals
        let lits: Vec<Lit> = if !c.active_low {
            let [p] = c.data.0.as_slice() else { return None };
            p.clone()
        } else {
            if c.data.0.is_empty() {
                return None;
            }
            c.data.0.iter().map(|p| if let [(s, v)] = p.as_slice() { Some((s.clone(), !v)) } else { None }).collect::<Option<Vec<_>>>()?
        };
        let mut out: Vec<Lit> = vec![];
        for (s, v) in lits {
            match &s {
                Signal::Fb(n, false) if index.get(n.as_str()).is_some_and(|&i| d.cells[i].storage == Storage::Comb) => {
                    let sub = flat_product(d, index, n, memo)?;
                    if v {
                        out.extend(sub);
                    } else if let [(x, xv)] = sub.as_slice() {
                        out.push((x.clone(), !xv));
                    } else {
                        return None;
                    }
                }
                Signal::Fold(_) => return None,
                _ => out.push((s, v)),
            }
        }
        out.sort();
        out.dedup();
        // (x·!x: the node is 0, no product of interest)
        if out.windows(2).any(|w| w[0].0 == w[1].0) {
            return None;
        }
        Some(out)
    })();
    memo.insert(name.to_string(), r.clone());
    r
}

/// A name's sort key with its numbers as numbers (`q2` before `q10`).
fn natural(s: &str) -> Vec<(u64, String)> {
    let mut out = vec![];
    let mut rest = s;
    while !rest.is_empty() {
        let digits = rest.find(|ch: char| !ch.is_ascii_digit()).unwrap_or(rest.len());
        if digits > 0 {
            out.push((rest[..digits].parse().unwrap_or(u64::MAX), String::new()));
            rest = &rest[digits..];
        } else {
            let text = rest.find(|ch: char| ch.is_ascii_digit()).unwrap_or(rest.len());
            out.push((0, rest[..text].to_string()));
            rest = &rest[text..];
        }
    }
    out
}

/// A name for a new cell that no cell of `d` has.
fn fresh(d: &Design, taken: &BTreeSet<String>, base: &str) -> String {
    let mut name = base.to_string();
    let mut k = 1;
    while taken.contains(&name) || d.cell(&name).is_some() {
        name = format!("{base}_{k}");
        k += 1;
    }
    name
}

/// Add the block-sized groups as choices (see the module documentation): every combinatorial
/// node whose value is a product of more than `threshold` literals gets an alternative that is
/// the AND of the groups it contains whole and of its other literals. The groups: the register
/// outputs these products read, per polarity, in the natural order of their names (a word's
/// bits in order), `group` at a time. Returns the number of nodes given an alternative.
pub fn add_groups(d: &mut Design, group: usize, threshold: usize) -> usize {
    let wide: Vec<(String, Vec<Lit>)> = {
        let index: BTreeMap<&str, usize> = d.cells.iter().enumerate().map(|(i, c)| (c.name.as_str(), i)).collect();
        let mut memo = BTreeMap::new();
        d.cells
            .iter()
            .filter(|c| c.storage == Storage::Comb && c.oe.is_none())
            .filter_map(|c| flat_product(d, &index, &c.name, &mut memo).filter(|p| p.len() > threshold).map(|p| (c.name.clone(), p)))
            .collect()
    };
    let mut chunks: Vec<Vec<Lit>> = vec![];
    for pol in [true, false] {
        let mut lits: Vec<Lit> = wide
            .iter()
            .flat_map(|(_, p)| p.iter().filter(|(s, v)| *v == pol && matches!(s, Signal::Fb(_, true))).cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        lits.sort_by(|a, b| natural(a.0.name()).cmp(&natural(b.0.name())).then(a.cmp(b)));
        chunks.extend(lits.chunks(group).filter(|c| c.len() >= 2).map(|c| c.to_vec()));
    }
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let names: Vec<String> = (0..chunks.len())
        .map(|k| {
            let n = fresh(d, &taken, &format!("map_group{k}"));
            taken.insert(n.clone());
            n
        })
        .collect();
    let mut used: BTreeSet<usize> = BTreeSet::new();
    let mut made = 0;
    let mut cells: Vec<Cell> = vec![];
    for (name, p) in &wide {
        let set: BTreeSet<&Lit> = p.iter().collect();
        let whole: Vec<usize> = (0..chunks.len()).filter(|&k| chunks[k].iter().all(|l| set.contains(l))).collect();
        let covered: BTreeSet<&Lit> = whole.iter().flat_map(|&k| chunks[k].iter()).collect();
        let rest: Vec<Lit> = p.iter().filter(|l| !covered.contains(l)).cloned().collect();
        // (a node that is one group is that group's structure already)
        if whole.is_empty() || (whole.len() == 1 && rest.is_empty()) {
            continue;
        }
        let alt = fresh(d, &taken, &format!("{name}_grouped"));
        taken.insert(alt.clone());
        let mut c = Cell::new(&alt);
        let mut prod: Vec<Lit> = whole.iter().map(|&k| (Signal::Fb(names[k].clone(), false), true)).collect();
        prod.extend(rest);
        c.data.push(prod);
        cells.push(c);
        d.choices.entry(name.clone()).or_default().push(alt);
        used.extend(whole);
        made += 1;
    }
    for k in used {
        let mut c = Cell::new(&names[k]);
        c.data = Sop(vec![]);
        c.data.push(chunks[k].clone());
        cells.push(c);
    }
    d.cells.extend(cells);
    made
}

/// Merge `alt`, another netlist of the same design (another lowering of its words, spec F9.14,
/// F9.15), into `base` as structural choices: every combinatorial cell of `alt` is copied as a
/// free node (named `{tag}_{name}`); each register of `alt` with a register of the same name,
/// storage, clock and resets in `base` gets a node of its next state (its clock enable merged)
/// as an alternative of that register, and each combinatorial output with an output of the
/// same name and output enable in `base` its copy as an alternative of that output. Signals
/// of registers and pins are shared; `alt`'s nodes read `alt`'s copies. Returns the number of
/// registers and outputs given an alternative; 0 (and `base` unchanged) for a netlist with
/// foldbacks of its own.
pub fn merge_structures(base: &mut Design, alt: &Design, tag: &str) -> usize {
    if !alt.folds.is_empty() || !base.folds.is_empty() {
        return 0;
    }
    let mut taken: BTreeSet<String> = base.cells.iter().map(|c| c.name.clone()).collect();
    let comb: BTreeMap<&str, String> = alt
        .cells
        .iter()
        .filter(|c| c.storage == Storage::Comb)
        .map(|c| {
            let n = fresh(base, &taken, &format!("{tag}_{}", c.name));
            taken.insert(n.clone());
            (c.name.as_str(), n)
        })
        .collect();
    let rename = |f: &Sop| -> Sop {
        let mut out = Sop::zero();
        for p in &f.0 {
            out.push(
                p.iter()
                    .map(|(s, v)| match s {
                        Signal::Fb(n, false) if comb.contains_key(n.as_str()) => (Signal::Fb(comb[n.as_str()].clone(), false), *v),
                        _ => (s.clone(), *v),
                    })
                    .collect(),
            );
        }
        out
    };
    let mut cells: Vec<Cell> = vec![];
    for c in alt.cells.iter().filter(|c| c.storage == Storage::Comb) {
        let mut x = Cell::new(&comb[c.name.as_str()]);
        x.data = rename(&c.data);
        x.active_low = c.active_low;
        if c.node.is_some() && !c.is_output {
            base.opaque.insert(x.name.clone());
        }
        cells.push(x);
    }
    let mut made = 0;
    let mut choices: Vec<(String, String)> = vec![];
    for c in &alt.cells {
        let Some(b) = base.cell(&c.name) else { continue };
        if c.storage == Storage::Comb {
            // a combinatorial output: its copy
            if c.is_output && b.is_output && b.storage == Storage::Comb && b.oe == c.oe {
                choices.push((c.name.clone(), comb[c.name.as_str()].clone()));
                made += 1;
            }
            continue;
        }
        if c.storage != Storage::Dff || b.storage != Storage::Dff || b.clk != c.clk || b.ar != c.ar || b.ap != c.ap {
            continue;
        }
        // its next state: `data ⊕ active_low`, held where the clock enable is off
        let data = rename(&c.data);
        let value = if c.active_low {
            match data.complement_within(crate::capacity::COMPLEMENT_CHOICE_CUBES) {
                Some(x) => x,
                None => continue,
            }
        } else {
            data
        };
        let next = match &c.ce {
            None => value,
            Some(ce) => {
                let ce = rename(ce);
                let q = Sop(vec![vec![(Signal::Fb(c.name.clone(), true), true)]]);
                ce.and(&value).or(&ce.complement().and(&q)).minimize()
            }
        };
        // (a base register with an enable of its own: its next state is merged before the
        // mapper sees it, `Design::merge_enables`, and so is this)
        let n = fresh(base, &taken, &format!("{tag}_{}_next", c.name));
        taken.insert(n.clone());
        let mut x = Cell::new(&n);
        x.data = next;
        cells.push(x);
        choices.push((c.name.clone(), n));
        made += 1;
    }
    if made == 0 {
        return 0;
    }
    base.fold_hints.extend(alt.fold_hints.iter().filter_map(|h| comb.get(h.as_str()).cloned()));
    base.kept_wide.extend(alt.kept_wide.iter().filter_map(|h| comb.get(h.as_str()).cloned()));
    base.cells.extend(cells);
    for (name, a) in choices {
        base.choices.entry(name).or_default().push(a);
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_in_natural_order() {
        let mut v = vec!["q10", "q2", "c[1]", "q1", "c[12]", "c[3]"];
        v.sort_by(|a, b| natural(a).cmp(&natural(b)));
        assert_eq!(v, vec!["c[1]", "c[3]", "c[12]", "q1", "q2", "q10"]);
    }
}
