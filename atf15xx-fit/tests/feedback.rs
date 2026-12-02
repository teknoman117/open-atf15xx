//! An always-enabled output read by logic: through its pad (the vendor's routing) or through its
//! macrocell feedback (`Options::feedback_first`, spec F4.6), and what each costs in time (spec
//! F8.5: the pad is behind the output buffer). The design: `q0 <= !q0`, `q1 <= q0 ^ q1`, both on
//! pins, clocked by GCLK1.
use atf15xx_arch::{Device, Family};
use atf15xx_fit::Options;
use atf15xx_tt2::Tt2 as Pla;

const TT2: &str = "#$ DEVICE  f1502plcc44\n#$ PINS   3 K+:43 q0+ q1+ \n.i 3\n.o 4\n.type f\n.ilb  K q0.Q q1.Q \n.ob   q0.D q0.C q1.D q1.C \n.phase 1111\n.p 5\n-0- 1000\n1-- 0100\n-10 0010\n-01 0010\n1-- 0001\n.e\n";

fn period(feedback_first: bool) -> f64 {
    let dev = Device::by_name("P1502C44").unwrap();
    let pla = Pla::parse(TT2).unwrap();
    let opts = Options { device: Some(dev.name.to_string()), feedback_first, ..Options::default() };
    let r = atf15xx_fit::fit(Family::F1502, &pla, &opts).unwrap_or_else(|e| panic!("{e}"));
    let rep = atf15xx_fit::search::timing_of(&r, "-10").unwrap();
    1000.0 / rep.fmax_mhz.expect("register-to-register paths")
}

#[test]
fn pad_feedback_is_timed_through_the_output_buffer() {
    // ATF1502AS-10: tRD 2 + tUIM 1 + tLAD 5 + tSU 3 = 11 ns through the feedback; through the
    // pad the output buffer (slow slew, the default: tOD3 5) and the pad's input buffer (tIO 0)
    // come on top
    assert_eq!(period(true), 11.0);
    assert_eq!(period(false), 16.0);
}
