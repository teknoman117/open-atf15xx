//! Foldbacks in the block assignment (spec F4.6a rule 9a, 2026-12-02): a block takes a cell only
//! while every foldback its cells read still finds a host there.
//!
//! The design, on an ATF1504AS (four blocks of 16): three groups of five outputs. Every output
//! of a group is five products, each reading one of the group's five foldback signals
//! (`n = a + b`, the foldback of `!a·!b`): a full macrocell, which cannot host a foldback. Filled
//! in the vendor's order, block A got 15 of the outputs and wanted 15 foldbacks on its one free
//! macrocell; the fit then fell back to the nodes as macrocells (30 instead of 15). With the
//! rule, an output goes to the next block once `foldbacks + macrocells that cannot host > 16`.
use atf15xx_arch::{Device, Family};
use atf15xx_fit::{Options, Place};
use atf15xx_sim::model::{Model, Options as SimOptions};
use atf15xx_sim::sim::Sim;
use atf15xx_tt2::Tt2 as Pla;
use std::collections::BTreeMap;

const GROUPS: usize = 3;
const K: usize = 5;

fn tt2() -> String {
    let mut ilb: Vec<String> = (0..K).map(|i| format!("E{i}")).collect();
    for g in 0..GROUPS {
        ilb.extend((0..K).flat_map(|i| [format!("A{g}_{i}"), format!("B{g}_{i}")]));
    }
    let inputs = ilb.clone();
    let nodes: Vec<String> = (0..GROUPS).flat_map(|g| (0..K).map(move |i| format!("N{g}_{i}"))).collect();
    ilb.extend(nodes.iter().cloned());
    let outs: Vec<String> = (0..GROUPS).flat_map(|g| (0..K).map(move |j| format!("Y{g}_{j}"))).collect();
    let ob: Vec<String> = nodes.iter().chain(&outs).cloned().collect();
    let row = |lits: &[&str], out: &str| -> String {
        let cube: String = ilb.iter().map(|n| if lits.contains(&n.as_str()) { '1' } else { '-' }).collect();
        let mask: String = ob.iter().map(|o| if o == out { '1' } else { '0' }).collect();
        format!("{cube} {mask}")
    };
    let mut rows = vec![];
    for g in 0..GROUPS {
        for i in 0..K {
            rows.push(row(&[&format!("A{g}_{i}")], &format!("N{g}_{i}")));
            rows.push(row(&[&format!("B{g}_{i}")], &format!("N{g}_{i}")));
        }
        for j in 0..K {
            for i in 0..K {
                rows.push(row(&[&format!("N{g}_{i}"), &format!("E{}", (i + j) % K)], &format!("Y{g}_{j}")));
            }
        }
    }
    let pins: Vec<String> = inputs.iter().chain(&outs).map(|n| format!("{n}+")).collect();
    let node_decl: Vec<String> = nodes.iter().map(|n| format!("{n}+")).collect();
    format!(
        "#$ DEVICE  f1504tqfp100\n#$ PINS {:>3} {} \n#$ NODES {:>2} {} \n.i {}\n.o {}\n.type f\n.ilb  {} \n.ob   {} \n.phase {}\n.p {}\n{}\n.e\n",
        pins.len(),
        pins.join(" "),
        node_decl.len(),
        node_decl.join(" "),
        ilb.len(),
        ob.len(),
        ilb.join(" "),
        ob.join(" "),
        "1".repeat(ob.len()),
        rows.len(),
        rows.join("\n")
    )
}

#[test]
fn blocks_keep_hosts_for_their_foldbacks() {
    let dev = Device::by_name("P1504T100").unwrap();
    let pla = Pla::parse(&tt2()).unwrap();
    let nodes: Vec<String> = (0..GROUPS).flat_map(|g| (0..K).map(move |i| format!("N{g}_{i}"))).collect();
    let opts = Options { device: Some(dev.name.to_string()), fold_nodes: nodes.clone(), ..Options::default() };
    let r = atf15xx_fit::fit(Family::F1504, &pla, &opts).unwrap_or_else(|e| panic!("{e}"));
    // the nodes are foldbacks: none has a macrocell of its own
    for n in &nodes {
        assert!(!r.placement.iter().any(|(m, _)| m == n), "{n} is a macrocell node");
    }
    let pin = |n: &str| match r.placement.iter().find(|(m, _)| m == n).map(|(_, p)| p) {
        Some(Place::Pin { pin, .. }) | Some(Place::Dedicated { pin, .. }) => *pin,
        p => panic!("{n}: {p:?}"),
    };
    // the fuses against the equations
    let m = Model::new(dev, &r.fuses.bits, SimOptions::default());
    let mut sim = Sim::new(&m);
    let mut seed = 0x1234_5678_9abc_def1u64;
    for step in 0..200 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let e = |i: usize| seed >> i & 1 == 1;
        let a = |g: usize, i: usize| seed >> (5 + 2 * (g * K + i)) & 1 == 1;
        let b = |g: usize, i: usize| seed >> (6 + 2 * (g * K + i)) & 1 == 1;
        let mut ext: BTreeMap<u16, bool> = (0..K).map(|i| (pin(&format!("E{i}")), e(i))).collect();
        for g in 0..GROUPS {
            for i in 0..K {
                ext.insert(pin(&format!("A{g}_{i}")), a(g, i));
                ext.insert(pin(&format!("B{g}_{i}")), b(g, i));
            }
        }
        sim.step(&ext);
        for g in 0..GROUPS {
            for j in 0..K {
                let want = (0..K).any(|i| (a(g, i) || b(g, i)) && e((i + j) % K));
                assert_eq!(sim.pin_value(pin(&format!("Y{g}_{j}"))), want, "step {step}: Y{g}_{j}");
            }
        }
    }
}
