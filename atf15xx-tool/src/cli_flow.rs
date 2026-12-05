//! The design flow of `atf15xx-tool` (until 2026-11-29 the `atf15xx-synth` binary): Verilog →
//! .jed/.svf through Yosys (`build`, `fit-json`, `yosys-script`; crate `atf15xx-yosys`, spec F9),
//! and CUPL `.tt2` netlists → .jed (`fit`; crate `atf15xx-fit`, spec F4).

use atf15xx_yosys::constraints::Constraints;
use atf15xx_yosys::flow::{self, FlowOptions, InitPolicy, MapMode};
use clap::{Args, Subcommand};
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum Cmd {
    /// Verilog → .jed, .svf, .fit, .pin, .pins.json, .map.json (Yosys, the fitter, the SVF)
    Build {
        /// Verilog source files
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[command(flatten)]
        common: Common,
    },
    /// Yosys JSON (from `yosys ... script synth_atf15xx.ys; write_json`) → .jed etc.
    FitJson {
        json: PathBuf,
        #[command(flatten)]
        common: Common,
    },
    /// Print the bundled Yosys synthesis script
    YosysScript {
        /// Initial-value policy the script is for (invert: Yosys inverts init-1 registers)
        #[arg(long, value_enum, default_value = "error")]
        init: InitPolicy,
        /// Logic mapping the script is for
        #[arg(long, value_enum, default_value = "none")]
        map: MapMode,
        /// Print the techmap rule the script reads as `atf15xx_pmux_z.v` (a `'z` in a `case`
        /// statement) instead of the script
        #[arg(long)]
        pmux_z_rule: bool,
    },
    /// CUPL `.tt2` netlist → .jed, .fit, .pin, .map.json (the vendor fitters' strategies as `--set`)
    #[command(after_help = atf15xx_fit::cli_native::AFTER_HELP)]
    Fit(atf15xx_fit::cli_native::FitArgs),
}

#[derive(Args)]
pub struct Common {
    /// Part, e.g. ATF1504AS-PLCC44, ATF1508ASV-TQFP100, ATF1502AS-10JC44, P1504C44
    #[arg(short, long)]
    device: Option<String>,
    /// Top module (default: Yosys auto-top / the JSON's top attribute)
    #[arg(long)]
    top: Option<String>,
    /// Constraints file (set_io / fast / open_collector / low_power / option / device)
    #[arg(short = 'c', long)]
    constraints: Option<PathBuf>,
    /// Pin constraint NAME=PIN (repeatable; NAME as in Verilog, e.g. q[3]=8)
    #[arg(long = "pin", value_name = "NAME=PIN")]
    pins: Vec<String>,
    /// Fitter option KEY=VALUE (repeatable), e.g. jtag=off, logic_doubling=on
    #[arg(long = "option", value_name = "KEY=VALUE")]
    options: Vec<String>,
    /// Output directory
    #[arg(short, long, default_value = "out")]
    output: PathBuf,
    /// Product terms per cell (its macrocell and cascade helpers, at most 30) when inlining or splitting logic
    #[arg(long, default_value_t = 10)]
    max_products: usize,
    /// A limit in seconds after which no further fitting strategy is started. Without it
    /// (the default) every strategy is fitted and the same input gives the same result on
    /// every machine and in every run; with it the clock decides what is reached, and a build
    /// that reaches the limit says so
    #[arg(long)]
    fit_time: Option<u64>,
    /// Required register-to-register frequency in MHz: strategies are tried until one meets it;
    /// exit status 2 if none does (the best fit is still written)
    #[arg(long)]
    fmax: Option<f64>,
    /// Optimisation goal once the timing targets are met: area (fewest macrocells, default) or
    /// speed (highest fmax); overrides the constraints file's `optimize`
    #[arg(long, value_enum)]
    optimize: Option<atf15xx_yosys::constraints::Goal>,
    /// Speed grade for timing (-7, -10, -15, -20, -25)
    #[arg(long, default_value = "-10", allow_hyphen_values = true)]
    grade: String,
    /// Do not convert counters to toggle flip-flops
    #[arg(long)]
    no_toggles: bool,
    /// Do not retime: no logic moved in front of registers, every register of the design kept
    /// (retiming saves macrocells and logic levels, and lengthens the input setup time)
    #[arg(long)]
    no_retime: bool,
    /// Also write a .tt2 (for the vendor fitter / our fit150x binaries, as an oracle)
    #[arg(long)]
    emit_tt2: bool,
    /// Do not write an SVF
    #[arg(long)]
    no_svf: bool,
    /// SVF revision C instead of D
    #[arg(long)]
    svf_rev_c: bool,
    /// Text for the JEDEC `Created:` and SVF `Created on:` lines (default: the time of the
    /// build, or of SOURCE_DATE_EPOCH if that is set). The date is the only thing in the
    /// outputs that differs between two builds of the same input
    #[arg(long)]
    timestamp: Option<String>,
    /// Yosys executable
    #[arg(long, default_value = "yosys")]
    yosys: String,
    /// Registers with a Verilog initial value of 1: error (default), ignore (power up at 0), or
    /// invert (store them inverted so that power-up 0 gives 1)
    #[arg(long, value_enum, default_value = "error")]
    init: InitPolicy,
    /// Logic mapping: auto (gates and words, the better fit kept; default), none (Yosys gates),
    /// words (Yosys word-level cells lowered by the flow, spec F9.9), abc-gates, abc-sop (Yosys <= 0.68)
    #[arg(long, value_enum, default_value = "auto")]
    map: MapMode,
}

fn options(c: &Common) -> Result<FlowOptions, String> {
    let mut cons = match &c.constraints {
        Some(p) => Constraints::parse(&std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?)
            .map_err(|e| format!("{}: {e}", p.display()))?,
        None => Constraints::default(),
    };
    for p in &c.pins {
        let (n, v) = p.split_once('=').ok_or("--pin expects NAME=PIN")?;
        cons.pins.insert(n.to_string(), v.parse().map_err(|_| format!("--pin {p}: bad pin"))?);
    }
    let fit_options = c
        .options
        .iter()
        .map(|o| {
            let (k, v) = o.split_once('=').unwrap_or((o, "on"));
            (k.to_string(), v.split(',').map(String::from).collect())
        })
        .collect();
    let chain = atf15xx_fit::capacity::MAX_CHAIN_PTS;
    if !(2..=chain).contains(&c.max_products) {
        return Err(format!("--max-products {}: must be 2 to {chain} (the longest cascade chain)", c.max_products));
    }
    Ok(FlowOptions {
        part: c.device.clone(),
        top: c.top.clone(),
        constraints: cons,
        fit_options,
        max_products: c.max_products,
        max_products_given: c.max_products != 10,
        fit_time: c.fit_time,
        toggles: !c.no_toggles,
        retime: !c.no_retime,
        emit_tt2: c.emit_tt2,
        svf: !c.no_svf,
        svf_rev_c: c.svf_rev_c,
        created: c.timestamp.clone(),
        yosys: c.yosys.clone(),
        init: c.init,
        debug_dir: Some(c.output.clone()),
        fmax: c.fmax,
        grade: c.grade.clone(),
        goal: c.optimize,
    })
}

/// Run a flow command; `Ok(2)` when a fit was written but missed its timing target.
pub fn run(cmd: Cmd) -> Result<i32, String> {
    let cmdline = std::env::args().collect::<Vec<_>>().join(" ");
    let mut fallback: Option<(Vec<PathBuf>, atf15xx_yosys::constraints::Goal)> = None;
    let (jsons, common) = match cmd {
        Cmd::YosysScript { init, map, pmux_z_rule } => {
            if pmux_z_rule {
                print!("{}", flow::PMUX_Z_MAP);
            } else {
                print!("{}", flow::synth_script(init, map));
            }
            return Ok(0);
        }
        Cmd::Fit(a) => {
            atf15xx_fit::cli_native::run(&a)?;
            return Ok(0);
        }
        Cmd::Build { files, common } => {
            // the goal decides which mappings `--map auto` fits
            let o = options(&common)?;
            let goal = o.goal.unwrap_or(o.constraints.timing.goal);
            let j = flow::synth_all(&files, common.top.as_deref(), &common.output, &common.yosys, common.init, common.map, goal)?;
            if common.map == MapMode::Auto {
                fallback = Some((files, goal));
            }
            (j, common)
        }
        Cmd::FitJson { json, common } => (vec![(MapMode::None, json)], common),
    };
    let o = options(&common)?;
    // every mapping's netlist; the fitter searches them all and keeps the best (--map auto);
    // when none fits, the goal's fallback mappings (flow::fallback_modes)
    let read = |jsons: &[(MapMode, PathBuf)]| -> Result<Vec<(MapMode, atf15xx_yosys::ynet::Netlist)>, String> {
        jsons
            .iter()
            .map(|(mode, json)| {
                let text = std::fs::read_to_string(json).map_err(|e| format!("{}: {e}", json.display()))?;
                Ok((*mode, atf15xx_yosys::ynet::Netlist::from_json(&text)?))
            })
            .collect()
    };
    let netlists = read(&jsons)?;
    let fallback_runs = || -> Result<Vec<(MapMode, atf15xx_yosys::ynet::Netlist)>, String> {
        let Some((files, goal)) = &fallback else { return Ok(vec![]) };
        let modes = flow::fallback_modes(*goal);
        if modes.is_empty() {
            return Ok(vec![]);
        }
        read(&flow::synth_modes(files, common.top.as_deref(), &common.output, &common.yosys, common.init, &modes)?)
    };
    let fitted = flow::fit_mappings(&netlists, fallback_runs, &o, &cmdline).map_err(|u| u.to_string())?;
    let n_modes = fitted.notes.len();
    let mut out = fitted.outputs;
    if n_modes > 1 {
        out.warnings.push(format!("mapping {:?} kept ({})", fitted.mode, fitted.notes.join("; ")));
    }
    for w in &out.warnings {
        eprintln!("warning: {w}");
    }
    let files = flow::write_outputs(&out, &common.output)?;
    eprintln!("{}", out.summary);
    for f in files {
        eprintln!("wrote {}", f.display());
    }
    Ok(if out.timing_met == Some(false) { 2 } else { 0 })
}
