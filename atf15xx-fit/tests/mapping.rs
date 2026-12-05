//! Retimed cuts through a cover (spec F11.5a; worklog 10, 2026-12-05).
//!
//! `tests/mapping/acc16.tt2` is the netlist the flow hands the mapper for `tests/rtl/acc16.v`
//! (`q <= q + rx` behind input registers) on the ATF1508AS-TQFP100: host Yosys 0.69,
//! `ATF15XX_MAP_DUMP=FILE atf15xx-tool build tests/rtl/acc16.v -d ATF1508AS-TQFP100`. A
//! propagate node of a bit reads two registers; as a register of its own its data is over the
//! next values of the two, and the accumulator bit's next value reads the node itself and a
//! carry behind it. The enumeration cannot make that cut (it goes around the cells of the
//! cover, and a leaf had to come before the node); through the cover it is made, and the
//! design gets a cell level faster by the mapper's delays, and stays the same design.
use atf15xx_arch::Family;
use atf15xx_fit::map::arch::PlaArch;
use atf15xx_fit::map::check::first_difference;
use atf15xx_fit::map::{MapOptions, Mapper, Prices};
use atf15xx_fit::netlist::Design;
use atf15xx_tt2::Tt2;

#[test]
fn an_accumulator_is_retimed_through_its_cover() {
    let path = format!("{}/tests/mapping/acc16.tt2", env!("CARGO_MANIFEST_DIR"));
    let d = Design::from_pla(&Tt2::parse(&std::fs::read_to_string(&path).unwrap()).unwrap()).unwrap();
    let arch = PlaArch::atf15xx(Family::F1508, "-10").unwrap();
    let prices = Prices::PLAIN;
    let mut m = Mapper::new(&d, &arch, &MapOptions::for_arch(&arch));
    let before = m.fastest_delay(&prices);
    let plain = m.map(0.0, &prices);
    assert_eq!(first_difference(&d, &plain.design, 1000, 7), None);
    let bounds: Vec<f64> = (0..4).map(|k| before + k as f64 * m.level()).chain([f64::INFINITY]).collect();
    assert!(m.refine(&bounds, &prices, 2) > 0);
    let after = m.fastest_delay(&prices);
    assert!(after <= before - m.level() + 1e-6, "{before} ns -> {after} ns");
    let r = m.map(0.0, &prices);
    assert!((r.delay - after).abs() < 1e-6, "mapped for {} ns, fastest {after} ns", r.delay);
    assert_eq!(first_difference(&d, &r.design, 3000, 7), None);
    assert!(r.retimed > plain.retimed, "{} retimed, {} before", r.retimed, plain.retimed);
    // every bound of a sweep keeps the design, and none is slower than its bound
    for b in bounds {
        let r = m.map(b, &prices);
        assert_eq!(first_difference(&d, &r.design, 500, 7), None, "bound {b}");
        assert!(r.delay <= b.max(after) + 1e-6, "bound {b}: {} ns", r.delay);
    }
}
