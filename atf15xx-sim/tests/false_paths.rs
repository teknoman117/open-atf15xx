//! False paths through pins (spec F8.5 item 3a): a register that loads from a bus pin, the pin
//! driven from the register. With the pin enabled only while the register does not load
//! (`rd & !wr` against `wr`) the register's value never travels pin -> pad -> register in one
//! cycle: the path is not timed. With an enable that can overlap a load (`rd`) it is.
//! Configurations in the text form (spec C2), product terms by signal name.
use atf15xx_arch::config::text;
use atf15xx_arch::Device;
use atf15xx_sim::model::{Model, Options};
use atf15xx_sim::timing::{analyse, Params, Vccio};

/// MC1: `r <= wr ? bus : r` (wr on pin 6, MC3; the bus on pin 5, MC2), GCLK1. MC2: the bus,
/// driven with `r` while `oe`.
fn bus(oe: &str) -> String {
    format!(
        "format = \"atf15xx-config/1\"\nfamily = \"ATF1502AS\"\ndevice = \"ATF1502AS-PLCC44\"\n\n\
         [mc.1]\npt1 = \"MC3.pad & MC2.pad\"\npt2 = \"!MC3.pad & MC1.fb\"\npt4_func = \"ce\"\npt_power = \"on\"\n\
         storage = \"ff\"\ngclk_mux = \"gclk1\"\nfb_mux = \"reg\"\n\n\
         [mc.2]\npt1 = \"MC1.fb\"\npt5 = \"{oe}\"\npt5_mux = \"special\"\npt5_func = \"oe\"\npt_power = \"on\"\noe_mux = \"pt5\"\n"
    )
}

fn analysed(oe: &str) -> atf15xx_sim::timing::Report {
    let c = text::parse(&bus(oe)).unwrap();
    let dev = Device::by_name("P1502C44").unwrap();
    let m = Model::new(dev, &c.to_fuses().bits, Options::default());
    analyse(&m, &Params::for_model(&m, "-10").unwrap(), Vccio::V5)
}

#[test]
fn a_bus_read_back_while_not_loading_is_not_timed() {
    // rd = MC4's pin; the bus is driven only while the register holds
    let r = analysed("!MC3.pad & MC4.pad");
    assert_eq!(r.false_pads, vec![(1, 2)]);
    // tRD 2 + tUIM 1 + tLAD 5 + tSU 3: the hold path through the register's own feedback
    assert_eq!(r.period, Some(11.0));
}

#[test]
fn a_bus_read_back_while_loading_is_timed() {
    // the bus driven whenever rd: rd and wr together load the register from its own value
    let r = analysed("MC4.pad");
    assert!(r.false_pads.is_empty());
    let worst = &r.reg_to_reg[0];
    assert_eq!((worst.mc, worst.passes), (1, 2), "{worst:?}");
    assert_eq!(r.period, Some(24.0));
}
