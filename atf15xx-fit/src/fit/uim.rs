//! UIM routing (spec F4.6): matching every block's sources onto its 40 multiplexers.

use super::*;

/// UIM routing (spec F4.7): every block's inputs matched onto its 40 multiplexers.
pub(super) fn route_uim(
    dev: &'static Device,
    design: &Design,
    opts: &Options,
    placed: &Placed,
    plans: &[PtPlan],
    folds: &Folds,
) -> Result<Routing, FitError> {
    let f = dev.family;
    let Placed { uses, place_of, .. } = placed;
    let Folds { fold_at, .. } = folds;
    let source_of = |s: &Signal| signal_source(design, place_of, s);
    // ---- UIM routing
    let mut routing: BTreeMap<usize, Vec<(usize, String, String)>> = BTreeMap::new();
    let mut col_of: BTreeMap<(usize, Source), usize> = BTreeMap::new();
    let mut sel_of: BTreeMap<(usize, usize), Source> = BTreeMap::new();
    for b in 0..f.blocks() {
        let mut need: Vec<(Source, String)> = vec![];
        for m in (b * 16 + 1)..=(b * 16 + 16) {
            let u = &uses[m];
            let plan = u.cell.map(|i| &plans[i]).or_else(|| u.helper_for.and_then(|t| uses[t as usize].cell).map(|i| &plans[i]));
            let mut prods: Vec<&Vec<(Signal, bool)>> = vec![];
            if let Some(p) = fold_at.get(&(m as u16)) {
                prods.push(p);
            }
            if let Some(plan) = plan {
                if u.cell.is_some() {
                    prods.extend(plan.pts.values());
                } else if let Some(t) = u.helper_for {
                    prods.extend(helper_pts_at(plan, t, m as u16).map(|(_, p)| p));
                }
            }
            for p in prods {
                for (s, _) in p {
                    if matches!(s, Signal::Fold(_)) {
                        continue;
                    }
                    let src = source_of(s)?;
                    if !need.iter().any(|x| x.0 == src) {
                        need.push((src, s.to_string()));
                    }
                }
            }
        }
        // a macrocell holding a cell *and* the cascade helper of its neighbour also carries the
        // helper's PTs (the writer puts them there): their inputs need routing too. Added last,
        // so a block whose other PTs already read them keeps its order (and its fuses).
        for m in (b * 16 + 1)..=(b * 16 + 16) {
            let u = &uses[m];
            let (Some(_), Some(t)) = (u.cell, u.helper_for) else { continue };
            let Some(i) = uses[t as usize].cell else { continue };
            for (_, p) in helper_pts_at(&plans[i], t, m as u16) {
                for (s, _) in p {
                    if matches!(s, Signal::Fold(_)) {
                        continue;
                    }
                    let src = source_of(s)?;
                    if !need.iter().any(|x| x.0 == src) {
                        need.push((src, s.to_string()));
                    }
                }
            }
        }
        if std::env::var_os("ATF_FIT_DEBUG").is_some() {
            let mut who: Vec<String> = vec![];
            for m in (b * 16 + 1)..=(b * 16 + 16) {
                if let Some(i) = uses[m].cell {
                    let c = &design.cells[i];
                    who.push(format!("{}{}({})", c.name, if c.is_output { "*" } else { "" }, c.inputs().len()));
                }
                if let Some(i) = uses[m].hosted {
                    who.push(format!("+{}({})", design.cells[i].name, design.cells[i].inputs().len()));
                }
            }
            eprintln!("block {}: {} inputs: {}", atf15xx_arch::block_letter(b), need.len(), who.join(" "));
        }
        // an always-enabled output's pad and feedback carry the same value: either may be routed
        let alt_of = |src: Source| -> Option<Source> {
            if let Source::Pad(mc) = src {
                let u = &uses[mc as usize];
                if u.hosted.is_none() {
                    if let Some(i) = u.cell {
                        let c = &design.cells[i];
                        if c.is_output && c.oe.is_none() && !(c.registered() && c.storage == Storage::Latch) {
                            return Some(Source::Fb(mc));
                        }
                    }
                }
            }
            None
        };
        let alts: Vec<Vec<Source>> = need.iter().map(|x| std::iter::once(x.0).chain(alt_of(x.0)).collect()).collect();
        // `Options::feedback_first`: every such output through its feedback if the block's
        // multiplexers allow; else the feedback first, the pad where it has to be
        let feedback = opts
            .feedback_first
            .then(|| {
                let only: Vec<Vec<Source>> = need.iter().map(|x| vec![alt_of(x.0).unwrap_or(x.0)]).collect();
                let first: Vec<Vec<Source>> = need.iter().map(|x| alt_of(x.0).into_iter().chain(std::iter::once(x.0)).collect()).collect();
                route_block_alt(f, &only).or_else(|| route_block_alt(f, &first))
            })
            .flatten();
        if std::env::var_os("ATF_FIT_DEBUG").is_some() && route_block_alt(f, &alts).is_none() {
            for (a, (_, name)) in alts.iter().zip(need.iter()) {
                let n: usize = a.iter().map(|s| (0..40).filter(|&m| f.uim_choices(m).contains(s)).count()).sum();
                eprintln!("uim block {b}: {name:?} {a:?}: {n} muxes");
            }
        }
        let assign = feedback.or_else(|| route_block_alt(f, &alts)).ok_or_else(|| {
            // floating buried cells of this block, most inputs first: candidates to move elsewhere
            let mut movable: Vec<(usize, String)> = ((b * 16 + 1)..=(b * 16 + 16))
                .flat_map(|m| [uses[m].cell, uses[m].hosted])
                .flatten()
                .map(|i| &design.cells[i])
                .filter(|c| !c.is_output && (c.node.is_none() || c.node == Some(0)))
                .map(|c| (c.inputs().len(), c.name.clone()))
                .collect();
            movable.sort_by(|a, b| b.cmp(a));
            // then floating buried cells elsewhere that feed this block: another macrocell puts
            // their feedback on other UIM multiplexers
            let mut feeders: Vec<(usize, String)> = need
                .iter()
                .filter_map(|(src, _)| match src {
                    Source::Fb(m) => uses[*m as usize].cell.map(|i| &design.cells[i]),
                    _ => None,
                })
                .filter(|c| !c.is_output && (c.node.is_none() || c.node == Some(0)))
                .filter(|c| !movable.iter().any(|(_, n)| n == &c.name))
                .map(|c| (c.inputs().len(), c.name.clone()))
                .collect();
            feeders.sort();
            movable.extend(feeders);
            // last, the block's floating outputs (another pin puts them in another block), those
            // with the most inputs no other cell of the block reads first
            let here: Vec<usize> = ((b * 16 + 1)..=(b * 16 + 16)).flat_map(|m| [uses[m].cell, uses[m].hosted]).flatten().collect();
            let mut outs: Vec<(std::cmp::Reverse<usize>, String)> = here
                .iter()
                .map(|&i| &design.cells[i])
                .filter(|c| c.is_output && c.pin.is_none())
                .map(|c| {
                    let others: BTreeSet<Signal> =
                        here.iter().map(|&j| &design.cells[j]).filter(|o| o.name != c.name).flat_map(|o| o.inputs()).collect();
                    (std::cmp::Reverse(c.inputs().into_iter().filter(|s| !others.contains(s)).count()), c.name.clone())
                })
                .collect();
            outs.sort();
            movable.extend(outs.into_iter().map(|x| (0, x.1)));
            FitError::with(
                FitErrorKind::Routing,
                Reason::Uim { block: b, need: need.len(), movable: movable.iter().map(|x| x.1.clone()).collect() },
                format!(
                    "UIM routing failed for block {} ({} distinct inputs) [movable: {}]",
                    atf15xx_arch::block_letter(b),
                    need.len(),
                    movable.iter().map(|x| x.1.clone()).collect::<Vec<_>>().join(",")
                ),
            )
        })?;
        let mut r = vec![];
        for ((src, name), (mux, chosen)) in need.iter().zip(assign) {
            col_of.insert((b, *src), mux);
            sel_of.insert((b, mux), chosen);
            r.push((mux, name.clone(), chosen.vendor_name()));
        }
        r.sort();
        routing.insert(b, r);
    }

    Ok(Routing { routing, col_of, sel_of })
}

/// Bipartite matching of sources onto the 40 UIM muxes of one block.
/// Like [`route_block`], but each requirement may be met by any of its alternative sources (the
/// first is preferred). Returns `(mux, source used)` per requirement.
pub fn route_block_alt(f: Family, need: &[Vec<Source>]) -> Option<Vec<(usize, Source)>> {
    let cands: Vec<Vec<(usize, Source)>> = need
        .iter()
        .map(|alts| alts.iter().flat_map(|s| (0..40).filter(|&m| f.uim_choices(m).contains(s)).map(move |m| (m, *s))).collect())
        .collect();
    let mut owner: [Option<(usize, Source)>; 40] = [None; 40];
    fn augment(i: usize, cands: &[Vec<(usize, Source)>], owner: &mut [Option<(usize, Source)>; 40], seen: &mut [bool; 40]) -> bool {
        for &(m, s) in &cands[i] {
            if seen[m] {
                continue;
            }
            seen[m] = true;
            if owner[m].map_or(true, |(j, _)| augment(j, cands, owner, seen)) {
                owner[m] = Some((i, s));
                return true;
            }
        }
        false
    }
    for i in 0..need.len() {
        let mut seen = [false; 40];
        if !augment(i, &cands, &mut owner, &mut seen) {
            return None;
        }
    }
    let mut out = vec![(0, Source::Gnd); need.len()];
    for (m, o) in owner.iter().enumerate() {
        if let Some((i, s)) = o {
            out[*i] = (m, *s);
        }
    }
    Some(out)
}

pub fn route_block(f: Family, need: &[Source]) -> Option<Vec<usize>> {
    let cands: Vec<Vec<usize>> = need.iter().map(|s| (0..40).filter(|&m| f.uim_choices(m).contains(s)).collect()).collect();
    let mut owner: [Option<usize>; 40] = [None; 40];
    fn augment(i: usize, cands: &[Vec<usize>], owner: &mut [Option<usize>; 40], seen: &mut [bool; 40]) -> bool {
        for &m in &cands[i] {
            if seen[m] {
                continue;
            }
            seen[m] = true;
            if owner[m].map_or(true, |j| augment(j, cands, owner, seen)) {
                owner[m] = Some(i);
                return true;
            }
        }
        false
    }
    for i in 0..need.len() {
        let mut seen = [false; 40];
        if !augment(i, &cands, &mut owner, &mut seen) {
            return None;
        }
    }
    let mut out = vec![0; need.len()];
    for (m, o) in owner.iter().enumerate() {
        if let Some(i) = o {
            out[*i] = m;
        }
    }
    Some(out)
}

/// One UIM input of a block, as [`routable_pins`] sees it: a source that stays, or the feedback
/// or pin of a floating output (which moves with it).
#[derive(Clone, Debug)]
enum RepinNeed {
    Fixed(Source),
    /// The output's register or combinatorial feedback; `pad_too`: an always-enabled output,
    /// whose pin carries the same value
    Fb {
        out: usize,
        pad_too: bool,
    },
    /// The output's pin read as an input (an output with an enable)
    Pad {
        out: usize,
    },
}

/// Pins for a fit's floating outputs (and its floating inputs where they are) under which the
/// blocks' multiplexers take more of the outputs' feedbacks (spec F11.9, a placement of a fit
/// slower than mapped). The fit `r` says what each block reads (its UIM routing) and where
/// each cell is; a floating output (no pin in `d`) may move to another pin of its block, to a
/// free one or swapping with another floating output, so every block reads the same signals,
/// from other macrocells. The cost of a block: the feedbacks of always-enabled outputs that
/// the block can only route through their pins (a maximum matching after every other input:
/// pins add tOD + tIN to the path, F8.5), and, far above, inputs it cannot route at all.
/// Greedy moves, each output in name order to its best macrocell, until a pass changes
/// nothing. `None` when no move lowers the cost.
pub fn routable_pins(d: &Design, r: &FitResult, taken: &BTreeSet<u16>) -> Option<BTreeMap<String, u16>> {
    let dev = r.device;
    let f = dev.family;
    let mcs = f.macrocells();
    let nblk = mcs / 16;
    let place_of: BTreeMap<&str, &Place> = r.placement.iter().map(|(n, p)| (n.as_str(), p)).collect();
    // the floating outputs (in name order) and the macrocell each has now
    let mut outs: Vec<(&str, bool)> = d
        .cells
        .iter()
        .filter(|c| c.is_output && c.pin.is_none())
        .map(|c| (c.name.as_str(), c.oe.is_none() && !(c.registered() && c.storage == Storage::Latch)))
        .collect();
    outs.sort();
    let mut at: Vec<u16> = vec![];
    for (n, _) in &outs {
        match place_of.get(n) {
            Some(Place::Pin { mc, .. }) => at.push(*mc),
            _ => return None,
        }
    }
    let mut out_on: Vec<Option<usize>> = vec![None; mcs + 1];
    for (i, &m) in at.iter().enumerate() {
        out_on[m as usize] = Some(i);
    }
    // what each block reads, the floating outputs' sources by output
    let needs: Vec<Vec<RepinNeed>> = (0..nblk)
        .map(|b| {
            r.routing
                .get(&b)
                .into_iter()
                .flatten()
                .map(|(_, _, vref)| match Source::parse(vref) {
                    Some(Source::Fb(m)) if out_on[m as usize].is_some() => {
                        let o = out_on[m as usize].unwrap();
                        RepinNeed::Fb { out: o, pad_too: outs[o].1 }
                    }
                    Some(Source::Pad(m)) if out_on[m as usize].is_some() => {
                        let o = out_on[m as usize].unwrap();
                        if outs[o].1 {
                            RepinNeed::Fb { out: o, pad_too: true }
                        } else {
                            RepinNeed::Pad { out: o }
                        }
                    }
                    Some(s) => RepinNeed::Fixed(s),
                    None => RepinNeed::Fixed(Source::None),
                })
                .collect()
        })
        .collect();
    // the macrocells a floating output may take: pins of its block not given to anything else
    let fixed_pins: BTreeSet<u16> = taken
        .iter()
        .copied()
        .chain(r.placement.iter().filter(|(n, _)| d.inputs.contains_key(n)).filter_map(|(_, p)| match p {
            Place::Pin { pin, .. } => Some(*pin),
            _ => None,
        }))
        .collect();
    let mut slots: Vec<Vec<u16>> = vec![vec![]; nblk];
    for (p, m) in dev.io_pins() {
        if !fixed_pins.contains(&p) {
            slots[(m as usize - 1) / 16].push(m);
        }
    }
    for s in slots.iter_mut() {
        s.sort();
    }
    // the cost of a block: 1 per output feedback through a pin, 1000 per input it cannot route
    let block_cost = |b: usize, at: &[u16]| -> u64 {
        let ns = &needs[b];
        let cands = |srcs: &[Source]| -> Vec<usize> { (0..40).filter(|&m| srcs.iter().any(|s| f.uim_choices(m).contains(s))).collect() };
        let mut owner: [Option<usize>; 40] = [None; 40];
        let mut lists: Vec<Vec<usize>> = Vec::with_capacity(ns.len() * 2);
        fn augment(i: usize, lists: &[Vec<usize>], owner: &mut [Option<usize>; 40], seen: &mut [bool; 40]) -> bool {
            for &m in &lists[i] {
                if !seen[m] {
                    seen[m] = true;
                    if owner[m].is_none_or(|j| augment(j, lists, owner, seen)) {
                        owner[m] = Some(i);
                        return true;
                    }
                }
            }
            false
        }
        let mut cost = 0u64;
        // every input that has no choice first, then the feedbacks, then the pins of the rest
        for n in ns {
            let l = match *n {
                RepinNeed::Fixed(s) => cands(&[s]),
                RepinNeed::Pad { out } => cands(&[Source::Pad(at[out])]),
                RepinNeed::Fb { .. } => continue,
            };
            lists.push(l);
            if !augment(lists.len() - 1, &lists, &mut owner, &mut [false; 40]) {
                cost += 1000;
            }
        }
        let mut through_pins = vec![];
        for n in ns {
            if let RepinNeed::Fb { out, pad_too } = *n {
                lists.push(cands(&[Source::Fb(at[out])]));
                if !augment(lists.len() - 1, &lists, &mut owner, &mut [false; 40]) {
                    through_pins.push((out, pad_too));
                }
            }
        }
        for (out, pad_too) in through_pins {
            cost += 1;
            if !pad_too {
                cost += 1000;
                continue;
            }
            lists.push(cands(&[Source::Pad(at[out])]));
            if !augment(lists.len() - 1, &lists, &mut owner, &mut [false; 40]) {
                cost += 1000;
            }
        }
        cost
    };
    let total = |at: &[u16]| -> u64 { (0..nblk).map(|b| block_cost(b, at)).sum() };
    let start = total(&at);
    let mut cost = start;
    for _pass in 0..8 {
        let mut moved = false;
        for o in 0..outs.len() {
            let b = (at[o] as usize - 1) / 16;
            let mut best: Option<(u64, Vec<u16>)> = None;
            for &m in &slots[b] {
                if m == at[o] {
                    continue;
                }
                let mut trial = at.clone();
                if let Some(other) = trial.iter().position(|&x| x == m) {
                    trial[other] = at[o];
                }
                trial[o] = m;
                let c = total(&trial);
                if c < best.as_ref().map_or(cost, |x| x.0) {
                    best = Some((c, trial));
                }
            }
            if let Some((c, trial)) = best {
                cost = c;
                at = trial;
                moved = true;
            }
        }
        if !moved || cost == 0 {
            break;
        }
    }
    if cost >= start {
        return None;
    }
    let mut pins: BTreeMap<String, u16> = BTreeMap::new();
    for (i, (n, _)) in outs.iter().enumerate() {
        pins.insert(n.to_string(), dev.mc_pin(at[i]).expect("a pin macrocell"));
    }
    // the floating inputs where the fit put them (the blocks' sources above assume them there)
    for (n, p) in &r.placement {
        if let (Some(None), Place::Pin { pin, .. }) = (d.inputs.get(n), p) {
            pins.insert(n.clone(), *pin);
        }
    }
    Some(pins)
}
