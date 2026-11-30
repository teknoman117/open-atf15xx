//! Yosys plugin core (spec F9.7): the `synth_atf15xx` pass is registered in C++ (`src/rtlil.cc`)
//! and implemented here, across a [`cxx`] bridge instead of a JSON text interchange:
//!
//! * Rust **drives Yosys**: the synthesis script (single-sourced in `atf15xx-yosys`) runs through
//!   `Pass::call` from Rust;
//! * Rust **reads RTLIL in-process**: modules, ports, cells and wires arrive as shared structs
//!   with the JSON backend's bit numbering and value encoding, so the flow's importer is reused
//!   unchanged (`-check-json` proves the two netlists identical);
//! * Rust **writes back**: every placed wire gets `atf15xx_mc` / `atf15xx_pin` attributes, visible to
//!   `select`, `stat`, `write_verilog` and later passes.
//!
//! Built with feature `yosys` by `tools/yosys-plugin/build.sh` inside the Yosys image (it needs the
//! Yosys headers).

use std::pin::Pin;

use crate::constraints::{Constraints, Goal};
use crate::flow::{self, FlowOptions, InitPolicy, MapMode};
use crate::ynet::{self, Bit, Const, Netlist};
use serde_json::Value;
use std::collections::BTreeMap;

#[cxx::bridge(namespace = "atf15xx")]
mod ffi {
    /// A parameter or attribute value, encoded as `write_json -compat-int` writes it.
    struct Kv {
        key: String,
        /// 0 string, 1 signed int, 2 unsigned int, 3 bit string (MSB first)
        kind: u8,
        text: String,
        int_val: i64,
    }
    /// Bits: ids from 2 (one per SigMap-canonical bit); constants -1 "0", -2 "1", -3 "x", -4 "z".
    struct Conn {
        port: String,
        dir: String,
        bits: Vec<i64>,
    }
    struct CellRec {
        name: String,
        public_name: bool,
        ty: String,
        params: Vec<Kv>,
        attrs: Vec<Kv>,
        known: bool,
        conns: Vec<Conn>,
    }
    struct PortRec {
        name: String,
        dir: String,
        offset: i32,
        upto: bool,
        signed_: bool,
        bits: Vec<i64>,
    }
    struct WireRec {
        name: String,
        public_name: bool,
        bits: Vec<i64>,
        offset: i32,
        upto: bool,
        signed_: bool,
        attrs: Vec<Kv>,
    }
    struct ModuleRec {
        name: String,
        attrs: Vec<Kv>,
        ports: Vec<PortRec>,
        cells: Vec<CellRec>,
        wires: Vec<WireRec>,
    }
    /// A string attribute to set on a wire.
    struct Annot {
        wire: String,
        key: String,
        value: String,
    }
    struct FitArgs {
        top: String,
        part: String,
        constraints: String,
        out_dir: String,
        grade: String,
        /// 0 = no timing target
        fmax: f64,
        check_json: bool,
        annotate: bool,
        /// Replace the design with the fitted implementation (`<top>.fitted.v`, spec F9.7 item 4).
        write_back: bool,
        toggles: bool,
        /// Fitter options `KEY=VALUE[,VALUE]` (as the CLI's `--option`).
        options: Vec<String>,
        /// `auto` (the goal's candidate mappings, the best fit kept), `gates`/`none`, `words`,
        /// `abc-lut4`, `abc-lut6`, `abc-lut8` (spec F9.9).
        map: String,
        /// `area`, `speed` or `density` (empty: the constraints file's `optimize`, else area).
        optimize: String,
    }

    unsafe extern "C++" {
        include!("atf15xx-yosys/src/plugin/rtlil.h");
        type Design;
        fn read_design(design: Pin<&mut Design>) -> Vec<ModuleRec>;
        fn json_text(design: Pin<&mut Design>) -> String;
        fn run_pass(design: Pin<&mut Design>, command: &str);
        fn annotate(design: Pin<&mut Design>, module: &str, annots: &Vec<Annot>) -> usize;
        fn log_message(text: &str);
        fn canonical_names(design: Pin<&mut Design>) -> usize;
    }

    extern "Rust" {
        fn synth_and_fit(design: Pin<&mut Design>, args: &FitArgs) -> Result<String>;
    }
}

use ffi::{Design, FitArgs, Kv, ModuleRec};

fn consts(kvs: &[Kv]) -> BTreeMap<String, Const> {
    kvs.iter()
        .map(|k| {
            let v = match k.kind {
                1 | 2 => Const::Int(k.int_val),
                _ => Const::Str(k.text.clone()),
            };
            (k.key.clone(), v)
        })
        .collect()
}

fn bits(b: &[i64]) -> Vec<Bit> {
    b.iter()
        .map(|&x| match x {
            -1 => Bit::Const('0'),
            -2 => Bit::Const('1'),
            -3 => Bit::Const('x'),
            -4 => Bit::Const('z'),
            n => Bit::Net(n as u64),
        })
        .collect()
}

/// The modules as a typed netlist (spec F9.7 item 1), filled straight from RTLIL: the same
/// structs the JSON reader fills, so the importer cannot tell the two producers apart.
pub fn netlist(mods: &[ModuleRec]) -> Netlist {
    let mut modules = BTreeMap::new();
    for m in mods {
        let ports = m.ports.iter().map(|p| (p.name.clone(), ynet::Port { direction: p.dir.clone(), bits: bits(&p.bits) })).collect();
        let cells = m
            .cells
            .iter()
            .map(|c| {
                let cell = ynet::Cell {
                    ty: c.ty.clone(),
                    parameters: consts(&c.params),
                    attributes: consts(&c.attrs),
                    port_directions: c.known.then(|| c.conns.iter().map(|k| (k.port.clone(), k.dir.clone())).collect()),
                    connections: c.conns.iter().map(|k| (k.port.clone(), bits(&k.bits))).collect(),
                };
                (c.name.clone(), cell)
            })
            .collect();
        let netnames = m
            .wires
            .iter()
            .map(|w| {
                let n = ynet::NetName {
                    hide_name: u64::from(!w.public_name),
                    bits: bits(&w.bits),
                    offset: i64::from(w.offset),
                    upto: i64::from(w.upto),
                    attributes: consts(&w.attrs),
                };
                (w.name.clone(), n)
            })
            .collect();
        modules.insert(m.name.clone(), ynet::Module { attributes: consts(&m.attrs), ports: Some(ports), cells, netnames });
    }
    Netlist { modules }
}

/// Placement annotations from the flow's `map.json`: per placed cell, its Yosys source net gets
/// `atf15xx_mc` (and `atf15xx_pin`); a bit of a vector net gets `atf15xx_mc_<bit>`.
fn annotations(map_json: &str) -> Vec<ffi::Annot> {
    let v: Value = serde_json::from_str(map_json).unwrap_or(Value::Null);
    let mut out = vec![];
    for c in v["cells"].as_array().into_iter().flatten() {
        let (Some(src), Some(mc)) = (c["source"].as_str(), c["mc"].as_u64()) else { continue };
        let (wire, suffix) = match src.split_once('[') {
            Some((w, rest)) => (w.to_string(), format!("_{}", rest.trim_end_matches(']'))),
            None => (src.to_string(), String::new()),
        };
        out.push(ffi::Annot { wire: wire.clone(), key: format!("atf15xx_mc{suffix}"), value: format!("MC{mc}") });
        if let Some(pin) = c["pin"].as_u64() {
            out.push(ffi::Annot { wire, key: format!("atf15xx_pin{suffix}"), value: pin.to_string() });
        }
    }
    out
}

fn synth_and_fit(mut design: Pin<&mut Design>, a: &FitArgs) -> Result<String, String> {
    let run = std::panic::AssertUnwindSafe(|| -> Result<String, String> {
        // Rust drives Yosys: hierarchy, then for each mapping the flow's synthesis script line by
        // line, from the same saved RTLIL (`design -save/-load`), each fitted in-process
        let hier = if a.top.is_empty() { "hierarchy -check -auto-top".to_string() } else { format!("hierarchy -check -top {}", a.top) };
        ffi::run_pass(design.as_mut(), &hier);
        // names as the CLI's (sources read by relative path from their common directory), so that
        // the result does not depend on the path the sources were read by (spec F9.7)
        let renamed = ffi::canonical_names(design.as_mut());
        if renamed > 0 {
            ffi::log_message(&format!("synth_atf15xx: {renamed} names made path-independent\n"));
        }
        // and, as the CLI does, written out and read back with plain names in sorted order, so
        // that Yosys interns them in one order whatever happened before (spec F9.7)
        std::fs::create_dir_all(&a.out_dir).map_err(|e| format!("{}: {e}", a.out_dir))?;
        let rtl = std::path::Path::new(&a.out_dir).join("rtl.il");
        let rtl = format!("\"{}\"", rtl.display());
        // (`-readable` exists since Yosys 0.71, whose names are interned fragments; older versions
        // write plain names anyway; build.rs sets the cfg from the headers)
        let readable = if cfg!(atf15xx_twines) { " -readable" } else { "" };
        ffi::run_pass(design.as_mut(), &format!("write_rtlil -sort{readable} {rtl}"));
        ffi::run_pass(design.as_mut(), "design -reset");
        ffi::run_pass(design.as_mut(), &format!("read_rtlil {rtl}"));
        // the goal (`-optimize`, else the constraints file's) decides the candidate mappings and
        // the fit time, as in `atf15xx-tool build`
        let cons = if a.constraints.is_empty() { Constraints::default() } else { Constraints::parse(&a.constraints)? };
        let given_goal = match a.optimize.as_str() {
            "" => None,
            "area" => Some(Goal::Area),
            "speed" | "timing" => Some(Goal::Speed),
            "density" => Some(Goal::Density),
            g => return Err(format!("-optimize {g}: expected area, speed or density")),
        };
        let goal = given_goal.unwrap_or(cons.timing.goal);
        let modes: Vec<MapMode> = match a.map.as_str() {
            "" | "auto" => flow::auto_modes(goal),
            "gates" | "none" => vec![MapMode::None],
            "words" => vec![MapMode::Words],
            "abc-lut4" => vec![MapMode::AbcLut4],
            "abc-lut6" => vec![MapMode::AbcLut6],
            "abc-lut8" => vec![MapMode::AbcLut8],
            m => return Err(format!("-map {m}: expected auto, gates, words, abc-lut4, abc-lut6 or abc-lut8")),
        };
        // every mapping failed: the goal's fallback mappings (flow::fallback_modes), from the
        // same RTLIL
        let fallback: Vec<MapMode> = if matches!(a.map.as_str(), "" | "auto") { flow::fallback_modes(goal) } else { vec![] };
        let save = modes.len() > 1 || !fallback.is_empty();
        if save {
            ffi::run_pass(design.as_mut(), "design -save atf15xx_rtl");
        }
        let mut modes = modes;
        let o = FlowOptions {
            part: (!a.part.is_empty()).then(|| a.part.clone()),
            grade: a.grade.clone(),
            fmax: (a.fmax > 0.0).then_some(a.fmax),
            toggles: a.toggles,
            fit_options: a
                .options
                .iter()
                .map(|o| {
                    let (k, v) = o.split_once('=').unwrap_or((o, "on"));
                    (k.to_string(), v.split(',').map(String::from).collect())
                })
                .collect(),
            goal: given_goal,
            fit_time: match goal {
                Goal::Density | Goal::Speed => 25,
                Goal::Area => 120,
            },
            constraints: cons,
            ..FlowOptions::default()
        };
        let mut notes = vec![];
        // 1. Yosys (not thread-safe): each mapping's script from the saved RTLIL, its netlist read;
        // 2. the fits, in parallel (pure Rust); then, if all failed, the same for the fallback
        use rayon::prelude::*;
        let mut fits: Vec<Result<flow::Outputs, String>> = vec![];
        let mut done = 0;
        for phase in 0..2 {
            if phase == 1 {
                if fallback.is_empty() || fits.iter().any(|r| r.is_ok()) {
                    break;
                }
                modes.extend(fallback.iter().copied());
            }
            let mut netlists: Vec<Netlist> = vec![];
            for k in done..modes.len() {
                let mode = modes[k];
                if k > 0 {
                    ffi::run_pass(design.as_mut(), "design -load atf15xx_rtl");
                }
                for line in flow::synth_script(InitPolicy::Error, mode).lines() {
                    let cmd = line.split('#').next().unwrap_or("").trim();
                    if !cmd.is_empty() {
                        ffi::run_pass(design.as_mut(), cmd);
                    }
                }
                // the netlist straight from RTLIL (word-level cells included for `words`)
                let mods = ffi::read_design(design.as_mut());
                let netlist = netlist(&mods);
                if a.check_json {
                    let j = Netlist::from_json(&ffi::json_text(design.as_mut())).map_err(|e| format!("JSON backend: {e}"))?;
                    if j.modules != netlist.modules {
                        return Err(format!("-check-json ({mode:?}): the RTLIL bridge and the JSON backend disagree"));
                    }
                    notes.push(format!("-check-json ({mode:?}): RTLIL bridge netlist == JSON backend netlist"));
                }
                if save {
                    ffi::run_pass(design.as_mut(), &format!("design -save atf15xx_map{k}"));
                }
                netlists.push(netlist);
            }
            fits.extend(netlists.par_iter().map(|n| flow::fit_netlist(n, &o, "yosys synth_atf15xx")).collect::<Vec<_>>());
            done = modes.len();
        }
        let mut best: Option<(usize, flow::Outputs)> = None;
        let mut errs = vec![];
        for (k, (mode, fit)) in modes.iter().zip(fits).enumerate() {
            match fit {
                Ok(r) => {
                    notes.push(format!(
                        "{mode:?}: {} macrocells{}",
                        atf15xx_fit::search::macrocells_used(&r.result),
                        r.fmax_mhz.map_or(String::new(), |f| format!(", fmax {f:.1} MHz"))
                    ));
                    if best.as_ref().map_or(true, |(_, b)| flow::better(b, &r)) {
                        best = Some((k, r));
                    }
                }
                Err(e) => {
                    notes.push(format!("{mode:?}: {e}"));
                    errs.push(e);
                }
            }
        }
        let Some((k, r)) = best else { return Err(errs.join("; ")) };
        if save && modes.len() > 1 {
            // the design the kept fit came from, for the annotations
            ffi::run_pass(design.as_mut(), &format!("design -load atf15xx_map{k}"));
            notes.push(format!("mapping {:?} kept", modes[k]));
        }
        flow::write_outputs(&r, std::path::Path::new(&a.out_dir))?;
        if a.write_back {
            // the design becomes the fitted implementation: `<top>` with its own ports over the
            // chip's model for the fit's fuses (`<top>_atf15xx`), so that `stat`, `write_verilog`
            // and `sim` see what was fitted (spec F9.7 item 4); the annotations of the replaced
            // netlist do not apply to it
            let fitted = std::path::Path::new(&a.out_dir).join(format!("{}.fitted.v", r.top));
            ffi::run_pass(design.as_mut(), "design -reset");
            ffi::run_pass(design.as_mut(), &format!("read_verilog \"{}\"", fitted.display()));
            ffi::run_pass(design.as_mut(), &format!("hierarchy -top {}", r.top));
            ffi::run_pass(design.as_mut(), "proc");
            ffi::run_pass(design.as_mut(), "opt_clean");
            notes.push(format!("design replaced by the fitted implementation ({})", fitted.display()));
        } else if a.annotate {
            let ann = annotations(&r.map_json);
            let n = ffi::annotate(design.as_mut(), &r.top, &ann);
            notes.push(format!("annotated {n} wire attribute(s) (atf15xx_mc, atf15xx_pin)"));
        }
        let mut s = r.summary.clone();
        for w in r.warnings.iter().map(|w| format!("warning: {w}")).chain(notes) {
            s.push('\n');
            s.push_str(&w);
        }
        if r.timing_met == Some(false) {
            return Err(format!("{s}\ntiming target missed"));
        }
        Ok(s)
    });
    std::panic::catch_unwind(run).unwrap_or_else(|_| Err("internal error (panic) in the ATF15xx flow".into()))
}
