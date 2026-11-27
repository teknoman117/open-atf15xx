//! Exact block assignment (exploration, feature `exact`): the floating buried cells to blocks
//! by an integer program (HiGHS through `good_lp`), minimising the largest block fan-in, under
//! the same capacities, fixed cells and avoid list as [`partition_blocks`]. A time limit bounds
//! it; the placer then fills the blocks as with the partitioner's assignment.

use super::*;
use good_lp::{constraint, variable, Expression, ProblemVariables, Solution, SolverModel, Variable};

/// What the solver found: the assignment, its largest block fan-in, and whether that is proven
/// optimal (then no assignment of these cells has a smaller largest fan-in).
pub(super) struct Exact {
    pub assigned: BTreeMap<String, u16>,
    pub fan_max: usize,
    pub optimal: bool,
}

pub(super) fn exact_blocks(
    design: &Design,
    place_of: &BTreeMap<String, Place>,
    reserved: &BTreeSet<u16>,
    demand: &[usize],
    nb: u16,
    avoid: &BTreeSet<(String, u16)>,
    time: f64,
) -> Option<Exact> {
    let nb = nb as usize;
    let mut cap: Vec<f64> = vec![16.0; nb];
    for m in reserved {
        cap[(*m as usize - 1) / 16] -= 1.0;
    }
    // the signals of the cells already placed are in their blocks for free
    let mut fixed_sig: Vec<BTreeSet<u32>> = vec![BTreeSet::new(); nb];
    let mut floating: Vec<usize> = vec![];
    for (i, c) in design.cells.iter().enumerate() {
        match place_of.get(&c.name) {
            Some(Place::Pin { mc, .. }) | Some(Place::Node { mc }) => {
                let b = (*mc as usize - 1) / 16;
                fixed_sig[b].extend(uim_ids(design, c).iter().copied());
                cap[b] -= 1.0;
            }
            None if !c.is_output => floating.push(i),
            _ => {}
        }
    }
    if floating.is_empty() {
        return None;
    }
    let size = |i: usize| (1 + helpers_for(demand[i])) as f64;
    let mut vars = ProblemVariables::new();
    let x: Vec<Vec<Option<Variable>>> = floating
        .iter()
        .map(|&i| {
            (0..nb)
                .map(|b| if avoid.contains(&(design.cells[i].name.clone(), b as u16)) { None } else { Some(vars.add(variable().binary())) })
                .collect()
        })
        .collect();
    let mut signals: Vec<u32> =
        floating.iter().flat_map(|&i| uim_ids(design, &design.cells[i]).iter().copied().collect::<Vec<_>>()).collect();
    signals.sort();
    signals.dedup();
    // y[s][b]: block b reads signal s (fixed to 1 where a placed cell reads it)
    let y: Vec<Vec<Variable>> = signals.iter().map(|_| (0..nb).map(|_| vars.add(variable().min(0.0).max(1.0))).collect()).collect();
    let big_f = vars.add(variable().min(0.0));
    let sum_y: Expression = y.iter().flatten().map(|&v| Expression::from(v)).sum();
    let mut model = vars.minimise(1000.0 * big_f + sum_y).using(good_lp::highs).set_time_limit(time);
    for xi in &x {
        model = model.with(constraint!(xi.iter().flatten().map(|&v| Expression::from(v)).sum::<Expression>() == 1.0));
    }
    for b in 0..nb {
        let used: Expression = floating.iter().zip(&x).filter_map(|(&i, xi)| xi[b].map(|v| size(i) * v)).sum();
        model = model.with(constraint!(used <= cap[b].max(0.0)));
        // the block's fan-in: its fixed signals plus the floating cells' new ones
        let extra = fixed_sig[b].iter().filter(|s| signals.binary_search(s).is_err()).count() as f64;
        let fan: Expression = y.iter().map(|ys| Expression::from(ys[b])).sum::<Expression>() + extra;
        model = model.with(constraint!(fan <= big_f));
        for (k, s) in signals.iter().enumerate() {
            if fixed_sig[b].contains(s) {
                model = model.with(constraint!(y[k][b] >= 1.0));
            }
        }
    }
    for (&i, xi) in floating.iter().zip(&x) {
        for s in uim_ids(design, &design.cells[i]).iter() {
            let k = signals.binary_search(s).unwrap();
            for b in 0..nb {
                if let Some(v) = xi[b] {
                    model = model.with(constraint!(y[k][b] >= v));
                }
            }
        }
    }
    let sol = model.solve().ok()?;
    let optimal = matches!(sol.status(), good_lp::SolutionStatus::Optimal);
    let mut assigned = BTreeMap::new();
    let mut fan: Vec<BTreeSet<u32>> = fixed_sig.clone();
    for (&i, xi) in floating.iter().zip(&x) {
        let b = (0..nb).find(|&b| xi[b].is_some_and(|v| sol.value(v) > 0.5))?;
        assigned.insert(design.cells[i].name.clone(), b as u16);
        fan[b].extend(uim_ids(design, &design.cells[i]).iter().copied());
    }
    let fan_max = fan.iter().map(|s| s.len()).max().unwrap_or(0);
    Some(Exact { assigned, fan_max, optimal })
}
