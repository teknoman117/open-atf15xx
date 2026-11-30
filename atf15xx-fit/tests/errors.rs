//! Error messages are user interface (the flow and the benchmarks match on them): the derived
//! `Display` (thiserror, since 2026-11-27) must print exactly what the hand-written impls did.
use atf15xx_fit::fit::{FitError, FitErrorKind, Reason};
use atf15xx_tt2::ParseError;

#[test]
fn messages_are_unchanged() {
    let e = FitError::new(FitErrorKind::Capacity, "no free macrocell for node n1");
    assert_eq!(e.to_string(), "no free macrocell for node n1");
    assert!(std::error::Error::source(&e).is_none());
    assert_eq!(ParseError { line: 12, message: "bad cube".into() }.to_string(), "line 12: bad cube");
}

/// The fitter's retries tell failures apart by [`Reason`], set where they are raised (2026-11-29;
/// before, they matched the message text). Each design here must fail, with the reason named.
fn fit_err(text: &str) -> FitError {
    let pla = atf15xx_tt2::Tt2::parse(text).unwrap();
    let opts = atf15xx_fit::fit::Options { device: Some("P1502C44".into()), ..Default::default() };
    atf15xx_fit::fit::fit(atf15xx_arch::Family::F1502, &pla, &opts).err().expect("must not fit")
}

/// A `.tt2` for the ATF1502AS-PLCC44: `n_out` outputs, each the AND of two of 8 inputs, and
/// `n_reg` buried D registers of one product each, clocked from pin 43.
fn tt2(n_out: usize, n_reg: usize) -> String {
    let ins: Vec<String> = (0..8).map(|i| format!("A{i}")).chain(["K".to_string()]).chain((0..n_reg).map(|i| format!("R{i}.Q"))).collect();
    let mut ob: Vec<String> = (0..n_out).map(|i| format!("Y{i}")).collect();
    for i in 0..n_reg {
        ob.push(format!("R{i}.D"));
        ob.push(format!("R{i}.C"));
    }
    let row = |lits: &[(String, char)], o: &str| -> String {
        let cube: String = ins.iter().map(|n| lits.iter().find(|(m, _)| m == n).map_or('-', |x| x.1)).collect();
        format!("{cube} {}", ob.iter().map(|x| if x == o { '1' } else { '0' }).collect::<String>())
    };
    let mut rows = vec![];
    for i in 0..n_out {
        let r = if n_reg > 0 { format!("R{}.Q", i % n_reg) } else { format!("A{}", (i + 1) % 8) };
        rows.push(row(&[(format!("A{}", i % 8), '1'), (r, '1')], &format!("Y{i}")));
    }
    for i in 0..n_reg {
        rows.push(row(&[(format!("A{}", i % 8), '1'), (format!("A{}", (i + 3) % 8), '0')], &format!("R{i}.D")));
        rows.push(row(&[("K".to_string(), '1')], &format!("R{i}.C")));
    }
    let pins: Vec<String> =
        (0..8).map(|i| format!("A{i}+")).chain(["K+:43".to_string()]).chain((0..n_out).map(|i| format!("Y{i}+"))).collect();
    let nodes: Vec<String> = (0..n_reg).map(|i| format!("R{i}+")).collect();
    format!(
        "#$ DEVICE  f1502plcc44\n#$ PINS {:>3} {} \n#$ NODES {:>2} {} \n.i {}\n.o {}\n.type f\n.ilb  {} \n.ob   {} \n.phase {}\n.p {}\n{}\n.e\n",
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

#[test]
fn reasons_name_what_failed() {
    // 30 outputs and 8 inputs on 32 I/O pins (4 of them JTAG): out of output pins
    let e = fit_err(&tt2(30, 0));
    assert!(matches!(&e.reason, Reason::NoOutputPin(_)), "{e:?}");
    assert_eq!(e.reason.cell(), e.msg.strip_prefix("no free output pin for "));
    // 8 outputs and 40 buried registers: 48 cells for 32 macrocells, at most 8 pairs sharing one
    // (logic doubling, the fitter's retry, fits 8 outputs + 30 registers)
    let e = fit_err(&tt2(8, 40));
    assert!(e.reason.no_macrocell(), "{e:?}");
    assert!(e.is_capacity());
}
