//! The mapper (`atf15xx_fit::map`, spec F11) keeps every function: a 6-input parity built from
//! 2-input XOR nodes (as Yosys's gate netlist has it) and two outputs reading it in both
//! polarities, mapped with several limits, prices and delay bounds, then every output evaluated
//! through the nodes that are left, on all 64 inputs. (Until 2026-12-03 the test of the E5 cut
//! mapper, `cuts::map_cuts`, which the mapper replaced.)
use atf15xx_fit::logic::{Signal, Sop};
use atf15xx_fit::map::arch::PlaArch;
use atf15xx_fit::map::{MapOptions, Mapper, Prices};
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
    fn lit(d: &Design, s: &Signal, v: &BTreeMap<String, bool>) -> bool {
        match s {
            Signal::Pad(p) => v[p],
            Signal::Fb(n, false) => value(d, n, v),
            Signal::Fold(k) => !d.folds[k].iter().all(|(s, b)| lit(d, s, v) == *b),
            s => panic!("unexpected {s:?}"),
        }
    }
    let lit = |s: &Signal| lit(d, s, v);
    let f: &Sop = &c.data;
    let x = f.0.iter().any(|p| p.iter().all(|(s, b)| lit(s) == *b));
    x != c.active_low
}

#[test]
fn mapping_keeps_the_functions() {
    let pla = Tt2::parse(&tt2()).unwrap();
    let mut base = Design::from_pla(&pla).unwrap();
    // (the nodes the .tt2 declares are the design's to keep; here the mapper may absorb them)
    for c in base.cells.iter_mut() {
        c.node = None;
    }
    let arch = PlaArch::atf15xx(atf15xx_arch::Family::F1504, "-10").unwrap();
    let opts = MapOptions::for_arch(&arch);
    for (o, prices) in [
        (opts.clone(), Prices::PLAIN),
        (MapOptions { cuts: 4, max_inputs: 6, ..opts.clone() }, Prices::PLAIN),
        (MapOptions { max_inputs: 4, ..opts.clone() }, Prices { helper: 0.3, fold: Some(0.25), input: 0.0 }),
        (MapOptions { max_terms: 10, ..opts.clone() }, Prices { helper: 1.0, fold: Some(0.1), input: 0.0 }),
    ] {
        let m = Mapper::new(&base, &arch, &o);
        for bound in [0.0, m.fastest_delay(&prices) + m.level(), f64::INFINITY] {
            let r = m.map(bound, &prices);
            let mut d = r.design.clone();
            for n in r.design.fold_hints.clone() {
                d.node_to_foldback(&n);
            }
            let what = format!("{o:?}, {prices:?}, bound {bound}");
            for m in 0..64u32 {
                let v: BTreeMap<String, bool> = (0..6).map(|i| (format!("A{i}"), (m >> i) & 1 == 1)).collect();
                let parity = m.count_ones() % 2 == 1;
                assert_eq!(value(&d, "Y", &v), parity, "{what}: Y, inputs {m:06b}");
                assert_eq!(value(&d, "Z", &v), !parity && m & 1 == 1, "{what}: Z, inputs {m:06b}");
            }
            // nodes are absorbed (the 6-input parity flat, 32 products in either polarity, is
            // over every limit: Y takes it as a 5-input parity of 16 products with A0 on the
            // XOR term, or reads a node that stays)
            assert!(r.absorbed > 0, "{what}: nothing absorbed");
            for c in &d.cells {
                let terms = c.data.0.len().min(c.data.complement().0.len());
                let split = d.xor_given.get(&c.name).map(|(_, x)| 1 + x.g.0.len().min(x.gbar.0.len()));
                assert!(split.unwrap_or(terms).min(terms) <= o.max_terms, "{what}: {} has {terms} terms", c.name);
            }
        }
    }
}
