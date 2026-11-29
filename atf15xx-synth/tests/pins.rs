//! Pin assignments reach the placement from both sources (spec F7.5): Verilog port attributes
//! (`LOC`, also `PIN` / `CHIP_PIN`, per bit LSB first) and the constraints file (`set_io`),
//! the file overriding an attribute. The netlist is a small Yosys JSON (no Yosys needed):
//! `y[1:0] = {a & b, a | b}` with `a` and `y` carrying `LOC` attributes.
use atf15xx_fit::Place;
use atf15xx_synth::constraints::Constraints;
use atf15xx_synth::flow::{fit_json, FlowOptions};

fn netlist(a_attr: &str, y_attr: &str) -> String {
    let attr = |kv: &str| if kv.is_empty() { String::new() } else { format!(r#""attributes": {{ {kv} }},"#) };
    format!(
        r#"{{ "modules": {{ "t": {{
          "attributes": {{ "top": "00000000000000000000000000000001" }},
          "ports": {{
            "a": {{ "direction": "input", "bits": [2] }},
            "b": {{ "direction": "input", "bits": [3] }},
            "y": {{ "direction": "output", "bits": [4, 5] }}
          }},
          "cells": {{
            "and": {{ "type": "$_AND_", "port_directions": {{ "A": "input", "B": "input", "Y": "output" }},
                      "connections": {{ "A": [2], "B": [3], "Y": [5] }} }},
            "or":  {{ "type": "$_OR_", "port_directions": {{ "A": "input", "B": "input", "Y": "output" }},
                      "connections": {{ "A": [2], "B": [3], "Y": [4] }} }}
          }},
          "netnames": {{
            "a": {{ {} "bits": [2] }},
            "b": {{ "bits": [3] }},
            "y": {{ {} "bits": [4, 5] }}
          }}
        }} }} }}"#,
        attr(a_attr),
        attr(y_attr)
    )
}

fn pins(json: &str, acf: &str) -> Vec<(String, u16)> {
    let o = FlowOptions { part: Some("ATF1504AS-PLCC44".into()), constraints: Constraints::parse(acf).unwrap(), ..FlowOptions::default() };
    let out = fit_json(json, &o, "test").unwrap_or_else(|e| panic!("{e}"));
    let mut v: Vec<(String, u16)> = out
        .result
        .placement
        .iter()
        .filter_map(|(n, p)| match p {
            Place::Pin { pin, .. } => Some((n.clone(), *pin)),
            _ => None,
        })
        .collect();
    v.sort();
    v
}

fn pin_of(v: &[(String, u16)], name: &str) -> u16 {
    v.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("{name} not placed: {v:?}")).1
}

#[test]
fn loc_attributes_place_the_pins() {
    let v = pins(&netlist(r#""LOC": "4""#, r#""LOC": "16 17""#), "");
    assert_eq!(pin_of(&v, "a"), 4);
    assert_eq!(pin_of(&v, "y0"), 16, "LOC lists bits LSB first");
    assert_eq!(pin_of(&v, "y1"), 17);
}

#[test]
fn pin_and_chip_pin_attributes_work_too() {
    let v = pins(&netlist(r#""PIN": "5""#, r#""chip_pin": "18 19""#), "");
    assert_eq!((pin_of(&v, "a"), pin_of(&v, "y0"), pin_of(&v, "y1")), (5, 18, 19));
}

#[test]
fn constraints_file_places_the_pins() {
    let v = pins(&netlist("", ""), "set_io a 6\nset_io y[1:0] 20 21\nset_io b 8\n");
    assert_eq!((pin_of(&v, "a"), pin_of(&v, "b"), pin_of(&v, "y0"), pin_of(&v, "y1")), (6, 8, 20, 21));
}

#[test]
fn constraints_file_overrides_loc() {
    let v = pins(&netlist(r#""LOC": "4""#, r#""LOC": "16 17""#), "set_io y[1] 24\n");
    assert_eq!(pin_of(&v, "a"), 4, "attribute kept where the file says nothing");
    assert_eq!(pin_of(&v, "y0"), 16);
    assert_eq!(pin_of(&v, "y1"), 24, "file wins over the attribute");
}
