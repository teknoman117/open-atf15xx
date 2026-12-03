//! A fit slower than mapped, placed again (spec F11.9, `fit::routable_pins`): the 65-cell
//! netlist of `tests/rtl/counter64.v` on the ATF1508AS-TQFP100 (`tests/routing/counter64.tt2`,
//! as `atf15xx-tool build tests/rtl/counter64.v -d ATF1508AS-TQFP100 -c tests/rtl/counter64.acf
//! --emit-tt2` writes it, 2026-12-03). Its outputs on the pins the fitter takes in order leave
//! some blocks without a multiplexer for some register feedbacks, which then come through their
//! pins (15 ns for 10). Moved within their blocks by `routable_pins`, fewer do: 7 before, 2
//! after, fitted as the `.tt2` path fits it (in the search, after its netlist passes, none on
//! a critical path: 65 macrocells at 100 MHz for the 69 of the outputs in pin order).
use atf15xx_arch::Device;
use atf15xx_fit::netlist::Design;
use atf15xx_fit::{fit_design, routable_pins, FitResult, Options};
use atf15xx_tt2::Tt2;
use std::collections::BTreeSet;

/// Register feedbacks of outputs routed through their pins.
fn through_pins(r: &FitResult) -> usize {
    let outs: BTreeSet<&str> = r.design.cells.iter().filter(|c| c.is_output).map(|c| c.name.as_str()).collect();
    r.routing.values().flatten().filter(|(_, n, v)| v.ends_with('p') && outs.contains(n.trim_end_matches(".Q"))).count()
}

#[test]
fn outputs_moved_where_their_feedbacks_route() {
    let dev = Device::by_name("P1508T100").unwrap();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/routing/counter64.tt2");
    let d = Design::from_pla(&Tt2::parse(&std::fs::read_to_string(path).unwrap()).unwrap()).unwrap();
    let opts = Options { device: Some(dev.name.to_string()), jtag: false, feedback_first: true, ..Options::default() };
    let r = fit_design(dev, d.clone(), &opts).unwrap();
    let before = through_pins(&r);
    assert!(before > 0, "the fit in pin order routes every feedback: the test lost its case");
    let pins = routable_pins(&d, &r, &BTreeSet::new()).expect("a pinout with more feedbacks");
    let mut d2 = d.clone();
    for c in d2.cells.iter_mut().filter(|c| c.is_output) {
        c.pin = c.pin.or_else(|| pins.get(&c.name).copied());
    }
    for (n, p) in d2.inputs.iter_mut() {
        *p = p.or_else(|| pins.get(n).copied());
    }
    let r2 = fit_design(dev, d2, &opts).unwrap();
    let after = through_pins(&r2);
    assert!(after < before, "{before} feedbacks through pins before, {after} after");
    let used = |r: &FitResult| r.placement.iter().filter(|(_, p)| !matches!(p, atf15xx_fit::Place::Dedicated { .. })).count();
    assert_eq!(used(&r2), used(&r));
}
