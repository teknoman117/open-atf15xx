//! Lender cells (spec F4.3): a cascade helper's macrocell also holds a one-product cell. The
//! design, on an ATF1502AS (32 macrocells): 10 combinatorial outputs of 6 products each (one
//! cascade helper each, 4 of its PTs to spare) and 20 buried D registers with one product each,
//! clocked by GCLK1. 30 cells and 10 helpers need 40 macrocells, so it fits only when 8 of the
//! registers share their macrocell with a helper: the register's product in PT2 (`Pt2Mux` = 1),
//! the helper's sum to the cascade (`CasMux` = 1), `x = PT2 ⊕ Invert` (F2.8 row 6, silicon).
//! Checked by simulating the fuses against the equations.
use atf15xx_arch::{Device, Family};
use atf15xx_fit::{Options, Place};
use atf15xx_sim::model::{Model, Options as SimOptions};
use atf15xx_sim::sim::Sim;
use atf15xx_tt2::Tt2 as Pla;
use std::collections::BTreeMap;

const NW: usize = 10;
const NR: usize = 20;

/// R_i.D = A[i % 8] & (A[(i + 3) % 8] == (i even)).
fn r_next(i: usize, a: u32) -> bool {
    let b = |k: usize| (a >> (k % 8)) & 1 == 1;
    b(i) && b(i + 3) == (i % 2 == 0)
}

/// The products of Y_w: R[(6w + p) % NR] & (A[w + p] == (p even)) & A[w + 2p + 1].
fn y_products(w: usize) -> Vec<(usize, usize, bool, usize)> {
    (0..6).map(|p| ((w * 6 + p) % NR, (w + p) % 8, p % 2 == 0, (w + 2 * p + 1) % 8)).collect()
}

fn tt2() -> String {
    let a: Vec<String> = (0..8).map(|i| format!("A{i}")).collect();
    let mut ilb: Vec<String> = a.clone();
    ilb.push("K".into());
    ilb.extend((0..NR).map(|i| format!("R{i}.Q")));
    let mut ob: Vec<String> = vec![];
    for i in 0..NR {
        ob.push(format!("R{i}.D"));
        ob.push(format!("R{i}.C"));
    }
    ob.extend((0..NW).map(|w| format!("Y{w}")));
    let row = |lits: &[(String, bool)], out: &str| -> String {
        let cube: String = ilb.iter().map(|n| lits.iter().find(|(m, _)| m == n).map_or('-', |(_, v)| if *v { '1' } else { '0' })).collect();
        let mask: String = ob.iter().map(|o| if o == out { '1' } else { '0' }).collect();
        format!("{cube} {mask}")
    };
    let mut rows = vec![];
    for i in 0..NR {
        rows.push(row(&[(a[i % 8].clone(), true), (a[(i + 3) % 8].clone(), i % 2 == 0)], &format!("R{i}.D")));
        rows.push(row(&[("K".into(), true)], &format!("R{i}.C")));
    }
    for w in 0..NW {
        for (r, x, v, z) in y_products(w) {
            rows.push(row(&[(format!("R{r}.Q"), true), (a[x].clone(), v), (a[z].clone(), true)], &format!("Y{w}")));
        }
    }
    let pins: Vec<String> =
        a.iter().map(|n| format!("{n}+")).chain(["K+:43".to_string()]).chain((0..NW).map(|w| format!("Y{w}+"))).collect();
    let nodes: Vec<String> = (0..NR).map(|i| format!("R{i}+")).collect();
    format!(
        "#$ DEVICE  f1502plcc44\n#$ PINS {:>3} {} \n#$ NODES {:>2} {} \n.i {}\n.o {}\n.type f\n.ilb  {} \n.ob   {} \n.phase {}\n.p {}\n{}\n.e\n",
        pins.len(),
        pins.join(" "),
        nodes.len(),
        nodes.join(" "),
        ilb.len(),
        ob.len(),
        ilb.join(" "),
        ob.join(" "),
        "1".repeat(ob.len()),
        rows.len(),
        rows.join("\n")
    )
}

fn pin_of(r: &atf15xx_fit::FitResult, name: &str) -> u16 {
    match r.placement.iter().find(|(n, _)| n == name).map(|(_, p)| p) {
        Some(Place::Pin { pin, .. }) | Some(Place::Dedicated { pin, .. }) => *pin,
        p => panic!("{name}: {p:?}"),
    }
}

#[test]
fn helpers_hold_one_product_registers() {
    let dev = Device::by_name("P1502C44").unwrap();
    let pla = Pla::parse(&tt2()).unwrap();
    let opts = Options { device: Some(dev.name.to_string()), ..Options::default() };
    let r = atf15xx_fit::fit(Family::F1502, &pla, &opts).unwrap_or_else(|e| panic!("{e}"));
    // the registers share macrocells with helpers: some register sits below a wide output
    // within its chain
    let mc_of = |n: &str| match r.placement.iter().find(|(m, _)| m == n).map(|(_, p)| p) {
        Some(Place::Pin { mc, .. }) | Some(Place::Node { mc }) => *mc,
        p => panic!("{n}: {p:?}"),
    };
    let ys: Vec<u16> = (0..NW).map(|w| mc_of(&format!("Y{w}"))).collect();
    let lenders = (0..NR).filter(|i| ys.contains(&(mc_of(&format!("R{i}")) + 1))).count();
    assert!(lenders >= NW + NR + NW - 32, "only {lenders} registers in helper macrocells");
    // the fuses against the equations, 64 random input vectors, one clock edge each
    let m = Model::new(dev, &r.fuses.bits, SimOptions::default());
    let a: Vec<u16> = (0..8).map(|i| pin_of(&r, &format!("A{i}"))).collect();
    let (k, y): (u16, Vec<u16>) = (pin_of(&r, "K"), (0..NW).map(|w| pin_of(&r, &format!("Y{w}"))).collect());
    let mut sim = Sim::new(&m);
    let mut q = [false; NR];
    let mut seed = 0x2545_f491u32;
    for step in 0..64 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let v = seed & 0xff;
        let mut ext: BTreeMap<u16, bool> = a.iter().enumerate().map(|(j, &p)| (p, (v >> j) & 1 == 1)).collect();
        ext.insert(k, false);
        sim.step(&ext);
        ext.insert(k, true);
        sim.step(&ext);
        for (i, qi) in q.iter_mut().enumerate() {
            *qi = r_next(i, v);
        }
        for w in 0..NW {
            let want = y_products(w).iter().any(|&(ri, x, val, z)| q[ri] && ((v >> x) & 1 == 1) == val && (v >> z) & 1 == 1);
            assert_eq!(sim.pin_value(y[w]), want, "step {step}: Y{w}, inputs {v:08b}");
        }
    }
}
