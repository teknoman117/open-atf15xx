//! The RTL test designs (`tests/rtl`): each design built with this `atf15xx-tool` on each of its
//! parts and its fit checked against its Verilog source, as `tests/rtl/Makefile` describes
//! (`atf15xx-tool build`, then `tools/sim/equiv.py`). One test per design and part, `NAME-PART`.
//!
//! The tests are ignored by default: they need `make`, Yosys, Python and a simulator (iverilog or
//! Verilator), and all of them take minutes. A test fails when a fitted design fails its check,
//! when a design no longer fits a part the Makefile does not list in `NAME_NOFIT`, or when its
//! fuse map has a macrocell feature combination that neither a vendor fit nor a bench image
//! has (`tools/fuzzers/fuse-coverage/covered.tsv`): the check proves a fit against the model,
//! and for such a combination the model is all there is.
//!
//! ```text
//! cargo test --release -p atf15xx-tool --test rtl -- --ignored            # every design
//! cargo test --release -p atf15xx-tool --test rtl -- --ignored cmp16      # the runs matching cmp16
//! RTL_GOAL=density cargo test --release -p atf15xx-tool --test rtl -- --ignored
//! ```
//!
//! Outputs: `target/tmp/rtl[-GOAL]/NAME-PART/` (the build's files, `build.log`, `check.log`).
use libtest_mimic::{Arguments, Failed, Trial};
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let args = Arguments::from_args();
    let rtl = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("tests").join("rtl");
    let tool = PathBuf::from(env!("CARGO_BIN_EXE_atf15xx-tool"));
    let goal = std::env::var("RTL_GOAL").ok().filter(|g| !g.is_empty());
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(match &goal {
        Some(g) => format!("rtl-{g}"),
        None => "rtl".to_string(),
    });
    // the runs and which of them are known not to fit, from the Makefile
    let listing = match Command::new("make").arg("-s").arg("-C").arg(&rtl).arg("runs").output() {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).into_owned(),
        _ => {
            eprintln!("rtl: `make -C tests/rtl runs` failed: no RTL tests (is make installed?)");
            String::new()
        }
    };
    // the simulator the checks use (tools/sim/equiv.py: $CARGO_TARGET_DIR/release/atf15xx-sim, the
    // release build whatever this test's profile), brought up to date once before they run
    let sim_ok = if (args.ignored || args.include_ignored) && !args.list {
        let st = Command::new(env!("CARGO"))
            .args(["build", "--release", "-q", "-p", "atf15xx-sim"])
            .current_dir(rtl.join("..").join(".."))
            .status();
        matches!(st, Ok(s) if s.success())
    } else {
        true
    };
    let trials: Vec<Trial> = listing
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            Some((w.next()?.to_string(), w.next() == Some("nofit")))
        })
        .map(|(run, nofit)| {
            let (rtl, tool, out, goal) = (rtl.clone(), tool.clone(), out.clone(), goal.clone());
            Trial::test(run.clone(), move || {
                if !sim_ok {
                    return Err("cargo build --release -p atf15xx-sim failed".into());
                }
                check(&rtl, &tool, &out, goal.as_deref(), &run, nofit)
            })
            .with_ignored_flag(true)
        })
        .collect();
    libtest_mimic::run(&args, trials).exit();
}

/// The fit's macrocell feature combinations (`atf15xx-sim combos`) against the covered ones.
fn covered(rtl: &Path, out: &Path, run: &str) -> Result<(), Failed> {
    let root = rtl.join("..").join("..");
    let list = root.join("tools").join("fuzzers").join("fuse-coverage").join("covered.tsv");
    let text = std::fs::read_to_string(&list).map_err(|e| format!("{}: {e}", list.display()))?;
    let known: std::collections::BTreeSet<(&str, &str)> = text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut f = l.split('\t');
            Some((f.next()?, f.next()?))
        })
        .collect();
    // (the fuse map is named after the build's top module, which a design with a fixed pinout
    // shares with the design it is the pinout of)
    let dir = out.join(run);
    let jed = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.extension().is_some_and(|x| x == "jed"))
        .ok_or_else(|| format!("no fuse map in {}", dir.display()))?;
    let sim =
        std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| root.join("target")).join("release").join("atf15xx-sim");
    let o = Command::new(&sim).arg("combos").arg(&jed).output().map_err(|e| format!("{}: {e}", sim.display()))?;
    if !o.status.success() {
        return Err(format!("atf15xx-sim combos failed: {}", String::from_utf8_lossy(&o.stderr)).into());
    }
    let listing = String::from_utf8_lossy(&o.stdout);
    let new: Vec<String> = listing
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let (g, s) = (f.next()?, f.next()?);
            (!known.contains(&(g, s))).then(|| format!("{g}: {s}"))
        })
        .collect();
    if new.is_empty() {
        return Ok(());
    }
    Err(format!(
        "proven, but with macrocell feature combinations that no vendor fit and no bench image has ({}): {}; see tools/fuzzers/fuse-coverage/README.md",
        jed.display(),
        new.join("; ")
    )
    .into())
}

/// Build and check one run through the Makefile, and judge its `check.log`.
fn check(rtl: &Path, tool: &Path, out: &Path, goal: Option<&str>, run: &str, nofit: bool) -> Result<(), Failed> {
    let log = out.join(run).join("check.log");
    let mut make = Command::new("make");
    make.arg("-s").arg("-C").arg(rtl).arg(format!("TOOL={}", tool.display())).arg(format!("OUT={}", out.display())).arg("SIM_BUILT=1");
    if let Some(g) = goal {
        make.arg(format!("GOAL={g}"));
    }
    let o = make.arg(&log).output().map_err(|e| format!("make: {e}"))?;
    if !o.status.success() {
        return Err(format!("make failed:\n{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)).into());
    }
    let text = std::fs::read_to_string(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let result = text.lines().find_map(|l| l.strip_prefix("RESULT:")).map(str::trim).unwrap_or("none");
    if result == "not fitted" {
        if nofit {
            return Ok(());
        }
        let build = std::fs::read_to_string(out.join(run).join("build.log")).unwrap_or_default();
        return Err(format!("does not fit: {}", build.lines().last().unwrap_or("?")).into());
    }
    if result == "PASS" {
        return covered(rtl, out, run);
    }
    let guarantee = text.lines().find(|l| l.starts_with("GUARANTEE:")).unwrap_or("no GUARANTEE line");
    Err(format!("{guarantee}; RESULT {result} ({})", log.display()).into())
}
