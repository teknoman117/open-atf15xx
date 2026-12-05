//! The flow driver: Verilog → Yosys → netlist → fitter → `.jed` / `.svf` / reports.

use crate::constraints::{Constraints, Goal};
use crate::part::Part;
use crate::yosys;
use atf15xx_fit::fit::{FitResult, Options, Place};
use atf15xx_fit::search::{judge, macrocells_used, timing_of, SearchOptions};
use atf15xx_fit::{jed, report};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const SYNTH_SCRIPT: &str = include_str!("../data/synth_atf15xx.ys");

/// What to do with Verilog initial values of 1 (`reg q = 1;`, `initial q = 1;`). The flow
/// assumes every macrocell register powers up at 0 (no fuse selects a power-up value); whether
/// that holds on silicon is open (docs/worklog/04-simulator.md, 05-verilog-flow.md), so the
/// default refuses designs that need a 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum InitPolicy {
    /// Fail if any register has an initial value of 1 (default).
    Error,
    /// Accept, warn, and implement power-up 0 anyway.
    Ignore,
    /// Let Yosys (`dfflegalize`, init 0 only) store such registers inverted, so that power-up 0
    /// gives the initial value 1. Correct only if the registers really power up at 0.
    Invert,
}

/// How Yosys maps the logic before atf15xx-tool builds the covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum MapMode {
    /// Fine-grained gates straight from `synth -noabc` (works with any Yosys).
    None,
    /// ABC re-synthesis to simple gates (`abc -g ...`).
    AbcGates,
    /// ABC two-level covers (`abc -sop -I 40 -P 80`): Yosys 0.68 and older only.
    AbcSop,
    /// ABC's cut-based LUT mapping with choice networks (`abc -lut 4`, whose script runs `dch`),
    /// each LUT imported as a sum of products: a structurally different starting point.
    AbcLut4,
    /// `abc -lut 6`.
    AbcLut6,
    /// `abc -lut 8`.
    AbcLut8,
    /// Word level (spec F9.9): Yosys stops at its coarse cells, `wordmap` lowers them.
    Words,
    /// Both `none` (gates) and `words`, fitted, the better fit kept; for `speed` and `density`
    /// also `abc-lut4` and `abc-lut6`, for `area` those only when neither fits (spec F9.9;
    /// default).
    Auto,
}

/// The word-level synthesis script (spec F9.9).
pub const SYNTH_SCRIPT_WORDS: &str = include_str!("../data/synth_atf15xx_words.ys");

/// The mappings `--map auto` fits for a goal (spec F9.9): gates and words; for the scanning goals
/// (density, speed) also ABC's LUT mappings, which win on some designs and lose on others
/// (`docs/plan/structural.md` E2), so they are extra candidates, never the only one.
pub fn auto_modes(goal: Goal) -> Vec<MapMode> {
    match goal {
        Goal::Area => vec![MapMode::None, MapMode::Words],
        Goal::Density | Goal::Speed => vec![MapMode::None, MapMode::Words, MapMode::AbcLut4, MapMode::AbcLut6],
    }
}

/// The synthesis script for an initial-value policy and a logic mapping.
/// The techmap rule of the scripts' `#@PMUXZ@` line (a `$pmux` with a constant `'z` input as a
/// chain of two-way multiplexers, spec F7.4.2a): Yosys reads it from a file.
pub const PMUX_Z_MAP: &str = include_str!("../data/pmux_z.v");
/// The file name the scripts expect it under when no path is given ([`synth_script`]).
pub const PMUX_Z_FILE: &str = "atf15xx_pmux_z.v";

/// The synthesis script, the rule for `'z` in `case` statements read from [`PMUX_Z_FILE`] in
/// Yosys's working directory (`atf15xx-tool yosys-script`; write [`PMUX_Z_MAP`] there).
pub fn synth_script(init: InitPolicy, map: MapMode) -> String {
    synth_script_with(init, map, Some(PMUX_Z_FILE))
}

/// Does Verilog text have a `'z` in a literal (`1'bz`, `8'hzz`, `'z`, `4'b?1z0`)? Comments are
/// left out; a string that looks like one counts (the rule is then run for nothing).
pub fn has_z_literal(verilog: &str) -> bool {
    let mut text = String::with_capacity(verilog.len());
    let mut rest = verilog;
    // comments out
    while let Some(i) = rest.find('/') {
        text.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with("//") {
            rest = tail.find('\n').map_or("", |j| &tail[j..]);
        } else if tail.starts_with("/*") {
            rest = tail[2..].find("*/").map_or("", |j| &tail[j + 4..]);
        } else {
            text.push('/');
            rest = &tail[1..];
        }
    }
    text.push_str(rest);
    let b = text.as_bytes();
    (0..b.len()).filter(|&i| b[i] == b'\'').any(|i| {
        // the base letter (after an optional `s`), then digits up to the literal's end
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        if j < b.len() && (b[j] == b's' || b[j] == b'S') {
            j += 1;
        }
        if j < b.len() && matches!(b[j], b'b' | b'B' | b'o' | b'O' | b'd' | b'D' | b'h' | b'H') {
            j += 1;
        }
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        b[j..].iter().take_while(|c| c.is_ascii_alphanumeric() || **c == b'_' || **c == b'?').any(|c| matches!(c, b'z' | b'Z' | b'?'))
    })
}

/// [`synth_script`] with the path of the file that holds [`PMUX_Z_MAP`], or without the rule
/// (`None`: `synth` runs the rule in its own step before the script, and only for designs
/// with a `'z`; the rule's bookkeeping moves the numbers in Yosys's automatic names, on whose
/// order a fit depends).
pub fn synth_script_with(init: InitPolicy, map: MapMode, pmux_z: Option<&str>) -> String {
    let base = if map == MapMode::Words { SYNTH_SCRIPT_WORDS } else { SYNTH_SCRIPT };
    let rule = pmux_z.map_or(String::new(), |p| format!("techmap -autoproc -map {p} t:$pmux"));
    let base = base.replace("#@PMUXZ@", &rule);
    let s = match init {
        InitPolicy::Invert => base.replace(" 01 ", " 0 ").replace(" 01\n", " 0\n"),
        _ => base.to_string(),
    };
    if map == MapMode::Words {
        let sel: Vec<String> = crate::wordmap::UNSUPPORTED.iter().map(|t| format!("t:{t}")).collect();
        return s.replace("#@TECHMAP@", &format!("techmap {}", sel.join(" ")));
    }
    let m = match map {
        MapMode::None => String::new(),
        MapMode::AbcGates => "abc -g AND,NAND,OR,NOR,XOR,XNOR,ANDNOT,ORNOT,MUX".into(),
        MapMode::AbcSop => "abc -sop -I 40 -P 80".into(),
        MapMode::AbcLut4 => "abc -lut 4".into(),
        MapMode::AbcLut6 => "abc -lut 6".into(),
        MapMode::AbcLut8 => "abc -lut 8".into(),
        MapMode::Words | MapMode::Auto => String::new(),
    };
    s.replace("#@MAP@", &m)
}

#[derive(Clone, Debug)]
pub struct FlowOptions {
    pub part: Option<String>,
    pub top: Option<String>,
    pub constraints: Constraints,
    /// Extra fitter options (`key value...`).
    pub fit_options: Vec<(String, Vec<String>)>,
    /// Product terms per cell (its macrocell and cascade helpers) for inlining and splitting.
    pub max_products: usize,
    /// `max_products` was given explicitly (fewer strategies are tried).
    pub max_products_given: bool,
    /// Seconds after which no further fitting strategy is started.
    pub fit_time: Option<u64>,
    pub toggles: bool,
    /// Retiming (`SearchOptions::retime`).
    pub retime: bool,
    pub emit_tt2: bool,
    pub svf: bool,
    pub svf_rev_c: bool,
    pub created: Option<String>,
    pub yosys: String,
    pub init: InitPolicy,
    /// Directory for the pre-fit `.tt2` (with `emit_tt2`), also on fit failure.
    pub debug_dir: Option<PathBuf>,
    /// Required register-to-register frequency (MHz): strategies are tried until one meets it
    /// (spec F8.5); the best one is kept otherwise, with a warning.
    pub fmax: Option<f64>,
    /// Speed grade for the timing report (`-7` … `-25`).
    pub grade: String,
    /// Optimisation goal (overrides the constraints file's `optimize`).
    pub goal: Option<Goal>,
}

impl Default for FlowOptions {
    fn default() -> Self {
        FlowOptions {
            part: None,
            top: None,
            constraints: Constraints::default(),
            fit_options: vec![],
            max_products: 10,
            max_products_given: false,
            fit_time: None,
            toggles: true,
            retime: true,
            emit_tt2: false,
            svf: true,
            svf_rev_c: false,
            created: None,
            yosys: "yosys".into(),
            init: InitPolicy::Error,
            debug_dir: None,
            fmax: None,
            grade: "-10".into(),
            goal: None,
        }
    }
}

/// Run Yosys: Verilog files → JSON netlist (`<out>/<top>.json`, log in `<out>/yosys.log`).
/// Run Yosys for each mapping `map` stands for (`auto`: gates and words), writing
/// `netlist.json` (gates, abc) and/or `netlist-words.json`.
pub fn synth_all(
    files: &[PathBuf],
    top: Option<&str>,
    out: &Path,
    yosys: &str,
    init: InitPolicy,
    map: MapMode,
    goal: Goal,
) -> Result<Vec<(MapMode, PathBuf)>, String> {
    let modes = if map == MapMode::Auto { auto_modes(goal) } else { vec![map] };
    synth_modes(files, top, out, yosys, init, &modes)
}

/// The mappings `--map auto` falls back to when every one of [`auto_modes`] failed to fit: for
/// the area goal the ABC LUT mappings the scanning goals fit anyway (they are not among the area
/// goal's candidates because they can win by a few macrocells at a much lower fmax, spec F9.9; as
/// a fallback they cannot replace a fit). The 22-bit compare on the ATF1504AS fits only so,
/// through the E5 cut mapper (spec F4.2a).
pub fn fallback_modes(goal: Goal) -> Vec<MapMode> {
    match goal {
        Goal::Area => vec![MapMode::AbcLut4, MapMode::AbcLut6],
        Goal::Density | Goal::Speed => vec![],
    }
}

/// [`synth`] for each of `modes`, side by side.
pub fn synth_modes(
    files: &[PathBuf],
    top: Option<&str>,
    out: &Path,
    yosys: &str,
    init: InitPolicy,
    modes: &[MapMode],
) -> Result<Vec<(MapMode, PathBuf)>, String> {
    // the Yosys runs are independent processes: run them side by side (spec F9.11)
    std::thread::scope(|s| {
        let hs: Vec<_> = modes.iter().map(|&m| s.spawn(move || synth(files, top, out, yosys, init, m).map(|p| (m, p)))).collect();
        hs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("yosys thread panicked".into()))).collect()
    })
}

pub fn synth(files: &[PathBuf], top: Option<&str>, out: &Path, yosys: &str, init: InitPolicy, map: MapMode) -> Result<PathBuf, String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    // Yosys runs from the sources' common directory and reads them by relative path: its
    // internal names embed the path as given, and their sort order against path-free names
    // decides bit numbering and kept wire names, hence the fit (spec F9.7). Results then depend
    // on the file names only, not on how the command line spelled them.
    let abs = |p: &Path| std::fs::canonicalize(p).map_err(|e| format!("{}: {e}", p.display()));
    let out = abs(out)?;
    let out = out.as_path();
    let files_abs: Vec<PathBuf> = files.iter().map(|f| abs(f)).collect::<Result<_, _>>()?;
    let base: PathBuf = {
        let mut b = files_abs.first().and_then(|f| f.parent()).map(Path::to_path_buf).unwrap_or_default();
        while !files_abs.iter().all(|f| f.starts_with(&b)) {
            if !b.pop() {
                break;
            }
        }
        b
    };
    let rel: Vec<PathBuf> = files_abs.iter().map(|f| f.strip_prefix(&base).map(Path::to_path_buf).unwrap_or_else(|_| f.clone())).collect();
    let files = &rel[..];
    // one file set per mapping: they run side by side
    let tag = match map {
        MapMode::Words => "-words",
        MapMode::AbcLut4 => "-lut4",
        MapMode::AbcLut6 => "-lut6",
        MapMode::AbcLut8 => "-lut8",
        _ => "",
    };
    let script = out.join(format!("synth_atf15xx{tag}.ys"));
    std::fs::write(&script, synth_script_with(init, map, None)).map_err(|e| e.to_string())?;
    let json = out.join(format!("netlist{tag}.json"));
    let reads: Vec<String> = files.iter().map(|f| format!("read_verilog -sv {};", shell_word(f))).collect();
    let hier = match top {
        Some(t) => format!("hierarchy -check -top {t};"),
        None => "hierarchy -check -auto-top;".into(),
    };
    // the design after hierarchy written out and read back with plain names in sorted order
    // (spec F9.7): Yosys 0.71 interns names in creation order and some passes follow that order,
    // so this makes the result a function of the design's text alone; the plugin does the same
    // after making the names path-independent, so both give the same fits
    let rtl = out.join(format!("rtl{tag}.il"));
    let readable = if rtlil_readable(yosys) { " -readable" } else { "" };
    let canon = format!("write_rtlil -sort{readable} {0}; design -reset; read_rtlil {0};", shell_word(&rtl));
    let run = |cmd: &str, log: &str| -> Result<(), String> {
        let r = Command::new(yosys)
            .current_dir(&base)
            .args(["-q", "-l"])
            .arg(out.join(log))
            .arg("-p")
            .arg(cmd)
            .stderr(std::process::Stdio::piped())
            .output()
            .map_err(|e| format!("cannot run {yosys}: {e} (install Yosys 0.33 to 0.71, or pass --yosys)"))?;
        // Yosys's warnings and errors (all it prints with -q), each once: a build runs it
        // several times on the same sources
        static SHOWN: std::sync::Mutex<std::collections::BTreeSet<String>> = std::sync::Mutex::new(std::collections::BTreeSet::new());
        for line in String::from_utf8_lossy(&r.stderr).lines() {
            // (not what Yosys says about the flow's own rule file, which has a 'z in it)
            if line.contains(PMUX_Z_FILE) && line.contains("Warning") {
                continue;
            }
            if SHOWN.lock().unwrap().insert(line.to_string()) {
                eprintln!("{line}");
            }
        }
        if r.status.success() {
            Ok(())
        } else {
            Err(format!("yosys failed (see {})", out.join(log).display()))
        }
    };
    // Tri-states (spec F7.4.2a). Where a source has a `'z`, the design is looked at right
    // after elaboration: if some tri-state is not one buffer straight on a pin (several
    // drivers, a `'z` behind a multiplexer or in a `case`, a tri-state net without a pin),
    // the drivers are made regular there, before any optimisation or mapping can take a
    // multiplexer of a tri-state value apart, and the script runs on that netlist. A design
    // whose tri-states are regular already (or that has none) goes the one way it always did.
    let mut regular: Option<PathBuf> = None;
    if files_abs.iter().any(|f| std::fs::read_to_string(f).is_ok_and(|t| has_z_literal(&t))) {
        let rule = out.join(PMUX_Z_FILE);
        std::fs::write(&rule, PMUX_Z_MAP).map_err(|e| e.to_string())?;
        let early = out.join(format!("tristate{tag}.json"));
        let cmd = format!(
            "{} {hier} {canon} {buf}; tribuf; proc; techmap -autoproc -map {} t:$pmux; {buf}; flatten; tribuf; opt_clean; write_json {}",
            reads.join(" "),
            shell_word(&rule),
            shell_word(&early),
            // `assign y = x;` onto an output port as a cell (Yosys makes one net of x and y,
            // and a tri-state x would take y with it): before `proc`, which moves readers of
            // one side to the other, and after it for what it makes of `always @*` blocks
            buf = format_args!("insbuf -buf {} A Y o:*", crate::tristate::BUF),
        );
        run(&cmd, &format!("yosys{tag}-tristate.log"))?;
        // (written without -compat-int: a parameter that goes out as a number comes back 32
        // bits wide, and a flip-flop's reset value of another width crashes later passes)
        let text = std::fs::read_to_string(&early).map_err(|e| format!("{}: {e}", early.display()))?;
        let mut n = crate::ynet::Netlist::from_json(&text)?;
        // the top module alone: the others are flattened into it
        let tops: Vec<String> = n.modules.iter().filter(|(_, m)| m.attributes.contains_key("top")).map(|(k, _)| k.clone()).collect();
        if let [t] = &tops[..] {
            n.modules.retain(|k, _| k == t);
        }
        let (pins, inside) = crate::tristate::normalize(&mut n).map_err(|e| format!("tri-states: {e}"))?;
        if pins + inside > 0 {
            std::fs::write(&early, n.to_json()).map_err(|e| e.to_string())?;
            regular = Some(early);
        }
    }
    let cmd = match &regular {
        Some(j) => {
            format!("read_json {}; script {}; stat; write_json -compat-int {}", shell_word(j), shell_word(&script), shell_word(&json))
        }
        None => {
            format!("{} {hier} {canon} script {}; stat; write_json -compat-int {}", reads.join(" "), shell_word(&script), shell_word(&json))
        }
    };
    run(&cmd, &format!("yosys{tag}.log"))?;
    Ok(json)
}

/// Whether `yosys`'s `write_rtlil` takes `-readable` (Yosys 0.71 and later, whose names are
/// interned fragments and are written as such without it; older versions write plain names
/// anyway and reject the option). Asked once per executable, from its own help text.
fn rtlil_readable(yosys: &str) -> bool {
    use std::sync::{Mutex, OnceLock};
    static SEEN: OnceLock<Mutex<std::collections::BTreeMap<String, bool>>> = OnceLock::new();
    let seen = SEEN.get_or_init(Default::default);
    if let Some(&r) = seen.lock().unwrap().get(yosys) {
        return r;
    }
    let r = Command::new(yosys)
        .args(["-p", "help write_rtlil"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("-readable"));
    seen.lock().unwrap().insert(yosys.to_string(), r);
    r
}

fn shell_word(p: &Path) -> String {
    let s = p.display().to_string();
    if s.contains(|c: char| c.is_whitespace() || c == ';') {
        format!("\"{s}\"")
    } else {
        s
    }
}

/// Everything a run produces.
pub struct Outputs {
    pub top: String,
    pub part: Part,
    pub result: FitResult,
    pub jed: String,
    pub svf: Option<Vec<u8>>,
    pub tt2: Option<String>,
    pub fit_report: String,
    pub pin_report: String,
    /// JSON: Verilog port bit -> pin, plus fitter names (for equivalence checkers).
    pub pins_json: String,
    /// `<top>.map.json`: netlist/source name -> macrocell, Invert fuse etc. (`atf15xx-map/1`).
    pub map_json: String,
    pub warnings: Vec<String>,
    pub summary: String,
    /// Static timing report (`<top>.timing.rpt`, spec F8.5).
    pub timing: String,
    /// `<top>.fitted.v`: the fitted implementation with the design's own ports (spec F9.7 item 4,
    /// [`fitted_verilog`]): post-fit simulation, and the plugin's `-write-back`.
    pub fitted_v: String,
    /// fmax (MHz) of the fit, and whether it meets the timing targets (None: none given).
    pub fmax_mhz: Option<f64>,
    pub timing_met: Option<bool>,
    /// The worst relative shortfall against the targets (0 when met; None without targets).
    pub timing_shortfall: Option<f64>,
    /// The optimisation goal the fit was chosen for.
    pub goal: Goal,
}

/// Netlist JSON → fitted design and outputs.
pub fn fit_json(json_text: &str, o: &FlowOptions, cmdline: &str) -> Result<Outputs, String> {
    let n = crate::ynet::Netlist::from_json(json_text)?;
    fit_netlists(&[(MapMode::None, n)], o, cmdline).map(|f| f.outputs).map_err(|u| u.to_string())
}

/// No netlist fitted: every netlist's note (its mapping and error) and the errors.
#[derive(Debug)]
pub struct Unfitted {
    pub notes: Vec<String>,
    pub errors: Vec<String>,
}

impl std::fmt::Display for Unfitted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.errors.join("; "))
    }
}

/// What [`fit_netlists`] kept, and what every netlist gave.
pub struct Fitted {
    /// The kept fit's outputs, and the index of the netlist it came from.
    pub outputs: Outputs,
    pub netlist: usize,
    /// The kept netlist's mapping.
    pub mode: MapMode,
    /// One line per netlist: its mapping and its fit (macrocells, fmax) or its error.
    pub notes: Vec<String>,
}

/// A candidate netlist made ready for the fitter: its import (ports and names, for the outputs)
/// and what to fit it with. The front end's half of a fit; the fitter searches the candidates
/// ([`atf15xx_fit::search::search_all`]) and ranks them.
struct Prepared {
    design: atf15xx_fit::netlist::Design,
    imp: yosys::Imported,
    part: Part,
    part_name: String,
    opts: Options,
    so: SearchOptions,
    warnings: Vec<String>,
}

/// The candidates of [`fit_netlists`] with each netlist's forms merged into one candidate as
/// structural choices (`map::choices::merge_structures`); with `keep`, the other forms too.
/// A netlist with one form, or one whose forms did not all prepare, stays as it is.
#[allow(clippy::type_complexity)]
fn merge_forms(
    jobs: Vec<(usize, Option<crate::wordmap::ChunkForm>, usize)>,
    prepared: Vec<Result<Prepared, String>>,
    keep: bool,
) -> (Vec<(usize, Option<crate::wordmap::ChunkForm>, usize)>, Vec<Result<Prepared, String>>) {
    let mut out_jobs = vec![];
    let mut out_prep = vec![];
    let mut i = 0;
    let mut prepared: Vec<Option<Result<Prepared, String>>> = prepared.into_iter().map(Some).collect();
    while i < jobs.len() {
        let (k, _, nf) = jobs[i];
        let group: Vec<usize> = (i..i + nf).collect();
        let all_ok = group.iter().all(|&j| prepared[j].as_ref().is_some_and(|p| p.is_ok()));
        if nf < 2 || !all_ok {
            for &j in &group {
                out_jobs.push(jobs[j]);
                out_prep.push(prepared[j].take().expect("once"));
            }
            i += nf;
            continue;
        }
        // the merged design (the first form's, the others merged in), then the forms' own
        // candidates if they stay: the first form's carries the merged design, and with `keep`
        // the first form comes again as its own candidate
        let mut design = match &prepared[i] {
            Some(Ok(p)) => p.design.clone(),
            _ => unreachable!("checked"),
        };
        let mut n = 0;
        for (m, &j) in group.iter().enumerate().skip(1) {
            if let Some(Ok(p)) = &prepared[j] {
                n += atf15xx_fit::map::choices::merge_structures(&mut design, &p.design, &format!("form{m}"));
            }
        }
        if n == 0 {
            for &j in &group {
                out_jobs.push(jobs[j]);
                out_prep.push(prepared[j].take().expect("once"));
            }
            i += nf;
            continue;
        }
        // (with `keep`: the merged candidate in place of the first form's, the other forms)
        let total = if keep { nf } else { 1 };
        let mut merged = prepared[i].take().expect("once").expect("checked");
        merged.design = design;
        out_jobs.push((k, jobs[i].1, total));
        out_prep.push(Ok(merged));
        if keep {
            for &j in group.iter().skip(1) {
                out_jobs.push((k, jobs[j].1, total));
                out_prep.push(prepared[j].take().expect("once"));
            }
        }
        i += nf;
    }
    (out_jobs, out_prep)
}

/// Fit the netlists of a design's mappings (spec F9.9). Each netlist with word-level cells is
/// lowered (`wordmap`) in each of its forms (wide compares built from pieces in two ways, the
/// first form kept on a tie, F9.12), each candidate is prepared (import, constraints, pins,
/// timing targets), the fitter searches all candidates side by side and keeps the best by its
/// rank ([`atf15xx_fit::search::rank`], the first on a tie), and the kept fit's outputs are
/// rendered. Fails with every netlist's error when none fits.
pub fn fit_netlists(netlists: &[(MapMode, crate::ynet::Netlist)], o: &FlowOptions, cmdline: &str) -> Result<Fitted, Unfitted> {
    use crate::wordmap;
    use atf15xx_fit::search::{best, search_all, Candidate};
    use rayon::prelude::*;
    // tri-state drivers have to be regular here (spec F7.4.2a): one buffer straight on each
    // tri-state pin. `synth` makes them so right after elaboration; a netlist that comes
    // another way (`fit-json`, the Yosys plugin) with another shape is refused, since
    // synthesis may already have taken a multiplexer of a tri-state value apart (its enable
    // would be lost without a trace)
    for (mode, n) in netlists {
        let shape = crate::tristate::normalize(&mut n.clone()).and_then(|(pins, inside)| {
            if pins + inside > 0 {
                Err("tri-states that are not one buffer on a pin each (several drivers, a 'z behind a multiplexer or in a case, \
                     or a tri-state net without a pin) are made regular before synthesis: build from the Verilog with `atf15xx-tool build`"
                    .to_string())
            } else {
                Ok(())
            }
        });
        if let Err(e) = shape {
            return Err(Unfitted { notes: vec![format!("mapping {mode:?}: tri-states: {e}")], errors: vec![format!("tri-states: {e}")] });
        }
    }
    // the candidates: (netlist, its form or none, its number of forms)
    let mut jobs: Vec<(usize, Option<wordmap::ChunkForm>, usize)> = vec![];
    for (k, (_, n)) in netlists.iter().enumerate() {
        let mut forms: Vec<Option<wordmap::ChunkForm>> = if !wordmap::has_coarse(n) {
            vec![None]
        } else if wordmap::has_wide_compare(n) {
            vec![Some(wordmap::CHUNK_XOR4), Some(wordmap::CHUNK_FLAT3)]
        } else {
            vec![Some(wordmap::CHUNK_XOR4)]
        };
        // adders also by carry lookahead (spec F9.14)
        if wordmap::has_coarse(n) && wordmap::has_adder(n) {
            forms.push(Some(wordmap::LOOKAHEAD4));
        }
        // and by carry lookahead over foldback propagate terms (spec F9.15), where a sum goes
        // straight into registers or to pins
        if wordmap::has_coarse(n) && wordmap::has_direct_adder(n) {
            forms.push(Some(wordmap::FOLD4));
            forms.push(Some(wordmap::FOLD8));
            forms.push(Some(wordmap::FOLD12));
        }
        // test hook: only the forms named (ATF15XX_FORMS=ripple,lookahead,fold4,fold8,fold12)
        if let Ok(only) = std::env::var("ATF15XX_FORMS") {
            let name = |f: &wordmap::ChunkForm| {
                if f.fold == 4 {
                    "fold4"
                } else if f.fold == 8 {
                    "fold8"
                } else if f.fold > 0 {
                    "fold12"
                } else if f.lookahead {
                    "lookahead"
                } else {
                    "ripple"
                }
            };
            let named: Vec<Option<wordmap::ChunkForm>> =
                forms.iter().copied().filter(|f| f.as_ref().map_or(true, |f| only.split(',').any(|o| o == name(f)))).collect();
            // (a netlist without any of the named forms keeps its own)
            if !named.is_empty() {
                forms = named;
            }
        }
        let nf = forms.len();
        jobs.extend(forms.into_iter().map(|f| (k, f, nf)));
    }
    let prepared: Vec<Result<Prepared, String>> = jobs
        .par_iter()
        .map(|&(k, form, _)| match form {
            None => prepare(&netlists[k].1, o),
            Some(f) => {
                let mut n = netlists[k].1.clone();
                wordmap::lower(&mut n, f)?;
                prepare(&n, o)
            }
        })
        .collect();
    // the forms of a netlist as structural choices of one candidate (spec F11.3a): the first
    // form's netlist with the others merged in, the mapper choosing per register and output
    // which structure to build it from. `ATF15XX_CHOICES` (a test hook): `off` keeps one
    // candidate per form, `both` the merged one in place of the first form's and the others
    let mode = std::env::var("ATF15XX_CHOICES").unwrap_or_default();
    let (jobs, prepared) = if mode == "merge" || mode == "both" { merge_forms(jobs, prepared, mode == "both") } else { (jobs, prepared) };
    // the fitter's search, over the candidates that could be prepared (all for the same part)
    let dev = prepared.iter().find_map(|p| p.as_ref().ok().map(|p| p.part.device));
    let mut found: Vec<Result<atf15xx_fit::search::Found, String>> = Vec::with_capacity(jobs.len());
    let mut meta: Vec<Option<Prepared>> = Vec::with_capacity(jobs.len());
    {
        let mut cands = vec![];
        let mut slots = vec![];
        for p in prepared {
            match p {
                Ok(mut p) => {
                    let design = std::mem::take(&mut p.design);
                    cands.push(Candidate { design, opts: p.opts.clone(), so: p.so.clone(), part: p.part_name.clone() });
                    slots.push(Ok(cands.len() - 1));
                    meta.push(Some(p));
                }
                Err(e) => {
                    slots.push(Err(e));
                    meta.push(None);
                }
            }
        }
        let mut searched: Vec<Option<Result<atf15xx_fit::search::Found, String>>> = match dev {
            Some(dev) => search_all(dev, cands).into_iter().map(Some).collect(),
            None => vec![],
        };
        for s in slots {
            found.push(match s {
                Ok(i) => searched[i].take().expect("each candidate once"),
                Err(e) => Err(e),
            });
        }
    }
    // per netlist the best of its forms (the fitter's `best`: the first on a tie) or its first
    // error, for the notes; the kept fit is the best of all (the candidates are in netlist order,
    // so this is the best netlist's best form, the first on a tie)
    let mut notes = vec![];
    let mut errs = vec![];
    for (k, (mode, _)) in netlists.iter().enumerate() {
        let start = jobs.iter().position(|j| j.0 == k).expect("every netlist has a candidate");
        let end = start + jobs[start].2;
        match best(&found[start..end]) {
            Some(i) => {
                let f = found[start + i].as_ref().expect("fitted");
                notes.push(format!(
                    "{mode:?}: {} macrocells{}",
                    f.macrocells,
                    f.fmax_mhz.map_or(String::new(), |x| format!(", fmax {x:.1} MHz"))
                ));
            }
            None => {
                let e = found[start..end].iter().find_map(|r| r.as_ref().err().cloned()).unwrap_or_else(|| "no fit".into());
                notes.push(format!("{mode:?}: {e}"));
                errs.push(e);
            }
        }
    }
    let kept = best(&found).map(|j| (jobs[j].0, j));
    let Some((k, j)) = kept else { return Err(Unfitted { notes, errors: errs }) };
    // the trade-offs every candidate's search saw (spec F8.7)
    let front = atf15xx_fit::search::pareto(found.iter().flatten().flat_map(|f| f.front.iter().copied()).collect());
    let f = std::mem::replace(&mut found[j], Err(String::new())).expect("fitted");
    let p = meta[j].take().expect("prepared");
    let kept_point = f.rank.3;
    let mut outputs = render(p, f, o, cmdline).map_err(|e| Unfitted { notes: notes.clone(), errors: vec![e] })?;
    if front.len() > 1 {
        // (the delay is the longer of the register-to-register period and tPD, spec F8.7)
        // (the input setup time next to it where it differs between the points: retiming buys
        // fmax with it, and it is not ranked unless a tsu target is given)
        let setups = front.iter().any(|p| (p.2 - front[0].2).abs() > 0.05);
        let list: Vec<String> = front
            .iter()
            .map(
                |&(m, d, s)| {
                    if setups {
                        format!("{m} macrocells / {d:.1} ns (setup {s:.1} ns)")
                    } else {
                        format!("{m} macrocells / {d:.1} ns")
                    }
                },
            )
            .collect();
        outputs.warnings.push(format!(
            "trade-offs seen (macrocells / longest delay; kept: {} macrocells): {}; --optimize density | area | speed chooses among them, --fmax asks for a speed",
            -kept_point as usize,
            list.join(", ")
        ));
    }
    if jobs[j].2 > 1 {
        let f = jobs[j].1.expect("a form");
        outputs.warnings.push(format!(
            "word-level cells lowered with {} compare pieces of {} bits, adders by {} (of {} forms fitted)",
            if f.xor_nodes { "XOR-node" } else { "flat" },
            f.bits,
            match (f.lookahead, f.fold) {
                (_, 4) => "carry lookahead over foldback propagate terms (group carries rippled)",
                (_, 8) => "carry lookahead over foldback propagate terms (group carries over two groups)",
                (_, 1..) => "carry lookahead over foldback propagate terms (group carries flat)",
                (true, _) => "carry lookahead",
                _ => "ripple",
            },
            jobs[j].2
        ));
    }
    Ok(Fitted { outputs, netlist: k, mode: netlists[k].0, notes })
}

/// [`fit_netlists`] for a goal's mappings, then, only when none of them fits, its fallback
/// mappings (`fallback`, [`fallback_modes`]): the kept fit (`netlist` indexes the mappings, then
/// the fallback ones) and the notes of every mapping tried, or why none fitted.
pub fn fit_mappings(
    mappings: &[(MapMode, crate::ynet::Netlist)],
    fallback: impl FnOnce() -> Result<Vec<(MapMode, crate::ynet::Netlist)>, String>,
    o: &FlowOptions,
    cmdline: &str,
) -> Result<Fitted, Unfitted> {
    let first = match fit_netlists(mappings, o, cmdline) {
        Ok(f) => return Ok(f),
        Err(u) => u,
    };
    let more = fallback().map_err(|e| Unfitted { notes: first.notes.clone(), errors: vec![e] })?;
    if more.is_empty() {
        return Err(first);
    }
    match fit_netlists(&more, o, cmdline) {
        Ok(mut f) => {
            f.netlist += mappings.len();
            f.notes = first.notes.into_iter().chain(f.notes).collect();
            Ok(f)
        }
        Err(u) => Err(Unfitted {
            notes: first.notes.into_iter().chain(u.notes).collect(),
            errors: first.errors.into_iter().chain(u.errors).collect(),
        }),
    }
}

/// Make a netlist ready for the fitter: import, power-up check, part and options, constraints,
/// pins, timing targets (the front end's part of [`fit_netlists`]).
fn prepare(netlist: &crate::ynet::Netlist, o: &FlowOptions) -> Result<Prepared, String> {
    let mut imp = yosys::import_netlist(netlist, o.top.as_deref())?;
    let mut warnings = std::mem::take(&mut imp.warnings);
    let ones: Vec<&String> = imp.inits.iter().filter(|(_, v)| **v).map(|(n, _)| n).collect();
    if !ones.is_empty() {
        let list = ones.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" ");
        match o.init {
            InitPolicy::Error => {
                return Err(format!(
                    "initial value 1 on {list}: registers power up at 0 in this flow; remove the initial value, \
                     reset the register explicitly, or pass --init ignore"
                ))
            }
            InitPolicy::Ignore => warnings.push(format!("initial value 1 ignored (power-up 0) on {list}")),
            InitPolicy::Invert => {
                return Err(format!("initial value 1 left on {list}: run Yosys with `atf15xx-tool yosys-script --init invert`"))
            }
        }
    }
    let part_name = o
        .part
        .clone()
        .or_else(|| o.constraints.device.clone())
        .ok_or("no device given (--device ATF1504AS-PLCC44, or `device` in the constraints file)")?;
    let part = crate::part::parse(&part_name)?;
    // The open flow uses hardware features the vendor fitter leaves unused (spec F2.6, F4):
    // a free clock network for the other polarity of a clock pin instead of a PT clock.
    let mut opts = Options {
        device: Some(part.device.name.to_string()),
        share_clock_networks: true,
        pack_input_registers: true,
        observable_registers: true,
        xor_synthesis: true,
        xor_split: true,
        ..Options::default()
    };
    warnings.extend(o.constraints.apply(&mut imp.ports, &mut opts)?);
    for (k, v) in &o.fit_options {
        if !atf15xx_fit::cli::apply(&mut opts, k, v) {
            return Err(format!("unknown fitter option {k}"));
        }
    }
    opts.created = o.created.clone();
    // pins from attributes / constraints
    let mut d = std::mem::take(&mut imp.design);
    for p in &imp.ports {
        if let Some(v) = d.inputs.get_mut(&p.name) {
            *v = p.loc;
        }
        if let Some(i) = d.cell_index(&p.name) {
            d.cells[i].pin = p.loc;
        }
        if let Some(pin) = p.loc {
            if part.device.pin_mc(pin).is_none() && part.device.dedicated(pin).is_none() {
                return Err(format!("{}: pin {pin} is not an I/O or input pin of {}", p.verilog, part.device.name));
            }
        }
    }
    // optimisation (§F7.4) and fitting: a few strategies, the fit with the fewest macrocells wins
    // (max products, inline ties, clock-enable recovery, spread output pins); the first that fits wins
    // timing targets (spec F8.7): the constraints file's, with --fmax / --optimize on top
    let mut targets = o.constraints.timing.clone();
    if let Some(f) = o.fmax {
        targets.fmax = Some(f);
    }
    if let Some(g) = o.goal {
        targets.goal = g;
    }
    let clock_targets: Vec<(String, String, f64)> = targets
        .clocks
        .iter()
        .map(|(v, f)| {
            imp.ports
                .iter()
                .find(|p| p.verilog == *v || p.name == *v)
                .map(|p| (v.clone(), p.name.clone(), *f))
                .ok_or_else(|| format!("timing constraint for unknown clock port {v}"))
        })
        .collect::<Result<_, _>>()?;
    let so = SearchOptions {
        max_products: o.max_products,
        max_products_given: o.max_products_given,
        fit_time: o.fit_time,
        toggles: o.toggles,
        retime: o.retime,
        emit_tt2: o.emit_tt2,
        debug_dir: o.debug_dir.clone(),
        grade: o.grade.clone(),
        targets,
        clocks: clock_targets,
    };
    Ok(Prepared { design: d, imp, part, part_name, opts, so, warnings })
}

/// The outputs of the kept fit: timing report, JEDEC, reports, maps, pin hazards, SVF, summary.
fn render(p: Prepared, found: atf15xx_fit::search::Found, o: &FlowOptions, cmdline: &str) -> Result<Outputs, String> {
    let Prepared { imp, part, opts, so, mut warnings, .. } = p;
    let (targets, clock_targets) = (so.targets, so.clocks);
    warnings.extend(found.warnings);
    let (result, tt2, strategy) = (found.result, found.tt2, found.strategy);
    warnings.push(format!("fitted with {strategy}"));
    let tr = timing_of(&result, &o.grade)?;
    let names: std::collections::BTreeMap<u16, String> = result
        .placement
        .iter()
        .filter_map(|(n, p)| match p {
            Place::Pin { mc, .. } | Place::Node { mc } => Some((*mc, n.clone())),
            _ => None,
        })
        .collect();
    let timing = tr.text(&|mc| names.get(&mc).map_or(format!("MC{mc}"), |n| format!("{n} (MC{mc})")), 20);
    let (timing_met, timing_shortfall) = if targets.any() {
        let (ok, _, v, short) = judge(&result, &targets, &o.grade, &clock_targets)?;
        if !ok {
            warnings.push(format!("timing targets missed (speed grade {}): {}; see {}.timing.rpt", o.grade, v.join(", "), imp.top));
        }
        (Some(ok), Some(short))
    } else {
        (None, None)
    };
    // the one thing in the outputs that is not a function of the input: the date line. Given
    // (`--timestamp`), or from SOURCE_DATE_EPOCH (the convention for reproducible builds), the
    // files are the same byte for byte from run to run
    let created = o.created.clone().unwrap_or_else(|| atf15xx_arch::isp::timefmt::build_time("%a %b %d %H:%M:%S %Y"));
    let jed_text = jed::write(&result.fuses, &created, part.device.pin_count());
    let fit_report = report::fit_report(&result, cmdline);
    let pin_report = report::pin_report(&result);
    let mut map = report::map_json(&result, Some(&imp.origins));
    // with --init invert, Yosys may store registers inverted (the source value is then !Q)
    map["init_policy"] = serde_json::json!(format!("{:?}", o.init).to_lowercase());
    let map_json = serde_json::to_string_pretty(&map).unwrap();
    // pin map for checkers
    let mut pins = serde_json::Map::new();
    for p in &imp.ports {
        let place = result.placement.iter().find(|(n, _)| n == &p.name).map(|(_, pl)| pl.clone());
        let pin = match place {
            Some(Place::Pin { pin, .. }) | Some(Place::Dedicated { pin, .. }) => Some(pin),
            _ => None,
        };
        pins.insert(p.verilog.clone(), serde_json::json!({ "name": p.name, "dir": p.dir, "pin": pin }));
    }
    // pad hazards (spec F2.9): floating dedicated inputs with the keeper off; JTAG disabled
    {
        let used: Vec<u16> = result
            .placement
            .iter()
            .filter_map(|(_, pl)| match pl {
                Place::Pin { pin, .. } | Place::Dedicated { pin, .. } => Some(*pin),
                _ => None,
            })
            .collect();
        let dev = part.device;
        if !opts.pin_keep {
            let free: Vec<String> = [(dev.gclk1, "GCLK1"), (dev.gclr, "GCLR"), (dev.oe1, "OE1"), (dev.gclk2_oe2, "GCLK2/OE2")]
                .iter()
                .filter(|(p, _)| !used.contains(p))
                .map(|(p, n)| format!("{p} ({n})"))
                .collect();
            if !free.is_empty() {
                warnings.push(format!(
                    "bus keeper off: unused dedicated input pin(s) {} will float; tie them high or low on the board (floating inputs caused errors on silicon, spec F2.9)",
                    free.join(", ")
                ));
            }
        }
        if !opts.jtag {
            warnings.push("JTAG is disabled (jtag off): the JTAG pins become I/O and the device can then only be reprogrammed with 12 V on OE1; tools/silicon/program.sh refuses such images".to_string());
        }
    }
    let pins_json = serde_json::to_string_pretty(&serde_json::json!({
        "top": imp.top, "device": part.device.name, "chip": part.chip, "ports": pins
    }))
    .unwrap();
    let svf = if o.svf { Some(make_svf(&part.chip, jed_text.as_bytes(), o.svf_rev_c, &created)?) } else { None };
    let used = macrocells_used(&result);
    let total = part.device.family.macrocells();
    let summary = format!(
        "{}: {} on {} — {} of {} macrocells used, {}, {}; Yosys cells: {}",
        imp.top,
        part.chip,
        part.device.package,
        used,
        total,
        format!(
            "{}{}",
            tr.fmax_mhz.map_or("no register-to-register path".to_string(), |f| format!("fmax {f:.1} MHz at {}", o.grade)),
            tr.tsu.first().map_or(String::new(), |p| format!(", input setup {:.1} ns", p.ns))
        ),
        strategy,
        imp.cell_stats.iter().map(|(k, v)| format!("{k}×{v}")).collect::<Vec<_>>().join(" ")
    );
    // (a model that cannot be written is a warning, never a failed build)
    let fitted_v = fitted_verilog(&result, &pins_json, &imp.top).unwrap_or_else(|e| {
        warnings.push(format!("no {}.fitted.v: {e}", imp.top));
        String::new()
    });
    Ok(Outputs {
        fitted_v,
        top: imp.top,
        part,
        result,
        jed: jed_text,
        svf,
        tt2,
        fit_report,
        pin_report,
        pins_json,
        map_json,
        warnings,
        summary,
        timing,
        fmax_mhz: tr.fmax_mhz,
        timing_met,
        timing_shortfall,
        goal: targets.goal,
    })
}

/// `.jed` → SVF (Program/Verify) with atf15xx-tool's ISP module, as ATMISP 7.3 would write it.
pub fn make_svf(chip: &str, jed_bytes: &[u8], rev_c: bool, created: &str) -> Result<Vec<u8>, String> {
    use atf15xx_arch::isp::chain::{Chain, Device};
    use atf15xx_arch::isp::device::Instr;
    use atf15xx_arch::isp::generate::{generate, GenOptions};
    use atf15xx_arch::isp::svf::{Rev, SvfOptions};
    let chain = Chain {
        calibration: 1,
        devices: vec![Device {
            name: chip.to_string(),
            ir_width: 10,
            idcode: true,
            instr: Instr::ProgramVerify,
            jed_path: "design.jed".into(),
        }],
    };
    let opts = GenOptions {
        svf: SvfOptions { rev: if rev_c { Rev::C } else { Rev::D }, tck: 1, state_reset: true, strict: false },
        allow_mixed_voltage: false,
        ctime: created.to_string(),
        load_output: false,
    };
    let bytes = jed_bytes.to_vec();
    let out = generate(&chain, |_, _| Ok(bytes.clone()), &opts, Default::default()).map_err(|e| format!("svf: {e}"))?;
    Ok(out.svf)
}

/// The fitted implementation as Verilog with the design's own ports (spec F9.7 item 4): the
/// chip's functional model for the fit's fuses (`atf15xx_sim::verilog::emit`, module
/// `<top>_atf15xx`, the model the equivalence checks use; docs/architecture/sim/02-verilog.md)
/// and a module `<top>` with the ports of `pins_json` (each port bit to its pin): an input bit
/// drives its pin, an output bit is `pN_oe ? pN_out : 1'bz` (its pad reads back the driven
/// value, 0 while not driven), an inout both; pins without a port are tied to 0. The model's
/// registers power up at 0 (`atf15xx_sim::model::Options::default`).
pub fn fitted_verilog(r: &FitResult, pins_json: &str, top: &str) -> Result<String, String> {
    use atf15xx_sim::model::{Model, Options as ModelOptions, PinKind};
    use std::collections::BTreeMap;
    use std::fmt::Write as _;
    let m = Model::new(r.device, &r.fuses.bits, ModelOptions::default());
    let core = format!("{top}_atf15xx");
    let mut v = atf15xx_sim::verilog::emit(&m, &atf15xx_sim::verilog::EmitOptions { module: core.clone(), pins_wrapper: false });
    let pj: serde_json::Value = serde_json::from_str(pins_json).map_err(|e| format!("pins.json: {e}"))?;
    let ports = pj["ports"].as_object().ok_or("pins.json: no ports")?;
    // the ports from their bits: `a[3]` -> port `a`, bit 3; `y` -> scalar `y`
    #[derive(Default)]
    struct P {
        dir: String,
        bits: std::collections::BTreeMap<u32, Option<u16>>,
        vector: bool,
    }
    let mut by: BTreeMap<String, P> = BTreeMap::new();
    for (key, e) in ports {
        let (name, bit, vector) = match key.split_once('[') {
            Some((n, rest)) => {
                (n.to_string(), rest.trim_end_matches(']').parse::<u32>().map_err(|_| format!("pins.json: port bit {key}"))?, true)
            }
            None => (key.clone(), 0, false),
        };
        let p = by.entry(name).or_default();
        p.dir = e["dir"].as_str().unwrap_or("input").to_string();
        p.vector |= vector;
        p.bits.insert(bit, e["pin"].as_u64().map(|x| x as u16));
    }
    let esc = |n: &str| {
        if n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !n.starts_with(|c: char| c.is_ascii_digit()) {
            n.to_string()
        } else {
            format!("\\{n} ")
        }
    };
    let mut decl = vec![];
    for (name, p) in &by {
        let dir = match p.dir.as_str() {
            "output" => "output",
            "inout" => "inout",
            _ => "input",
        };
        let hi = p.bits.keys().max().copied().unwrap_or(0);
        decl.push(if p.vector { format!("{dir} wire [{hi}:0] {}", esc(name)) } else { format!("{dir} wire {}", esc(name)) });
    }
    let _ = writeln!(v, "\n// The fitted design with its own ports (each port bit to its pin, {}.pins.json).", top);
    let _ = writeln!(v, "(* atf15xx_device = \"{}\", atf15xx_macrocells = {} *)", r.device.name, crate_macrocells(r));
    let _ = writeln!(v, "module {} (\n  {}\n);", esc(top), decl.join(",\n  "));
    // pin -> what drives its input, and the port bits it drives
    let mut pin_in: BTreeMap<u16, String> = BTreeMap::new();
    let mut outs: Vec<(String, u16)> = vec![];
    for (name, p) in &by {
        for (&bit, pin) in &p.bits {
            let Some(pin) = pin else { continue };
            let net = if p.vector { format!("{}[{bit}]", esc(name)) } else { esc(name) };
            match p.dir.as_str() {
                "output" => {
                    pin_in.insert(*pin, format!("p{pin}_oe ? p{pin}_out : 1'b0"));
                    outs.push((net, *pin));
                }
                "inout" => {
                    pin_in.insert(*pin, net.clone());
                    outs.push((net, *pin));
                }
                _ => {
                    pin_in.insert(*pin, net);
                }
            }
        }
    }
    let mut conns = vec![];
    // the model's outputs first (a pad's input may read them back)
    for &(pin, kind) in &m.pins {
        if let PinKind::Io(_) = kind {
            let _ = writeln!(v, "  wire p{pin}_oe, p{pin}_out;");
        }
    }
    for &(pin, kind) in &m.pins {
        let _ = writeln!(v, "  wire p{pin}_in = {};", pin_in.get(&pin).cloned().unwrap_or_else(|| "1'b0".into()));
        conns.push(format!(".p{pin}_in(p{pin}_in)"));
        if let PinKind::Io(_) = kind {
            conns.push(format!(".p{pin}_oe(p{pin}_oe)"));
            conns.push(format!(".p{pin}_out(p{pin}_out)"));
        }
    }
    let _ = writeln!(v, "  {core} chip (\n    {}\n  );", conns.join(",\n    "));
    for (net, pin) in outs {
        let _ = writeln!(v, "  assign {net} = p{pin}_oe ? p{pin}_out : 1'bz;");
    }
    let _ = writeln!(v, "endmodule");
    Ok(v)
}

fn crate_macrocells(r: &FitResult) -> usize {
    macrocells_used(r)
}

/// Write the outputs into `dir` as `<top>.jed`, `.svf`, `.fit`, `.pin`, `.pins.json` (and `.tt2`).
pub fn write_outputs(o: &Outputs, dir: &Path) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut files = vec![];
    let mut put = |ext: &str, data: &[u8]| -> Result<(), String> {
        let p = dir.join(format!("{}.{ext}", o.top));
        std::fs::write(&p, data).map_err(|e| format!("{}: {e}", p.display()))?;
        files.push(p);
        Ok(())
    };
    put("jed", o.jed.as_bytes())?;
    if let Some(s) = &o.svf {
        put("svf", s)?;
    }
    put("fit", o.fit_report.as_bytes())?;
    put("pin", o.pin_report.as_bytes())?;
    put("pins.json", o.pins_json.as_bytes())?;
    put("map.json", o.map_json.as_bytes())?;
    put("timing.rpt", o.timing.as_bytes())?;
    if !o.fitted_v.is_empty() {
        put("fitted.v", o.fitted_v.as_bytes())?;
    }
    if let Some(t) = &o.tt2 {
        put("tt2", t.as_bytes())?;
    }
    Ok(files)
}
