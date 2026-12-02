//! The pin search (spec F4.5 rule 5 "pin search"): on the ATF1504AS an input pad reaches only 2
//! of a block's 40 UIM multiplexers, so whether a block's inputs route depends on the input pins
//! taken together. The two netlists in `tests/routing/` are routing-stress designs of
//! the benchmark (`tests/rtl/bench/rnd*.v`: combinational sums of pseudo-random products over 48
//! and 44 inputs), as `atf15xx-tool build X.v -d ATF1504AS-TQFP100 --optimize density
//! --emit-tt2` writes them; the vendor fits both (24 and 32 macrocells), and before the pin
//! search ours failed both ("UIM routing failed"). `rnd48x12p6l4` needs the dedicated input pins
//! as slots, `rnd44x16p6l4` also floating outputs moved between blocks. Checked by simulating the
//! fuses against the netlist's own products.
use atf15xx_arch::{Device, Family};
use atf15xx_fit::{Options, Place};
use atf15xx_sim::model::{Model, Options as SimOptions};
use atf15xx_sim::sim::Sim;
use atf15xx_tt2::{Bit, Tt2};
use std::collections::BTreeMap;

fn fits_and_matches(path: &str) {
    let dev = Device::by_name("P1504T100").unwrap();
    let pla = Tt2::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let opts = Options { device: Some(dev.name.to_string()), ..Options::default() };
    let r = atf15xx_fit::fit(Family::F1504, &pla, &opts).unwrap_or_else(|e| panic!("{path}: {e}"));
    let pin_of = |name: &str| match r.placement.iter().find(|(n, _)| n == name).map(|(_, p)| p) {
        Some(Place::Pin { pin, .. }) | Some(Place::Dedicated { pin, .. }) => *pin,
        p => panic!("{name}: {p:?}"),
    };
    let ins: Vec<u16> = pla.inputs.iter().map(|l| pin_of(&l.name)).collect();
    let outs: Vec<u16> = pla.outputs.iter().map(|l| pin_of(&l.name)).collect();
    let m = Model::new(dev, &r.fuses.bits, SimOptions::default());
    let mut sim = Sim::new(&m);
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    for step in 0..256 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let v: Vec<bool> = (0..ins.len()).map(|i| (seed >> (i % 64)) & 1 == 1).collect();
        let ext: BTreeMap<u16, bool> = ins.iter().copied().zip(v.iter().copied()).collect();
        sim.step(&ext);
        for (o, &pin) in outs.iter().enumerate() {
            let on = pla.cubes.iter().filter(|c| c.outputs[o]).any(|c| {
                c.inputs.iter().zip(&v).all(|(b, &x)| match b {
                    Bit::One => x,
                    Bit::Zero => !x,
                    Bit::Any => true,
                })
            });
            let want = on == pla.phase.as_ref().map_or(true, |p| p[o]);
            assert_eq!(sim.pin_value(pin), want, "{path}: step {step}, {}", pla.outputs[o].name);
        }
    }
}

#[test]
fn dedicated_inputs_as_slots() {
    fits_and_matches(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/routing/rnd48x12p6l4.tt2"));
}

#[test]
fn outputs_moved_between_blocks() {
    fits_and_matches(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/routing/rnd44x16p6l4.tt2"));
}
