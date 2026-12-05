//! Placement rules found by the search's trace (worklog 02, 2026-12-04; spec F4.5 rule 6,
//! F4.6a). The netlists in `tests/routing/` are what `atf15xx-tool build tests/rtl/NAME.v
//! --emit-tt2` writes for the part named (host Yosys 0.69); the `.tt2` path failed all three
//! before:
//! * `cmp12` and `par24` on the ATF1502AS-PLCC44: wide cells whose cascade helpers have to lie
//!   under input pins (a pad and a helper's product terms share a macrocell; the greedy
//!   placement keeps helpers off them, the placer after it does not);
//! * `acc8` on the ATF1504AS-TQFP100: a block with no macrocell for a foldback its cell reads;
//!   the cell is moved out of the block and the placement runs again.
use atf15xx_arch::{Device, Family};
use atf15xx_fit::{Options, Place};
use atf15xx_tt2::Tt2;

fn fits(name: &str, device: &str, family: Family) -> usize {
    let dev = Device::by_name(device).unwrap();
    let path = format!("{}/tests/routing/{name}.tt2", env!("CARGO_MANIFEST_DIR"));
    let pla = Tt2::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let opts = Options { device: Some(dev.name.to_string()), ..Options::default() };
    let r = atf15xx_fit::fit(family, &pla, &opts).unwrap_or_else(|e| panic!("{name} on {device}: {e}"));
    // every cell has a macrocell of the device
    assert!(r.placement.iter().all(|(_, p)| match p {
        Place::Pin { mc, .. } | Place::Node { mc } => (*mc as usize) <= family.macrocells(),
        Place::Dedicated { .. } => true,
    }));
    atf15xx_fit::search::macrocells_used(&r)
}

#[test]
fn cascade_helpers_lie_under_input_pins() {
    assert!(fits("cmp12", "P1502C44", Family::F1502) <= 32);
    assert!(fits("par24", "P1502C44", Family::F1502) <= 32);
}

#[test]
fn a_cell_leaves_a_block_without_a_foldback_host() {
    assert!(fits("acc8", "P1504T100", Family::F1504) <= 64);
}
