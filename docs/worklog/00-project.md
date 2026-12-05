# 00 — Project overview

## Status

**2026-12-05 (mapper).** The late retiming's gain for the accumulators is the mapper's own
now (retimed cuts through a cover, log 10): five runs better, none worse, the late passes
kept for the two designs that still need them.

**2026-12-05 (the front end, checked from outside).** Every fit of a Verilog design is now
also compared with a simulation of the source itself in a second front end (Icarus Verilog;
log 04, sim/03 §E1b). It and eleven boundary designs found four errors, one of them in a
design that had been PROVEN since it was written (`assign y = io;` from a tri-state pin, log
05); fixed, and confirmed on the chip (log 06). The reference model now knows where the
source is undefined (`x` don't-cares, log 04). 190 RTL runs, every fit PROVEN and
source-simulated under each goal.

**2026-12-05 (release 0.0.3).** Tags: `v0.0.1` (the first public commit), `v0.0.2`,
`v0.0.3`; the workspace version follows the last tag. Journal 2026-12-05.

**2026-12-05 (on the bench).** The work of 2026-12-04 on the chip (log 06): periodic check
47 of 47, tri-states in the new shapes 32 of 32 (`exp_vtri.py`), bench firmware 4 flashed
and its counter calibrated. 176 RTL runs, the fuse-coverage audit without a gap.

**2026-12-04 (open issues, unsupervised).** Placement traced before a placer was built
(`tools/flow/search_lost.py`): three rules of the existing placement fixed, no new placer
(log 02). The XOR term on wide cuts as a candidate of the search; special functions flattened
into the nodes they read (log 10). Verilog tri-states in any shape: several drivers on a pin,
a `'z` behind a multiplexer or in a `case`, internal buses (spec F7.4.2a, log 05), with two
silent errors of the flow found on the way and the proofs' reference model rewritten for it
(sim/03 §E1a, log 04). 175 RTL runs, every fit PROVEN under each goal (dev image); against
the baselines of 2026-12-03 area 11 runs better, density 8, speed 9, none worse. Not done:
the late refinements as mapper styles (log 10). Not run: anything on the bench, which was
unavailable (periodic check and firmware 4 are open in log 06). Also since 2026-12-03:
`counter64` ahead of the old scan (a slow fit placed again), false paths through pins left
out of the timing, the vendor's pad feedback confirmed on silicon, ring oscillators (logs 10,
04, 06).

**2026-12-03 (the mapper).** The Verilog flow's fitting strategy scan (up to 759 strategy runs
a build) is replaced by a mapper (`atf15xx-fit/src/map/`, spec F11, log 10): which functions
become cells, by the macrocell's own cost and a delay model, for a bound on the delay,
parametric in the architecture (the ATF15xx, and in its tests an XC9500XL-like cell and a plain
one). Against the scan on the 163 RTL runs, every fit proven (dev image): 4545 → 3763
macrocells and 70.2 → 76.8 MHz geometric-mean fmax under the area goal, 79 runs better and 1
worse (`counter64`, 69 macrocells at 100 MHz for 67), the suite in under half the time.
Retiming moved into the mapper: logic behind input registers may be computed in front of
them, and the registers go (more input setup time; `--no-retime` keeps them). Three more
macrocell settings confirmed on the chip (log 06). Release tag `v0.0.2` (local) on the step
before. Log 10.

**2026-12-02 (a model error).** The bench contradicted a proven fit: a T flip-flop has no
product term on its XOR (spec F2.8 row 6a). The simulators had it wrong and the fitter had
used it since 2026-11-24: 15 of 161 RTL runs per goal were PROVEN and would not have worked
(accumulators, a FIFO controller, a quadrature counter). Corrected in the simulators, the
timing analysis and the fitter, with a bench experiment and tests (logs 06, 04, 02). A design
built from Verilog since 2026-11-24 should be rebuilt; a `.tt2` fit is affected only if it
was given `xor_split`. Then: adders over foldback propagate terms (spec F9.15, logs 05, 02).

**2026-12-02.** Fitter: one cost-ranked scan for the three goals, helpers on register
macrocells, feedback-first routing, retiming, flattening and block-sized groups (logs 02, 05);
the timing analysis now counts paths through an output's pad (log 04: earlier fmax figures are
too high where output registers feed logic). Open: lookahead arithmetic (log 02).

**2026-12-01.** Goal: an open, maintainable toolchain for Microchip/Atmel ATF15xx CPLDs
(ATF1502/1504/1508, AS/ASL/ASV/ASVL, BE, ATF1508RE): **Verilog → Yosys → our fitter → `.jed` →
SVF → JTAG**, because the vendor toolchain (WinCUPL fitters `fit1502/1504/1508` 1.8.7.8, ATMISP
7.3) is old and Windows-only and its Verilog compiler can no longer be obtained. The vendor tools
are used **only as oracles** (under wine) to verify our output (SVF byte for byte, fuse maps fuse
for fuse, or functionally); no vendor-written JEDEC text is kept in the repository.

There is no separate handoff document (the user, 2026-12-01): what is open or next is in the
**Open issues** of each work log, project-level ones below. Every session follows the root
`CLAUDE.md`.

| Stage | Component | State | Verified by |
|---|---|---|---|
| `.jed` → SVF | `atf15xx-arch` (module `isp`, `atf15xx-arch/src/isp/`, re-exported as `atf15xx_tool::isp`); `atf15xx-tool` commands `svf`, `chain`, `jed` | **done** | SVF byte-identical to ATMISP 7.3 on 145 vectors + all 16 Microchip sample designs; Load JEDEC output fuse-identical (own layout, spec §8.2) |
| device configuration | `atf15xx-arch` (`config`, `fuses`, `jedec`); `atf15xx-tool config show/build/diff` | **done** (spec C1–C3) | lossless: every committed JED survives fuses → model → TOML text → model → JEDEC unchanged; spec tables tested against the code; the fitter's fuse assembly writes through it, 106/106 fits identical (log 09) |
| `.tt2` format | `atf15xx-tt2` (library: reader, canonical writer, checks; its CLI was retired 2026-11-30) | **done** (spec F3) | byte-identical round trip of the 5 CUPL-written files of the user's designs and the 95 committed vectors; all 106 local `.tt2` fit identically before and after (log 09) |
| `.tt2` → `.jed` | `atf15xx-fit`; `atf15xx-tool fit` (native CLI; also the binary `atf15xx-fit`), `fit1502/1504/1508` (the vendor's command line) | **done for the user's designs** | all 8 real CUPL designs fit with their vendor options (`motioncontroller` too: BOUNDED 20 against its `.tt2`, as the vendor's JED is, 2026-11-29); fuse-identical to the vendor (JED in our own layout, F5.0) on the `feat` corpus 98.5 % (1502) / 99.7 % (1504) / 92.8 % (1508) |
| Verilog → `.jed` → SVF | `atf15xx-yosys` (library; until 2026-11-29 `atf15xx-synth`); `atf15xx-tool build`; the mapper `atf15xx-fit/src/map` (spec F11, since 2026-12-03) | **first version done** | every corpus design that fits is PROVEN against its Verilog, incl. the user's Xilinx `blink.v` (ATF1508AS) and `spi_controller_mode0.v` (ATF1504AS) and a behavioural 64-bit counter (65 MCs at 100 MHz, ATF1508AS, 2026-12-01) |
| programming + in-circuit debugging | `atf15xx-tool` (module `dbg`, feature `jtag`; commands `program`, `erase`, `part`, `idcode`, `probe`, `sample`, `watch`, `capture`, `drive`, `seq`, `release`/`sample` inside `seq`) | **first version done**; `program`/`erase` checked on the bench (13 s / 6 s at 4 MHz, verify failure detected) | boundary-scan SAMPLE/watch/VCD capture/EXTEST through OpenOCD, cell maps generated at build time from the prjbureau BSDLs (all 12 part/package pairs agree with the device tables); bench: named readout of a 40-bit counter 8/8 (spec D1, log 08) |
| `.jed` simulation / equivalence | `atf15xx-sim`, `tools/sim/` | **done** | self-checks (emitter vs iverilog, the former Python model 95/95 until 2026-11-25), mutation tests; Verilator engine 100/100; `tools/sim/tests/run_tests.sh` 12/12 |
| Architecture / fuse semantics | `atf15xx-arch`, `docs/architecture/fitter/` | **done**, with evidence level per item (incl. UIM routing fuses, F2.4) | oracle experiments (`tools/fuzzers/`), prjbureau database and cross-check, silicon |
| Timing data | `docs/architecture/fitter/08-timing.md`, `atf15xx-arch/data/timing.json` | **done**: data plus static timing analysis (`--fmax`, timing targets F8.7) | derived from the datasheets and the vendor's SDF output for all 3 families × 5 grades (`tools/fuzzers/fitter-timing`); 6,895/6,895 vendor SDF delays explained |
| Silicon | `tools/silicon/`, log 06 | **periodic check in one command** (`tools/silicon/check.sh`; 2026-12-01 on `main` 70210a4: 19 of 19 pass; 2026-11-30 on 243cda2: 18 of 19, the one failure a bench clock-line effect that the vendor's image shows too). **First device programmed and measured automatically** (Arduino bench, log 06): our `.tt2` fits and the Verilog flow work on silicon; reset priority, post-ISP register state, GCLR polarity, foldback verified (F2.9). Our Verilog flow's deep counters fail at 66.6 MHz (timing) | programming + independent readback verify 0 errors; verify negative control fails as it should; JTAG still answers |

## The whole flow (Verilog → SVF)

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

## Method (all workstreams)

1. **Oracle first**: every behaviour is established by running the original vendor tool (ATMISP 7.3,
   fit150x 1.8.7.8) under wine on generated inputs and comparing outputs byte for byte.
2. **Fuzzing**: each derived fact has its own workflow in `tools/fuzzers/<workflow>/` (generated
   inputs, vendor runs, decoding), reproducible by others.
3. **Specifications are normative** and say how each claim is known (oracle-verified / labelled /
   external / inferred).
4. **Implementations are tested against recorded oracle outputs** (`cargo test`) and can be checked
   live against the vendor tools (`tools/fuzzers/atmisp-svf/verify_jeds.py`, `verify_tt2.py`).
5. **External toolchains**: the host's toolchains build and check everything; the root
   `Dockerfile` (pinned Yosys 0.71, target `dev` with the checking tools) is for convenience and
   reproducible runs. Vendor files never enter the repository; test vectors are synthetic.

## Decisions (project level)

- **2026-12-01: no handoff document** (user: "no more handoff document. handoff notes should be
  in the worklog as open issues"). `docs/HANDOFF.md` is retired: its state, flow, layout,
  environment and checks are in this log, its next steps and findings in the Open issues of the
  matching logs, and the user's fitter guidance in `CLAUDE.md`. Its former roadmap items are
  referred to as "HANDOFF item N" in older journal entries.
- **2026-11-25: prjbureau data comes in through atf15xx-arch at build time** (user: "any data we
  derive from prjbureau should come in through atf15xx-arch ... no runtime parsing of json tables.
  no storage of prjbureau assets in our projects essentially, only derivatives"). The crate's
  build script generates Rust statics from the pinned submodule (database.json, BSDL files) and
  from our own `data/devices.json` and `data/timing.json`. Supersedes the 2026-11-25 decision to
  commit a generated `arch.json` (rejected alternative then: "a build.rs reading the submodule").
  Consequence: every build needs the submodule; `atf15xx-arch` cannot be published to crates.io
  without shipping the generated code (docs/plan/prjbureau-import.md §5).
- **2026-11-25: Black box only** (user request: "we want to be able to reproduce the entire
  fuzzing flow we took for others to see"). Every fact comes from what ATMISP and the fitters write for inputs we generated, organised as one
  workflow per derived fact in `tools/fuzzers/<workflow>/` (scripts + `README.md` + `CLAUDE.md`), so
  the whole fuzzing flow can be reproduced by others.
- **2026-11-19: Specification before implementation**, in `docs/architecture/`, precise enough to
  build from (user requirement).
- **2026-11-19: Rust for the implementations**, using widely used upstream crates (user requirement;
  see the `prefer-upstream-crates` memory).
- **2026-11-23: Cargo workspace**: `atf15xx-tool` (root crate), `atf15xx-arch` (shared architecture
  model), `atf15xx-fit` (fitter library), `fit1502/1504/1508` (per-family binaries), `atf15xx-sim`
  (simulator).
- **2026-11-23: prjbureau is a cross-check and reference, not a dependency.** It has no fitter and no
  ATF1508 data; its EDIF flow needs a fitter build the user lacks. Our changes to it stay on a local
  branch (`external/prjbureau`, `open-atf150x`) until the user decides otherwise.
- **2026-11-23: Yosys JSON (SOP + legal storage) is the front-end interchange format.**
- **2026-11-23: Validation of fitted designs is functional**, by simulation and formal
  equivalence against the source Verilog (simulator workstream), as well as byte identity with
  the vendor where that's achievable.

## Journal

* **2026-11-30** (branch `retire-wrappers`) — Docker wrappers retired, prjbureau over HTTPS,
  `atf15xx-tt2` a library, crate examples trimmed (user requests: "convert them and retire old
  wrappers. switch to https for prjbureau. also retire the atf15xx-tt2 cli … consider retiring
  any … unneeded rust examples inside crates").
  * The wrappers `docker/run.sh`, `docker/yosys/run.sh`, `docker/prjbureau/run.sh`,
    `tools/sim/run.sh` and the four images under `docker/` are gone. Scripts call the tools from
    the `PATH` (the Rust ones through `$CARGO_TARGET_DIR`) and run unchanged on the host or in the
    dev image: the root `Dockerfile`'s target `dev` (the toolchain plus Rust, Verilator 5.054,
    iverilog, z3, boolector, prjbureau's Python packages, wine; its state in `.scratch/docker/`,
    the vendor fitters mounted at `/vendor`). Old → new: `tools/sim/run.sh python3 X` →
    `python3 X`; `docker/yosys/run.sh cargo run -p atf15xx-tool -- build` →
    `target/release/atf15xx-tool build`; `docker/prjbureau/run.sh X` → `X` with the host's wine,
    or `docker run … -v FITTERS:/vendor:ro open-atf150x-dev X`. Script changes: `fit.sh` defaults
    (`/vendor` or `~/.wine32`'s Fitters; a private prefix `.scratch/wine`); `sdf_corpus.sh`,
    `check_corpus.sh`, `v2jed.sh` checkout-relative; `verify_tt2.py` honours `CARGO_TARGET_DIR`;
    `check.sh`, `run_tests.sh` call the tools directly; the harness changes are in log 04.
    Work-log entries keep the commands of their time.
  * Checked: the vendor fitter through `fit.sh` on the host (no settings) and in the dev image
    (`/vendor` mounted) both reproduce a recorded conformance vector (0 differences); dev image:
    `equiv.py` PROVEN on `tribus`, the harness suite 6 ok (6 skipped, inputs absent);
    host: `cargo test` 90 passed, the silicon check (results in log 06).
  * `.gitmodules`: the fork over HTTPS (anonymous clones work, checked with `git ls-remote`);
    pushes over SSH through the submodule's `pushurl`.
  * `atf15xx-tt2` is a library: its command line removed (the canonical layout of the committed
    vectors stays a test, `committed_vectors_are_canonical`); spec F3.8.
  * Crate examples: `jed_rewrite` removed (`atf15xx-tool config show`, then `config build -d`,
    reproduces our layout byte for byte), `mcbit_addr` removed (`make_broken.py` reads the PT rows
    from `atf15xx-sim fuses`); `oe_scan` kept (the only way to reproduce spec F2.3.2's scan).

* **2026-11-30** — README layout (user request: the README shows the single-command flow, not
  the synthesis/fit separation; "just give the atf15xx-tool build version and the programming
  instructions. more detailed usage should go in crate specific readmes"; and "don't place inline
  commands in sentences. command descriptions ought to be outline format"). The top-level README
  keeps `atf15xx-tool build` and `program`/`erase` as outlines, with links to the crates. Moved:
  every `build` option, the constraints file and the Yosys plugin to `atf15xx-yosys/README.md`;
  programming options and adapters, ATMISP-compatible SVF/chain files to `atf15xx-tool/README.md`;
  `.tt2` fitting and the vendor-compatible fitters and formats to `atf15xx-fit/README.md`; timing
  and the other commands to `atf15xx-sim/README.md`. All crate READMEs describe commands as
  outlines. Corrected on the way: the sim README named a model option that no longer exists
  (`--lender-a-is-one`, now `--lender-uses-own-sum`) and lacked `timing`, `stats`, `mc`, `device`
  and `fuses`; `build --help` called `--map none` the default (it is `auto`).
  Then (user: "outline format for description - preformatted section for workflow examples"):
  complete invocations moved out of bullets and sentences into code blocks; examples added for
  the constraints file, `config`, `atf15xx-sim`, `atf15xx-tt2` and the install steps, each run
  on real files before committing.
  Then (user): the top-level README keeps no vendor comparisons (match rates, byte-for-byte
  claims, "oracle-derived"; they belong in the crate READMEs, the spec and the logs) and no links
  to HANDOFF, STORY, the spec, the work logs or plan docs (internal for now). Doc fixes after a
  complaint are amended into the unpushed commit that introduced the docs (user directive), so
  the steps are one commit. And (user): the build instructions must not presume Docker; Docker is
  for convenience and automation, used through `docker build`, not wrapper scripts. The README's
  Building section lists the host requirements (Rust, Yosys 0.33 to 0.71, optional Verilator or
  iverilog, OpenOCD) and a Docker section with the root `Dockerfile` (log 05); the crate READMEs
  build and run everything with the installed Yosys. Order (user): building, usage, Docker, then
  the repository's contents (users care about using it more than about how it is built).

* **2026-11-29** (main session) — Specification layout (user request: "there are many docs under
  docs/architecture about atmisp that should be in their own folder"). The ATMISP chapters §1–§11
  and their README moved from `docs/architecture/` to `docs/architecture/atmisp/` (file names and
  section numbers unchanged, so every `§n` citation stays valid); `docs/architecture/README.md` is
  now the index of all parts (ATMISP §1–§11, fitter F1–F9, sim, debugger D1). Links fixed in the
  specs, crate docs, tools and logs; `atf15xx-tool`'s fuse-map table test reads the new path.

* **2026-11-27** (main session) — Upstream crates (user request: "select upstream crates where
  they make sense (jedec, svf, etc.); ensure regression tests exist"). **`jedec`** 0.1.0 (0BSD)
  is the one JEDEC reader of fit and sim (`atf15xx_sim::parse_jed_bytes`; `atf15xx_fit::jed::parse`
  wraps it): same fuses as the old readers on all 17,318 JEDs in `.scratch` (vendor and ours),
  regression test with the old reader as reference over every committed JED. It is stricter (STX,
  ETX, file checksum, a right `C`): ATMISP's quirk inputs `C0000`, `X` digits and CR-in-address
  are refused (ATMISP's own reading stays in `atf15xx-tool`'s `isp::jedec`). `jedec` fails on a
  file with only `QF` + `F`; worked around (re-read with a no-op `L0`), tested. **`svf`** 0.3.0
  (MIT): every SVF the 145 ATMISP vectors generate must parse (4 reproduce ATMISP's backtick
  defect, recorded in `case.json`); the JTAG guard is ported to Rust on it (`atf15xx-tool
  jtag-guard`, `atf15xx_tool::guard`), tested against an independent fuse reading (`jedec` +
  `atf15xx-arch`'s address) and against ATMISP's SVFs, verdicts identical to
  `tools/silicon/jtag_guard.py` on 132 SVFs and 95 JEDs; `program.sh` prefers it; `atf15xx-tool
  program` refuses to play an SVF whose special-register writes disagree with the JED's fuse.
  **`thiserror`** 2: the three hand-written error types derive it (messages pinned by tests).
  **`bitvec`**: not adopted (reasons in `docs/plan/open-source.md` §5). Checks: tests 59/59, corpus
  and examples byte-identical, all 12,624 vendor designs byte-identical, plugin builds. A test of
  the guard first assumed the three `*_nojtag_*` conformance vectors disable JTAG; they were
  fitted with `-JTAG on -JTAG off` and keep it (all readers agree), so the test now reads the
  fuse independently instead of guessing from the arguments.
- **2026-12-05**: **release 0.0.3** (the user: "lets make a 0.0.3 release now"). The
  workspace version is 0.0.3 (`[workspace.package]` and the internal dependencies of the root
  `Cargo.toml`; it was 0.1.0 since the first commit, also in the tree of `v0.0.2`), so the
  tools and the first line of a JEDEC file say 0.0.3. Tag `v0.0.3` on that commit. The first
  commit, f6e9240, is tagged `v0.0.1` (the user: it "should've been tagged as 0.0.1"; its own
  files and message say 0.1.0, which stays as history). Checked before tagging: workspace
  tests 138 of 138; the RTL builds' fuses the same as before the version change (host, area
  goal, 175 runs: the files differ in their first line only, which `rtl_compare.py --same`
  now leaves out). Since `v0.0.2` (34 commits): the mapper's search without the scan's
  leftovers, outputs placed by their inputs and where their feedbacks route, three placement
  rules, the XOR term on wide cuts as a candidate, special functions flattened; tri-states in
  any shape; false paths through pins out of the timing; the configuration text form's
  summaries and signal names; ATMISP reading our JEDEC files, the vendor's pad feedback and the
  new tri-states confirmed on the chip.
- **2026-12-05**: the tag `v0.1.0` deleted, locally and on `origin` (the user: "we're not
  ready for a v0.1.0 release"). It was an annotated tag on `main`'s first commit, f6e9240 of
  2026-11-25, 105 commits before `v0.0.2`.
- **2026-11-25**: Release 0.1.0 (user request): the workspace version is 0.1.0 and `main` is one
  commit, tagged `v0.1.0` (deleted 2026-12-05, above). Licence: ISC (user decision: "the same that yosys and nextpnr use"; was
  MIT OR Apache-2.0); the examples ported from the user's MPL-2.0 CUPL sources are relicensed ISC too (user request). `examples/shift-register` added (user request): the
  breakout-atf1508as board's example (`Example/` @ `b473233`) ported to Verilog with the board's
  Arduino sketch; 128/128 macrocells, PROVEN equal to its Verilog and to the original CUPL
  design's `.tt2` (all 64 outputs open collector); on the 44 outputs the vendor makes open
  collector, PROVEN equal to the vendor JED (the vendor leaves OUT44-63 push-pull). The clones
  `external/breakout-atf1508as` and `external/P80C550-SPM-CPLD` were removed; the example READMEs
  say where the designs came from.
- **2026-11-25**: the SPI example carries its own Uno firmware (user request): `examples/spi/uno`
  (slave + reset/tie lines, Makefile) and `examples/spi/host/uno.py`; the SPI additions are taken
  back out of the bench firmware (`tools/silicon/bench` is bench 3 again). Re-tested: 64/64 both
  ways at 1.02 kHz and 254 Hz.
- **2026-11-25**: `examples/` (user request): `examples/spi` (the user's `atf1504as-spi` as a
  parameterised Verilog core with an ATF1504AS variant = the original, PROVEN equal to the old
  port, and an ATF1508AS bench variant: 17-bit prescaler for 1.02 kHz / 254 Hz SCK at 66.6 MHz,
  registered tick, synchronised strobes; host tooling that drives the bus over JTAG with the Uno
  as an echoing SPI slave) and `examples/spm` (SELFPROGRAMBOARD, moved from
  `tools/silicon/designs/spm`; now fits the open flow, 60/64). Bench 2026-11-25: 64/64 bytes both
  ways at 1.02 kHz and 254 Hz. `atf15xx-tool seq` gained `release`, `sample` and `scan N`; bus
  names accept `D0`-style bits. `atf15xx-yosys` got `default-run` (the `ilp` binary had broken
  plain `cargo run -p atf15xx-yosys`).
- **2026-11-25**: `atf15xx-ffi` removed (no caller of its C ABI was left); `atf15xx-yosys` merged into
  `atf15xx-flow`, renamed `atf15xx-yosys` (user request): the plugin core is `src/plugin.rs` +
  `src/plugin/rtlil.{cc,h}` behind feature `yosys` (optional `cxx` / `cxx-build`; `build.rs` compiles
  the bridge only with the feature), so the workspace builds without Yosys and the plugin is
  `cargo rustc -p atf15xx-yosys --features yosys --lib --crate-type staticlib` inside the Yosys
  image (`tools/yosys-plugin/build.sh`). The part-name parser moved to `atf15xx_arch::part`.
  Checked: workspace tests pass; the plugin builds; `check_corpus.sh` against a fresh CLI corpus
  build: 34/34 fuse-identical (against the stale 2026-11-24 corpus 11 differed, from fitter changes
  since).
- **2026-11-25**: Python duplicates of the Rust tools retired (user request), and with them
  `tools/arch/archdata.py` and atf15xx-arch's JSON export binary: scripts now ask the Rust tools
  they already run, in plain text. New `atf15xx-sim` subcommands (`src/info.rs`): `device D`
  (pins), `fuses F` (every fuse field, UIM / GOE inputs), `mc X.jed -d D --mc N` (a macrocell's
  bits and PTs; `--set MC16.CasMux=1 -o OUT.jed` edits in place, checksum recomputed) and
  `stats X.jed -d D`. Removed: `tools/sim/jedsim.py` (the Python model) + `xcheck_jedsim.py`,
  `tools/silicon/bscan.py`, `bscan_dump.py`, `mcbits.py`, `patch_jed.py`, `bench/exp_bscan.py`,
  `bench/exp_dbg_vcnt40.py`, `tools/fuzzers/fitter-conformance/check_user_designs.sh` (duplicate of
  `tools/sim/run_designs.sh`). Ported to `atf15xx-tool sample --json`: `bench/exp_vcnt40.py`,
  `exp_inreg_cascade.py` (not rerun on the bench). Checks before deleting: `stats` = the Python
  counts on 95 conformance + 300 vendor foldback JEDs; `mc` show = `mcbits.py show`; `mc --set`
  byte-identical to `patch_jed.py`; `device`/`fuses` = the exported tables (13 devices, 3 families);
  `regions.json` reproduced; simulator suite `tools/sim/tests/run_tests.sh` 12/12 correct.
- **2026-11-25**: atf15xx-arch generates its tables at build time (decision above). New
  `atf15xx-arch/build/` (`fuse_map.rs`: the former `tools/arch/import_prjbureau.py`, ported; 
  `bsdl.rs`: the former runtime BSDL reader of `atf15xx-tool`; `devices.rs`, `timing.rs`), shared
  McBit layout `src/layout.rs`, new modules `atf15xx_arch::{bsdl, timing}`. Removed:
  `atf15xx-arch/data/arch.json`, `tools/arch/import_prjbureau.py`, `xcheck_prjbureau.py` (its
  check is now in the build), `tools/silicon/bscan_map.py` + `bscan_maps/`, the debugger's
  `--bsdl-dir`/`ATF15XX_BSDL_DIR`, the runtime JSON in `atf15xx-sim` (timing) and the `bsdl`
  dependency of `atf15xx-tool`. Python tools get the tables through `tools/arch/archdata.py` (runs
  the crate's export binary `atf15xx-arch json|bscan PART`, caches under `target/`). Submodule
  pin unchanged (`e634784`, branch `atf1508as`, now recorded in `.gitmodules`). Checks: generated
  tables = the committed `arch.json` in every family field and device; generated
  ATF1508AS-PLCC84 map = the silicon-verified bench map in all 352 cells; all 12 parts build;
  workspace tests pass; `pinroles` vendor identity 180/876/856 through archdata; `regions.json`
  reproduced with the PT numbering from atf15xx-arch.
- **2026-11-25**: `patches/` removed (user: "the patches/ folder should not exist"). The prjbureau
  branches live on the user's fork only; all seven are checked out as worktrees under
  `.worktrees/prjbureau/<branch>` tracking `origin/<branch>`. The branch index and draft PR texts
  moved to `docs/prjbureau/branches.md`; `refresh.sh` is gone with the patches.
- **2026-11-25**: `patches/prjbureau/` cleaned up (user request): every directory holds only its
  branch's own commits (`tt2-toolchain` no longer repeats the two fix patches it stacks on),
  generated with `--zero-commit` by the new `patches/prjbureau/refresh.sh` from the fork; the
  README documents the stacking and is up to date (1504AS full run, fuseconv-be evidence). Every
  branch rebuilt from the patches onto `8b8a971` has exactly the fork branch's tree.
- **2026-11-25**: `atf15xx-oracle` is no longer a crate: it is the binary `fit-partition-bound` of
  `atf15xx-yosys`, behind the optional `ilp` feature (user request), so the default workspace build
  no longer compiles HiGHS. Renamed because "oracle" in this project means the vendor programs.
  `cargo run --release -p atf15xx-yosys --features ilp --bin fit-partition-bound -- partition ...`;
  checked on a feature design (ILP optimum = ours).
- **2026-11-25**: Black-box derivation of every fact (decision above).
  (1) ATMISP's fuse maps, new `tools/fuzzers/atmisp-fusemap`: 127 JEDEC files encoding every
  fuse's index bit by bit, through ATMISP; `atf15xx-tool` writes byte-identical SVF for 127/127
  across the seven device names, the register layout and the fuses in no row equal spec
  §4.4/§5.3. (2) The timing tables, `tools/fuzzers/fitter-timing/derive_timing.py`: the public
  datasheets (incl. the ATF1502AS and ATF1502ASV ones, downloaded from microchip.com) and the
  fitters' SDF output; 6,895/6,895 SDF delays explained; parameters no SDF delay shows (1502 -25
  column, 1502 tCNT -20, 1504 tPD2 -25) are the datasheet's. (3) `regions.json` from ATMISP's
  Load output with prjbureau's PT numbering, checked against the fitter's labels on 1001 rows.
  (4) `arch.json` `devices` from the pin experiments (`fitter-pins/export_devices.py`). (5) The
  UIM / GOE input tables from prjbureau. (6) The 1508BE JTAG fuse (only our warning uses it)
  follows the layout of every other family (configuration start + 33).
  *Reorganised:* vendor-running tools and their dependencies moved to `tools/fuzzers/`: `common/`
  (ATMISP and fitter runners, `drive.c`, `fit.sh`, `tt2gen.py`, `model.py`), `atmisp-svf`,
  `atmisp-fusemap`, `fuse-regions`, `fitter-pins`, `fitter-pterms`, `fitter-macrocell`,
  `fitter-foldback`, `fitter-timing`, `fitter-conformance`, `prjbureau`; `tools/oracle/`,
  `tools/fitter-re/`, `tools/prjbureau/` are gone (`jedsim.py`, `yosys2tt2.py`,
  `synth_atf15xx.ys` → `tools/sim/`, `xcheck_prjbureau.py` → `tools/arch/`).
  *Checks:* workspace tests 45/45; vendor identity unchanged (feat + ptcol2 + pinroles: 2017 /
  4025 / 6155 fuse-identical); `arch.json` regenerates identically from the fuzzers' outputs;
  `vendor_labels.json` regenerated (more labels from the grown corpus, none conflicting).
  *Follow-up (user approved):* the prjbureau branch `fuseconv-be` was rewritten so that its
  commit message, `util/device_be.py` and `docs/jtag/as.rst` describe the black-box derivation
  (`ffed17f`, `d3bbcc1`; tests 8/8 in the container) and force-pushed to the fork.
- **2026-11-25**: Repository cleanup (user request). Every black-box fuzzer moved to
  `tools/fuzzers/<name>/`, each with a `CLAUDE.md` holding the instructions for supervising a run:
  `fitter/` (the `exp_*.py` vendor-fitter experiments + `model.py`, `regions.py`; `ROOT` is now
  `<repo>/.scratch`, where their inputs really are, and `exp_dedic.py` reads the GOE table from
  `arch.json`), `fitter-timing/` (`sdf_corpus.sh`,
  `check_sdf_timing.py`), `atmisp/` (`gen_cases*.py`, `assemble.py`), `prjbureau/` (`suite.sh`,
  `dbdiff.py`, `stress_prefetch.py`, until now only in `.scratch`). There are no Rust fuzzers (the
  randomized Rust checks are plain `cargo test`s). The prjbureau worktrees moved from
  `external/prjbureau-wt/` to `.worktrees/prjbureau/` (git-ignored) with `git worktree move`;
  their caches came along (315,596 entries in `atf1508as`). Checks: every moved script compiles and
  resolves its imports and inputs; `gen_cases1.py` writes its 48 cases; `arch.json` regenerates
  byte-identically; workspace tests pass.
- **2026-11-25**: `fit1502`/`fit1504`/`fit1508` are no longer crates: they are binaries of
  `atf15xx-fit` (`atf15xx-fit/src/bin/`, same names, same command lines; user request).
- **2026-11-25**: Crates moved from `crates/` to the top level (user request): `atf15xx-arch/`,
  `atf15xx-fit/`, ..., `atf15xx-tool/`, `fit1502/` etc. next to `docs/` and `tools/`; workspace members listed
  explicitly. Regression unchanged (vendor identity on all corpora, user designs 8/8, tests 45/45,
  corpus identical, plugin == CLI 34/34, equivalence suite).
* **2026-11-24** — Renamed the project `open-atmisp7` → **open-atf150x** (user request), and the
  ATMISP crate `open-atmisp` → **`atf15xx-tool`** (binary `atf15xx-tool`, library `atf15xx-tool`), moved from the
  repository root to `atf15xx-tool`. Root `Cargo.toml` is now a virtual workspace
  (`members = ["crates/*"]`, `[workspace.package]`, all shared and internal dependencies in
  `[workspace.dependencies]`). Docker images retagged `open-atf150x-*` (the old tags remain);
  local prjbureau branch renamed `open-atf150x`. All docs, logs included, now use the new names
  (so commands such as `target/release/atf15xx-tool` work as written); only the generated test vectors'
  header comments (`generated by open-atmisp7 tt2gen`) keep the old name, as recorded data.
  The directory moved to `open-atf150x` (next to the old one); a temporary symlink `open-atmisp7 ->
  open-atf150x` was removed at the user's request.
  `.scratch/venv` scripts were re-pointed. Re-verified from the new path: tests 34/34, plugin
  build, user designs 8/8, `vxor` PROVEN.

- **2026-11-24**: First silicon (06): the user's ATF1508AS-PLCC84 breakout programmed with the user's
  `blink` fitted by our `fit1508`, SVF by `atf15xx-tool`, OpenOCD + FT232H; 0 errors, readback verify
  OK. JTAG-enable fuse traced (1508 fuse 74115 = SVF special-register bit 2) and guarded
  (`tools/silicon/jtag_guard.py`). Awaiting the user's confirmation that the LED blinks.
- **2026-11-24**: Timing (02, main session): vendor speed-grade tables extracted from all three
  fitters, vendor SDF composition verified on 260 vendor SDFs, datasheet cross-checks; spec F8
  (`docs/architecture/fitter/08-timing.md`), data `atf15xx-arch/data/timing.json`. Confirmed
  for the user that the UIM (interconnect → 40 block inputs) fuses are fully mapped (F2.4).
- **2026-11-24**: Fitter workstream closed the `.tt2` gaps: logic doubling, foldback expanders on
  occupied macrocells, and the 1508 mismatch, which was a model gap (tied-high latch enable, §F2.8
  rule 10). Found two vendor-fitter defects: register feedback via the pin on OE'd outputs, and the
  `-open_collector` list truncated after OUT43. The latter means the user's `shift-register` board
  has OUT44–OUT63 push-pull. Started the open Verilog flow workstream (05).
- **2026-11-24**: Simulator workstream (04) delivered a stable equivalence entry point
  (`tools/sim/equiv.py`, formal + simulation). It found a third vendor-fitter defect: on the user's
  Xilinx `blink.v` retargeted to ATF1508AS via `yosys2tt2`, the vendor's pass-2 cascade fit inverts 4
  LED registers, so the JED doesn't implement the design. Power-up value remains inferred (default 0;
  `--power-up fuse` alternative) pending silicon. The user's Xilinx `blink.v` and
  `spi_controller_mode0.v` became the target designs for the open Verilog flow (05); our fitter
  doesn't fit them yet (capacity).
- **2026-11-24**: Flow (05) fixed wide functions (`8b4b08b`): no panic on >64-input functions,
  cells with more than 40 inputs rejected with a clear error, collapse bounded (32 inputs) so
  carry chains stay as buried nodes. A plain behavioural 64-bit counter (enable, sync clear, async
  reset) fits ATF1508AS-PLCC84 in 87 MCs. Main re-verified: PROVEN in 2.6 s.
- **2026-11-24**: Put the project under git (branch `main`, no remote), with one commit per workstream.
  prjbureau changes are kept as `patches/prjbureau/`. A fresh clone passes all 31 tests.
- **2026-11-24**: Simulator (04): time-bounded Verilator engine (`vcompare.py`, `equiv.py
  --sim-engine verilator --budget S`), ABC dprove correspondence proofs first, state injection from
  `.map.json`; explicit `GUARANTEE:` line. Main re-ran `tools/sim/tests/run_tests.sh`: 12/12 correct,
  each ≤ 60 s. It found a fitter crash on functions with > 64 inputs (logic.rs:133), assigned to 05.
- **2026-11-24**: Open Verilog flow (05) done: pinned Yosys v0.71 (`abc -sop` was removed in 0.69,
  so the importer builds the covers from Yosys gates), Rust Yosys-JSON front end, `atf15xx-yosys` driver,
  `<top>.map.json` register map (§F5.4). It found and fixed two fitter bugs (mixed-polarity GCLK, PT
  power-down killing a PT5 OE). OE-PT5-in-sum settled as "never enabled" [I]. Main session
  re-verified `blink.v` end to end (PROVEN in 1.5 s; flow SVF = CLI SVF). User asked for a
  time-bounded Verilator comparison harness; assigned to 04.
- **2026-11-24**: Simulator workstream finished. The main session independently re-ran `spi`: vendor
  and our JED both PROVEN equal to the `.tt2`. Workspace tests: 31 passed.
- **2026-11-23**: User set the end goal (Yosys → CPLD). Started a fitter black-box analysis agent
  (02), a prjbureau agent (03) and a simulator agent (04). Paused prjbureau work in 02 until 03
  finished. Fixed the `atf15xx-tool` Windows-path bug (01). Introduced these work logs.
- **2026-11-19**: ATMISP 7.3 analysed black-box; spec §1–§11 and `atf15xx-tool` completed and verified (01).

## Open issues

Project level (the workstreams' own are in their logs):
* ~~**PROVEN is equal to the model, and the model has inferred rows**~~ (2026-12-02): done
  the same day as an audit and a test (spec F2.9a, `tools/fuzzers/fuse-coverage`, log 06):
  every macrocell setting a fit has must be in a vendor fit or a bench image. Left (log 06):
  settings of two circuits together, and a wider vendor set.
* **Upstream contributions**, each only with the user's go-ahead: prjbureau (the ATF1508AS
  database and `.tt2` route of the fork's branch `atf1508as`, BE programming, silicon facts; log
  03), an OpenOCD `atf15xx` PLD driver (log 08), a fix for `jedec` 0.1.0's default-only files
  (worked around in `atf15xx_arch::jedec::read_bytes`; log 09). Plans:
  `docs/plan/open-source.md`.
* ~~**The fitter regression harness is local**~~ (2026-12-03): the RTL tests' results under
  the three goals are committed as baselines (`tests/rtl/baseline/`, dev image) and
  `tools/flow/rtl_compare.py --goal` ranks a build against them by each goal's cost; the
  procedure is in `tests/rtl/README.md`. (The `.tt2` path's vendor identity stays
  `tools/fuzzers/fitter-conformance/verify_tt2.py --hashes`.)
* Plans still partly open: spec F9.5 (roadmap; R1–R6 done), F9.6/F9.7 (the Yosys plugin: the
  mapping–placement loop, log 05), `docs/plan/structural.md` (E1–E5; E5 done, log 02).

## Artifacts

### Where things are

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
| `tools/` | `fuzzers/` (every analysis that runs the vendor programs, one workflow per derived fact, each with `README.md` + `CLAUDE.md`; shared wrappers in `fuzzers/common/`), `sim/` (`equiv.py`, `vcompare.py`, the Verilog → `.tt2` route), `flow/` (the corpus summary, parameter studies), `silicon/` (bench). Index: `tools/README.md` |
| `tests/rtl/` | the RTL test designs as files (58: the flow's features and the parametric benchmark), one `Makefile` describing how each is built (parts, constraints, known no-fits) and checked; `cargo test -p atf15xx-tool --test rtl -- --ignored` runs it, one test per design and part (121); usage in `tests/rtl/README.md` |
| `Dockerfile` | `docker build`: the toolchain (default target: pinned Yosys v0.71 with the plugin, the tools, OpenOCD); target `dev`: also Rust, Verilator 5.054 (commit `bbb60a40`), iverilog, z3, boolector, prjbureau's Python packages, wine (vendor fitters mounted at `/vendor`); state in `.scratch/docker/` |
| `external/` | `external/prjbureau` is a **submodule** from the user's fork `https://github.com/teknoman117/prjbureau.git` (HTTPS since 2026-11-30, so anyone can clone it; pushes go over SSH, the `pushurl` of the submodule's remote `origin`; whitequark's repository is remote `upstream`, push disabled), pinned at branch `atf1508as`; topic-branch worktrees in `.worktrees/prjbureau/` (ignored) track the fork; others git-ignored |
| `.worktrees/` | git-ignored worktrees (of this repository and of submodules, e.g. `.worktrees/prjbureau/<branch>`) |
| `.scratch/` | git-ignored scratch work and caches (e.g. `.scratch/flow/corpus*/results.md`, `.scratch/sim/`) |

### Environment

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
  `tests/rtl/spi.*` and the ports in `examples/` (ISC, with the user's agreement).

### Checks

```
cargo test --release --workspace                          # everything (92 tests on 2026-12-01, incl. the 145 SVF vectors)
tools/sim/tests/run_tests.sh 60                            # equivalence engine suite (12 checks, ≤60 s each)
cargo test --release -p atf15xx-tool --test rtl -- --ignored   # the RTL test designs, built and checked (tests/rtl/README.md)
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
  (the whole flow, step 3, above) before it is committed.
