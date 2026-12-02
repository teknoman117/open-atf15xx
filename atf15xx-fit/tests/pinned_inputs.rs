//! Shared helpers with pinned inputs (spec F4.5 rule 7, 2026-12-02): a wide buried cell's cascade
//! helper sits on the macrocell of a PT-free input register also when that register's input pin
//! is given by a pin constraint. Before, the planner counted only inputs it could still place,
//! so a design bound to the pins of its own best fit came out a macrocell larger.
//!
//! The design, on an ATF1502AS: eight inputs A0..A7 on fixed pins, each registered (R_i <= A_i,
//! GCLK1), a buried node W of 8 products over the registers (one cascade helper; kept as a node,
//! no foldbacks), and an output Y = W & R0.
use atf15xx_arch::{Device, Family};
use atf15xx_fit::Options;
use atf15xx_tt2::Tt2 as Pla;

const N: usize = 8;
/// The inputs' pins: macrocells 1, 2 and 11 to 16 of block A (PLCC44). Macrocell 9, whose pin
/// is a JTAG pin, is where the placement puts a buried cell first; its neighbour below holds no
/// input, so only the planner gets W's helper onto a register.
const PINS: [u16; N] = [4, 5, 16, 17, 18, 19, 20, 21];

fn tt2() -> String {
    let ilb: Vec<String> = (0..N)
        .map(|i| format!("A{i}"))
        .chain(["K".to_string()])
        .chain((0..N).map(|i| format!("R{i}.Q")))
        .chain(["W".to_string()])
        .collect();
    let mut ob: Vec<String> = (0..N).flat_map(|i| [format!("R{i}.D"), format!("R{i}.C")]).collect();
    ob.push("W".into());
    ob.push("Y".into());
    // a literal is a name, or `!name` for its complement
    let row = |lits: &[&str], out: &str| -> String {
        let cube: String = ilb
            .iter()
            .map(|n| {
                if lits.contains(&n.as_str()) {
                    '1'
                } else if lits.contains(&format!("!{n}").as_str()) {
                    '0'
                } else {
                    '-'
                }
            })
            .collect();
        let mask: String = ob.iter().map(|o| if o == out { '1' } else { '0' }).collect();
        format!("{cube} {mask}")
    };
    let mut rows = vec![];
    for i in 0..N {
        rows.push(row(&[&format!("A{i}")], &format!("R{i}.D")));
        rows.push(row(&["K"], &format!("R{i}.C")));
    }
    // W = Σ R_i·R_(i+1)·!R_(i+3)·!R_(i+5): eight products, more in the complement
    for i in 0..N {
        let r = |k: usize| format!("R{}.Q", (i + k) % N);
        rows.push(row(&[&r(0), &r(1), &format!("!{}", r(3)), &format!("!{}", r(5))], "W"));
    }
    rows.push(row(&["W", "R0.Q"], "Y"));
    let pins: Vec<String> = (0..N).map(|i| format!("A{i}+:{}", PINS[i])).chain(["K+:43".to_string(), "Y+".to_string()]).collect();
    let nodes: Vec<String> = (0..N).map(|i| format!("R{i}+")).chain(["W+".to_string()]).collect();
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

#[test]
fn helper_on_a_pinned_input_register() {
    let dev = Device::by_name("P1502C44").unwrap();
    let pla = Pla::parse(&tt2()).unwrap();
    let fit = |share: bool| {
        // (W kept as a node: the `.tt2` path would collapse it into Y)
        let opts = Options {
            device: Some(dev.name.to_string()),
            pack_input_registers: true,
            share_helpers: share,
            keep_nodes: vec!["W".into()],
            foldback: false,
            ..Options::default()
        };
        atf15xx_fit::search::macrocells_used(&atf15xx_fit::fit(Family::F1502, &pla, &opts).unwrap_or_else(|e| panic!("{e}")))
    };
    // 8 registers in their pins' macrocells, W and Y; W's helper on one of the registers'
    assert_eq!(fit(true), N + 2);
    // without shared helpers the helper is a macrocell of its own
    assert_eq!(fit(false), N + 3);
}
