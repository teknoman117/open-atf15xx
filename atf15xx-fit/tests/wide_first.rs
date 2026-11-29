//! First-fit decreasing placement of buried cells (`Options::rescue`, `Placer::WideFirst`):
//! a cascade chain needs free macrocells directly below its cell, and narrow cells placed before
//! it can take them. The design, on an ATF1502AS: pinned outputs on every macrocell except 5, 11,
//! 15 and 16; the inputs on the dedicated pins and on MC 5's pad; a buried register W whose D has
//! 8 products (a four-input parity: one macrocell and one helper below it) and two buried
//! registers N1, N2 with one product each, declared before W (all outputs registered, so that no
//! buried register can share an output's macrocell). In design order N1 takes MC 5 (its
//! pad is an input)
//! and N2 MC 16, the top of the only run of two, so W has nowhere to go. Widest first, W takes
//! MC 16 with MC 15 as its helper, and N1, N2 take 5 and 11.
use atf15xx_arch::{Device, Family};
use atf15xx_fit::{Options, Place};
use atf15xx_sim::model::{Model, Options as SimOptions};
use atf15xx_sim::sim::Sim;
use atf15xx_tt2::Tt2 as Pla;
use std::collections::BTreeMap;

const FREE: [u16; 4] = [5, 11, 15, 16];

fn tt2(dev: &Device) -> (String, String) {
    let pinned: Vec<(u16, u16)> = dev.io_pins().filter(|(_, mc)| !FREE.contains(mc)).map(|(p, mc)| (mc, p)).collect();
    let in_pins = [dev.gclr, dev.oe1, dev.gclk2_oe2, dev.mc_pin(5).unwrap()];
    let mut pins: Vec<String> = in_pins.iter().enumerate().map(|(k, p)| format!("I{k}+:{p}")).collect();
    pins.push(format!("K+:{}", dev.gclk1));
    let mut outs: Vec<String> = vec![];
    for (mc, p) in &pinned {
        pins.push(format!("Y{mc}+:{p}"));
        outs.push(format!("Y{mc}"));
    }
    // inputs: I0..I3 K W.Q N1.Q N2.Q
    let ilb = ["I0", "I1", "I2", "I3", "K", "W.Q", "N1.Q", "N2.Q"];
    // the outputs are registers too: a buried register and a combinatorial output could share a
    // macrocell (logic doubling), and the run would not matter
    let ob: Vec<String> = ["N1.D", "N1.C", "N2.D", "N2.C", "W.D", "W.C"]
        .iter()
        .map(|s| s.to_string())
        .chain(outs.iter().flat_map(|o| [format!("{o}.D"), format!("{o}.C")]))
        .collect();
    let row = |cube: &str, out: &str| -> String {
        let mask: String = ob.iter().map(|o| if o == out { '1' } else { '0' }).collect();
        format!("{cube} {mask}")
    };
    let mut rows: Vec<String> = vec![];
    // W = I0 ^ I1 ^ I2 ^ I3: 8 products, irreducible in either polarity
    for m in 0..16u32 {
        if m.count_ones() % 2 == 1 {
            let c: String = (0..4).map(|k| if (m >> k) & 1 == 1 { '1' } else { '0' }).collect();
            rows.push(row(&format!("{c}----"), "W.D"));
        }
    }
    for clk in ["W.C".to_string(), "N1.C".into(), "N2.C".into()].into_iter().chain(outs.iter().map(|o| format!("{o}.C"))) {
        rows.push(row("----1---", &clk));
    }
    rows.push(row("11------", "N1.D"));
    rows.push(row("--11----", "N2.D"));
    // the nodes' readers (with an input each, so that no register moves into an output's macrocell)
    let yw = outs[0].clone();
    rows.push(row("1----1--", &format!("{yw}.D")));
    rows.push(row("1-----1-", &format!("{}.D", outs[1])));
    rows.push(row("1------1", &format!("{}.D", outs[2])));
    for (k, o) in outs.iter().enumerate().skip(3) {
        let c: String = (0..8).map(|j| if j == k % 4 { '1' } else { '-' }).collect();
        rows.push(row(&c, &format!("{o}.D")));
    }
    let t = format!(
        "#$ DEVICE  f1502plcc44\n#$ PINS  {} {} \n#$ NODES 3 N1+ N2+ W+ \n.i {}\n.o {}\n.type f\n.ilb  {} \n.ob   {} \n.phase {}\n.p {}\n{}\n.e\n",
        pins.len(),
        pins.join(" "),
        ilb.len(),
        ob.len(),
        ilb.join(" "),
        ob.join(" "),
        "1".repeat(ob.len()),
        rows.len(),
        rows.join("\n")
    );
    (t, yw)
}

fn pin_of(r: &atf15xx_fit::FitResult, name: &str) -> u16 {
    match r.placement.iter().find(|(n, _)| n == name).map(|(_, p)| p) {
        Some(Place::Pin { pin, .. }) => *pin,
        Some(Place::Dedicated { pin, .. }) => *pin,
        p => panic!("{name}: {p:?}"),
    }
}

#[test]
fn widest_chain_first_finds_the_run() {
    let dev = Device::by_name("P1502C44").unwrap();
    let (text, yw) = tt2(dev);
    let pla = Pla::parse(&text).unwrap();
    // (no logic doubling: it would put N1, N2 into output macrocells, and the run would not matter)
    let base = Options { device: Some(dev.name.to_string()), jtag: false, logic_doubling: false, ..Options::default() };
    // design order (the default, and the vendor's): out of macrocells
    let e = atf15xx_fit::fit(Family::F1502, &pla, &base).err().expect("no fit in design order");
    assert!(e.is_capacity(), "{e}");
    // widest first: fits, and W registers the parity
    let r = atf15xx_fit::fit(Family::F1502, &pla, &Options { rescue: true, ..base }).unwrap_or_else(|e| panic!("{e}"));
    let m = Model::new(dev, &r.fuses.bits, SimOptions::default());
    let ip: Vec<u16> = (0..4).map(|k| pin_of(&r, &format!("I{k}"))).collect();
    let (yw, k) = (pin_of(&r, &yw), pin_of(&r, "K"));
    let mut sim = Sim::new(&m);
    for v in 0..16u32 {
        let mut ext: BTreeMap<u16, bool> = ip.iter().enumerate().map(|(j, &p)| (p, (v >> j) & 1 == 1)).collect();
        // two edges: W registers the parity, then Y registers I0 & W
        for _ in 0..2 {
            ext.insert(k, false);
            sim.step(&ext);
            ext.insert(k, true);
            sim.step(&ext);
        }
        assert_eq!(sim.pin_value(yw), v & 1 == 1 && v.count_ones() % 2 == 1, "inputs {v:04b}");
    }
}
