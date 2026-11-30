//! The E5 cut mapper (`atf15xx_fit::cuts::map_cuts`, spec F4.2a) keeps every function: a 6-input
//! parity built from 2-input XOR nodes (as Yosys's gate netlist has it) and two outputs reading it
//! in both polarities, mapped with several knobs, then every output evaluated through the nodes
//! that are left, on all 64 inputs.
use atf15xx_fit::cuts::{map_cuts, CutOptions};
use atf15xx_fit::logic::{Signal, Sop};
use atf15xx_fit::netlist::Design;
use atf15xx_tt2::Tt2;
use std::collections::BTreeMap;

/// x0 = a0^a1, x1 = x0^a2, ..., x4 = x3^a5 (= the parity); Y = x4, Z = !x4 & a0.
fn tt2() -> String {
    let ins: Vec<String> = (0..6).map(|i| format!("A{i}")).chain((0..5).map(|i| format!("X{i}"))).collect();
    let ob: Vec<String> = (0..5).map(|i| format!("X{i}")).chain(["Y".to_string(), "Z".to_string()]).collect();
    let mut rows = vec![];
    let row = |lits: &[(&str, char)], o: &str| -> String {
        let cube: String = ins.iter().map(|n| lits.iter().find(|(m, _)| m == n).map_or('-', |x| x.1)).collect();
        format!("{cube} {}", ob.iter().map(|x| if x == o { '1' } else { '0' }).collect::<String>())
    };
    for i in 0..5 {
        let a = if i == 0 { "A0".to_string() } else { format!("X{}", i - 1) };
        let b = format!("A{}", i + 1);
        let o = format!("X{i}");
        rows.push(row(&[(&a, '1'), (&b, '0')], &o));
        rows.push(row(&[(&a, '0'), (&b, '1')], &o));
    }
    rows.push(row(&[("X4", '1')], "Y"));
    rows.push(row(&[("X4", '0'), ("A0", '1')], "Z"));
    let pins: Vec<String> = (0..6).map(|i| format!("A{i}+")).chain(["Y+".to_string(), "Z+".to_string()]).collect();
    let nodes: Vec<String> = (0..5).map(|i| format!("X{i}+")).collect();
    format!(
        "#$ DEVICE  f1504plcc44\n#$ PINS {:>3} {} \n#$ NODES {:>2} {} \n.i {}\n.o {}\n.type f\n.ilb  {} \n.ob   {} \n.phase {}\n.p {}\n{}\n.e\n",
        pins.len(),
        pins.join(" "),
        nodes.len(),
        nodes.join(" "),
        ins.len(),
        ob.len(),
        ins.join(" "),
        ob.join(" "),
        "1".repeat(ob.len()),
        rows.len(),
        rows.join("\n")
    )
}

/// The value of cell `name` (its data, through the combinatorial nodes) for input values `v`.
fn value(d: &Design, name: &str, v: &BTreeMap<String, bool>) -> bool {
    let c = d.cell(name).unwrap_or_else(|| panic!("{name} is gone"));
    let lit = |s: &Signal| match s {
        Signal::Pad(p) => v[p],
        Signal::Fb(n, false) => value(d, n, v),
        s => panic!("unexpected {s:?}"),
    };
    let f: &Sop = &c.data;
    let x = f.0.iter().any(|p| p.iter().all(|(s, b)| lit(s) == *b));
    x != c.active_low
}

#[test]
fn mapping_keeps_the_functions() {
    let pla = Tt2::parse(&tt2()).unwrap();
    let base = Design::from_pla(&pla).unwrap();
    for o in [
        CutOptions::default(),
        CutOptions { k: 6, per_node: 4, ..Default::default() },
        CutOptions { k: 4, ..Default::default() },
        CutOptions { helper_weight: 0.2, max_products: 30, recover: 2, ..Default::default() },
    ] {
        let mut d = base.clone();
        let r = map_cuts(&mut d, &o);
        assert_eq!(r.nodes_before, 5, "{o:?}");
        for m in 0..64u32 {
            let v: BTreeMap<String, bool> = (0..6).map(|i| (format!("A{i}"), (m >> i) & 1 == 1)).collect();
            let parity = m.count_ones() % 2 == 1;
            assert_eq!(value(&d, "Y", &v), parity, "{o:?}: Y, inputs {m:06b}");
            assert_eq!(value(&d, "Z", &v), !parity && m & 1 == 1, "{o:?}: Z, inputs {m:06b}");
        }
        // some nodes are absorbed (the whole 6-input parity, 32 products in either polarity, is
        // over the 10- and 30-product limits, so some stay)
        assert!(r.nodes_after < r.nodes_before && r.nodes_after > 0, "{o:?}: {r:?}");
    }
}
