//! A T flip-flop and the XOR's product term (spec F2.8 row 6a, silicon 2026-12-02,
//! `tools/silicon/bench/exp_txor.py`): the register's Q takes the XOR's B input, so PT2 is not
//! on the XOR of a T flip-flop. The design is the bench's (`tools/silicon/designs/txor.tt2`):
//! Y is a T flip-flop with PT1 = e·a and PT2 = d·b. The simulator must give the next states
//! the chip gave for every (`Pt2Mux`, `CasMux`, `Invert`), and the fitter must never put PT2 on
//! the XOR of a T flip-flop (it did until 2026-12-02: 15 of the 161 RTL runs were wrong on the
//! chip while proven against the old model).
use atf15xx_arch::{Device, Family, McBit};
use atf15xx_fit::{Options, Place};
use atf15xx_sim::model::{Model, Options as SimOptions};
use atf15xx_sim::sim::Sim;
use atf15xx_tt2::Tt2 as Pla;
use std::collections::BTreeMap;

const TXOR: &str = "#$ DEVICE  f1508plcc84
#$ PINS  7 ck+:2 d+:80 e+:81 a+:84 b+:1 Y+:4 Z+:5
.i 6
.o 3
.type f
.ilb ck d e a b Y.Q
.ob Y.T Y.C Z
.phase 111
.p 4
--11-- 100
-1--1- 100
1----- 010
-1---- 001
.e
";

/// What the chip did (2026-12-02): `next = (CasMux ? P : sum) ⊕ Invert ⊕ Q`, with P = PT2 if
/// `Pt2Mux` else 1 and PT2 out of the sum when `Pt2Mux` = 1.
fn silicon(pt1: bool, pt2: bool, q: bool, p2: bool, cas: bool, inv: bool) -> bool {
    let sum = pt1 || (!p2 && pt2);
    let p = !p2 || pt2;
    (if cas { p } else { sum }) ^ inv ^ q
}

#[test]
fn simulator_matches_the_chip_for_a_t_flip_flop() {
    let dev = Device::by_name("P1508C84").unwrap();
    let pla = Pla::parse(TXOR).unwrap();
    let opts = Options { device: Some(dev.name.to_string()), ..Options::default() };
    let r = atf15xx_fit::fit(Family::F1508, &pla, &opts).unwrap_or_else(|e| panic!("{e}"));
    let mc = match r.placement.iter().find(|(n, _)| n == "Y").map(|(_, p)| p) {
        Some(Place::Pin { mc, .. }) => *mc as usize,
        p => panic!("Y: {p:?}"),
    };
    let f = Family::F1508;
    for v in 0..8u32 {
        let (p2, cas, inv) = (v & 1 == 1, v & 2 == 2, v & 4 == 4);
        let mut bits = r.fuses.bits.clone();
        bits[f.mc_bit_addr(mc, McBit::Pt2Mux)] = p2;
        bits[f.mc_bit_addr(mc, McBit::CasMux)] = cas;
        bits[f.mc_bit_addr(mc, McBit::Invert)] = inv;
        let m = Model::new(dev, &bits, SimOptions::default());
        let mut sim = Sim::new(&m);
        let mut seed = 0x9e37_79b9u32;
        for step in 0..64 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let (d, e, a, b) = (seed & 1 == 1, seed & 2 == 2, seed & 4 == 4, seed & 8 == 8);
            let mut ext: BTreeMap<u16, bool> = [(80, d), (81, e), (84, a), (1, b), (2, false)].into_iter().collect();
            sim.step(&ext);
            let q = sim.pin_value(4);
            ext.insert(2, true);
            sim.step(&ext);
            assert_eq!(
                sim.pin_value(4),
                silicon(e && a, d && b, q, p2, cas, inv),
                "Pt2Mux {p2} CasMux {cas} Invert {inv}, step {step}: d {d} e {e} a {a} b {b} Q {q}"
            );
        }
    }
}

/// `Y.T = a·!b·!c + !a·b·!c + !a·!b·c + a·b·c` (a 3-input parity, which the general XOR split
/// takes as `c ⊕ (a·!b + !a·b)` on a D flip-flop or a combinatorial cell): on a T flip-flop it
/// must stay four products in the sum.
#[test]
fn fitter_keeps_pt2_off_a_t_flip_flops_xor() {
    let tt2 = "#$ DEVICE  f1502plcc44
#$ PINS  5 ck+:43 a+ b+ c+ Y+
.i 5
.o 2
.type f
.ilb ck a b c Y.Q
.ob Y.T Y.C
.phase 11
.p 5
-100- 10
-010- 10
-001- 10
-111- 10
1---- 01
.e
";
    let dev = Device::by_name("P1502C44").unwrap();
    let pla = Pla::parse(tt2).unwrap();
    for xor in [false, true] {
        let mut opts = Options { device: Some(dev.name.to_string()), ..Options::default() };
        opts.xor_synthesis = xor;
        opts.xor_split = xor;
        let r = atf15xx_fit::fit(Family::F1502, &pla, &opts).unwrap_or_else(|e| panic!("{e}"));
        let dec = atf15xx_arch::decode::decode(Family::F1502, &r.fuses.bits);
        for c in &dec.macrocells {
            let bit = |b: McBit| c.bits.iter().any(|&(k, v)| k == b && v);
            assert!(!(bit(McBit::XorB) && bit(McBit::Pt2Mux)), "T flip-flop with PT2 on the XOR (xor options {xor})");
        }
        // and it is the parity: toggles exactly when a ⊕ b ⊕ c
        let pin = |n: &str| match r.placement.iter().find(|(m, _)| m == n).map(|(_, p)| p) {
            Some(Place::Pin { pin, .. }) | Some(Place::Dedicated { pin, .. }) => *pin,
            p => panic!("{n}: {p:?}"),
        };
        let m = Model::new(dev, &r.fuses.bits, SimOptions::default());
        let mut sim = Sim::new(&m);
        for step in 0..32u32 {
            let v = step.wrapping_mul(5) & 7;
            let mut ext: BTreeMap<u16, bool> =
                [(pin("a"), v & 1 == 1), (pin("b"), v & 2 == 2), (pin("c"), v & 4 == 4), (pin("ck"), false)].into_iter().collect();
            sim.step(&ext);
            let q = sim.pin_value(pin("Y"));
            ext.insert(pin("ck"), true);
            sim.step(&ext);
            assert_eq!(sim.pin_value(pin("Y")), q ^ (v.count_ones() % 2 == 1), "step {step}, inputs {v:03b}");
        }
    }
}
