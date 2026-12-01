# Handoff: open-atf150x

**As of 2026-11-29** (release 0.1.0 plus later work, all on `main`). Project rules for every session: the root `CLAUDE.md`. This is the starting point for anyone (human or agent) picking up this
project. Details live in the linked documents; this page says where everything is, what state it
is in, and what to do next. Keep it current when the state changes.

## 1. Goal

An open, maintainable toolchain for Microchip/Atmel **ATF15xx CPLDs** (ATF1502/1504/1508, AS/ASL/
ASV/ASVL, BE, ATF1508RE): **Verilog → Yosys → our fitter → `.jed` → SVF → JTAG**. The vendor
toolchain (WinCUPL fitters `fit1502/1504/1508` 1.8.7.8, ATMISP 7.3) is old and Windows-only, and the
vendor Verilog compiler is unobtainable. The vendor tools are used **only as oracles** (run under
wine) to verify our output (SVF byte for byte, fuse maps fuse for fuse, or functionally). No
vendor-written JEDEC text is kept in the repository: both our JED writers use our own layout.

## 2. State

| Stage | Component | State | Verified by |
|---|---|---|---|
| `.jed` → SVF | `atf15xx-arch` (module `isp`, `atf15xx-arch/src/isp/`, re-exported as `atf15xx_tool::isp`); `atf15xx-tool` commands `svf`, `chain`, `jed` | **done** | SVF byte-identical to ATMISP 7.3 on 145 vectors + all 16 Microchip sample designs; Load JEDEC output fuse-identical (own layout, spec §8.2) |
| device configuration | `atf15xx-arch` (`config`, `fuses`, `jedec`); `atf15xx-tool config show/build/diff` | **done** (spec C1–C3) | lossless: every committed JED survives fuses → model → TOML text → model → JEDEC unchanged; spec tables tested against the code; the fitter's fuse assembly writes through it, 106/106 fits identical (log 09) |
| `.tt2` format | `atf15xx-tt2` (library: reader, canonical writer, checks; its CLI was retired 2026-11-30) | **done** (spec F3) | byte-identical round trip of the 5 CUPL-written files of the user's designs and the 95 committed vectors; all 106 local `.tt2` fit identically before and after (log 09) |
| `.tt2` → `.jed` | `atf15xx-fit`; `atf15xx-tool fit` (native CLI; also the binary `atf15xx-fit`), `fit1502/1504/1508` (the vendor's command line) | **done for the user's designs** | all 8 real CUPL designs fit with their vendor options (`motioncontroller` too: BOUNDED 20 against its `.tt2`, as the vendor's JED is, 2026-11-29); fuse-identical to the vendor (JED in our own layout, F5.0) on the `feat` corpus 98.5 % (1502) / 99.7 % (1504) / 92.8 % (1508) |
| Verilog → `.jed` → SVF | `atf15xx-yosys` (library; until 2026-11-29 `atf15xx-synth`); `atf15xx-tool build` | **first version done** | every corpus design that fits is PROVEN against its Verilog, incl. the user's Xilinx `blink.v` (ATF1508AS) and `spi_controller_mode0.v` (ATF1504AS) and a behavioural 64-bit counter (87 MCs, ATF1508AS) |
| programming + in-circuit debugging | `atf15xx-tool` (module `dbg`, feature `jtag`; commands `program`, `erase`, `part`, `idcode`, `probe`, `sample`, `watch`, `capture`, `drive`, `seq`, `release`/`sample` inside `seq`) | **first version done**; `program`/`erase` checked on the bench (13 s / 6 s at 4 MHz, verify failure detected) | boundary-scan SAMPLE/watch/VCD capture/EXTEST through OpenOCD, cell maps generated at build time from the prjbureau BSDLs (all 12 part/package pairs agree with the device tables); bench: named readout of a 40-bit counter 8/8 (spec D1, log 08) |
| `.jed` simulation / equivalence | `atf15xx-sim`, `tools/sim/` | **done** | self-checks (emitter vs iverilog, the former Python model 95/95 until 2026-11-25), mutation tests; Verilator engine 100/100; `tools/sim/tests/run_tests.sh` 12/12 |
| Architecture / fuse semantics | `atf15xx-arch`, `docs/architecture/fitter/` | **done**, with evidence level per item (incl. UIM routing fuses, F2.4) | oracle experiments (`tools/fuzzers/`), prjbureau database and cross-check, silicon |
| Timing data | `docs/architecture/fitter/08-timing.md`, `atf15xx-arch/data/timing.json` | **done**: data plus static timing analysis (`--fmax`, timing targets F8.7) | derived from the datasheets and the vendor's SDF output for all 3 families × 5 grades (`tools/fuzzers/fitter-timing`); 6,895/6,895 vendor SDF delays explained |
| Silicon | `tools/silicon/`, log 06 | **periodic check in one command** (`tools/silicon/check.sh`; 2026-11-30 on `main` 243cda2: 18 of 19 pass, the one failure a bench clock-line effect that the vendor's image shows too). **First device programmed and measured automatically** (Arduino bench, log 06): our `.tt2` fits and the Verilog flow work on silicon; reset priority, post-ISP register state, GCLR polarity, foldback verified (F2.9). Our Verilog flow's deep counters fail at 66.6 MHz (timing) | programming + independent readback verify 0 errors; verify negative control fails as it should; JTAG still answers |

`cargo test --release --workspace`: 78 passed, 0 failed (2026-11-29).
Git: `main` (one release commit for 0.1.0, tag `v0.1.0`, plus later commits), remote `origin` =
github.com/teknoman117/open-atf15xx (public; push only when the user asks); the pre-0.1.0 history
is the local branch `pre`, never pushed.

**Branch state (2026-11-30):**
* `main` is pushed to `origin/main` (2026-11-30; push only when the user asks). The last push
  (ec83f36..969da38): Yosys before 0.71 works again (CLI and plugin), one `docker build` for the
  whole toolchain (and target `dev` for the checks), the README for users (building, usage,
  Docker, contents; detailed usage in the crate READMEs), the Docker wrapper scripts retired,
  prjbureau over HTTPS, `atf15xx-tt2` a library. Before it the same day (2d312d3..74f94b5): the
  ATMISP chapters moved, `atf15xx-tt2`, the configuration model (C1–C3), wide cascades and sums,
  the motioncontroller port, coverage of the vendor-fitted corpora and the WinCUPL samples, lender
  cells, the vendor-comparable macrocell count, one command line, plugin parity, typed fit
  errors, E5 (the cut mapper), the BDD budget and its speed-up, the write-back, the pin search,
  and the periodic silicon check (`tools/silicon/check.sh`).
* The exploration was merged from branch `explore/structural` (fast-forward, 2026-11-29; the
  branch is kept locally, never pushed). Regression-clean against the commit before it: the
  12,624 vendor designs, the 39 corpus designs, the examples, the benchmark JEDs and the 146 host
  refits are byte-identical; every JED the new code changes (density/speed goals only) is PROVEN
  equivalent to its Verilog.

## 3. The whole flow (Verilog → SVF)

```
design.v ─Yosys─► netlist (ynet) ─importer─► fitter ─► fuse map ─► .jed ─atf15xx-tool─► .svf ─► chip
                                                                   └─ equiv.py / vcompare.py: .jed ≡ design.v
```

1. **Constraints**, either as Verilog port attributes (`(* LOC = "43" *)`, also `PIN`/`CHIP_PIN`;
   a list for a vector, LSB first; `(* FAST *)`, `(* OPEN_COLLECTOR *)`, `(* LOW_POWER *)`) or as a
   constraints file `-c design.acf` (`device ATF1504AS-PLCC44`, `set_io clk 43`, `fast`,
   `open_collector`, `low_power`, `option jtag off`, `option logic_doubling on`, …). File entries
   override attributes; `--pin NAME=PIN` and `--option KEY=VALUE` override both. Spec:
   `docs/architecture/fitter/07-yosys-flow.md` §F7.5.
2. **Build** (any Yosys 0.33 to 0.71 on the `PATH`; the regression baselines use the pinned
   v0.71, commit `b4c586fd…`, of the Docker images):
   ```
   cargo build --release
   target/release/atf15xx-tool build design.v -d ATF1504AS-PLCC44 [-c design.acf] -o out/
   docker build -t open-atf150x .   # or: the whole toolchain (pinned Yosys, plugin, OpenOCD) in one image
   ```
   Inside: Yosys `synth_atf15xx.ys` (proc; tribuf; synth -noabc; dfflegalize to DFF/DFFE/±async
   R/S/latch; write_json) → Rust importer (SOP covers from Yosys gates; clock-enable/toggle
   recovery; collapse bounded at 32 inputs so carry chains stay buried nodes) → fitter (macrocell
   placement, PT allocation, cascade/foldback, UIM routing, global clock/clear/OE, logic doubling,
   options) → fuse assembly → `.jed` → `atf15xx-tool`'s `isp` module → `.svf`. Outputs in `out/`: `.jed`,
   `.svf`, `.fit`, `.pin`, `.pins.json`, `.map.json` (register → macrocell map, §F5.4).
   The `.jed` is in our own layout (`atf15xx_arch::jedec::write`, F5.0/C3: one `L` field per fuse-map
   item with an `N` label, every fuse explicit, fields < 200 bytes so ATMISP loads it too); the
   reader accepts ours, the vendor fitters' and ATMISP's files. atmisp's `Load` output likewise
   (`atf15xx-tool/src/isp/jedout.rs`, spec §8.2). Tests and oracle harnesses compare fuses + checksum.
   Note: Yosys removed `abc -sop` in v0.69; the old mapping is `--map abc-sop` for Yosys ≤ 0.68.
3. **Verify** (time-bounded):
   ```
   python3 tools/sim/equiv.py out/design.jed --device P1504C44 \
       --verilog design.v --top design --fit out/design.fit --budget 60 [--sim-engine verilator]
   ```
   Formal first (ABC dprove: signal correspondence + induction; then PDR/BMC/sat), then simulation
   (iverilog, or Verilator with state injection). It ends with `GUARANTEE: PROVEN | BOUNDED n |
   SIMULATED n cycles + k injections | FAIL`. Exit 0/1/2 = PASS/FAIL/ERROR. `--device` takes the
   fitter name (`P1504C44`, `P1508C84`, …). Also `--tt2 X.tt2` or `--gold-jed Y.jed` as the gold
   model; `--assume EXPR` for bus-protocol constraints; `--init/--reset/--power-up` for
   initial-state handling. Standalone Verilator: `tools/sim/vcompare.py` (60 s default budget).
4. **Program**: `atf15xx-tool --part ATF1508AS-PLCC84 program out/design.jed` (starts OpenOCD,
   checks the IDCODE, erases, programs and verifies; `--interface`/`--openocd-file`/`--openocd-cmd`
   select the adapter; warns on JTAG-off images), or play the `.svf` with any SVF player. Silicon:
   ATF1508AS on the bench (log 06). On the bench use `tools/silicon/program.sh`, which refuses
   JTAG-off images.

Alternatives: CUPL `.tt2` → `atf15xx-fit design.tt2 -d ATF1504AS-PLCC44` (our fitter; `fit1504` takes the vendor's options) → `atf15xx-tool svf -d
ATF1504AS:pv:design.jed -o design.svf`. A vendor `.jed` → `atf15xx-tool svf` alone. Chain files:
`atf15xx-tool svf chain.chn --drive C=$HOME/.wine32/drive_c -o x.svf`.

## 4. Where things are

| Path | Contents |
|---|---|
| `docs/architecture/` | index of the spec parts (`README.md`): `atmisp/` §1–§11, `fitter/` F1–F9, `config/` C1–C3, `sim/`, `debug/` D1 |
| `docs/architecture/atmisp/` §1–§11 | normative spec of ATMISP 7.3 (chain files, JEDEC reader, fuse→row maps, SVF writer, algorithms, Load writer, validation/defects, CLI, conformance) |
| `docs/architecture/config/` C1–C3 | the device configuration: every fuse as a named field, the TOML text form, lowering to JEDEC |
| `docs/architecture/fitter/` F1–F9 | chip architecture, complete fuse map with evidence levels (§F2.8 functional semantics table), `.tt2` grammar, fitting algorithm, vendor outputs (+ `.map.json` §F5.4), conformance, Yosys flow |
| `docs/architecture/sim/` | simulator model, Verilog emitter, equivalence method, limitations, harness guide (stable entry point), Verilator engine |
| `docs/prjbureau/README.md` | prjbureau study (how it's meant to be used, cross-checks) |
| `docs/worklog/` | per-workstream logs (00 project, 01 ATMISP/SVF, 02 fitter, 03 prjbureau, 04 simulator, 05 Verilog flow, 06 silicon, 07 Yosys history, 08 debugger, 09 file formats); conventions in its README |
| `Cargo.toml` | virtual workspace: `[workspace.package]` (version, edition, licence) and `[workspace.dependencies]` (all shared and internal crates); the members are listed explicitly |
| crates (top-level directories) | `atf15xx-arch` (architecture, generated at build time), `atf15xx-tt2` (the `.tt2` format, F3), `atf15xx-fit` (fitter: netlist optimisation `opt`, strategy search `search`, capacity model `capacity`, fitting `fit/` with one module per pass, `.tt2` in and out; `cli_native` = `atf15xx-tool fit`; binaries `atf15xx-fit`, `fit1502/1504/1508`), `atf15xx-yosys` (Verilog front end: Yosys, import, `wordmap`, constraints, outputs; `ynet` typed netlist; feature `yosys` = the Yosys plugin, built in the Yosys image; no binary), `atf15xx-sim` (simulator, timing), `atf15xx-tool` (the one command line: `build`/`fit-json`/`yosys-script`/`fit`, SVF/chain/JEDEC with its 145 oracle vectors, programming, in-circuit debugger) |
| `examples/` | `spi` (ATF1504AS + bench ATF1508AS driven over JTAG, Uno firmware), `spm` (SELFPROGRAMBOARD), `shift-register` (breakout-atf1508as demo); each README names its source |
| `tools/` | `fuzzers/` (every analysis that runs the vendor programs, one workflow per derived fact, each with `README.md` + `CLAUDE.md`; shared wrappers in `fuzzers/common/`), `sim/` (`equiv.py`, `vcompare.py`, the Verilog → `.tt2` route), `flow/` (corpus runner), `silicon/` (bench). Index: `tools/README.md` |
| `Dockerfile` | `docker build`: the toolchain (default target: pinned Yosys v0.71 with the plugin, the tools, OpenOCD); target `dev`: also Rust, Verilator 5.054 (commit `bbb60a40`), iverilog, z3, boolector, prjbureau's Python packages, wine (vendor fitters mounted at `/vendor`); state in `.scratch/docker/` |
| `external/` | `external/prjbureau` is a **submodule** from the user's fork `https://github.com/teknoman117/prjbureau.git` (HTTPS since 2026-11-30, so anyone can clone it; pushes go over SSH, the `pushurl` of the submodule's remote `origin`; whitequark's repository is remote `upstream`, push disabled), pinned at branch `atf1508as`; topic-branch worktrees in `.worktrees/prjbureau/` (ignored) track the fork; others git-ignored |
| `.worktrees/` | git-ignored worktrees (of this repository and of submodules, e.g. `.worktrees/prjbureau/<branch>`) |
| `.scratch/` | git-ignored scratch work and caches (e.g. `.scratch/flow/corpus*/results.md`, `.scratch/sim/`) |

## 5. Environment

* Host: Gentoo Linux. Docker 29.8 (podman also present). Rust 1.99, Yosys 0.69 and Verilator 5.052
  on the host (2026-11-30: everything, the plugin included, builds and runs with them; no iverilog).
  The Docker images pin Yosys 0.71 for reproducible runs. MinGW `i686-w64-mingw32-gcc` for the ATMISP GUI driver.
* Wine prefix `~/.wine32` (32-bit): ATMISP 7.3 in `C:\ATMISP7` (note the upper case), WinCUPL with
  the vendor fitters in `~/.wine32/drive_c/Wincupl/WinCupl/Fitters/`. ATMISP's SVF output needs the
  GUI. `tools/fuzzers/common/drive.c` (installed as `C:\probe\drive.exe`) drives it inside
  `wine explorer /desktop=…` (control IDs: 1019 SVF path, 1020 write-SVF checkbox, 1022 revision combo
  sorted C=0/D=1, 1023 TCK, 1024 state reset, 1007 Run). The runner kills wineserver after each
  case. Only one wine job at a time (`pgrep -fa 'wine|ATMISP|fit15|drive.exe'` first). The
  vendor fitter wrapper (`tools/fuzzers/common/fit.sh`) uses a private prefix (`.scratch/wine` on
  the host, `.scratch/docker/wine` in the dev image).
* User data (not in the repo): CUPL designs in `~/Projects/pld/cpld/` (`atf1504as-*`, `atf1508as-*`;
  `motioncontroller` is unfinished), Xilinx Verilog in `~/Projects/pld/cpld/xilinx/` (`blink.v`,
  `spi-experiments-xilinx/spi-controller/spi_controller_mode0.v`). Datasheets: the public Microchip
  ones (the user also keeps a local collection). User-derived files in the repo: the regression test
  `atf15xx-yosys/tests/designs/spi.*` and the ports in `examples/` (ISC, with the user's agreement).

## 6. Conventions (the user's standing instructions)

The rules are in the root **`CLAUDE.md`** (loaded into every Claude Code session): black box
only with one `tools/fuzzers/<workflow>/` per derived fact; no vendor files in git; prjbureau
only through `atf15xx-arch`'s build script, fork branches in `.worktrees/`, no `patches/`; spec
first with evidence levels; Rust with upstream crates; host toolchains first, Docker (pinned,
`docker build`) for convenience and automation;
document everything (worklog, STORY, this file); git: work on a branch in a worktree, fast-forward
merges onto `main` only, no `Co-Authored-By`, push
only when asked; time-bounded verification reported honestly; bench safety (never program a
JTAG-off image on the bench); OpenOCD as a separate process only; privacy.

Fitter-specific guidance from the user: **the goal is to fit every design the vendor fitter can
fit** (2026-11-29); our output need not be identical to the vendor's, only equivalent (proven)
or better. The user must be able to either maximise performance
(`--optimize speed`) or maximise density (`--optimize density`); designs that will never fit
should fail fast; revisit algorithmic choices for computational efficiency; avoid runtimes over
30 s where possible; use multiple cores only where it measurably wins; when changing a library,
add a regression test. Don't spawn subagents unless asked; `cargo fmt --all` after Rust edits;
stage explicit paths (never `git add -A`).

## 7. Findings to keep in mind

* **Vendor fitter defects** (our fitter avoids all four):
  1. register feedback of an output that has an OE is routed via the pin, so the logic breaks while
     the OE is off (it is also how the vendor "fits" the WinCUPL sample `led32ser` on the ATF1502AS,
     whose JED fails equivalence against its `.tt2` while the OE is off; ours refuses that design);
  2. the `-open_collector` list is silently truncated after 43 entries. **The user's
     `shift-register` board has OUT44–OUT63 push-pull, not open collector.**
  3. the pass-2 CASCADE refit (after "Placement fail") sets the wrong `Invert` polarity (seen on the
     user's `blink.v` on 1508).
  4. unknown `.tt2` suffixes become new signals: `Y.P` (CUPL's synchronous preset) a new output
     pin `Y_P`, the preset itself never applied; `Y.dfb` (register feedback) a new floating input
     pin `Y_dfb` (F3.4; WinCUPL samples `control`, `ex375`, `cnt10`, …).
* **ATMISP defects** are reproduced by default (`--strict` corrects the safe ones), §9.4.
* **PT numbering:** ATMISP's own Load-output "PT n MC m" labels are reversed for half the macrocells;
  prjbureau's/vendor numbering is the functional one.
* **Inferred, need silicon:** register power-up value (default 0; `--power-up fuse` alternative),
  reset-vs-preset priority (reset assumed), 1502AS GOE invert bits (prjbureau `C+10−n` vs vendor
  `C+3+n`), OE-PT5-when-in-sum = never enabled.
* prjbureau upstream: fuse DB for 1502AS/BE, 1504AS/BE only, no fitter, no nextpnr; its EDIF flow
  needs `aprim.lib` (ProChip build), which the user doesn't have. The user's fork (branch
  `atf1508as`, our submodule) adds the ATF1508AS database from its own fuzzers and a `.tt2` route.
* **Structural-methods exploration** (2026-11-28, merged from `explore/structural`,
  `docs/plan/structural.md`): **placement is not the bottleneck; mapping is.** Every remaining
  failure measured comes from how logic is cut into macrocells.
  * E1, exact block assignment by integer program (HiGHS via `good_lp`, feature `exact`,
    `Placer::Exact`, env `ATF_EXACT` / `ATF_EXACT_LOG` / `ATF_EXACT_TIME`): rescued nothing,
    much slower, never proved infeasibility within its time limit. Kept off behind the feature.
  * E3, negotiated congestion (PathFinder-style) in the partitioner: rescued nothing, 1.5–2×
    slower. Code reverted (029b551); findings kept in the plan.
  * E2, ABC cut-based LUT mapping (`abc -lut K`, choice networks) as extra candidates
    (`MapMode::AbcLut4/6/8`; `flow::auto_modes(goal)`: area = [none, words], density and
    speed add lut4 and lut6; the importer turns `$lut` cells into minterm covers): 16-way mux
    10 → 7 MCs, parity 8 → 6, 6-bit compare 19 → 17, 40-bit accumulator 60 → 55, 68-bit
    102 → 94, 12 counters 29.4 → 71.4 MHz. Only a candidate: it wins on some designs, loses on
    others, the better fit is kept. Not in the area goal: there it would pick a fit 3 MCs smaller
    that runs at 6 MHz instead of 100.
  * `--fit-time` default: 25 s for density and speed (120 s for area). On every slow benchmark
    design this gives the 120 s result; of the 372 edge-sweep fits it lost one (64-bit
    accumulator, needs 29 s).
  * E4b, retry of failed fits (`Options::rescue`, `Strategy::rescue`, density and speed only):
    a sum too long for a cascade chain is split (`Design::split_sum_keeping`), and buried cells
    are placed widest chain first (`Placer::WideFirst`, test `atf15xx-fit/tests/wide_first.rs`).
    It runs as a second search pass after every strategy's normal fit, and gives up after 3
    consecutive misses (`RESCUE_MISSES`). Gains: 13-way registered mux on the ATF1508 fails →
    116 MCs; compares 6/8/10/14/16-bit 19→15, 27→20, 33→27, 45→39, 54→46 MCs; nothing worse.
    Cost: density sweep +21 % time; where every retry fails it eats the remaining budget (68-bit
    accumulator 14 → 26 s, same fit). Versions run inside the normal search made results worse
    (6 counters 56 → 84 MCs; accumulators ran out of time) and the 38-bit compare's 127 → 104
    win from those versions is lost, because its first pass already uses the whole budget.
  * The open target: the 22-bit compare on the ATF1504 still fails. On the ATF1508 the same logic
    fits in 57 MCs. On the 1504, 13 of its FLAT3 pieces need 6 product terms each, one over a
    macrocell's 5, so each takes a helper; 60 cells + 15 helpers = 75 of 64. ABC's best LUT
    mapping (K = 10/12) reaches exactly 64 cells and still doesn't fit. This motivates E5 (§8).

## 8. Open issues / next steps (in order)

Plans: spec F9.5 (roadmap), F9.6/F9.7 (Yosys plugin), `docs/plan/open-source.md` (upstream
contributions, repo split, OpenOCD driver, crate audit), `docs/plan/structural.md` (structural
methods, E1–E5). Done since the roadmap (R1–R6, F9.5): position-aware placement, STA and
`--fmax`, XOR synthesis, packing P1/P3, word-level mapping and `--map auto` (F9.9), timing targets
(F8.7), the exact placement bound (F4.6c), path independence of the CLI (F9.7), the typed netlist
IR (F9.7 item 1), typed fit errors (F9.9), programming over JTAG, synthesis structure for dense
designs (SELFPROGRAMBOARD from Verilog at the vendor's 60 MCs / 55.6 MHz), `--optimize density`,
the 20-bit compare's slowdown in the UIM repair loop (69 s → 6.9 s), and the structural exploration's
LUT candidates and the retry of failed fits (§7).

1. ~~30-term sums fail our UIM routing~~ **done 2026-11-29** (log 02, F4.5 step 5): sums of 26–30
   terms fit (floating inputs keep each block's input pads matchable), PROVEN; nothing else
   changed. Left there (small, needs the vendor oracle): the vendor's own pad-skipping rule and
   UIM mux assignment (it skips other pads than we do, and its 20/25-term chains differ from ours
   only in UIM selections; data in `tools/fuzzers/fitter-cascade/README.md`). A workflow that
   moves one input's pad at a time would show the rule, and probably fixes the multi-source UIM
   assignment of F4.6 too.
   **Coverage, 2026-11-29 (branch `coverage`):** every cascade-corpus sum fits (31–40 terms from
   5-term nodes, F4.3; PROVEN, smaller than the vendor), `motioncontroller` fits with its vendor
   options (the "does not fit" note was stale), and `examples/motioncontroller` is the user's
   design ported to Verilog. **Measured** (`tools/fuzzers/fitter-conformance/coverage.py`): of
   the 10,316 designs the vendor fits in the regenerated `.tt2` corpora, ours fits all (one gap,
   an I/O pin of the PQFP160 the device table had as input-only, fixed); on the Verilog corpus ours
   fits every run the vendor fits plus 4; counted the same way for both (2026-11-29, cells and
   macrocells with a PT on), ours was larger on 2 (`spi` 1504, `counter16` 1502; the first count,
   "never larger", left our helpers out). **The rule (the user, 2026-11-29): equal or better than
   the vendor: more macrocells only with a higher fmax; `--optimize density` never more.** After
   `Options::density` (F4.6a) no run breaks it: default builds 487 vs 518 macrocells, density
   builds 470 vs 497 (`coverage.py --flow [--density]`, all PROVEN). Next: the WinCUPL sample designs as an
   independent corpus (`tools/fuzzers/fitter-samples`), then E5.
2. **E5: a mapper with the macrocell cost model** (`docs/plan/structural.md` E5). The main
   remaining lever for density. **Done 2026-11-29** (F4.2a, F4.5 rule 7, plan E5): the cut
   mapper (`atf15xx-fit/src/cuts.rs`) with shared cascade helpers over PT-free input registers;
   the 22-bit compare fits the ATF1504AS (62/64, PROVEN); benchmark (`tools/flow/structures.py`)
   area 31 / density 22 of 61 better, 0 worse; corpora never worse than the vendor. Left: the
   12-way mux and wider compares on the 1504 not re-measured; E1's lower bound as a check of how
   far the covers are from optimal; the mapper's cost of a cut's UIM inputs. Cut enumeration
   over the gate netlist (priority cuts, K up to ~16, truth table per cut); a cut's cost is the
   macrocells of the smaller of its ISOP and its complement's (with foldback factoring),
   infinite over 30 PTs or 40 inputs; area flow for density, depth (UIM passes) for speed; the
   existing strategies, placement and timing ranking stay downstream. Targets: the 22-bit
   compare on the ATF1504 (re-cut the 6-PT pieces to ≤ 5 PTs, or to fill 10), the 12-way mux,
   compares above 20 bits on the 1504. Check reached MC counts against the integer-program lower
   bound (E1 / `fit-partition-bound`). This subsumes the former items "mapping for wide cells"
   (`docs/plan/partitioning.md` §5: wide adders / accumulators, wide `$pmux` / mux trees) and
   most of "mapping–placement loop" (F9.7 item 3; the retry of E4b covers the placement side;
   left: choosing what to re-map on a `Routing` / `Capacity` failure, with cost queries such as
   block fan-in and PT demand, F9.9 item 2). **2026-11-30** (branch `map-place`): the routing
   failures that a new stress family (`structures.py --only rnd`) provokes were all placement
   problems, now solved by the **pin search** (F4.5 rule 5: input pins, dedicated inputs and
   floating outputs moved together) and floating outputs as the UIM repair's last movable nodes;
   no design is known whose routing failure needs a different mapping, so re-mapping on
   `Routing` has no target yet.
3. ~~**XOR extension**~~ **done 2026-11-29** (branch `xor-ext`, F4.3 "Lender cells"): a cascade
   helper's macrocell also holds a one-product cell (`x = PT2 ⊕ Invert`, F2.8 row 6, silicon),
   used only when no macrocell or pin is left; test `atf15xx-fit/tests/lender.rs`. Left: using it
   as a preference in `--optimize density` (it would change fits that succeed today). The
   reported macrocells now count cascade helpers and foldback-only macrocells (F8.7).
4. ~~**Canonical cell order**~~ **done 2026-11-29** (branch `hygiene`, F9.7 "canonical names"):
   the plugin strips the sources' directory from Yosys's names and both plugin and CLI re-read
   the design with sorted plain names; plugin results no longer depend on the read path, and
   plugin = CLI on all 39 corpus builds.
5. **Crate hygiene** (plan §5): ~~typed errors where a caller needs to tell failures apart~~
   **done 2026-11-29** (branch `errors`, F9.9): the only callers that did, the fitter's own
   retries, parsed `FitError` message text; they match `FitError::reason` now. The other
   `Result<_, String>` functions (about 40, mostly in `atf15xx-yosys`) are only printed by their
   callers and stay strings. Left: an upstream fix for `jedec` 0.1.0's default-only files (worked
   around in `atf15xx_arch::jedec::read_bytes`), which needs the user's go-ahead (upstream
   contact).
6. **Coarse-level mapping** through the plugin (F9.3 B + C): **mostly done** (status
   2026-11-29). The coarse cut (B) is the word-level mapping (`--map words`, `wordmap`, F9.9),
   fitted by `--map auto` next to the gate mapping in the CLI and the plugin, which reads the
   word-level cells straight from RTLIL (C). Left, both larger features: the mapping–placement
   loop inside the plugin (F9.7 item 3: re-run Yosys passes on a congested block's logic between
   fit attempts; the cut mapper's capacity strategies already re-map after a capacity failure,
   F4.2a), and ~~writing the implementation back~~ (**done 2026-11-30**, F9.7 item 4, as a
   functional model: `<top>.fitted.v` from every build, `synth_atf15xx -write-back` in the
   plugin; a `$__ATF15XX_MC` cell type that `stat` would count is not done).

7. **Placement order sensitivity** (found 2026-11-30, log 05): the fitter's result depended on
   the order of the cells, i.e. on the string order of Yosys's generated names (`counter64`: 65
   macrocells at 100 MHz, 67 at 38.5–55.6, or no fit). **Branch `order-indep` (2026-12-01, not
   merged, spec F9.13):** structural cell orders, three placement orders searched side by side,
   the best kept; the cut mapper and the inlining pass made order-independent and cheaper: every
   build the same whatever the order; against `main` 29 better, 2 worse (`acc16` 1508 area fmax,
   `acc24` 1508 density +2; both varied with the order before), wall time as `main`'s, CPU
   ×2.2. The two need placement that shares cascade helpers and foldback hosts (log 05).

Blocked, not for an agent to start alone:
* Upstream: prjbureau contributions (1508 database, BE programming, silicon facts), OpenOCD
  `atf15xx` PLD driver — each only with the user's go-ahead.
* Silicon (needs the bench): cold power-up, slow vs fast slew, 1502AS GOE invert bits.

## 9. Quick checks

```
cargo test --release --workspace                          # everything (64 tests incl. 145 SVF vectors)
tools/sim/tests/run_tests.sh 60                            # equivalence engine suite (12 checks, ≤60 s each)
tools/sim/run_designs.sh spi                               # user design: vendor + our JED vs .tt2
python3 tools/fuzzers/atmisp-svf/verify_jeds.py some.jed  # live check of atf15xx-tool vs ATMISP (wine)
python3 tools/fuzzers/fitter-conformance/verify_tt2.py <dir>                   # our fitter vs vendor fitter (wine)
```

**Fitter regression harness (local, git-ignored, in `.scratch/`; not in the repository).** Every
fitter change so far has been checked with it; a new session can reuse it as long as `.scratch/`
survives:
* `.scratch/refac/check.sh NAME [--bench]`: fmt check, build, tests, the 39 corpus designs and the
  examples (via `.scratch/build_all.sh` in the Yosys image), the 12,624 vendor `.tt2` designs
  (hashes against `.scratch/refac/vendor-base.sha256`; also prints the fuse-identical counts
  2017 / 4025 / 6155), and with `--bench` the end-to-end benchmark (`.scratch/bench-e2e.sh`)
  JEDs, results and time against `bench-base.*`. Its baselines are from older commits: refresh
  them (or compare against a baseline build in `.scratch/target-base`, made with
  `git stash; CARGO_TARGET_DIR=.scratch/target-base cargo build --release; git stash pop`) when a
  change is meant to alter results.
* `.scratch/refac/hostcheck.py`: the 146 host refits, identical and timing.
* Edge sweep (density/speed behaviour): 372 fits under `.scratch/mploop/edge` (202 design/device
  directories).
* Every JED a change alters must be proven with `python3 tools/sim/equiv.py …`
  (§3 step 3) before it is committed.
