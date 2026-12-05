use super::arch::PlaArch;
use super::*;
use crate::netlist::Cell;
use rand::{Rng, SeedableRng};
use std::collections::BTreeMap;

fn pad(n: &str) -> Signal {
    Signal::Pad(n.into())
}
fn node(n: &str) -> Signal {
    Signal::Fb(n.into(), false)
}
fn q(n: &str) -> Signal {
    Signal::Fb(n.into(), true)
}
fn sop(products: &[&[(Signal, bool)]]) -> Sop {
    let mut s = Sop::zero();
    for p in products {
        s.push(p.to_vec());
    }
    s
}
fn comb(name: &str, data: Sop) -> Cell {
    let mut c = Cell::new(name);
    c.data = data;
    c
}
/// A registered output.
fn reg(name: &str, data: Sop) -> Cell {
    let mut c = buried(name, data);
    c.is_output = true;
    c
}
/// A register that no pin shows.
fn buried(name: &str, data: Sop) -> Cell {
    let mut c = comb(name, data);
    c.storage = Storage::Dff;
    c.clk = Some(sop(&[&[(pad("clk"), true)]]));
    c
}
fn out(name: &str, data: Sop) -> Cell {
    let mut c = comb(name, data);
    c.is_output = true;
    c
}
fn design(inputs: &[&str], cells: Vec<Cell>) -> Design {
    let mut d = Design { name: "t".into(), cells, ..Default::default() };
    for i in inputs.iter().chain(&["clk"]) {
        d.inputs.insert(i.to_string(), None);
        d.input_order.push(i.to_string());
    }
    d
}

use super::check::evaluate;

/// `mapped` behaves as `d`: from all registers at 0, under `n` random inputs in a row, every
/// output of the two is the same in every cycle (registers may differ: a mapping retimes).
fn assert_same_sequence(d: &Design, mapped: &Design, n: usize, what: &str) {
    if let Some(diff) = super::check::first_difference(d, mapped, n, 13) {
        panic!("{what}: {diff}");
    }
}

/// `mapped` computes what `d` does, in every cell the two share, under `n` random assignments
/// (a mapping without retimed nodes), and behaves as `d` over a sequence of inputs.
fn assert_same(d: &Design, mapped: &Design, n: usize, what: &str) {
    assert_same_sequence(d, mapped, n, what);
    if mapped.cells.iter().any(|c| c.storage != Storage::Comb && d.cell(&c.name).is_some_and(|o| o.storage == Storage::Comb)) {
        return;
    }
    let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(7);
    let mut sigs: Vec<Signal> = d.inputs.keys().map(|n| pad(n)).collect();
    sigs.extend(d.cells.iter().filter(|c| c.storage != Storage::Comb).map(|c| q(&c.name)));
    for round in 0..n {
        let env: BTreeMap<Signal, bool> = sigs.iter().map(|s| (s.clone(), rng.random::<bool>())).collect();
        let (a, b) = (evaluate(d, &env), evaluate(mapped, &env));
        for (name, v) in &b {
            // (a node built as the foldback of its complement comes out inverted)
            assert!(a[name] == *v || mapped.fold_hints.contains(name), "{what}: cell {name} differs in round {round}");
        }
    }
    for c in d.cells.iter().filter(|c| c.is_output) {
        assert!(mapped.cell(&c.name).is_some(), "{what}: {} is gone", c.name);
    }
}

/// [`assert_same`] for the outputs and registers only (a node may come out inverted).
fn assert_same_outputs(d: &Design, mapped: &Design, n: usize, what: &str) {
    let mut only = mapped.clone();
    let keep: Vec<String> = d.cells.iter().filter(|c| c.is_output || c.storage != Storage::Comb).map(|c| c.name.clone()).collect();
    let all = mapped.clone();
    // evaluate in the whole mapped netlist, compare the kept cells
    let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(11);
    let mut sigs: Vec<Signal> = d.inputs.keys().map(|n| pad(n)).collect();
    sigs.extend(d.cells.iter().filter(|c| c.storage != Storage::Comb).map(|c| q(&c.name)));
    for round in 0..n {
        let env: BTreeMap<Signal, bool> = sigs.iter().map(|s| (s.clone(), rng.random::<bool>())).collect();
        let (a, b) = (evaluate(d, &env), evaluate(&all, &env));
        for name in &keep {
            assert_eq!(a[name], b[name], "{what}: cell {name} differs in round {round}");
        }
    }
    only.cells.clear();
}

fn atf() -> PlaArch {
    PlaArch::atf15xx(atf15xx_arch::Family::F1508, "-10").unwrap()
}

/// An n-bit counter as a ripple of AND gates: every bit a T flip-flop of one product term, the
/// carries absorbed, one level.
#[test]
fn counter_bits_become_toggles() {
    let n = 12;
    let mut cells = vec![];
    for i in 0..n {
        let name = format!("q{i}");
        if i == 0 {
            cells.push(reg(&name, sop(&[&[(q("q0"), false)]])));
            continue;
        }
        let carry = if i == 1 { q("q0") } else { node(&format!("c{i}")) };
        if i > 1 {
            let before = if i == 2 { q("q0") } else { node(&format!("c{}", i - 1)) };
            cells.push(comb(&format!("c{i}"), sop(&[&[(before, true), (q(&format!("q{}", i - 1)), true)]])));
        }
        cells.push(reg(&name, sop(&[&[(q(&name), true), (carry.clone(), false)], &[(q(&name), false), (carry, true)]])));
    }
    let d = design(&[], cells);
    let arch = atf();
    let m = Mapper::new(&d, &arch, &MapOptions::for_arch(&arch));
    let fast = m.map(0.0, &Prices::PLAIN);
    assert_same(&d, &fast.design, 200, "counter");
    // (bit 0 always toggles: `D = !Q`, not a T flip-flop without a term)
    assert_eq!((fast.cells, fast.helpers, fast.toggles, fast.absorbed), (n, 0, n - 1, n - 2));
    assert!(fast.design.cells.iter().all(|c| (c.storage == Storage::Tff || c.name == "q0") && c.data.0.len() == 1));
    let dl = &arch.delays;
    assert_eq!(fast.delay, dl.reg_out + dl.route + dl.array + dl.setup);
    // without T flip-flops: bit i is its own Q on the XOR term and the carry on the sum, 2
    // terms, where the flat cover's i + 1 terms would need expansion (from bit 5)
    let mut o = MapOptions::for_arch(&arch);
    o.toggles = false;
    let m = Mapper::new(&d, &arch, &o);
    let fast = m.map(0.0, &Prices::PLAIN);
    assert_same(&d, &fast.design, 200, "counter with XOR terms");
    assert_eq!((fast.cells, fast.helpers, fast.toggles, fast.design.xor_given.len()), (n, 0, 0, n - 5));
    for (name, (full, x)) in &fast.design.xor_given {
        assert_eq!(&fast.design.cell(name).unwrap().data, full);
        assert_eq!((x.p.len(), x.g.0.len().min(x.gbar.0.len())), (1, 1), "{name}");
    }
    // with neither: bit i as a D flip-flop takes i + 1 terms flat; the mapper keeps the bound
    // it is given, and gives the cells back for two more levels
    // (nor a clock enable: with one, bit i is `D = !Q` enabled by the carry)
    let arch = PlaArch { clock_enable: false, ..atf() };
    let m = Mapper::new(&d, &arch, &o);
    let r = m.map(0.0, &Prices::PLAIN);
    assert_same(&d, &r.design, 200, "counter with clock enables");
    assert_eq!((r.cells, r.helpers, r.design.xor_given.len()), (n, 0, n - 5));
    let arch = PlaArch { xor_term: false, ..atf() };
    let r = Mapper::new(&d, &arch, &o).map(0.0, &Prices::PLAIN);
    assert_same(&d, &r.design, 200, "counter with clock enables");
    assert_eq!((r.cells, r.helpers, r.enables), (n, 0, n - 2));
    // (and no retiming: carries as registers of their own next value are as fast as flat)
    let arch = PlaArch { xor_term: false, t_flip_flop: false, clock_enable: false, ..atf() };
    let m = Mapper::new(&d, &arch, &MapOptions { retime: false, ..MapOptions::for_arch(&arch) });
    let fast = m.map(0.0, &Prices::PLAIN);
    assert_same(&d, &fast.design, 200, "counter of D flip-flops");
    assert_eq!(fast.toggles, 0);
    let dl = &arch.delays;
    assert_eq!(fast.delay, dl.reg_out + dl.route + dl.array + arch.expand_delay(n) + dl.setup);
    let small = m.map(fast.delay + 2.0 * m.level(), &Prices::PLAIN);
    assert_same(&d, &small.design, 200, "counter of D flip-flops, two more levels");
    assert!(small.area < fast.area, "{} cells after {}", small.area, fast.area);
    assert!(small.delay <= fast.delay + 2.0 * m.level() + 1e-9);
}

/// A register that loads under a two-literal condition and holds otherwise takes a clock
/// enable: the data alone on the sum, the condition on the enable's product term. Where the
/// condition is a sum, there is no such term, and the register keeps its hold path.
#[test]
fn a_hold_becomes_a_clock_enable() {
    let d5 = |k: usize| pad(&format!("d{k}"));
    // r <= (a & b) ? (d0 d1 + d2 d3 + d4 d5 + d6 d7 + d8 d9) : r
    let mut data: Vec<Vec<(Signal, bool)>> =
        (0..5).map(|k| vec![(pad("a"), true), (pad("b"), true), (d5(2 * k), true), (d5(2 * k + 1), true)]).collect();
    data.push(vec![(pad("a"), false), (q("r"), true)]);
    data.push(vec![(pad("b"), false), (q("r"), true)]);
    let mut inputs: Vec<String> = (0..10).map(|k| format!("d{k}")).collect();
    inputs.extend(["a".to_string(), "b".to_string(), "c".to_string()]);
    let refs: Vec<&[(Signal, bool)]> = data.iter().map(|p| p.as_slice()).collect();
    // s <= (a | c) ? d0 : s
    let s = sop(&[
        &[(pad("a"), true), (d5(0), true)],
        &[(pad("c"), true), (d5(0), true)],
        &[(pad("a"), false), (pad("c"), false), (q("s"), true)],
    ]);
    let d = design(&inputs.iter().map(|s| s.as_str()).collect::<Vec<_>>(), vec![reg("r", sop(&refs)), reg("s", s)]);
    let arch = atf();
    let m = Mapper::new(&d, &arch, &MapOptions::for_arch(&arch));
    let r = m.map(0.0, &Prices::PLAIN);
    assert_same(&d, &r.design, 400, "enable");
    // (5 data terms and the enable's: still a helper; the narrow one below saves it)
    assert_eq!((r.cells, r.helpers, r.enables), (2, 1, 1));
    let c = r.design.cell("r").unwrap();
    assert_eq!(c.ce, Some(sop(&[&[(pad("a"), true), (pad("b"), true)]])));
    assert_eq!((c.data.0.len(), c.storage), (5, Storage::Dff));
    // (r reads 13 signals: a wide cut, its covers by composition. With 8 data inputs it is a
    // narrow one, by truth table, and comes out the same)
    let mut narrow = d.clone();
    narrow.cells[0].data.0.remove(4);
    let r = Mapper::new(&narrow, &arch, &MapOptions::for_arch(&arch)).map(0.0, &Prices::PLAIN);
    assert_same(&narrow, &r.design, 400, "enable, narrow");
    assert_eq!((r.cells, r.helpers, r.enables, r.design.cell("r").unwrap().data.0.len()), (2, 0, 1, 4));
    assert!(r.design.cell("s").unwrap().ce.is_none());
    // an architecture without a clock enable keeps the hold paths
    let arch = PlaArch { clock_enable: false, ..atf() };
    let r = Mapper::new(&d, &arch, &MapOptions::for_arch(&arch)).map(0.0, &Prices::PLAIN);
    assert_same(&d, &r.design, 400, "no enable");
    assert_eq!(r.enables, 0);
}

/// A shared node that flattening would copy: the fastest cover pays for the level it saves
/// with cells, one more level allowed gives them back.
#[test]
fn a_delay_bound_trades_cells() {
    let a = |i: usize| pad(&format!("a{i}"));
    // n = a0 a1 + a2 a3 + a4 a5; r_i = n & (b_i0 b_i1 + b_i2 b_i3 + b_i4 b_i5): 9 terms flat
    let mut cells = vec![comb("n", sop(&[&[(a(0), true), (a(1), true)], &[(a(2), true), (a(3), true)], &[(a(4), true), (a(5), true)]]))];
    let mut inputs: Vec<String> = (0..6).map(|i| format!("a{i}")).collect();
    for i in 0..3 {
        let b = |k: usize| pad(&format!("b{i}{k}"));
        inputs.extend((0..6).map(|k| format!("b{i}{k}")));
        cells.push(comb(
            &format!("m{i}"),
            sop(&[&[(b(0), true), (b(1), true)], &[(b(2), true), (b(3), true)], &[(b(4), true), (b(5), true)]]),
        ));
        cells.push(reg(&format!("r{i}"), sop(&[&[(node("n"), true), (node(&format!("m{i}")), true)]])));
        // (a register behind it, so that the paths to r_i are paths from registers)
        cells.push(reg(&format!("s{i}"), sop(&[&[(q(&format!("r{i}")), true)]])));
    }
    // the inputs of n and m_i from registers
    let d0 = design(&inputs.iter().map(|s| s.as_str()).collect::<Vec<_>>(), cells);
    let mut d = d0.clone();
    for name in &inputs {
        d.cells.push(reg(&format!("{name}_r"), sop(&[&[(pad(name), true)]])));
    }
    for c in d.cells.iter_mut() {
        for p in c.data.0.iter_mut() {
            for (s, _) in p.iter_mut() {
                if let Signal::Pad(n) = s {
                    if n != "clk" && !c.name.ends_with("_r") {
                        *s = q(&format!("{n}_r"));
                    }
                }
            }
        }
    }
    let arch = atf();
    // (without retiming: n as a register of its own would be as fast as the flat cells)
    let m = Mapper::new(&d, &arch, &MapOptions { retime: false, ..MapOptions::for_arch(&arch) });
    let fast = m.map(0.0, &Prices::PLAIN);
    let small = m.map(m.fastest_delay(&Prices::PLAIN) + m.level(), &Prices::PLAIN);
    assert_same(&d, &fast.design, 300, "fast");
    assert_same(&d, &small.design, 300, "small");
    let regs = 6 + inputs.len();
    // fast: every r_i flat, 9 terms, one helper each; small: n and r_i reading it
    assert_eq!((fast.cells - regs, fast.helpers, fast.absorbed), (0, 3, 4));
    assert_eq!((small.cells - regs, small.helpers, small.absorbed), (1, 0, 3));
    assert!(small.delay > fast.delay && small.delay <= fast.delay + m.level() + 1e-9);
}

/// Random netlists of gates, registers and outputs, mapped for each architecture at the
/// fastest bound and at looser ones: every mapping computes what the netlist does, no cell
/// has more terms than the architecture gives one, and a looser bound never takes more area.
#[test]
fn random_netlists_keep_their_function() {
    let archs = [atf(), PlaArch::xc9500xl_like(), PlaArch::plain(6, 10, 22)];
    for seed in 0..40u64 {
        let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(seed);
        let inputs: Vec<String> = (0..6 + seed as usize % 5).map(|i| format!("i{i}")).collect();
        let n_regs = 2 + seed as usize % 4;
        let mut avail: Vec<Signal> = inputs.iter().map(|n| pad(n)).collect();
        avail.extend((0..n_regs).map(|i| q(&format!("r{i}"))));
        let mut cells: Vec<Cell> = vec![];
        let gate = |rng: &mut rand_chacha::ChaCha8Rng, avail: &[Signal]| -> Sop {
            let pick = |rng: &mut rand_chacha::ChaCha8Rng| (avail[rng.random_range(0..avail.len())].clone(), rng.random::<bool>());
            let (a, b, c) = (pick(rng), pick(rng), pick(rng));
            match rng.random_range(0..4) {
                0 => sop(&[&[a, b]]),
                1 => sop(&[&[a], &[b]]),
                2 => sop(&[&[(a.0.clone(), true), (b.0.clone(), false)], &[(a.0, false), (b.0, true)]]),
                _ => sop(&[&[a.clone(), b], &[(a.0, !a.1), c]]),
            }
        };
        for g in 0..20 + seed as usize % 30 {
            let name = format!("g{g}");
            let mut c = comb(&name, gate(&mut rng, &avail));
            c.active_low = rng.random_range(0..8) == 0;
            cells.push(c);
            avail.push(node(&name));
        }
        for i in 0..n_regs {
            cells.push(reg(&format!("r{i}"), gate(&mut rng, &avail)));
        }
        for i in 0..3 {
            cells.push(out(&format!("o{i}"), gate(&mut rng, &avail)));
        }
        let d = design(&inputs.iter().map(|s| s.as_str()).collect::<Vec<_>>(), cells);
        for arch in &archs {
            let m = Mapper::new(&d, arch, &MapOptions::for_arch(arch));
            let mut last = f64::INFINITY;
            // (every other netlist with foldbacks at a price, where the architecture has them)
            let prices = if seed % 2 == 0 { Prices::PLAIN } else { Prices { helper: 0.3, fold: Some(0.25), input: 0.0 } };
            for k in 0..4 {
                let bound = m.fastest_delay(&prices) + k as f64 * m.level();
                let r = m.map(bound, &prices);
                assert!(arch.foldback.is_some() || r.folds + r.factored == 0);
                let what = format!("seed {seed}, {}, bound +{k}", arch.name);
                assert_same(&d, &r.design, 64, &what);
                assert!(r.delay <= bound + 1e-9, "{what}: delay {} over the bound {bound}", r.delay);
                for c in &r.design.cells {
                    let terms = c.data.0.len().min(c.data.complement().0.len());
                    assert!(terms <= arch.max_terms(), "{what}: {} has {terms} terms", c.name);
                    assert!(arch.t_flip_flop || c.storage != Storage::Tff, "{what}: a T flip-flop");
                }
                assert!(r.area <= last + 2.0, "{what}: area {} after {last}", r.area);
                last = last.min(r.area);
            }
        }
    }
}

/// Sums of literals that several cells multiply: flat, every cell takes a helper; with
/// foldbacks at a price and a level to spare, the sums become foldbacks (or factor the cells'
/// sums), and every cell is one cell. A cell left flat is named, so that the planner does not
/// factor it.
#[test]
fn foldbacks_take_the_place_of_helpers() {
    let p = |n: &str| pad(n);
    let or3 = |a: &str, b: &str, c: &str| sop(&[&[(p(a), true)], &[(p(b), true)], &[(p(c), true)]]);
    let mut cells = vec![comb("n", or3("a", "b", "c"))];
    let mut inputs: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
    for i in 0..4 {
        let (x, y, z) = (format!("x{i}"), format!("y{i}"), format!("z{i}"));
        cells.push(comb(&format!("m{i}"), or3(&x, &y, &z)));
        // o_i = n·m_i ⊕ w_i: 11 terms in either polarity
        let (nm, w) = (vec![(node("n"), true), (node(&format!("m{i}")), true)], p(&format!("w{i}")));
        let mut on = nm.clone();
        on.push((w.clone(), false));
        cells.push(out(&format!("o{i}"), sop(&[&on, &[(node("n"), false), (w.clone(), true)], &[(nm[1].0.clone(), false), (w, true)]])));
        inputs.extend([x, y, z, format!("w{i}")]);
    }
    let d = design(&inputs.iter().map(|s| s.as_str()).collect::<Vec<_>>(), cells);
    // (without the XOR term, which would take w_i and leave the complement's two terms)
    let arch = PlaArch { xor_term: false, ..atf() };
    let m = Mapper::new(&d, &arch, &MapOptions::for_arch(&arch));
    let prices = Prices { helper: 1.0, fold: Some(0.25), input: 0.0 };
    let fast = m.map(0.0, &prices);
    assert_same(&d, &fast.design, 300, "flat");
    assert_eq!((fast.cells, fast.helpers, fast.folds, fast.factored), (4, 8, 0, 0));
    assert_eq!(fast.design.flat_sums.len(), 4);
    let small = m.map(fast.delay + arch.delays.foldback, &prices);
    assert_same(&d, &small.design, 300, "with foldbacks");
    assert_eq!((small.cells, small.helpers), (4, 0));
    assert!(small.folds + small.factored > 0);
    assert_eq!(small.delay, fast.delay + arch.delays.foldback);
    // the fitter's netlist passes make foldbacks of the nodes the mapper names
    let mut made = small.design.clone();
    for n in small.design.fold_hints.clone() {
        assert!(made.node_to_foldback(&n), "{n} is not a foldback");
    }
    assert_eq!(made.folds.len(), small.folds);
    // without foldbacks at any price nothing changes with the bound
    let plain = m.map(fast.delay + arch.delays.foldback, &Prices::PLAIN);
    assert_eq!((plain.cells, plain.helpers, plain.folds, plain.factored), (4, 8, 0, 0));
}

/// A product that its readers read inverted is a foldback too: the foldback is its
/// complement, and the readers' literals turn.
#[test]
fn an_inverted_product_is_a_foldback() {
    let p = |n: &str| pad(n);
    let and3 = |a: &str, b: &str, c: &str| sop(&[&[(p(a), true), (p(b), true), (p(c), true)]]);
    let mut cells = vec![comb("x", and3("a", "b", "c")), comb("y", and3("e", "f", "g"))];
    for i in 0..3 {
        // !x & !y & d_i + x & y & !d_i: 10 terms flat, more in the other polarity
        let di = p(&format!("d{i}"));
        cells.push(out(
            &format!("o{i}"),
            sop(&[&[(node("x"), false), (node("y"), false), (di.clone(), true)], &[(node("x"), true), (node("y"), true), (di, false)]]),
        ));
    }
    let d = design(&["a", "b", "c", "e", "f", "g", "d0", "d1", "d2"], cells);
    let arch = PlaArch { xor_term: false, ..atf() };
    let m = Mapper::new(&d, &arch, &MapOptions::for_arch(&arch));
    let prices = Prices { helper: 1.0, fold: Some(0.25), input: 0.0 };
    let r = m.map(m.fastest_delay(&prices) + arch.delays.foldback, &prices);
    assert_same_outputs(&d, &r.design, 300, "turned");
    // (one of the two as a foldback is enough: the other's three inverted literals fit)
    assert_eq!((r.cells, r.helpers), (3, 0));
    assert!(r.folds >= 1);
    let mut made = r.design.clone();
    for n in r.design.fold_hints.clone() {
        assert!(made.node_to_foldback(&n), "{n} is not a foldback");
    }
    assert!(made.cells.iter().all(|c| c.data.0.len() <= arch.cell_terms));
    assert_same_outputs(&d, &made, 300, "as foldbacks");
}

/// A node behind buried registers becomes a register in front of them where that is the
/// smaller cover, and the registers nothing reads any more are left out: `n = ra0 & ra1 & ra2`,
/// read by two registered outputs, is a register of the pins `a0 & a1 & a2`. Where the node is
/// 1 with all registers at 0 (`m = !ra0 & !ra1 & !ra2`), the new register stores its
/// complement.
#[test]
fn a_node_behind_registers_is_retimed() {
    let mut cells = vec![];
    for n in ["a0", "a1", "a2", "b0", "b1"] {
        cells.push(buried(&format!("r{n}"), sop(&[&[(pad(n), true)]])));
    }
    cells.push(comb("n", sop(&[&[(q("ra0"), true), (q("ra1"), true), (q("ra2"), true)]])));
    cells.push(comb("m", sop(&[&[(q("ra0"), false), (q("ra1"), false), (q("ra2"), false)]])));
    cells.push(reg("o1", sop(&[&[(node("n"), true), (q("rb0"), true)], &[(node("m"), true), (q("rb1"), true)]])));
    cells.push(reg("o2", sop(&[&[(node("n"), true), (q("rb1"), false)], &[(node("m"), true), (q("rb0"), false)]])));
    let d = design(&["a0", "a1", "a2", "b0", "b1"], cells);
    let arch = atf();
    let m = Mapper::new(&d, &arch, &MapOptions::for_arch(&arch));
    let r = m.map(0.0, &Prices::PLAIN);
    assert_same_sequence(&d, &r.design, 500, "retimed");
    // o1, o2, rb0, rb1, and n and m as registers; ra0, ra1 and ra2 gone
    assert_eq!((r.cells, r.retimed, r.dropped), (6, 2, 3));
    let n = r.design.cell("n").unwrap();
    assert_eq!((n.storage, n.data.0.len(), n.active_low), (Storage::Dff, 1, false));
    assert_eq!(n.data.signals(), vec![pad("a0"), pad("a1"), pad("a2")]);
    // m is 1 at reset: its register stores !m, and the readers read it inverted
    assert_eq!(r.design.cell("m").unwrap().storage, Storage::Dff);
    assert!(r.design.cell("o1").unwrap().data.0.iter().any(|p| p.contains(&(q("m"), false))));
    assert!(r.design.cell("ra0").is_none() && r.design.cell("rb0").is_some());
    // without retiming everything stays: seven cells
    let o = MapOptions { retime: false, ..MapOptions::for_arch(&arch) };
    let r = Mapper::new(&d, &arch, &o).map(0.0, &Prices::PLAIN);
    assert_same(&d, &r.design, 300, "not retimed");
    assert_eq!((r.cells, r.retimed, r.dropped), (7, 0, 0));
    // and where retiming saves nothing it is not done: with two registers behind n and m,
    // six cells either way, the design's registers stay
    let mut same = d.clone();
    same.cells.retain(|c| c.name != "ra2");
    for c in same.cells.iter_mut() {
        c.data.0.iter_mut().for_each(|p| p.retain(|(s, _)| *s != q("ra2")));
    }
    same.inputs.remove("a2");
    same.input_order.retain(|n| n != "a2");
    let r = Mapper::new(&same, &arch, &MapOptions::for_arch(&arch)).map(0.0, &Prices::PLAIN);
    assert_same(&same, &r.design, 300, "no gain");
    assert_eq!((r.cells, r.retimed, r.dropped), (6, 0, 0));
}

/// The XOR term on a wide cut (more leaves than a truth table has): `o = a ⊕ (b0·…·b12)`
/// is 14 products flat, two cells; with `a` on the XOR term it is the AND alone, one cell
/// of two product terms.
#[test]
fn a_wide_cut_takes_the_xor_term() {
    let bs: Vec<String> = (0..13).map(|i| format!("b{i}")).collect();
    let and: Vec<(Signal, bool)> = bs.iter().map(|b| (pad(b), true)).collect();
    let cells =
        vec![comb("n", sop(&[&and])), out("o", sop(&[&[(pad("a"), true), (node("n"), false)], &[(pad("a"), false), (node("n"), true)]]))];
    let mut inputs: Vec<&str> = bs.iter().map(|s| s.as_str()).collect();
    inputs.push("a");
    let d = design(&inputs, cells);
    let arch = atf();
    let o = MapOptions { wide_xor: true, ..MapOptions::for_arch(&arch) };
    let r = Mapper::new(&d, &arch, &o).map(0.0, &Prices::PLAIN);
    assert_same(&d, &r.design, 400, "wide XOR");
    assert_eq!((r.cells, r.helpers), (1, 0));
    let (_, x) = r.design.xor_given.get("o").expect("o split for the XOR term");
    assert_eq!((x.p.len(), x.g.0.len().min(x.gbar.0.len())), (1, 1));
    // without the XOR term: the flat cover and its helpers
    let arch = PlaArch { xor_term: false, ..atf() };
    let r = Mapper::new(&d, &arch, &o).map(0.0, &Prices::PLAIN);
    assert_same(&d, &r.design, 400, "wide, no XOR");
    assert!(r.helpers > 0 || r.cells > 1);
}

/// Special functions flattened into the nodes they read (spec F11.8): two outputs enabled by
/// decoded conditions of two select pins, as a `case` leaves them. `n0 = !s0·!s1`,
/// `n1 = s0·!s1`; `x`'s enable `!n1` is the complement of one product of the pins (a
/// foldback), `y`'s enable `n0` one product. Neither node is read by anything else, so both
/// go; an enable that would need a macrocell of its own (`z`: `n0 + s0·s1·a`, two products
/// and a two-product complement) is left reading its node.
#[test]
fn special_functions_take_in_the_nodes_they_read() {
    let (s0, s1, a) = (pad("s0"), pad("s1"), pad("a"));
    let n0 = comb("n0", sop(&[&[(s0.clone(), false), (s1.clone(), false)]]));
    let n1 = comb("n1", sop(&[&[(s0.clone(), true), (s1.clone(), false)]]));
    let mut x = out("x", sop(&[&[(a.clone(), true)]]));
    x.oe = Some(sop(&[&[(node("n1"), false)]]));
    let mut y = out("y", sop(&[&[(a.clone(), false)]]));
    y.oe = Some(sop(&[&[(node("n0"), true)]]));
    let mut d = design(&["s0", "s1", "a"], vec![n0.clone(), n1.clone(), x.clone(), y.clone()]);
    assert_eq!(d.inline_special_nodes(&[]), 2);
    let oe = |d: &Design, n: &str| d.cell(n).unwrap().oe.clone().unwrap();
    assert!(oe(&d, "x").signals().iter().chain(oe(&d, "y").signals().iter()).all(|s| matches!(s, Signal::Pad(_))));
    assert_eq!(oe(&d, "y").0.len(), 1);
    assert_eq!(oe(&d, "x").complement().0.len(), 1);
    // kept nodes are not looked into
    let mut k = design(&["s0", "s1", "a"], vec![n0.clone(), n1.clone(), x, y]);
    assert_eq!(k.inline_special_nodes(&["n0".to_string(), "n1".to_string()]), 0);
    // an enable that would not stay in place is left alone
    let mut z = out("z", sop(&[&[(a.clone(), true)]]));
    z.oe = Some(sop(&[&[(node("n0"), true)], &[(s0, true), (s1, true), (a, true)]]));
    let mut d2 = design(&["s0", "s1", "a"], vec![n0, n1, z]);
    assert_eq!(d2.inline_special_nodes(&[]), 0);
    assert!(oe(&d2, "z").signals().contains(&node("n0")));
}

/// A latch built of gates (a combinatorial loop) is mapped around: the node that closes the
/// loop stays a cell.
#[test]
fn a_loop_of_gates_is_kept() {
    let d = design(
        &["s", "r"],
        vec![
            comb("x", sop(&[&[(pad("s"), true)], &[(node("y"), true), (pad("r"), false)]])),
            comb("y", sop(&[&[(node("x"), true)]])),
            out("o", sop(&[&[(node("y"), true)]])),
        ],
    );
    let arch = atf();
    let m = Mapper::new(&d, &arch, &MapOptions::for_arch(&arch));
    let r = m.map(0.0, &Prices::PLAIN);
    assert!(r.design.cell("o").is_some());
    // one of x, y is the loop's cell, and every signal read has a driver
    for c in &r.design.cells {
        for s in c.data.signals() {
            if let Signal::Fb(n, false) = &s {
                assert!(r.design.cell(n).is_some(), "{} reads {n}, which is gone", c.name);
            }
        }
    }
    assert!(r.design.cell("x").is_some() || r.design.cell("y").is_some());
}
