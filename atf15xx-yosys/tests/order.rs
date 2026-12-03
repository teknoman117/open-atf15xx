//! A fit does not depend on how Yosys numbered the cells (spec F9.13). The same N-bit counter
//! netlist (a Yosys JSON written here, no Yosys needed) twice, its flip-flops named as two Yosys
//! runs might name them: `slice$88…` (crossing 99 → 100, so the name order is q12…, q0…q11) and
//! `slice$1618…` (bit order). Both must give the same fuses.
use atf15xx_yosys::flow::{fit_json, FlowOptions};

/// `q <= q + 1` over `n` bits from gates: d0 = ¬q0, di = qi ⊕ ci, c1 = q0, ci = ci-1 ∧ qi-1.
fn counter(n: usize, first_ff: usize) -> String {
    let (clk, q, d, c) = (2, 10, 10 + n, 10 + 2 * n);
    let mut cells = vec![];
    let cell = |name: String, ty: &str, conns: &[(&str, &str, usize)]| {
        let dirs: Vec<String> = conns.iter().map(|(p, dir, _)| format!(r#""{p}": "{dir}""#)).collect();
        let bits: Vec<String> = conns.iter().map(|(p, _, b)| format!(r#""{p}": [{b}]"#)).collect();
        format!(r#""{name}": {{ "type": "{ty}", "port_directions": {{ {} }}, "connections": {{ {} }} }}"#, dirs.join(", "), bits.join(", "))
    };
    for i in 0..n {
        cells.push(cell(
            format!("$auto$ff.cc:337:slice${}", first_ff + i),
            "$_DFF_P_",
            &[("C", "input", clk), ("D", "input", d + i), ("Q", "output", q + i)],
        ));
        if i == 0 {
            cells.push(cell("$abc$not$0".into(), "$_NOT_", &[("A", "input", q), ("Y", "output", d)]));
            continue;
        }
        let carry = if i == 1 { q } else { c + i };
        if i >= 2 {
            let prev = if i == 2 { q } else { c + i - 1 };
            cells.push(cell(format!("$abc$and${i}"), "$_AND_", &[("A", "input", prev), ("B", "input", q + i - 1), ("Y", "output", c + i)]));
        }
        cells.push(cell(format!("$abc$xor${i}"), "$_XOR_", &[("A", "input", q + i), ("B", "input", carry), ("Y", "output", d + i)]));
    }
    let qbits: Vec<String> = (0..n).map(|i| (q + i).to_string()).collect();
    format!(
        r#"{{ "modules": {{ "t": {{
          "attributes": {{ "top": "00000000000000000000000000000001" }},
          "ports": {{
            "clk": {{ "direction": "input", "bits": [{clk}] }},
            "q": {{ "direction": "output", "bits": [{qb}] }}
          }},
          "cells": {{ {cells} }},
          "netnames": {{
            "clk": {{ "bits": [{clk}] }},
            "q": {{ "bits": [{qb}] }}
          }}
        }} }} }}"#,
        qb = qbits.join(", "),
        cells = cells.join(",\n")
    )
}

fn fuses(json: &str) -> Vec<bool> {
    let o = FlowOptions { part: Some("ATF1504AS-TQFP100".into()), ..FlowOptions::default() };
    let out = fit_json(json, &o, "test").unwrap_or_else(|e| panic!("{e}"));
    out.result.fuses.bits.clone()
}

#[test]
fn fit_does_not_depend_on_yosys_numbering() {
    let a = fuses(&counter(32, 88));
    let b = fuses(&counter(32, 1618));
    assert!(a == b, "the same counter fitted differently with its flip-flops numbered from 88 and from 1618");
}

/// A fit is a function of its input (spec F10.2; the user, 2026-12-02: rerunning the fitter
/// must never give a different result unless the fitter has changed). The default options
/// have no fit-time limit, so no clock is in the search; and the searches that run side by
/// side (cell orders, candidates) do not influence each other: the same netlist fitted alone
/// on one thread, on three and on sixteen, and twice over, gives the same fuses, the same
/// macrocell count and the same strategy. The counter is 60 bits on an ATF1504AS: carry-chain
/// nodes, cascades, and strategies that fail before one fits.
#[test]
fn a_fit_is_a_function_of_its_input() {
    assert!(FlowOptions::default().fit_time.is_none(), "the default search must not depend on the clock");
    let json = counter(60, 88);
    let fit = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| {
            let o = FlowOptions { part: Some("ATF1504AS-TQFP100".into()), ..FlowOptions::default() };
            let out = fit_json(&json, &o, "test").unwrap_or_else(|e| panic!("{e}"));
            (out.result.fuses.bits.clone(), out.summary.clone())
        })
    };
    let first = fit(1);
    for threads in [3, 16, 1] {
        let again = fit(threads);
        assert!(again.0 == first.0, "different fuses on {threads} threads:\n{}\n{}", first.1, again.1);
        assert_eq!(again.1, first.1, "on {threads} threads");
    }
}
