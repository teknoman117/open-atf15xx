# 02 — Vendor fitters → fuse semantics → `atf15xx-*` fitter crates

## Status

**2026-12-04 (placement, traced)** — Asked for a real placer, the search's trace was asked
first what the fitter loses (`tools/flow/search_lost.py`: mapped netlists that failed although
they would have beaten the result). Three rules, not a missing algorithm: cascade helpers were
kept off macrocells under input pins; a block without a foldback host ended the attempt; the
second placer's routing failure was thrown away for the first's "no macrocell". Fixed (spec
F4.5 rule 6, F4.6a): `cmp22` and `cmp24` on the ATF1504AS 30 → 25 and 35 → 27 macrocells at
100 MHz, `acc16` there 37 → 35, `acc24` there 17.2 → 25.6 MHz; the `.tt2` path fits 3 of the
RTL netlists it failed. What the trace still lists is capacity or inherent. Journal
2026-12-04.

**2026-12-02 (open issues)** — Failed fits no longer repeat attempts that cannot differ
(failed fits −28 % on the largest designs, no result changed); kept carries stay flat for a
third adder form over foldbacks (log 05); `acc16_pinned` was its pinout. Journal 2026-12-02.

**2026-12-02 (T flip-flop XOR; foldbacks per block)** — A correction first: since
2026-11-24 the XOR split was applied to T flip-flops, which have no product term on their XOR
(spec F2.8 row 6a, found on the chip, log 06). 15 of 161 RTL runs per goal were PROVEN and
wrong; **the fmax and macrocell figures of those runs in the entries below (`acc*`,
`fifo_ctl`, `nco12`, `quadpos`) are of fits that do not work.** Fixed, with tests. New: XOR
operand absorption (F4.6b), a block's foldbacks kept within its hosts in the placement (F4.5
rule 8), and with them adders over foldback propagate terms (F9.15, log 05). 162 runs, no run
worse than the corrected fitter under any goal, 157 PROVEN per goal as before. Journal
2026-12-02.

**2026-12-02 (pinouts)** — A design bound to pins fits as well as with its pins free in all but
one known case: shared helpers over pinned inputs (rule 7c), a deliberate choice between
cascade and foldbacks (7d, which also improved 9 free fits), and refits from the best fit's
pinout in the search. Eight pinned designs are in the RTL tests. Journal 2026-12-02.

**2026-12-02 (levels)** — Three netlist passes that take logic levels out, each a strategy
knob the search ranks: state-only nodes retimed into registers (spec F4.2b), the longest paths
flattened (F4.2c), block-sized groups for wide structures (F9.8a). 143 RTL runs: fmax
(geometric mean) 54.5 → 64.8 MHz under area, 51.4 → 59.4 under density, 56.5 → 66.6 under
speed, no run worse, all fits proven as before. `counter64`: 67 macrocells at 100 MHz. Journal
2026-12-02.

**2026-12-02 (feedback)** — Outputs that feed logic are routed through their macrocell
feedback, not their pad (`Options::feedback_first`, on in every Verilog build): the pad is
behind the output buffer, which the timing analysis now counts (log 04). fmax +10 % on the 143
RTL runs by the corrected analysis; earlier fmax figures in this log are too high where output
registers feed logic. Journal 2026-12-02.

**2026-12-02 (density)** — Cascade helpers cost a macrocell far less often: input registers are
packed with their pins also on packages with pinless macrocells (they were not at all on the
ATF1508AS-TQFP100), and one-product registers move into helpers' macrocells after a fit (lender
compaction). 143 RTL runs: area 4158 → 4030 macrocells, density 4008 → 3929, speed 4207 → 4087,
fmax equal or higher, no run worse, none worse than the vendor. Journal 2026-12-02.

**2026-12-01 (architecture)** — The fitter's architecture and passes are specified in one place
(spec F10: who decides what, the levels of a build, every pass in order, the one ranking). Every
choice between fits is the fitter's now (`search::rank`, `search_all`, `best`), and the netlist
passes have their own module (`passes`); every JED of the RTL tests unchanged. Journal
2026-12-01.

**2026-11-30 (pin search)** — UIM routing failures that a new routing-stress family provokes
(`structures.py --only rnd`) were placement problems: on the ATF1502/1504 an input pad reaches
only 2 of a block's 40 UIM multiplexers, so the input pins decide the matching together. A seeded
local search over the floating inputs' pins, the free dedicated input pins and the floating
outputs' blocks (spec F4.5 rule 5 "pin search"), plus floating outputs as the UIM repair's last
movable nodes, fits all 4 stress builds per goal that failed on the ATF1504AS (2 of them the
vendor fails too); equal to the vendor's macrocells everywhere it fits; regression-clean (journal).

**2026-11-25 (own JED layout)** — The fitter writes JEDs in our own layout (`jed::write`, spec
F5.0); `write_vendor` (byte-exact vendor layout and NOTE text) is gone. Conformance with the
vendor fitter is now fuse identity (same fuses, security fuse, correct checksum); the 95 vectors
were rewritten in our layout with unchanged fuses. All match counts unchanged (journal).

**2026-11-24 (timing)** — Timing data (spec F8): speed-grade tables (all 3 families ×
-7/-10/-15/-20/-25, 53/51 parameters each, from the datasheets and the fitters' SDF), the delay composition of the
vendor SDF writer (all 6,895 delays of 260 vendor SDFs explained, oracle), and datasheet
cross-checks. No timing analyser yet
(F8.5 says what it must do).

**2026-11-24** — The `.tt2` path is complete for the user's finished designs: both `blink`s,
`atf1508as-example/shift-register` and `spi` fit with our fitters and match their `.tt2` in
simulation; so do `input`, `rpi-pico-8088` and the 1508 `system-controller`. Only
`motioncontroller` (which the user says is unfinished) does not fit (UIM congestion in block A).
Synthetic corpus byte-identical rates unchanged (1502 96.8 %, 1504 98.0 %, 1508 91.2 %). All vendor
JEDs of the user's designs now match their `.tt2` under the model (the 1508 gap was a tied-high
latch enable, `ClockSource::AlwaysHigh`). Next: Yosys-JSON front end; vendor-like UIM heuristic.

## Scope and ownership

Owns: `atf15xx-arch`, `atf15xx-fit`, `fit1502`, `fit1504`,
`fit1508`; `tools/fuzzers/fitter-*/`; `tools/fuzzers/common/fitter_oracle.py`, `tt2gen.py`,
`verify_tt2.py`, `jedsim.py`; `docs/architecture/fitter/`; `docker/Dockerfile`, `docker/run.sh`.
Does not own `atf15xx-sim`, `tools/sim/`, `docs/architecture/sim/` (simulator workstream,
which uses `atf15xx_arch::decode` read-only), nor `external/prjbureau`, `docs/prjbureau/`,
`tools/prjbureau/` (prjbureau workstream).

## Results

| result | numbers | reproduce |
|---|---|---|
| JED writer (own layout, F5.0) | fuses round-trip for all 95 vectors; every field < 200 bytes. (Until 2026-11-25: the vendor-layout writer re-emitted 3000/3000 vendor JEDs byte-identical; removed) | `cargo run --release -p atf15xx-fit --example jed_rewrite -- FILE.jed…` (rewrites in place, asserts the fuses survive) |
| fitter vs vendor, feature corpus | 1502 1591/1615, 1504 2146/2153, 1508 1777/1915 fuse-identical (2026-11-25) | `python3 tools/fuzzers/fitter-conformance/verify_tt2.py --bin-dir target/release .scratch/oracle/feat` |
| fitter vs vendor, source×block corpus | 1502 246/251, 1504 1003/1013, 1508 3522/3550 | `verify_tt2.py .scratch/oracle/ptcol2` |
| fitter vs vendor, node-number corpus | 1502 64/64, 1504 128/128, 1508 4/256 | `verify_tt2.py .scratch/oracle/dir` |
| fitter vs vendor, pin experiments | 1502 401/403, 1504 1884/1884, 1508 1850/2255 | `verify_tt2.py .scratch/oracle/{pinmap,pinroles,dedic,gclk3}` |
| non-identical synthetic cases, functional | 59/59 sampled equivalent to vendor JED | `jedsim.py equiv vendor.jed ours.jed --device D` |
| vendor JEDs vs their `.tt2` (model check) | user 1504 `input`, `motioncontroller`, `rpi-pico-8088`, `spi`: match; 95/95 XOR designs match; 1508 `system-controller`: 45 mismatching pin samples (open) | `jedsim.py golden X.jed X.tt2 --fit X.fit --device D` |
| our JEDs vs `.tt2` (user designs) | 7/8 fit and match: `blink` ×2, `shift-register`, `spi`, `input`, `rpi-pico-8088`, `system-controller`; `motioncontroller` does not fit | `tools/fuzzers/fitter-conformance/check_user_designs.sh` |
| vendor JEDs vs `.tt2` (user designs) | 8/8 match (`shift-register` only with the vendor's truncated open-collector list) | same |
| Yosys-flow prototypes | ours 4/4 match `.tt2`; vendor 0/4 (pad feedback defect) | see F7 |
| regression tests | 95 vectors with vendor-identical fuses + checksum (`vendor_identical_fuses`) + arch unit tests + decode test; atmisp 139 vectors still pass | `docker/run.sh cargo test --workspace` |
| timing tables (F8.3) | 1502/1504/1508 tables from the datasheets and the fitters' SDF, 5 grades × 51/53/53 rows | `python3 tools/fuzzers/fitter-timing/derive_timing.py` |
| vendor SDF composition (F8.4) | 6,895/6,895 delays in 52 designs × 5 grades explained, 0 unexplained | `docker/prjbureau/run.sh sh tools/fuzzers/fitter-timing/sdf_corpus.sh`; `python3 tools/fuzzers/fitter-timing/check_sdf_timing.py atf15xx-arch/data/timing.json .scratch/timing/corpus` |
| prjbureau cross-check | 1502/1504: every PT range, option fuse and value, UIM range and input, GOE field, config bit agrees; 1502 GOE invert bits disagree | `python3 tools/arch/xcheck_prjbureau.py` |

## Evidence levels

Per item; the same markings are used in `docs/architecture/fitter/02-fuse-map.md`.

| item | level | how |
|---|---|---|
| region layout, mcfg/UIM field labels | labelled | ATMISP Load `NOTE` labels (`fuse-regions`) and vendor-fitter `NOTE` labels from ~20 000 vendor JEDs (`vendor_labels.py`); 0 conflicts |
| PT row addresses | labelled + external + oracle-verified | vendor `NOTE PT k of MC m` labels; formula has 0 disagreements; = prjbureau `pterm_ranges` (external, commit 8b8a971) |
| PT column formula (all 40 muxes) | oracle-verified | `exp_ptcol2.py`, `exp_ptcol3.py`: 1502 471, 1504 1572, 1508 4555 observations, 0 counterexamples |
| foldback column = local MC index | oracle-verified | `exp_fold.py`, all families |
| cascade MC−1 → MC | oracle-verified | `exp_fold.py` (`cas`), all families |
| MC field slot/direction/parity | oracle-verified | `exp_dir.py`, `exp_mcpos.py`, `exp_feat.py` (consistent for every MC of every family) |
| 24 MC bit meanings | oracle-verified | `exp_feat.py`, ~45 configurations × all pinned MCs × 3 families; = prjbureau option fuses for 1502/1504 (external) |
| OE codes GOE1/2/4/5, 0, 7 | oracle-verified | `exp_feat.py` `oe_*` |
| OE codes GOE3/GOE6 | external (prjbureau); inferred for 1508 | would be confirmed by a design using ≥3 GOE networks |
| UIM / GOE input tables | external (prjbureau) + oracle | since 2026-11-25 generated by `tools/arch/import_prjbureau.py` from prjbureau's database: 1502/1504 from upstream `8b8a971`, 1508 from prjbureau's own fuzzers run on branch `atf1508as` of the fork the submodule is pinned at; identical to the tables formerly read from fit150x.exe wherever determined; the 1508's 24 UIM and 57 GOE entries the fuzzers cannot determine are marked unconnected (used by none of 8,727 vendor JEDs or our outputs); the binary-derived tables are no longer used |
| config bits (termination, PD, GOE/GCLR/GCLK invert, ITD, pull-ups, power_reset, JTAG) | oracle-verified | `exp_feat.py` global options; `-strategy security on` → JEDEC `G1` only |
| config bits 26–31, special 0/2/3, mcfg fillers | inferred (never observed ≠ default) | — |
| 1502 GOE invert offset `C+3+n` | oracle-verified (vendor behaviour) | `exp_feat.py` `oe_g1n`/`oe_g2n`; prjbureau says `C+10−n` — silicon untested |
| pin maps, dedicated/JTAG/PD/GCLK3 pins, 13 devices | oracle-verified | `exp_pinmap.py`, `exp_pinroles.py`, `exp_dedic.py`, `exp_gclk3.py`; agree with datasheets |
| functional rules (F2.8: sum, XOR polarity, D source, storage, clocks, AR/AP, OE, feedback/pad, open drain, foldback inversion, fast PT2) | oracle-verified by simulation | `jedsim.py golden` on vendor JEDs (user designs, XOR corpus) |
| reset over preset priority; power-up state 0 | inferred | see Open issues |

## Decisions

* **2026-11-25 — Fuse identity, not byte identity, with the vendor fitter.** For copyright
  hygiene no vendor-written JEDEC text stays in the repository: our writer uses its own layout
  (F5.0) and every comparison (conformance test, `verify_tt2.py`) checks fuses, security fuse and
  checksum. Alternatives: keep `write_vendor` (reproduces the vendor's NOTE text verbatim), or
  keep vendor files as vectors and only change the writer (vendor text would stay in git).
  Byte identity added no functional strength: every byte-level difference would also be a fuse,
  `G`, `QP` or checksum difference, and the counts are the same under both definitions.
* **2026-11-23 — Vendor labels over ATMISP templates for PT numbering.** The ATMISP Load templates
  number PT rows differently; the fitter's `.fit` and JED labels are the functional numbering
  (confirmed independently by the prjbureau workstream). All code and docs use the fitter's.
* **2026-11-23 — Data from our own experiments only.** `arch.json` is generated from
  oracle results; prjbureau's database is read for cross-checking only (licence and provenance kept clean).
* **2026-11-23 — Crate split.** `atf15xx-arch` (database + formulas + decode, no fitter logic),
  `atf15xx-fit` (front-end-agnostic IR `netlist::Design`, `fit_design` library API, `tt2` front end,
  vendor-exact `jed` writer), thin `fit150x` binaries with vendor-compatible arguments. Chosen so a
  Yosys front end and the simulator can reuse pieces without the CLI.
* **2026-11-23 — Byte-identity as a target, function as the requirement.** Where the vendor's
  output is functionally wrong (register feedback of OE'd outputs via the pad) we do not copy it.
* **2026-11-23 — Reproduce vendor "don't care" bits by rule**, learned from the feature corpus
  (`encode_unused`/`encode_logic` in `fit.rs`), rather than a lookup table: generalises to new
  combinations and documents intent.
* **2026-11-23 — Placement heuristics mirror observed vendor order** (inputs lowest MC first,
  outputs highest MC of the lowest block, nodes on unusable-pin MCs) with fan-in-budget retries and
  sum splitting as fallbacks for dense designs.
* **2026-11-23 — UIM routing by bipartite matching**, candidates in ascending mux order (vendor's
  single-source choice); the vendor's multi-source heuristic is not reproduced.
* **2026-11-23 — Builds in Docker** (`docker/Dockerfile`, `docker/run.sh`, toolchain world-readable
  so the container runs as the host user; caches in `.scratch/`). Vendor fitters run under wine on
  the host (`~/.wine32`); the prjbureau workstream's Docker fitter (`tools/fuzzers/common/fit.sh`) is an
  alternative.

## Journal

* **2026-12-04** (branch `fitter-next`; the user: "a real placer", unsupervised) —
  **Placement, traced before anything was built** (the standing rule: question the placement).
  The trace got two fields, `need` (cells and cascade helpers before placement,
  `fit::macrocell_demand`) and `expect` (the mapped delay), and `tools/flow/search_lost.py`
  lists per run the failed netlists whose `need × expect^e` is under the result's cost. Host,
  area goal, 165 runs: 13 `Routing_Uim`, 15 `NoMacrocellForNode`, 18 `NoFoldbackHost` by cells
  alone; by `need`, 9, 1 and 11. Three defects came out of it:
  1. **Helpers under input pins.** `cmp22` on the ATF1504AS-TQFP100: a 25-macrocell netlist
     (14 cells, registers behind the compare, 44 input pins) failed with "no free macrocell
     for node" on a 64-macrocell device. The debug map showed every macrocell free of logic
     and `helpers_free` false: a cascade helper took only macrocells with nothing placed, input
     pins included, though the spec says the two share a macrocell. Lifted for the placer
     after the greedy one (the greedy one keeps the vendor's order): 30 → 25 macrocells at
     100 MHz, PROVEN; `cmp24` 33 → 32, `cmp12` on the ATF1502AS 15 → 14.
  2. **A block without a foldback host** ended the attempt (`Capacity`), where a routing
     failure moves a cell out of the block. Now the reading cell avoids the block and the
     placement runs again (48 times at most): `acc16`-1504 37 → 35 macrocells, `acc24`-1504
     17.2 → 25.6 MHz.
  3. **The second placer's failure was dropped.** `cmp24`-1504 still failed its 27-macrocell
     netlist: the greedy placement found no macrocell, the partitioner placed everything and
     failed routing block A with a list of movable cells, and the loop kept the first error,
     which no repair works on. The routing failure is reported now: 32 → 27 macrocells at
     100 MHz.
  The `.tt2` path, the released tree's `fit15xx` against the new one on the 165 RTL runs'
  `.tt2` files: 155 the same fuses, 3 newly fitted (`acc8`-1504, `cmp12`-1502, `par24`-1502),
  7 different and none worse (one trades 4 macrocells for 38.5 → 66.7 MHz); the greedy
  placement's fits, which are the vendor-identical ones, are untouched (the conformance tests
  pass). What `search_lost.py` still lists: foldback netlists whose hosts would be macrocells
  of their own (not in `need`), routing of the random-logic stress designs (each output reads
  up to 24 of 40–60 inputs), `cnt24`-1504's feedbacks through pads, and combinational designs
  mapped for 9 ns and fitted at 13 (the mapper's output buffer is the fast-slew one: next).
  So no annealing placer was built: nothing in the trace asks for one.
  ```
  ATF15XX_SEARCH_TRACE=1 make -C tests/rtl build OUT=$PWD/.scratch/trace
  python3 tools/flow/search_lost.py .scratch/trace
  ```

* **2026-12-02** (branch `fitter-next`; the user: go after the recorded open issues) —
  **Failed fits that repeated themselves; kept carries left flat** (spec F4.5, F9.15).
  1. *What a failed fit does.* A trace of full scans with the failure's reason in each line
     (`ATF15XX_SEARCH_TRACE`: `fail Capacity_NoMacrocellForNode`) on ten of the largest
     designs: failed fits take almost as long as the fits that succeed. `fit_design_with`
     walks a ladder of (fan-in limit, extra pairs for logic doubling); after a failure for
     lack of a macrocell it skipped the tighter fan-in limits and went on to "more doubling",
     six more rungs with two placements each. But doubling pairs cells only when macrocells
     run short: on a device that is not full every rung asked for 0 pairs and repeated the
     first placement and its failure. Now a rung is tried only if it pairs more cells than the
     one that failed, and a sum too long for any cascade chain ends the fit (no placement
     shortens it).
  2. *Measured*, the same binary with and without the two rules (a hook, removed), the same
     quiet machine, full scans of ten large designs (17 builds): failed fits 1000 → 723 s; a
     failure for lack of a macrocell 0.70 → 0.39 s, for lack of a foldback host 0.68 → 0.26 s;
     processor time 2459 → 1864 s; all 17 results the same. RTL tests (163 runs × 3 goals, dev
     image): every result the same as before.
  3. *Not found:* a failure for a chain too long still costs 0.27 s (open issue, log 05).
  4. *Kept carries* (`Design::kept_wide`, for the adders with flat group carries, log 05):
     `opt::split_large` leaves a node the front end built flat whole up to a chain's 30 product
     terms, and `opt::factor_wide` counts what its foldback hints read, not the hints. Test
     `opt::tests::kept_wide_nodes_stay_flat`.
  5. *`.tt2` fits:* `--set density=on`.
  ```
  ATF15XX_SEARCH_TRACE=1 make -C tests/rtl -j3 build GOAL=density BUILD_FLAGS="--fit-time 600" \
      OUT=$PWD/.scratch/trace DESIGNS="alu8 stepper acc32 add16 cmp20 timer16 rnd60x16p6l5 rnd56x20p6l4 cmp16 pwm3"
  python3 tools/flow/search_trace.py .scratch/trace
  ```

* **2026-12-02** (branch `fitter-next`; the user: go after the recorded open issues) —
  **`acc16_pinned`: the open issue was the test's pinout, not the placement.** The issue
  (41 macrocells bound to pins for 40 free, small cells taking foldback hosts) was written
  against the fit with propagate nodes. With the adders over foldbacks the free fit is 35
  under area and density, and the test's pinout, taken from the older fit, spreads the bits
  over the blocks in a way that form cannot host. Bound to the pins of its own best fit
  (`tools/flow/pins_to_acf.py` on the density fit) `acc16` fits the same 35 macrocells under
  area and density and the same 48 at 38.5 MHz under speed as with its pins free:
  `tests/rtl/acc16_pinned.acf` is now that pinout. (A pinout made for one structure costs
  another its form; that is the board's choice, not a fitter defect.) Also: `.tt2` fits take
  `--set density=on` (`Options::density`), which the bench's chain design needs for its
  lender (log 06).

* **2026-12-02** (branch `fitter-next`; the user: do the foldback form for accumulators) —
  **A model error in the XOR split, XOR operand absorption, foldbacks per block** (spec F2.8
  row 6a, F4.6b, F4.5 rule 8, F7.4, F10.3; the front end's side in log 05, the bench in log 06).
  1. *The error.* `Design::find_xor_splits` (general split, 2026-11-24) took any cell, T
     flip-flops included, and the planner put the split's product on PT2 with `XorB` = 1. The
     chip has Q on that XOR input: PT2 is then on nothing. Found when the accumulator form
     built on it failed on the bench (log 06). Fixed in three places: `find_xor_splits` and
     the absorption skip T flip-flops, the planner (`pts.rs`) does, and the encoder asserts
     that `Pt2Mux` and `XorB` are never both set for a cell's own XOR. Tests
     `atf15xx-fit/tests/tff_xor.rs`: the simulator against the chip's table for all 8 fuse
     combinations; a T flip-flop with a 3-input parity as its T keeps four products in the
     sum. Both fail on the code before.
  2. *What the correction costs* (161 runs, the tools of commit `73e1ad8` → corrected, without
     the new forms; these are not regressions, the earlier fits did not work): area 5 runs
     with more macrocells or less fmax (`acc16` 46 → 48 macrocells, `acc32` 98 → 104, `acc8`
     55.6 → 43.5 MHz), 2 traded; density 4 and 4; speed 6 and 2. Totals: area 4593 → 4599
     macrocells, 71.0 → 70.6 MHz.
  3. *XOR operand absorption* (`Design::absorb_xor_nodes`, pass 10a): a cell that is
     `P ⊕ node`, `P` one product and the node read by nobody else, takes the node's products
     as its sum and `P` as PT2; the split is recorded (`Design::xor_given`) for cells the
     general search skips (more than 12 signals, foldback readers). Alone (before the
     correction was known): `par32` 43 → 42 macrocells, `parity` 90.9 → 100 MHz, no run worse.
     Which of two XOR-ed nodes goes in matters (`parity` 100 or 90.9 MHz): the candidates are
     taken in the order of the cover's literals.
  4. *Toggle flip-flops from the cover* (`Design::toggles_from_covers`, pass 10a): `D = Q ⊕ T`
     as the cover stands, with nodes the mapper kept. Ablated on four designs it changed
     nothing and was removed; the next full run had `acc24` on the ATF1504AS not fitting at
     all (it fits only with 20 such flip-flops, 61 macrocells), so it is back. An ablation on
     a handful of designs is not one.
  5. *The flattening analyses leave kept nodes alone* (`opt::substitutable`): the toggle
     analysis flattened a 16-bit accumulator's kept carries into covers of hundreds of
     products and took 5 minutes (76 % of it in `logic::merge`); now 7 s.
  6. *Question the placement: foldbacks per block* (`place::BlockFolds`, F4.5 rule 8). Traced
     (`ATF_FIT_DEBUG`) why every strategy with foldback signals failed on a 16-bit adder over
     foldbacks: outputs take pins in block order whatever they read, so block A held bits of
     all four groups and wanted 13 foldbacks on 9 hosts. A block now takes a cell only while
     `foldbacks + cascade helpers + cells with five own product terms <= 16`. With it the
     strategy fits (`acc16` 35 macrocells). Test `atf15xx-fit/tests/fold_blocks.rs`; designs
     without netlist foldbacks are untouched.
  7. *Dead ends.* (a) Foldback hosts on macrocells whose PT1 reads a foldback or that have a
     cascade helper (`fit::fold_movable` relaxed): helped the T flip-flop form before rule 8
     (`acc8` 19 → 17), nothing after it; not kept. (b) The two earlier accumulator forms
     (log 05).
  8. *Measured* (162 runs, dev image, against the corrected fitter without the new forms):
     area 3 better, 6 traded, 0 worse (4607 → 4534 macrocells, 70.5 → 69.7 MHz); density 9, 6,
     0 (4408 → 4371, 61.5 → 63.5 MHz); speed 3, 0, 0 (4623 → 4614, 71.4 → 71.5). 157 of 162
     PROVEN per goal (the others: `latchsr` ×3 simulated, a known harness limit; 2 designs
     that do not fit their part). Workspace tests: 111.
  9. *Against the vendor fitter on the same netlists* (the 162 runs' `.tt2`,
     `tools/fuzzers/fitter-conformance/vendor_oracle.sh` and `coverage.py`): no run worse
     than the vendor under any goal, none that only the vendor fits. Where both fit (127 /
     129 / 123 runs under area / density / speed): ours smaller in 63 / 69 / 62, the same in
     62 / 60 / 57, larger and faster in 2 / 0 / 4; macrocells 2956 against 3249, 2975 against
     3389, 2791 against 3034.
  ```
  cargo test --release --workspace
  cargo test --release -p atf15xx-fit --test tff_xor --test fold_blocks
  docker run --rm -u $(id -u):$(id -g) -v $PWD:/work -w /work open-atf150x-dev \
      cargo test --release -p atf15xx-tool --test rtl -- --ignored
  python3 tools/flow/rtl_compare.py BASE NEW --list
  ```

* **2026-12-02** (branch `fitter-next`) — **The partitioner before the greedy placement:
  worse** (the user: always question the placement algorithm). The buried cells are placed
  first fit in the vendor's block order; the block assignment by fan-in (`Placer::Partition`)
  only follows a failure. Tried the other way round (a hook, not kept), 161 runs: area no run
  better, 3 traded, 8 worse (`stepper` 54 → 56 macrocells, `cmpreg` 17 → 19, `timer16` 49 →
  50); density 4 better, 3 traded, 3 worse; speed 2 better, 4 traded, 7 worse. Fewer inputs per
  block is not what saves macrocells; where helpers and foldback hosts fall is (the two entries
  below). The greedy order stays.

* **2026-12-02** (branch `fitter-next`; the user: go after the open issues, always question
  the placement algorithm) — **Fixed pinouts: cascade or foldbacks, refits from a pinout, two
  dead ends** (spec F4.5 rule 7d, F10.2, F10.4).
  1. *Why a design bound to its own pins was still worse* (`cmp16` on the 1504: the same 41
     cells on the same pins, 15 ns for 10). Not the order of placement: in the free build the
     first attempt, with foldback factoring, failed for lack of a foldback host, and the retry
     without foldbacks put `eq`'s 11 products into a cascade over two input registers; bound,
     the foldbacks found hosts and the slower fit was kept. The better fit was an accident.
     Now, with shared helpers, a fit with foldbacks is always followed by one without, and the
     one with no more macrocells and fewer foldbacks kept. This improved the free fits too
     (140 unconstrained runs, area: 9 better, 2 traded, none worse; `cmp6` and `cmpreg` 19 →
     17 macrocells, `cmp8` 25 → 21, `quadpos` 28 → 18 ns) for 4 % more time.
  2. *Bound again, to the pins of the improved fits:* 133 of 140 the same, 3 better
     (`cmp10` on the 1504 31 → 28 macrocells, `cmp22`, `cmp24` 42 → 10 ns), 2 traded, 2 worse.
     The better ones say the free search does not find its own best: with the pins placed
     first the greedy placement decides differently. So the search now refits its best
     strategy and refinements from the best fit's pinout, twice at most (`search.rs`).
  3. *Measured, both together* (153 runs, `rtl_compare.py`): area 10 runs better, 2 traded,
     none worse (4226 → 4218 macrocells, fmax 66.6 → 68.4 MHz geometric mean, the mixed designs
     42.1 → 44.6); density 7 better, 1 traded (61.1 → 63.2 MHz); speed 12 better, 5 traded
     (4304 → 4263 macrocells, 68.5 → 69.8 MHz). Sum of build times: area 555 → 612 s, density
     931 → 1002 s, speed 832 → 909 s. 148 of 153 checks PROVEN as before.
  4. *Eight pinned designs in the RTL tests* (the designs' own Verilog with `NAME_pinned.acf`: `cmp16`, `acc16`,
     `alu8`, `uart_rx`, `timer16`, `stepper`, `quadpos`, `mux32`): all fit and are PROVEN
     under the three goals. Against their free twins under the goal whose fit gave the pinout
     (area; `rtl_compare.py --pinned`): 6 the same, `alu8` 2 macrocells better, `acc16` on
     the 1508 one worse (41 for 40).
  5. *That last one, traced:* the extra macrocell holds only a foldback. In the free fit two
     small buried nodes sit in that block and host its foldbacks on their free terms; in the
     pinned fit they land one block further. Two attempts, both taken out again:
     * a second move for the foldback hosting repair, bringing a cell with a free product term
       into the block that is short of hosts: did not reach the 40 here, and across the set 2
       runs better and 2 traded under area for the extra attempts;
     * hosting a foldback also on a macrocell whose own first product reads a foldback (the
       planner refuses those): nothing under area, `alu8_pinned` under speed 64 → 74
       macrocells.

* **2026-12-02** (branch `fitter-next`; `docs/plan/density-speed.md` step D and the user's
  request of the day: large structures partitioned across logic blocks, e.g. a 64-bit counter
  handing one "all ones" signal from block to block) — **Retiming, flattening, block-sized
  groups** (spec F4.2b, F4.2c, F9.8a, F10.2, F10.3).
  1. *What limits a wide counter.* With the timing corrected (log 04) `counter64` runs at
     55.6 MHz: its upper bits read a carry node, two levels. A foldback cannot replace the node
     (a foldback is local to a block, and the block would still need all 63 bits on its 40
     inputs). But the node depends on registers only, so its value can be computed a clock
     earlier and registered.
  2. *Retiming* (`retime::retime_state_nodes`): any buried node that reads only registers of
     one clock and reset becomes a D register of the same function over their next-state
     functions (stored inverted if the function is 1 at reset). General, not a counter rule:
     it also takes terminal counts, state decodes and the first level behind input registers.
  3. *Block-sized groups* (`opt::factor_groups`): for cells reading more than 20 signals, the
     16 register outputs shared by the most products become a group node of registers only,
     read side by side. First attempt grouped by sharing among the wide cells only: ties, broken
     by name, gave groups like q0, q1, q10…q18, whose next-state function had 9 products;
     sharing counted over all cells gives runs of neighbours (2, 3 and 4 products).
     `counter64`: 64 T flip-flops and 3 group registers, 67 macrocells at 100 MHz, PROVEN
     (PDR, 68 s; the 65-macrocell chain fit: 55.6 MHz).
  4. *Flattening* (`opt::flatten_critical`, the plan's step D as a netlist pass): the registers
     and outputs with the most levels in front take their deepest nodes into their sums, round
     by round, a round undone if one of them does not fit 30 products and 32 signals.
  5. *In the search:* strategy knobs `retime`, `flat`, `groups`; four refinements (retimed;
     with groups; flattened by one; flattened fully) on the first plain strategy and the cut
     mapper's, right after the first strategy, and on the best strategy at the end.
  6. Measured (`tools/flow/rtl_compare.py` on the runs `f1` and `g1`, every fit re-timed):

     | goal | macrocells | fmax, geometric mean | better / traded / worse |
     |---|---|---|---|
     | area | 4035 → 4095 | 54.5 → 64.8 MHz | 21 / 22 / 0 |
     | density | 3929 → 3933 | 51.4 → 59.4 MHz | 28 / 12 / 0 |
     | speed | 4098 → 4173 | 56.5 → 66.6 MHz | 23 / 20 / 0 |

     E.g. `cmp10` on the ATF1504AS 26 macrocells at 43.5 MHz → 31 at 100 (area) or 26 at 66.7
     (density); `cmp24` on the ATF1508AS, density: 61 at 43.5 → 63 at 100; `mux32` 39 at 55.6 →
     41 at 100. The mixed designs gain little (area 41.6 → 42.2 MHz, 932 → 921 macrocells):
     their long paths are adder and compare carries behind inputs, which neither pass reaches
     (open issue below). 138 of 143 checks PROVEN per goal as before (the rest: `latchsr`'s
     known error, two no-fits). Against the vendor on the same netlists: no run worse.
     Build time for the 143 runs, 8 at a time: 141 / 178 / 177 s (before: 127 / 160 / 162).
  7. Noted: the benchmark designs register their inputs, so part of the gain is logic moved in
     front of the input registers; the input setup time of those pins grows by a level
     (spec F8.7; a `tsu` target ranks such fits down).

* **2026-12-02** (branch `fitter-next`) — **Feedback first** (spec F4.6 routing alternatives,
  F8.5 item 2). After the timing analysis was corrected (log 04: a register read back through
  its pin goes through the output buffer), the fitter's vendor-like preference for the pad
  showed as lost speed: `counter16` 66.7 MHz instead of 100. `Options::feedback_first` routes a
  block with every always-enabled output through its feedback if the multiplexers allow, else
  feedback first; the strategy search sets it, the `.tt2` path keeps the vendor's choice
  (conformance) unless `feedback_first on` is given.
  Measured, all fits re-timed with the corrected analysis (`tools/flow/rtl_compare.py` on the runs `e4` and `f1`; it
  re-times every JED with the current `atf15xx-sim`): area 4030 → 4035 macrocells, fmax 49.3 →
  54.5 MHz geometric mean (33 runs better, 3 traded, none worse); density 3929 → 3929, 46.7 →
  51.4 MHz (37 better); speed 4087 → 4098, 50.8 → 56.5 MHz. `counter16` is at 100 MHz again,
  `counter64` at 55.6 (its carry node is a second level: the block-partitioning work).
  The whole day against the morning's baseline, same analysis (`rtl_compare.py`, runs `base` and `f1`): see
  log 05. Against the vendor on the same netlists: no run worse under any goal.

* **2026-12-02** (branch `fitter-next`; `docs/plan/density-speed.md` step E) — **Cascade
  helpers on macrocells that hold a register** (spec F4.3 lender compaction, F4.5 rule 7,
  F4.2a, F10.4).
  1. *Why a larger part fitted worse* (the plan's 16 pairs, e.g. `cmp16`: 41 macrocells on the
     ATF1504AS-TQFP100, 45 on the ATF1508AS-TQFP100). Traced with `ATF_FIT_DEBUG`: "11 helper
     pins planned", then "0 of 32 input registers packed". Placement's first buried-cell phase
     (macrocells without a usable pin first, the vendor's order) took the input registers before
     their pins were placed; the 1508's TQFP100 has 6 such macrocells per block, the 1504's none.
     So no register was packed with its pin and no chain could sit on one. Fix: with packing on,
     registers fed by an unplaced input pin wait (`awaits_input_pin`). Also: chains planned with
     only part of their helpers on pins, and cut-mapper strategies for chains of one and two
     helpers. Result (`tools/flow/rtl_compare.py` on the runs `a5` and `e3`): area −102 macrocells (24 runs better, 2
     traded, none worse), density −51, speed −93, fmax slightly up (`cmp16` on the 1508: 42
     macrocells at 55.6 MHz, before 46 at 29.4; `cmp20` 57 → 52).
     Two dead ends on the way: sharing helpers in every strategy (`ATF_SHARE_HELPERS=1`: 5 runs
     worse per goal, it moves the input pins), and partly shared chains alone (no change: the
     registers were not packed at all).
  2. *Lender compaction.* Counted first (`.scratch/helpers.py`): 122 helper macrocells without
     a cell outside the purely combinational designs, 52 of them in a block that also holds a
     one-product register, mostly in the mixed designs. A helper can hold such a cell (lender
     cells, F4.3, silicon), but placement used that only when no macrocell was left. Now, under
     `Options::density`, a second attempt moves them in after placement and is kept if smaller.
     Result (`rtl_compare.py`, runs `e3` and `e4`): area −26 macrocells (mixed designs 949 → 927; `quadpos` 44 →
     39), density −28, speed −27, none worse.
  3. Totals for step E, 143 runs, against step A: area 4158 → 4030 macrocells (fmax 55.0 →
     55.4 MHz geometric mean), density 4008 → 3929 (50.7 → 52.5), speed 4207 → 4087 (57.3 →
     57.7). Guarantees unchanged (138 PROVEN per goal; the rest are `latchsr`'s known check
     error and the two no-fits). Against the vendor on the same netlists: no run worse under
     any goal (area: smaller on 49, equal on 56, larger on none).
  4. Time for the 143 runs, 8 at a time: area 125 s, density 161 s, speed 161 s (step A: 118,
     153, 150).

* **2026-12-01** (branch `fitter-next`; the user: analyse the algorithm and the result history,
  propose changes for density, speed, area) — **Analysis and proposals:
  `docs/plan/density-speed.md`.** Measured on the 121 RTL runs under each goal (3146 / 3086 /
  3338 macrocells for area / density / speed, 2613 of them mandatory; against the vendor on the
  same netlists 1914 to 2067 where both fit, the vendor fitting 94 and ours 119). The loss is in
  arithmetic: adders and accumulators run through 5–28 levels of carry nodes (4–30 MHz),
  compares through 2–5. More search time changes nothing (density at 120 s = at 25 s on all
  119). Search defects found: a larger part gives a worse fit in 16 pairs (the capacity
  strategies run only after a capacity failure); the speed goal is dominated by another goal's
  fit in 20 runs. An 8-bit accumulator by carry lookahead, hand-written as `.tt2`: 55.6 MHz
  PROVEN with the propagate terms as macrocell nodes (the flow: 32.3 MHz, speed goal 43.5); as
  foldbacks it could not be built (hosting never uses cascade helpers; the XOR decomposition
  skips cells reading foldbacks). Nothing implemented.

* **2026-12-01** (branch `fitter-arch`; the user: study the fitting algorithm, make sure logic has
  not leaked back into `atf15xx-yosys`, refactor the passes as needed, document the architecture
  and its passes) — **The fitter's architecture (spec F10) and two refactors.**
  Study: the levels of a Verilog build (candidates, candidate search, strategy search per
  placement order, netlist passes, `fit_design`'s rounds and repairs, an attempt's passes) and
  the `.tt2` path, written down as F10 with each pass's function and spec section.
  Findings:
  1. *Fit selection had leaked into the front end.* Fits were compared in four places: the
     search's ranking, `flow::better` (the piece forms of wide compares), and two copies of the
     mapping loop (`atf15xx-tool`'s `cli_flow` and the plugin), each rendering every mapping's full
     outputs (reports, SVF) before keeping one. Now `search::rank` is the one ranking (the search's
     strategies and orders use it too), `search::search_all` fits a front end's candidates side
     by side and `search::best` keeps one, `check_bounds` runs in the fitter, and the front end's
     `flow::fit_netlists` / `fit_mappings` (one function for the CLI and the plugin) prepare the
     candidates and render only the kept fit. `flow::better` is gone.
  2. *The netlist passes had no home.* Their order lived in a closure of the strategy search;
     `passes::prepare` (passes 2–7, cached per `passes::Knobs`) and `passes::finish` (8–10) now
     run them, with the order documented (F10.3).
  3. *Kept in the front end, on purpose*: the importer (translation only), the word-level
     lowering (device-aware decompositions of Yosys's word-level cells; its forms are
     candidates), `fitted_verilog` (the source's port names).
  Checked: the RTL tests under area, density and speed in the dev image before and after
  (`cargo test --release -p atf15xx-tool --test rtl -- --ignored`, `RTL_GOAL=density|speed`):
  every JED byte-identical (119 per goal, the same 2 no-fits, `latchsr`'s known check error);
  the Yosys plugin (built against Yosys 0.71 in the dev image) fuse-identical to the command line
  on all 119 fits (`tools/yosys-plugin/check_corpus.sh .scratch/rtl` after `make -C tests/rtl
  build`); `cargo test --release --workspace` 92 passed. Also fixed: `positions.rs` cited F4.6b
  (XOR synthesis) for the UIM-aware positions (F4.6a).

* **2026-11-30** (branch `map-place`) — **The pin search** (HANDOFF item 2/6, spec F4.5 rule 5
  "pin search" and the UIM repair after F4.5's list, F9.7 item 3 status). Looking for routing
  failures to drive the mapping–placement loop, none was left in the corpus or the E5 benchmark,
  so `tools/flow/structures.py` got a routing-stress family `rnd` (P inputs, K outputs, each an
  OR of NP products of NL pseudo-random literals). With `main`, 4 builds of the 26 failed on the
  ATF1504AS-TQFP100 (`rnd40x20p5l5`, `rnd40x20p6l4`, `rnd44x16p6l4`, `rnd48x12p6l4`, all
  "UIM routing failed"), of which the vendor fits 2 (32 and 24 macrocells). Cause, from the
  `uim_table`s: a pad reaches exactly 2 of a block's 40 multiplexers on the 1502/1504 (4 on the
  1508), a dedicated input 3 (5), a feedback 2–3 on the 1502, 3 on the 1504, 4–5 on the 1508, the
  same ones in every block; so a block
  reading 37 pads needs the right pins *together*, and the one-input-at-a-time rule (F4.5 rule 5,
  2026-11-29) gets stuck. The vendor's `rnd48x12p6l4` fit puts 4 inputs on the dedicated input
  pins 87–90 and leaves 4 I/O macrocells unused. Steps, each measured on the 4 stress netlists
  (`fit` of the emitted `.tt2`):
  1. Swaps of floating inputs' pins only (no free I/O pin left): unmatched pads 17 → 3, never 0,
     whatever the move budget (20 000 / 100 000 / 400 000). Dead end.
  2. Plus the free dedicated input pins as slots: `rnd48x12p6l4` fits (PROVEN).
  3. Plus floating outputs moved to another block (swapped with an input's pin or a free pin,
     helpers checked): all 4 fit, 0.12–0.33 s each (`main` fails in 0.2–0.4 s).
  4. Floating outputs also as the last movable nodes of the UIM repair: `counter64` on the
     ATF1508AS-TQFP100 (outputs floating) fits after 8 failed attempts instead of 20, in 65
     macrocells instead of 67 (same 100 MHz), PROVEN.
  Dead end: a repair that, with no node left to move, banned an unmatched input pad's pin for the
  next attempt (an `avoid` entry per input pin) found nothing in 96 attempts and made failing
  fits take 19–29 s; removed. Hopeless blocks (> 40 inputs) skip the search, and it stops 4 000
  moves after its last improvement: failing fits now take 0.6–0.9 s. The UIM error's `need` is a
  field of `Reason::Uim` (the repair parsed it from the message).
  Results: stress set (`structures.py --only rnd`, 13 designs, 22 builds per goal, built with
  `--emit-tt2`, the vendor on the same `.tt2`): density and area, all 22 fit (`main`, density: 18), the
  vendor 18; where both fit, macrocells equal on all 18 (counted as `coverage.py --flow` counts,
  `.scratch/rndcount.py`), none worse; all 44 builds PROVEN against their Verilog (`.scratch/rndprove.sh`).
  Regressions against `main`: `cargo test` 88 passed; the 106 `.tt2` fits identical (JED, pin,
  map, fit report); the Yosys regression 21 of 22 identical, `counter64` above; the E5 benchmark
  61 + 61 builds (density, area) identical.
  Reproduce: `python3 tools/flow/structures.py .scratch/rnd --only rnd`; per design and part,
  `atf15xx-tool build X.v --top X -d PART --optimize density -o OUT --no-svf --emit-tt2`; the
  vendor with `docker/prjbureau/run.sh tools/fuzzers/fitter-conformance/vendor_oracle.sh OUT...`;
  proofs with `tools/sim/equiv.py OUT/X.jed --device PART --verilog X.v --top X --fit OUT/X.fit
  --budget 120`.

* **2026-11-29** (branch `e5-mapper`) — **E5: the 22-bit compare fits the ATF1504AS** (62 of 64
  macrocells, 23.8 MHz, PROVEN), the open target of HANDOFF item 2; spec F4.2a (the cut mapper),
  F4.5 rule 7 (shared helpers), plan `docs/plan/structural.md` E5 (what made it work, in order,
  and the tables). New benchmark generator `tools/flow/structures.py` (61 design/part pairs).
  Final build vs `main`: area 31 better / 0 worse, density 22 better / 0 worse; Verilog regression
  6 of 23 changed, all fewer macrocells; both corpora 39/39 PROVEN and never worse than the vendor
  (area 477 vs 509, density 526 vs 555); every changed build PROVEN (`.scratch/e5/prove.sh`: the 6
  regression builds and 53 benchmark results; `mux24`, which `main` cannot fit on the 1502, only
  after a generator fix: its select indexed past the data, which is `x` in Yosys and stops the
  proof, so `structures.py` pads such muxes to 2^s inputs; same fits, then PROVEN). Dead
  ends on the way: the first cover kept only the smallest merged cuts (no gain at all); cheap
  helpers alone (λ < 1) without placing them over input registers (63 cells + 7 helpers for 64);
  the packing's fan-in check refusing the registers the plan placed (it counted their pad); the
  dense strategies' vendor-style collapse un-keeping the cover (a 144-PT node); the area goal
  without the LUT mappings (the compare's fit is a LUT4 netlist). A first measurement with the
  mapper forced into every strategy had made 17 benchmark designs worse: as an extra candidate the
  search keeps, it cannot. `mux16` (area): its cover took 13 macrocells where the vendor, fitting
  that netlist, took 12; leaving the cover's nodes for the greedy inlining and adding the
  vendor-collapse cut strategy, the final run has no run worse than the vendor. Tests:
  `atf15xx-fit/tests/cuts.rs`, `cuts::tests` (ISOP).

* **2026-11-29** (branch `e5-mapper`, not merged) — **E5 started: a cut mapper with the
  macrocell cost** (`atf15xx-fit/src/cuts.rs`, plan `docs/plan/structural.md` E5, where the
  measurement table and the next steps are). Priority cuts (K 10, 8 per node), truth tables,
  Minato–Morreale ISOP (tests: parity 8/64 products, majority 3, covers exact), cost in
  macrocells, area-flow cover, covers rebuilt from the cuts; a search knob, forced by
  `ATF_CUTS=1`, off by default. First result: on the test designs it matches the greedy collapse
  (13 of 15 the same), costs fmax on two and a macrocell on `cmpwide`, and the 22-bit compare on
  the 1504 still fails (cover estimated 66 macrocells for 64; 20 logic cells for 18 free).

* **2026-11-29** (branch `errors`) — **Typed fit-failure reasons** (HANDOFF item 5, spec F9.9).
  Survey of the ~40 `Result<_, String>` functions in the library crates: their callers only print
  the error, except the fitter itself, whose retries parsed `FitError.msg`: `contains("foldback
  expander")`, `"no free macrocell"`, `"no free output pin"`, `"more than a cascade chain"`,
  `"distinct signals"`, the cell name before the first `:`, and the block letter and the
  comma-separated movable list out of `"UIM routing failed for block X … [movable: …]"`. Now
  `FitError::reason: Reason` carries those (set at the 10 raise sites), the retries match it, and
  the messages are unchanged. Test `reasons_name_what_failed` (a design out of output pins, one out
  of macrocells). Regression: 106 local `.tt2` and 23 Verilog builds byte-identical to `main`,
  corpora and samples same status (below), 85 tests pass.

* **2026-11-29** (branch `xor-ext`) — **Never worse than the vendor** (the user's rule, saved in
  F8.7: more macrocells only with a higher fmax; a `density` build never more). `coverage.py
  --flow` now times both JEDs (`atf15xx-sim timing`) and flags runs that break the rule
  (`--density` for density builds). The Verilog corpus broke it once: `counter16` on the 1502,
  17 vs 16 at 100 MHz (our foldback on a free macrocell; the vendor's on a register's), and a
  density build of `spi` on the 1504 used 36 vs 32 (we paired no registers; the vendor doubles 8
  macrocells). New `Options::density` (spec F4.6a), set by the search for `area` (the default) and
  `density`: foldbacks on logic first, and with `logic_doubling` every eligible register paired.
  Results, both corpora rebuilt and fitted by the vendor from the same `.tt2`
  (`.scratch/flow/{area,density}`): default builds ours smaller on 12 runs, same on 23, worse on
  none, 487 vs 518 macrocells; density builds smaller on 14, same on 21, worse on none, 470 vs
  497; `spi` 1504 now 30 macrocells at 55.6 MHz (vendor 32 at 43.5). All 39 builds of each corpus
  PROVEN against their Verilog (`corpus.py --stage check`). The Verilog regression: 8 of 23 builds
  changed (all fewer or equal macrocells counted the new way), every one PROVEN. Also: a
  one-product cell of either polarity can be a lender (`!a # b`, the complement of one product,
  was refused), found by the silicon test (`tools/silicon/bench/exp_lender.py`: 72/72 on the
  ATF1508AS, log 06).

* **2026-11-29** (branch `xor-ext`) — **Macrocells counted with the cascade helpers.**
  `search::macrocells_used` (the flow's summary, the `area`/`density` ranking) counted only the
  macrocells holding a cell. It now counts those and every macrocell with a product term on
  (cascade helpers, foldback expanders on free macrocells; spec F8.7). The vendor's own figure
  counts the helpers too (all 56 cascade-corpus designs: its figure = the macrocells with a PT
  on) but not foldback-only macrocells (`counter16`: figure 16, 17 with a PT on, the 17th a
  foldback expander), and on the WinCUPL samples it is no macrocell count at all (`led32ser` on
  the 32-macrocell ATF1502AS: 64), so `coverage.py --flow` now counts both fits the same way from
  JED and placement. The Verilog corpus recounted: ours smaller on 7 runs, the same on 26, larger
  on 2 (`spi` 1504 36 vs 32, `counter16` 1502 17 vs 16), 498 vs 518 (before: "never larger",
  486 vs 520). Verilog builds with the new count: 22 of 23 identical; `cmpwide` on the 1508 now
  ranks a different fit first (66 macrocells, ≥ 69 before, 38.5 instead of 43.5 MHz), PROVEN
  against its Verilog (`equiv.py --budget 300`). Reported counts rise where chains exist:
  `cmpwide` 1504 54 → 63/64, `mux16` 11 → 14, `counter64` 65 → 66, `spi` 35 → 36.

* **2026-11-29** (branch `xor-ext`) — **Lender cells** (HANDOFF item 3, spec F4.3): a cascade
  helper's macrocell also holds a cell that needs one product and no special PT; its product
  goes to PT2 (`Pt2Mux` = 1), the helper's PTs 1, 3, 4, 5 to the cascade (`CasMux` = 1), and the
  macrocell outputs `x = PT2 ⊕ Invert` (F2.8 row 6, silicon since 2026-11-24). Used only where a
  fit would otherwise fail: a buried cell with no macrocell left, an output with no pin left (and
  the `.tt2` retry after "no free output pin" places outputs with chains first). Generated test
  designs on the ATF1502AS (`.scratch/lend/gen.py`, `geno.py`): 10 six-product outputs + N
  one-product buried registers fail from N = 16 on before ("no free macrocell for node R12"),
  fit up to N = 22 now (all 32 macrocells; 10 lenders), PROVEN (`equiv.py --tt2 --budget 60`,
  N = 16, 20, 22); 8 six-product outputs + 14 one-product registered outputs failed with "no free
  output pin", fit now (a lender output on a helper's pin), PROVEN. Regression: 106 local `.tt2`
  byte-identical, 23 Verilog builds identical, 10,470 corpus/sample designs same status, tests
  pass (new: `atf15xx-fit/tests/lender.rs`). Not a lever for the 22-bit compare on the 1504: its
  cells fail before placement (sums over 30 PTs), which is E5's work. Found on the way: our
  reported "macrocells used" (`search::macrocells_used`) counts only macrocells that hold a cell,
  while the vendor's "Total Logic cells used" counts the cascade helpers too (all 56
  cascade-corpus designs: the vendor's count = the macrocells with PTs powered); so the flow's
  "ours smaller than the vendor" comparisons undercount ours where chains exist (next commit).

* **2026-11-29** (branch `coverage`) — **The WinCUPL sample designs: 153 of 154 vendor-fitted
  cases fit** (`tools/fuzzers/fitter-samples`, 42 samples × 5 devices; was 102). Fixes, each
  found by a sample: (1) `.tt2` suffixes `.P` (CUPL's synchronous preset, implemented as D ∨ P)
  and `.dfb`/`.tfb`/`.lfb` (register feedback = `.Q`); the vendor mis-fits both as extra pins
  (vendor defect 4, F3.4). (2) A node that reads itself is never collapsed (roulette). (3)
  `FOLD`/`global_fold` nodes become foldback expanders where their complement is one product
  (`Design::node_to_foldback`), `SOFT_BUFFER` nodes stay macrocell nodes (F4.3); found because
  collapsing latchsyn's follow node `PinLFollowN` made its pin latches lose their value when ALE
  fell (a static hazard, caught by simulation). These change fits of designs that use the options;
  they were the hazardous ones. (4) Failure-only retries in `fit`: foldbacks off (lookup), logic
  doubling on, floating outputs spread by fan-in (pwm8x4). (5) CUPL right-aligns the PINS/NODES
  counts; the canonical writer does too (all 190 sample `.tt2` and the user's 5 byte-identical;
  the 95 committed vectors and `tt2gen.py` rewritten to that layout). The remaining case,
  led32ser on the 1502, the vendor fits only through defect 1 (its JED fails equivalence); ours
  refuses it. Proofs (`check_design.py --no-vendor --budget 60`): 131 of 153 PROVEN; the
  loop-latch designs (latchsyn, led32ser, pwm8x4, roulette, atf8255n on the 1508 under the bus
  assumption) fail formally for the vendor and for us alike and pass simulation; atf8255n on the
  1504 oscillates in simulation for both; ex375 BOUNDED 14–15. Found on the way (6) the FOLD
  conversion order: converting a read FOLD node before its reader inlined it and dropped the delay
  chain (pwm8x4 failed simulation, the vendor's JED passed); now readers first, with a
  macrocell-node fallback when the foldbacks find no macrocell.
  Regression: the 10,316 corpus designs unchanged (0 status changes), the 106 local `.tt2`
  byte-identical, 82 tests pass.

* **2026-11-29** (branch `coverage`) — **Coverage measured: ours fits every vendor-fitted design
  of every corpus.** The `.scratch/` corpora were regenerated (the fuzzers now create their own
  output directories; `fuse-regions` can take its tables from atf15xx-arch with
  `regions.py --from-arch` when ATMISP's GUI has no display, which is the case here: all three
  ATMISP cases timed out at 60 s). `verify_tt2.py --json` on `feat`, `ptcol2`, `pinroles`,
  `cascade`, then `tools/fuzzers/fitter-conformance/coverage.py`: the vendor fits 10,316 designs;
  ours fits all of them (1502 1370/1370, 1504 3199/3199, 1508 5747/5747), 9,945 fuse-identical.
  **One gap found and closed:** pin 110 of the ATF1508AS-PQFP160 is an I/O pin (MC109), which our
  device table had as input-only, so three `pinroles` designs (an output pinned there) failed in
  ours only; a fresh `exp_pinmap.py` and a serial vendor run both fit an output there
  (`../fitter-pins` README), `devices.json` corrected, every other pin of the 13 devices agrees.
  The non-identical results: 20 random `pinroles` ones and all 136 of `feat`/`ptcol2` checked with
  `tools/sim/check_design.py --no-vendor --budget 60`: **PROVEN 20/20 and 136/136**. Verilog corpus
  (`tools/flow/corpus.py`, 40 runs; `vendor_oracle.sh` fits each run's emitted `.tt2`;
  `coverage.py --flow`): vendor 35, ours 39 (all 35 plus cmpwide ×2 and counter64 ×2), never more
  macrocells, 486 vs 520 in total; all 39 of ours PROVEN against their Verilog.

* **2026-11-29** (branch `coverage`) — **Every cascade-corpus design fits; motioncontroller.**
  The goal is now coverage (fit what the vendor fits, equivalent or better; user, 2026-11-29).
  (1) Sums over 30 terms or over 40 inputs: `fit` (the `.tt2` path) catches those two errors, cuts
  the named cell's sum into 5-term buried nodes (`Design::split_wide_sum`) and refits (spec F4.3).
  Cascade corpus 56/56 fit (was 48), the 8 new ones (35, 40 terms) PROVEN, smaller than the
  vendor's (35 terms 47 vs 51 macrocells incl. input pads); 36 fuse-identical unchanged; the 106
  local `.tt2` designs byte-identical. `tests/cascade.rs`: the refusal test is now
  `sums_beyond_the_longest_chain_are_built_from_nodes` (31, 35, 40 terms, simulated). (2)
  `motioncontroller` was listed as not fitting (F4.7, HANDOFF): stale. With the vendor's options
  (`compile.bash`, incl. `logic_doubling on`) it fits, and did before today (baseline build
  too); my own harness had run it with only `--no-jtag`, where a block needs 47 inputs. Our JED is
  BOUNDED 20, sim PASS against its `.tt2`, the same level as the vendor's (`run_designs.sh`).

* **2026-11-29** — **Wide cascades: 26–30-term sums fit** (HANDOFF §8 item 1; spec F4.5 step 5).
  Re-ran `tools/fuzzers/fitter-cascade/exp_cascade.py 1504` (56 designs; `.scratch/` had been
  lost). Our fitter failed every sum of 26 terms or more, not only 30 (README said 30): 32–36
  input pads in one block, each pad reachable through exactly 2 of the 40 muxes (F2.4), and the
  lowest-free-pin rule (MC1–7, 9–15, 17–31, 33–35 for 26 terms) leaves a group of pads on too few
  muxes (at most 31 of 32 matchable). Fix in `place_floating_inputs`: an input takes the lowest
  free MC whose pad keeps every reading block's input pads matchable (`uim::route_block`), else the
  lowest. Pads have no alternative route, so the rule only changes fits that failed. Results:
  26/28/30 terms (floating; 30 with Y on pin 46) fit and are **PROVEN** against their `.tt2`
  (`tools/sim/equiv.py --budget 60`, 0.5–4.6 s); cascade conformance (`verify_tt2.py`) 48/56 fit
  (was 44), 36 fuse-identical (unchanged), only the four 30-term designs changed (failed → fit);
  the 106 local `.tt2` designs are byte-identical (`.scratch/tt2reg/run.sh`); `tests/cascade.rs`
  now covers 26, 28, 30. Verilog flow (`.scratch/synthreg.sh` in the pinned-Yosys image, the 15
  `atf15xx-yosys/tests/designs` on each device of their `.parts`, and the 4 examples; 22 builds):
  21 byte-identical; `mux16` on the ATF1508AS-TQFP100 changed (strategy 0 used to fail routing,
  so the search took strategy 2; now strategy 0 routes and wins; both 11 macrocells), and the new
  JED is **PROVEN** against `mux16.v` (2.4 s of 60). Fit time unchanged (system-controller 20 ms).
  Vendor finding (open): it also skips pads, but others (MC19, 20, 23, 24 on
  `cas1504_comb_30`, putting D11, D12, D15, D16 last on MC42, 45, 57, 62), and its mux assignment is
  not lowest-free greedy (pad MC2 → mux 15); details in the cascade README.

* **2026-11-27** (branch `explore/structural`, `docs/plan/structural.md`) — Structural methods
  measured against the greedy heuristics. (1) Exact block assignment by integer program (HiGHS,
  feature `exact`): no rescue, slower, never a proof in time; kept off. (2) Negotiated congestion
  in the partitioner: no rescue, 1.5–2× slower; reverted. Both confirm that the failures are
  mapping and macrocell failures, not placement ones. (3) Kept, for the scanning goals only
  (`Options::rescue`): a cell over the 30-term chain gives the rest of its sum to a buried node
  (`Design::split_sum_keeping`), and a fit whose node found no macrocell is repeated with the
  buried cells placed widest chain first (`Placer::WideFirst`, test `wide_first.rs`). Both run as
  a second search pass over the failed strategies, after every strategy's usual fit, and stop
  after three misses in a row. Run inside the first pass they had made results worse. Edge
  sweep (density): 2 new fits (13-way mux), 5 compares 4–8 MCs smaller, 0 worse, all 7 JEDs
  proven. The area goal is byte-identical (vendor 12,624, corpus, examples, benchmark).
* **2026-11-27** (main session) — (1) Toggle recovery's analysis (flattening, BDD covers) does
  not depend on `max_products`, which the netlist passes are keyed by: `opt::toggle_analysis`
  runs once per search on the base netlist and `apply_toggles` applies each pass's limit (the BDD
  cover is extracted up to 30 terms, with the raw DNF size kept, so a smaller limit converts
  exactly what the old per-limit extraction converted). Density and speed modes: all 116 fits of
  the benchmark netlists byte-identical, 597 → 423 s. (2) HANDOFF item 1: SELFPROGRAMBOARD's
  52.6 MHz against the vendor's 55.6 came from input-register packing: `SPI_IN` (D from its pin,
  packed into the pin's macrocell) has a 1 ns slower clock-enable path (19 ns, the others 18).
  Unpacked it still fits in 60 macrocells, at 55.6 MHz. Packing is now a strategy knob
  (`Strategy::pack_inputs`): the area goal tries the first fit's strategy unpacked as one more
  alternative (only when some register's D is an input pin), the scanning goals also fit the
  plain strategies unpacked. Results: SELFPROGRAMBOARD 60 MCs at 55.6 MHz from Verilog (both
  mappings; BOUNDED 19 against the Verilog, as before for this design with its combinational
  loop); every other corpus, example, vendor-design, benchmark and refit output byte-identical;
  benchmark 82 → 75.6 s.
* **2026-11-27** (main session) — The demand estimate and the planner's polarity choice ask
  for the other polarity only to see whether it is smaller (or, in planning, under 99 products):
  both use `complement_if_smaller` now (memoised, its "not smaller" answers too). The 36-bit
  compare's `lt` (34 products over 38 signals) had cost 12.9 s per estimate for a 16,109-product
  complement; the word mapping of that design 15.6 → 2.2 s, the wide compare's gate mapping
  6.7 → 0.4 s. Wherever the complement is smaller, the bounded version returns the same cover
  (checked on the design's cells: 38, 22, 31 products). All outputs byte-identical (corpus,
  examples, vendor designs, benchmark, 146 refits); benchmark 94 → 82 s.
* **2026-11-27** (main session) — Placement per attempt (the 36-bit compare's gate mapping, 529
  attempts that all fail, was 56 s): a fit whose first failing block needs 60 inputs or more now
  ends there (the sweep's 21 such fits never fitted with any other fan-in limit or doubling
  either); the partitioner costs a move or a swap from the two blocks' counts before applying it
  (a marker per signal for swaps, whose two cells can share signals), keeps each block's members
  in `placed` order for the swap partner (same draw), and the distinct counts in a stack array;
  the position search returns at once when a block has more sourced signals than muxes (moves
  within blocks never change them, and its result is kept only if all are matched); the
  buried-cell phases compute the occupied macrocells (`occupied_mcs`), each block's fan-in
  (`BlockFanin`, once per block instead of per macrocell) and the avoided blocks once per cell.
  36-bit compare gates 67 → 19.4 s. Tests 61/61; corpus, examples, all 12,624 vendor designs,
  benchmark JEDs and results and all 146 refits byte-identical; benchmark 163.7 → 93.9 s.
* **2026-11-27** (main session) — Long-tail run times (user goal: no 30 s+ runs if avoidable;
  designs that cannot fit fail fast). Each fix measured on the slow cases, then the whole set:
  * `factor_with_foldback`: one pass groups the products by "product minus one literal" (hash
    map) instead of scanning every candidate against every product; same groups, same tie order;
    randomized test against the old step (`one_pass_factoring_equals_the_reference`, 3,000 covers).
  * `opt::flatten` (toggle recovery): a cover cannot have less support than its function, so when
    the fully substituted D depends on more than `MAX_SUPPORT` signals the substitution is bound to
    fail: `support_exceeds` says so first (structural leaves as the cheap upper bound, then the
    exact support from a BDD in depth-first variable order, given up beyond 50,000 nodes; a sorted
    order made a 36-bit comparator's BDD explode in the first attempt). 68-bit accumulator: pass
    14.4 → 8.1 s.
  * `logic::merge` expansion checks only the other half of a cube (it is inside the function
    already), `irredundant` no longer copies the cover per cube, `complement_within` reuses its
    plain expansion.
  * `split_large` asks `Sop::complement_if_smaller(n)`: the same cover as `complement_within`
    whenever it answers, but it stops at 64 raw cubes per product of the cover (a 12-way mux bit's
    complement has 4,096 products; 1.4 s each to find out it is not smaller): split pass 11 →
    0.03 s.
  * UIM repairs: the 404-fit edge sweep (repair log now with the first and best failing-block
    need) showed no rescue when the first failing block needed 60 inputs or more (0 of 21), one
    rescue above 44 (54 inputs, after 1 repair) and at most 38 stale repairs before a rescue at
    43 or fewer; repairs now stop at >= 60, and above 44 after 8 stale repairs. Fits found by a
    later *strategy* after a hopeless one exist (10-way mux: 64, then a fit), so the strategy
    search itself is not cut.
  Results: tests 61/61; corpus, examples, all 12,624 vendor designs, the benchmark's JEDs and
  results and all 146 stored-netlist refits byte-identical. Benchmark 397.5 → 163.7 s; refits
  443 → 268 s (36-bit compare gates 120 → 67 s, 12-way mux words 41 → 16.5 s, 68-bit accumulator
  gates 31 → 14.5 s).
* **2026-11-27** (main session) — Repair-loop cost (user request: fix the 20-bit compare's
  slowdown; no multicore unless it wins). Measured on the 20-bit compare's gate mapping (fails
  either way; 83.6 s single-threaded): (1) strategies 0/3/4 and 1/2 handed the fitter identical
  netlists: `search` now fits each distinct netlist once (key: the netlist's full `Debug` text
  and `special_foldback`; deterministic fitter, one shared deadline); (2) the PT-demand estimate
  of every cell was recomputed in every attempt: once per round in `fit_design` now; (3)
  planning was 40 ms per attempt, all placement-independent: per-thread memos of
  `factor_with_foldback`, of the polarity choice (`polarity_memo`, by cover and polarity) and
  of a cell's whole foldback factoring (`FACTORED`, replaying the foldbacks it created): 1.9 ms;
  (4) the partitioner cloned a cell name for every one of its 160,000 moves to ask the avoid set:
  a cell × block table now, and the swap candidates reuse one buffer (same random sequence,
  same decisions). Gate mapping 83.6 → 25.6 s. Then the strategy search's speculative parallel
  batches were measured over the whole benchmark: 1 thread 405.3 s, 16 threads 397.9 s (cold
  per-thread memos; some designs faster, some slower), so the search is sequential now; the
  mappings and piece forms still run side by side (independent jobs). Host regression (no
  Docker that day: every stored Yosys netlist of the corpus, examples and benchmark refitted with
  the pushed HEAD and with the new code, `.scratch/refac/hostcheck.py`): 146 of 146 fits
  byte-identical, 628.9 → 443.2 s; tests 60/60; vendor identity 2017 / 4025 / 6155 and all
  12,624 JEDs byte-identical; cascade designs 36 of 44 identical as before.
* **2026-11-27** (main session) — Chains laid out as the vendor does (HANDOFF item 6). The vendor
  corpus of 12,624 designs has no cascade at all (`atf15xx-sim stats`), so the chain layout had
  never been compared; the 60 `fitter-cascade` designs showed it: products 1, 2, …, n−1, 0 fill
  the helpers from the deepest up, the cell keeps the rest; helpers are configured as registers
  with OE select 111 (000 under an input pad: 108 of 108); floating inputs follow that order,
  and within a product the source's column order. A first version reordered every sum wider than
  the free PTs and lost 25 ATF1502AS identities (8-term ORs of literals, which the vendor folds
  back instead of chaining); it now reorders only sums the planner will chain. Cascade designs:
  0 → 36 of 44 fuse-identical; vendor corpus 2017 / 4025 / 6155 and all 12,624 JEDs
  byte-identical. Changed outputs (chain layouts): corpus cmpreg, cmpwide, mux16, parity, spi
  (11 JEDs), the spi1504 example and 10 benchmark JEDs, all PROVEN against their Verilog;
  benchmark results (macrocells, fmax) unchanged. New test `chains_are_laid_out_as_the_vendor_does`.
* **2026-11-27** (main session) — `fit.rs` (2,800 lines) split into the module `fit/`, one file
  per pass (user request: cut the spaghetti): `mod.rs` (options, results, errors, the attempt
  driver and the state between passes, 600 lines), `place.rs`, `partition.rs`, `positions.rs`,
  `nets.rs`, `pts.rs`, `fold.rs`, `uim.rs`, `encode.rs`, `bound.rs`; cut mechanically by top-level
  item (git keeps `fit.rs` → `fit/mod.rs`). Then: the foldback products travel explicitly
  (`FoldTable`, returned by `plan_pts` and passed to `host_foldbacks`) instead of through the
  thread-local `FOLDS`, which every factoring step wrote, including the estimate during
  placement; placement is a `PlaceState` with one method per phase (the 486-line `place_cells`
  is now a 40-line driver in the vendor's order, no closures taking `&mut` maps); planning is a
  `Planner` with a method per macrocell feature (polarity, clock and enable, reset, OE, sum and
  chain) plus `double_logic` and `reserve_cascade_helpers`; the never-filled
  `Placed::placement` is gone (the result's placement is built once, from `place_of`). Largest
  function now `partition_blocks` (179 lines). Checks after each of the three steps, all
  byte-identical: tests 52/52, corpus and examples, all 12,624 vendor-design JEDs (identity 2017 /
  4025 / 6155), the 29-design benchmark (JEDs and results; 397 s).
* **2026-11-27** (main session) — Cascade chains and one capacity model (user request: make the
  splitter, placement and the planner agree). The three disagreed: the flow's splitter assumed
  a macrocell plus one helper (10 terms), placement reserved up to 15 helpers (80 terms), the
  planner used exactly one helper. New workflow `tools/fuzzers/fitter-cascade` asked the vendor
  fitter (ATF1504AS, N-term sums, 6–40, comb/reg, floating/pinned, 56 + 4 designs): chains of one
  helper per further 5 terms, MC−1, MC−2, … downwards, at most 6 macrocells (30 terms); from 31
  terms no cascade (*oracle-verified*). New `atf15xx-fit/src/capacity.rs` holds that model
  (`PTS_PER_MC`, `MAX_CHAIN_MCS` = 6, `helpers_for`, `helper_slot`) and the PT estimate
  `pt_demand` (moved from fit.rs, with `pt_demand_with` for a cover not yet substituted), used by
  placement, the planner (chains: term k beyond the own free PTs into MC−h, h = ⌈k/5⌉) and the
  netlist passes (`opt::collapse_limited` counts macrocells with `capacity::mcs_for`). A first
  attempt that kept opt's own cost (no foldback factoring) counted a 15-product cover as 3
  macrocells where the fitter needs 2 and made the 20-bit accumulator's speed fit worse (30 MCs
  at 62.5 MHz → 31 at 10.1 MHz); sharing `pt_demand` restored it. `--max-products` is checked
  against 2…30. Fixed on the way: `tools/sim/simlib.fit_bin` built the long-gone package
  `fit1504`, so `check_design.py` silently checked a stale binary; it now builds `atf15xx-fit`
  and refuses a stale binary unless `SIM_ALLOW_STALE=1`.
  Results: the 44 chained cascade designs our fitter fits (6–25 terms) are PROVEN equivalent to
  their `.tt2`, as are the vendor's; not fuse-identical (the vendor places inputs in another order,
  D0 last: an input-order heuristic we do not model); 30 terms fail our UIM routing. Regression:
  tests 52/52 (new `tests/cascade.rs`: chain layout and the function in the simulator for 6–25
  terms, refusal beyond 30), corpus and examples byte-identical, vendor identity 2017 / 4025 /
  6155 and all 12,624 vendor-design JEDs byte-identical. End-to-end benchmark: the 12-way
  registered mux on the ATF1508AS now fits (108 MCs, 43.5 MHz; was "12 product terms do not
  fit"), the 11-way one takes 100 MCs at 43.5 MHz (was 109 at 55.6; area goal; with `--optimize
  speed` 100 MCs at 55.6 MHz, was 109), both PROVEN against their Verilog; failing designs now
  name the chain limit; total 399 s (was 355): the 20-bit compare's gate mapping, which fails
  either way, takes 69 s instead of 23 s, because the wide equality cell now passes planning and
  reaches the UIM repair loop (max 32 repairs without progress, so a stall rule would not help).
* **2026-11-26** (main session) — Crate boundary moved (user request: keep synth and fit
  separate, with technology mapping on the fitter's side): `opt.rs` (netlist optimisation) and the
  `.tt2` writer (`tt2out.rs`) moved from `atf15xx-yosys` to `atf15xx-fit` (git mv, paths only); the
  strategy search, `judge`, `fit_key`, `timing_of`, `macrocells_used`, `vendor_cmd`, `spread_pins`,
  the fail-fast bounds (`check_bounds`) and `Goal`/`TimingTargets` are the new module
  `atf15xx-fit/src/search.rs` (`search()` with `SearchOptions` → `Found`), taken from
  `flow::fit_lowered` verbatim apart from names. `atf15xx-fit` now depends on `atf15xx-sim`
  (timing; it depends only on `atf15xx-arch`), the BDD crate and rayon; synth drops rand and the
  BDD crate. Synth keeps Yosys, import, init policy, constraints, outputs and `better` (between
  piece forms and mappings, via `fit_key`). Checks, all byte-identical: tests 49/49, corpus and
  examples, vendor identity 2017 / 4025 / 6155 plus a new per-design hash snapshot of our JEDs
  for all 12,624 vendor designs (`verify_tt2.py --hashes`, added for refactor regression), the
  29-design end-to-end benchmark (JEDs, results; 355.7 vs 354.6 s). Plugin builds.
* **2026-11-26** — Partitioning recommendations tested (`docs/plan/partitioning.md` §5), both
  negative: (1) a UIM-matching-aware second partition search (lexicographic: over-limit blocks,
  then unmatched sources with an optimistic per-block mux mask, then balance) never ran on the
  corpus and, on 150 hard edge-sweep fits, changed nothing (103 = 103 fits, identical macrocell
  counts, time within noise): removed. (2) Replication: at 10,403 over-40 routing failures, copies
  of other blocks' buried nodes could cover the excess in 3 %; 73 % were 10+ inputs over: not
  implemented. Kept: `ATF_FIT_REPAIR_LOG=FILE` (one line per `fit_design`: repairs, longest run
  without improvement, time). It showed that no vendor-corpus (12,624) or corpus/example (134) fit
  needs a repair, while 7 hard fits succeed only after repairs (one after a 38-repair plateau), so
  the repair loop is not cut. The remaining hard failures are cells needing too many inputs, a
  mapping question (coarse-level mapping, F9.3), not placement.
* **2026-11-26** — Clone pass (user: "ensure we're not widely using borrow checker appeasement in
  ways that slows our execution"), batch 1, by profile (SELFPROGRAMBOARD, frame-pointer build):
  `Sop::signals` / `Cell::inputs` cloned every literal's `Signal` (a heap `String`) before
  deduplicating; now they sort references (`signal_refs`, `input_refs`) and clone only the
  distinct signals, and `support()` clones nothing. `fanin_count` replaces the "how far over
  budget" loop that called `fanin_ok` with limits 0, 1, 2, ... (one union instead of one per
  step). The general XOR-split search is memoised (`general_xor_split`, pure in the cover and the
  polarity; it ran again in every strategy's `fit_design`). SELFPROGRAMBOARD fit 1.98 → 1.46 s
  (Verilog build 3 s, was 14 s this morning); 18-bit compare 43 → 34 s. Checks: vendor identity
  unchanged, corpus and examples byte-identical, SELFPROGRAMBOARD unchanged, tests 48/48, clippy
  count unchanged. Edge sweep (`edge-v3.json`, before this batch): 3,712 s for 198 builds (first
  sweep 15,537 s), failures median 0.2 s, 90 % 48 s, max 137 s; fits median 15.5 s.
* **2026-11-26** — Time to failure, continued (18-bit registered compare, ATF1504AS-TQFP100,
  one thread 74 → 50 s, same fit 60/64): (1) `Design::collapse_comb_nodes`: the foldback check of
  every candidate node computed both its covers even when no foldback product reads the node (then
  the answer is always yes): 21 s of complements skipped. (2) `plan_pts`' flipped polarity and
  `pt_demand`'s alternative cost ask `Sop::complement_within` (memoised now, `COMPLEMENT_CHOICE_CUBES`
  = 16384): a complement too large to compute is never the cheaper polarity; within the plain
  complement's 4096 cubes the answer is unchanged. Remaining: the UIM repair loop (96 moves, ~0.11
  s per attempt in placement: `fanin_ok`, `uim_ids`) in failing strategies, ~38 of the 50 s.
  `ATF15XX_FLOW_TIMING` now also times the netlist passes, the vendor-style collapse and
  absorb/legalize. Checks: vendor identity unchanged, corpus (37) and examples byte-identical,
  SELFPROGRAMBOARD unchanged, tests 48/48.
* **2026-11-26** — `fit_attempt` (1165 lines) split into its passes (user request): `place_cells`
  → `global_nets` → `plan_pts` → `host_foldbacks` → `route_uim` → `assemble`, with the state
  they hand on in `Placed`, `Nets`, `Folds`, `Routing`; `fit_attempt` is the 15-line driver.
  The pass bodies moved unchanged (each destructures its inputs into the old local names); the
  closures shared across passes became functions (`signal_source`, `placed_pin`,
  `gclk_net_of_pin`); the `FOLD_MC` thread-local is gone (`write_pt` takes the expander map).
  Checks: vendor identity unchanged (2017 / 4025 / 6155), corpus (37) and examples
  byte-identical, SELFPROGRAMBOARD unchanged, tests 48/48. Edge sweep after the time work
  (`.scratch/mploop/edge-v2.json`): 198 builds 15,537 → 4,190 s, timeouts (180 s) 48 → 0; the
  registered compare now fits up to 30 bits on the ATF1508AS (was 14).
* **2026-11-26** — Time to failure, continued (16-bit registered compare, ATF1508AS-TQFP100):
  gate mapping 126 → 5.0 s, word mapping 324 → 8.3 s, same fits (54 / 65 MCs). (1) `pt_demand`'s
  foldback-factoring estimate is memoised per thread (`factored_len`): each of the 7 fit attempts
  of each strategy re-factored the same 128-product cover (3.9 s per attempt). (2) A cell whose
  estimate exceeds what one block's cascade chain holds (`MAX_CHAIN_PTS` = 80) is rejected as soon
  as the estimate is known, with that reason (placement uses the same estimate, so it could never
  be placed; before, the attempt failed later as "no free macrocell for node ..."). (3)
  `split_large` asks `Sop::complement_within(16384 cubes)` whether the complement is cheaper: the
  16-product, 32-signal `lt` cover's complement took 281 s to compute and was not cheaper. Within
  the plain complement's 4096 cubes the answer is unchanged. (4) `ATF15XX_FLOW_DEBUG` times each
  netlist pass (`pass toggles|enables|collapse|split`). Checks: vendor identity unchanged, corpus
  (37) and examples byte-identical, SELFPROGRAMBOARD unchanged, tests 48/48.
* **2026-11-26** — Time to failure (user: "the time bounds before failure are not so horrible on
  designs that won't fit"). (1) `logic::complement`: the plain Shannon expansion runs as before up
  to 4096 raw cubes; beyond that `complement_folded` recombines the halves at every split (a cube
  in both halves, or contained in a cube of the other, loses the split variable), test
  `folded_complement_is_exact` (truth tables; an 8-pair equality's complement stays ≤ 64 cubes).
  (2) The flow fails at once when the design cannot fit whatever the strategies do: more
  registers than macrocells, or more outputs / inputs than (non-JTAG) I/O / input pins (dedicated
  GCLK/OE/GCLR pins counted). Measured: 14-input registered mux on the ATF1502AS 198 → 0.02 s;
  72-bit accumulator on the ATF1508AS-TQFP100 133 → 0.02 s (82 pins for 80); 12-bit registered
  compare (word mapping) 95 → 20 s; the 16-bit one now fits (was > 400 s; 126 s gates, 324 s
  words: open). Checks: vendor identity unchanged (2017 / 4025 / 6155), corpus (37) and examples
  byte-identical, SELFPROGRAMBOARD unchanged (flow 60 MCs 52.6 MHz, BOUNDED 21 vs the vendor JED;
  fit1504 on the vendor `.tt2` 60 MCs 55.6 MHz; `.scratch/spm_oracle.sh`), tests 48/48.
* **2026-11-26** — `logic::merge` (the merge/containment/expand loop behind `Sop::minimize` and
  `Sop::complement`) rewritten to give *exactly* the old result faster: the first mergeable pair
  of the sorted cover is found by looking up distance-1 neighbours in a sorted set, resuming
  from a frontier (only partners of the new cube can pair below it), and once the cover is
  containment-free only the new cube is checked. The old algorithm stays as `merge_general` (the
  fallback for cubes with bits outside their care set, and the test reference:
  `merge_equals_the_plain_algorithm`, 460 random covers and their complements, identical).
  Why: the mapping–placement edge sweep's 12-bit registered compare timed out (> 180 s): its
  complements reach 20,590 raw cubes (the Shannon complement does not merge halves) and the
  old merge was ~n³. Now: gate mapping 15 → 9.2 s, word mapping 139 → 95 s (single thread
  82 s: the vendor-style collapse of `lt` takes 36 s, open). Checks: vendor identity unchanged
  (2017 / 4025 / 6155), corpus and examples byte-identical, workspace tests 47/47.
* **2026-11-26** — **Bug fixed** (found by the mapping–placement edge sweep,
  `.scratch/mploop/edge.py`): a registered 6-bit compare panicked on the ATF1502AS
  (`write_pt`, "no entry found for key"). A macrocell holding a cell *and* the cascade helper of
  its neighbour gets the helper's PTs written into it, but the block's UIM `need` list only took
  the cell's own PTs, so the helper's inputs were routed only when another PT happened to need
  them. Fix: those helper PTs' inputs are added to the list (after the others, so blocks that
  already routed them keep their order). The two map lookups in `write_pt` now return internal
  errors (the flow then tries the next strategy) instead of panicking. Regression design
  `atf15xx-yosys/tests/designs/cmpreg.v`: 19 MCs on all three parts, PROVEN (52.6 MHz on the
  1502 by strategy 0; before, the first strategies panicked). Checks: vendor identity unchanged
  (2017 / 4025 / 6155, `verify_tt2.py` on feat + ptcol2 + pinroles), corpus and examples
  byte-identical, workspace tests 46/46.
* **2026-11-26** — Typed fit errors (F9.9 item 1, prerequisite of the mapping–placement loop):
  `FitError` carries a `FitErrorKind` set at each of the 28 raise sites instead of being
  classified from its text afterwards; "no free input pin" is its own kind `InputPins` (counted as
  capacity by `is_capacity()`, as before), so the flow's capacity trigger is exactly `Capacity`
  (the same three messages it matched). Check: workspace tests 46/46 (95 vendor-identity vectors
  included); 34 corpus JEDs and the 4 examples byte-identical (`.scratch/build_all.sh`).
- **2026-11-25**: New binary `atf15xx-fit` (user request): `-d` takes a part, ordering code, fitter or
  CUPL name and selects the family; typed flags for the common settings, `--set KEY=VALUE` for every
  vendor strategy (later wins), `-o` for the output stem; `fit150x` keep the vendor command line. JED
  byte-identical to `fit150x` on all 95 conformance designs (the three `nojtag` vectors differ only
  in option precedence: the vendor honours the first `-JTAG`, `--set` the last).
- **2026-11-25**: `arch.json` retired: the fuse map is generated at build time from prjbureau's
  database (`atf15xx-arch/build/fuse_map.rs`, the port of `import_prjbureau.py`, same checks; any
  inconsistency fails the build), devices from `data/devices.json`, timing from `data/timing.json`.
  Identical to the retired file in every field (docs/plan/prjbureau-import.md §3).
- **2026-11-25**: Timing table derived as a workflow
  (`tools/fuzzers/fitter-timing/derive_timing.py`): datasheets (1502AS 0995L, 1502ASV 1615J,
  1504AS 0950P, 1508AS) truncated to whole ns, overridden by the fitters' SDF for every parameter
  a delay shows (120 values), 1504 -15/-20 from the 1508 [I]; all 6,895 SDF delays explained;
  SDF-invisible parameters are the datasheet's (F8.3.4). `regions.json` rebuilt from
  ATMISP Load output + prjbureau `pterm_ranges` (ATMISP's text numbers PT rows differently, the
  fitter's labels agree with prjbureau on 160/305/536 rows), identical to the old one. Experiments
  moved to `tools/fuzzers/fitter-{pins,pterms,macrocell,foldback,timing,conformance}`; vendor
  identity unchanged (2017 / 4025 / 6155). F2's evidence is [L] (vendor labels) or [P] (the UIM
  tables, from prjbureau).
* **2026-11-25** — `arch.json` fuse map now generated from prjbureau (`tools/arch/import_prjbureau.py
  --write`, with a `provenance` section). Full
  regression unchanged: vendor identity on all three corpora (1502 1591/1615, 1504 2146/2153, 1508
  1777/1915; ptcol2 246/1003/3522; pinroles 180/876/856), user designs 8/8, workspace tests 45/45,
  corpus results identical to corpus29, plugin == CLI 34/34, equivalence suite ok.

* **2026-11-25** — Own JED layout (task "JED writers without vendor text"). `jed::write`: header
  `JEDEC fuse map for <chip>, written by open-atf150x <version>`, `Created:`, `QF QP F0 G`, then one
  `L` field per fuse-map item in address order with an `N` label (`MC7 PT2`, `block C UIM mux 13`,
  `global OE 1`, `device configuration`, `JTAG special bits`, …), `C`, ETX `0000`; CRLF; every fuse
  explicit; fields < 200 bytes (ATMISP's reader limit, spec §3.2). `write_vendor` removed (cli.rs,
  atf15xx-yosys switched); `jed::parse` also recognises our header (device only if its fuse count
  matches QF); `created_on` reads our `Created:` line. `examples/jed_roundtrip.rs` → `jed_rewrite.rs`
  (rewrites files, asserting unchanged fuses). The 95 vectors were rewritten with it; the
  conformance test (`vendor_identical_fuses`) passed on the vendor files before and on ours after
  **[O]**. `tools/fuzzers/fitter-conformance/verify_tt2.py`: `identical` = same fuses + same `G` + correct `C` in ours
  (`bad-checksum` = same fuses, wrong `C`; `same-fuses` no longer exists). Regression, all
  unchanged against the figures just before the switch **[O]**: `verify_tt2.py` `feat` 1591/1615,
  2146/2153, 1777/1915; `ptcol2` 246/251, 1003/1013, 3522/3550; `pinroles` 180/180, 876/876,
  856/1071; `check_user_designs.sh` 8 × `ours: matches`; workspace tests 36 passed, 0 failed;
  corpus (`.scratch/flow/corpus29` vs `corpus28`) `results.md` identical (559 macrocells, 34/35
  PROVEN); Yosys plugin 34/34 fuse-identical; `tools/sim/tests/run_tests.sh 60` 12/12 ok. JTAG
  guard on our files: `vblink.v` built for ATF1508AS-PLCC84 → fuse 74115 = 1, accepted;
  the same with `--option jtag=off` → 74115 = 0, refused (JED and SVF), **[O]** on our own
  output (no hardware programmed). Reproduce:
  ```
  cargo build --release --workspace; B=$PWD/target/release
  for c in feat ptcol2 pinroles; do python3 tools/fuzzers/fitter-conformance/verify_tt2.py --bin-dir $B .scratch/oracle/$c | tail -3; done
  docker/yosys/run.sh .scratch/target-yosys/release/atf15xx-tool build tools/silicon/designs/vblink.v -d ATF1508AS-PLCC84 -o /tmp/vb
  python3 tools/silicon/jtag_guard.py --jed /tmp/vb/vblink.jed --svf /tmp/vb/vblink.svf
  ```
* **2026-11-25** — Memoisation (user request): `Sop::minimize`/`complement` cached per thread
  (hit rate 50–65%, small gain); `fanin_ok` from memoised interned UIM inputs and a bitset (the
  real win: SELFPROGRAMBOARD 6.1 s → 2.6 s); strategy-prefix cache in the flow (2.3 s). Corpus
  298 s → 47 s. Fuses and vendor identity unchanged.

* **2026-11-25** — Performance (user request; profile first, F9.11): `tautology` from whole-word
  masks; the partitioner's signals interned (dense counts, no clones, `Vec` block map):
  SELFPROGRAMBOARD 26 s → 8.9 s. `FitError::kind()` (typed failure kinds); after a capacity
  failure the budget levels that only lower the fan-in limit are skipped. Fail-fast macrocell
  bound (`cells − min(eligible registers, hosts)`): shift32/1502 75 s → 10 s. All fuse-identical;
  vendor corpora unchanged.

* **2026-11-25** — Exact block-assignment oracle (`atf15xx-oracle`, HiGHS via `good_lp`;
  `fit::block_problem`; F4.6c): our partition is optimal on every tight case (counter64,
  SELFPROGRAMBOARD, motioncontroller) and unbalanced but feasible on easy ones; no missed fit.
  `nodes_to_foldbacks_with(…, one_level)` for timing (F8.7). The tools image gains cmake.

* **2026-11-25** — Library oracles (user request; `docs/plan/libraries.md`):
  `tests/oracles.rs` checks `logic.rs` against Berkeley Espresso (exact on 1000 random
  functions; `minimize` within one cube; `complement` larger on 381 of 978) and the UIM matcher
  against petgraph's maximum matching (agrees on 1200 random source sets of the real UIM
  tables). Adoption attempts: Espresso in the planner stalls (57.7 s on a 15-variable
  counter-bit cover; Berkeley's own C program too). A BDD-derived "smaller of the two" cover
  changed nothing on 70 corpus fits, so it was removed again. The tools image gains libclang
  (bindgen).

* **2026-11-24** — XOR synthesis (F4.6b). The vendor's XOR tests all ran with
  `-XOR_Synthesis on` (102 of the 6120 feat designs; no other corpus uses it), so the
  two-literal pattern follows that flag (`Options::xor_synthesis`); the general split is ours
  (`xor_split`, flow default). Vendor XOR tests 94/95 byte-identical (were 0/95). Byte identity
  feat 1564/2110/1746 → **1591/2146/1777**; ptcol2, pinroles, user designs unchanged. Silicon
  `designs/vxor.v` 16/16.

* **2026-11-24** — Packing P2+ (user question: use the fast input register but keep the
  combinational part). The shared `OMux`/dfast fuse forces pin = Q with D = pad, so `x` has no
  exit while Q is on the feedback, but the PTs, sum and cascade stay free. Now a PT-free input register
  may sit in a cascade-helper macrocell (`helpers_free` share set, packer, helper encoding
  overlay); foldback hosting on fast-input MCs already worked (`fold_movable`). Silicon 32/32
  (`designs/inreg_cascade.tt2`).

* **2026-11-24** — UIM-aware position search (F4.6a) inside the partitioned attempt; kept only
  when it makes every block routable. First version ran as a third attempt with 4000 full
  re-matchings per call: counter64/TQFP100 lost its fit because the flow's 120 s budget ran out
  before strategy 3 (28 searches, none helping). Now incremental (only blocks reading the moved
  cells are re-matched), bounded (500 stale moves, hopeless starts skipped) and with no extra
  attempt: counter64 back at 87 MCs (101 s), SELFPROGRAMBOARD Verilog fits in 9 s. Vendor byte
  identity unchanged (feat 1564/2110/1746, ptcol2 246/1003/3522, pinroles 180/876/856), user
  designs 8/8, open-flow corpus identical, tests 34/34.
* **2026-11-24** — `observable_registers` (flow default): buried registers get `OMux` = 0 so the
  boundary-scan output cell captures Q (F2.10); the vendor writes `OMux` = 1 there.

* **2026-11-24** — Read the vendor's SELFPROGRAMBOARD `.fit` (user suggestion): 41 buried + 23
  pin cells = 64, no logic doubling; all 10 combinatorial nodes collapsed; `SPI_Count_Enable`
  lowered to a two-level foldback network (`XXL_375` = NAND of `FB_410..413`) **replicated in
  all four blocks**; per-block fan-in 38/38/36/32; foldbacks 6/16/16/9. Implemented shared
  foldback signals (F4.6a) and the fixes they needed (fold products may read nodes; collapse
  respects them; no inverted foldback literals; self-hosting; partition to the attempt's fan-in
  budget). The Verilog port now has **64 cells** like the vendor and every block ≤ 40 inputs, but
  UIM matching of block A fails at 37–39 inputs: which sources a block's muxes can select depends
  on the macrocell each source sits in, and our placement chooses blocks, not positions. Next:
  UIM-aware placement within blocks. Regression: byte identity, user designs (8/8), corpus,
  workspace tests unchanged; the `.tt2` SELFPROGRAMBOARD still fits and matches.

* **2026-11-24** — Macrocell packing study (user: "stealing the flip flop … as an input register,
  output register, or buried flip flop"): D/Q group allows P1–P4 (F4.6a table). Implemented P2
  (input registers, `pack_input_registers`, flow default) and fixed both models, which treated a
  PT-less fast-input macrocell as idle. Corpus identical; feature corpus byte identity unchanged;
  8/8 user designs. SELFPROGRAMBOARD Verilog port: 64 cells for 64 MCs with
  `--no-toggles --option special_foldback=on`, now short of foldback hosts (next: host foldbacks
  on any cell with a free PT slot, as the vendor does with 47 foldbacks).

* **2026-11-24** — Real-design benchmark SELFPROGRAMBOARD (user, P80C550-SPM-CPLD): vendor fits
  64/64 MCs with 47 foldbacks. Fixes found on the way: identical special-function nodes are now
  shared (16 per-bit `MISOn_CE$` nodes → 1); a multi-product asynchronous reset goes through
  `one_product` (foldback / two-level) instead of an error; the GCLR polarity is fixed by its first
  user and the other polarity becomes a PT reset (before: silently overwritten per cell); logic
  doubling only hosts registers clocked by a global clock pin. Still does not fit (UIM block A 46 >
  40): needs the partitioning placer (F9.5 R3). Model: cascade-lender XOR input is 1 (silicon).

* **2026-11-24** — (main session, user request "make foldback terms work … demorganizing")
  Foldback factoring generalised to any common cube (De Morgan: an OR of literals is one NAND
  foldback) and applied to both polarities; two-level foldback (a fold PT reading folds) for
  multi-product special functions behind `special_foldback`. Feature/ptcol2 corpora byte identity
  unchanged (1564/2110/1746, 246/1003/3522); fold corpus never vendor-identical before or after;
  workspace tests pass. **`motioncontroller` now fits** and matches its `.tt2` (jedsim golden; the
  vendor JED passes the same check) → 8/8 user designs. Silicon: fold3 (common cube) and fold4
  (two-level OE) 64/64. Note: `verify_tt2.py` and `check_user_designs.sh` default to the Docker
  binaries in `.scratch/target-docker`; pass an absolute `--bin-dir` to test a host build.

* **2026-11-24** — Timing (F8), main session, on the user's request. Found `-strategy Verilog_sim sdf`
  and `-strategy tPD = N` in the fitters' help text; the vendor writes `.vo` + `.sdo` (SDF 1.0). The
  SDF delays match the datasheets' AC tables truncated to whole ns; their composition was checked
  on 260 vendor SDFs (all explained after adding the foldback rule, latches and T flip-flops).
  `MC_power on` and `output_fast on` don't change the SDF: the vendor annotation ignores slow slew
  (tOD3, the default!) and the reduced-power adder (tRPA). The datasheet internal parameters sum
  exactly to its pin-to-pin specs at -7/-10/-15; -20/-25 specs have margin. (Re-derived as a
  workflow on 2026-11-25: `tools/fuzzers/fitter-timing`.)
* **2026-11-24** — Fitter capacity work: logic doubling (`-strategy logic_doubling`), hosted
  T→D+CE conversion, foldback factoring of large sums, foldback hosting on used macrocells,
  pad-or-feedback routing alternatives, routing repair loop; `open_collector` lists split on commas.
  `shift-register` (128 flip-flops, 1508) and `system-controller` now fit and match their `.tt2`.
  `motioncontroller` still fails (block A needs 36–38 UIM inputs; vendor 34).
* **2026-11-24** — Vendor defect found: the fitter truncates long `open_collector` lists (its `.fit`
  echoes `OUT0, … OUT43, O,`), so the user's `shift-register.jed` has OUT44–OUT63 push-pull.
  Reproduced the user's `shift-register.jed` byte-identically (apart from the date) from their
  `.pld` with their build flags (`.scratch/user2/atf1508as-example`). Note: zsh does not split
  `$OC` unquoted — use `${=OC}`.
* **2026-11-24** — Reset/preset priority and power-up state researched (datasheet, *Using the
  ATF1500 CPLD*, prjbureau naming): still inferred; notes added to F2.8.

* **2026-11-23** — **Decode API change (for `atf15xx-sim`)**: `ClockSource::AlwaysHigh` added
  (`Pt4Func` = 1, `Pt4Mux` = 0: clock/enable tied high). jedsim models it; with it the vendor's
  1508 `system-controller` JED matches its `.tt2` (was 45 mismatches). F2.8 rule 10 updated.
  Latches with a real enable are sampled once per stimulus step (loops through transparent latches,
  as in `input`, are order-dependent otherwise).

* **2026-11-23** — User: the finished real designs are `atf1508as-example` (shift register, many
  flip-flops), `atf1504as-blink`, `atf1508as-blink` and `atf1504as-spi`. Compiled the blink designs
  and the shift register with CUPL + vendor fitter in `.scratch/user2/` (same flags as the user's
  build scripts) to add them to the real-design set.
* **2026-11-23** — `system-controller` mismatch traced: no register diverges; the vendor turned the
  combinational node `CPU_Peripheral_Select` (`-global_fold`) into a **latch with no enable**
  (`L----`, `Storage` = 0, `Gclk` = GCLK2 code, `Pt4Mux` = 0) read through `FbMux` = 0. jedsim
  updates latches only at clock time, so this "transparent" latch lagged one step. Fix in progress.
* **2026-11-23** — XOR semantics settled: `x = sum ⊕ B ⊕ ¬Invert`, `B = PT2` in XOR mode else 1;
  95/95 vendor XOR designs match their `.tt2` under it.
* **2026-11-23** — Added `atf15xx_arch::decode` (fuse array → structural netlist) for the simulator
  workstream; added F2.8 functional semantics table.
* **2026-11-23** — Suspected vendor defect found with the Yosys-flow counter: register feedback
  `q0.Q` of an output with `q0.OE = oe` routed through the pad (`A1p`); breaks when `oe` = 0
  (with `oe` held high the vendor JED matches the source).
* **2026-11-23** — prjbureau findings arrived; cross-check script written (all agree except 1502
  GOE invert bits). Documented in F2.7.
* **2026-11-23** — jedsim: golden mode (simulate the `.tt2`) added; found that the foldback line is
  inverted, and that `DMux` = 0 ∧ `OMux` = 1 removes PT2 from the sum (vendor `spi` fails
  otherwise); empty OE cover means "always enabled" in the vendor (`rpi-pico-8088` `RQGT`).
* **2026-11-23** — Fitter: comb-node collapse, output-register absorption, `.PIN` substitution,
  pad routing for always-enabled outputs, special-function legalisation (foldback or helper node),
  cascade reservation, fan-in budgets, sum splitting; the vendor honours the *first* of repeated
  `-strategy` options.
* **2026-11-23** — **Bug fixed** in `tools/fuzzers/common/fitter_oracle.py::read_jed`: its regex consumed
  the `*` that terminates one `L` field as the start of the next, so every other field was skipped
  (mcfg fields pairwise, PT rows). All earlier analyses were re-run after the fix.
* **2026-11-23** — Template PT labels found inconsistent with vendor labels (e.g. 1504 template
  "MC3 PT1" = vendor "MC14 PT5"); region table rebuilt from vendor labels.
* **2026-11-23** — Experiments: PT columns, MC positions/directions, features, foldback/cascade,
  pin maps/roles/dedicated/GCLK3. Oracle flakiness under
  parallel wine load observed (3 spurious failures in ~5000 runs).
* **2026-11-23** — Start: surveyed the user's examples, fitter invocations, datasheets; reproduced
  the user's `input.jed` exactly with the vendor fitter under wine; cloned prjbureau
  (`.scratch/upstream/prjbureau`, 8b8a971) before the prjbureau pause; built `open-atf150x-tools`.

## Open issues

* **Foldback adders: where they are offered, and their hosts** (2026-12-02; spec F9.15).
  (1) They are offered only where the sum goes straight into registers or pins
  (`wordmap::has_direct_adder`); through a load or up/down multiplexer the sum bit is inlined
  and the form is a third larger. Measured 2026-12-03 with the mapper (log 10): offering the
  forms for every adder changes no RTL run under area or density, so a multiplexer-aware form
  would have to beat what the mapper makes of the plain forms; not pursued. (2) Rule 8 of F4.5 counts hosts by a bound (five own product terms = no host);
  the planner could instead leave PT1 free where a block is short of hosts. (3) Beyond 16
  bits `FOLD12` chains its group carries again (a 24-bit accumulator 32.3 MHz); group
  generate and propagate nodes would keep three levels at any width.
* **Retiming in front of input registers and input setup** (2026-12-02): the setup time is
  now reported (the summary line; the trade-off list where its points differ), still not
  ranked unless a `tsu` target is given. Open: whether a default bound belongs in the rank.

* **Density and speed: the proposals of `docs/plan/density-speed.md`** (2026-12-01), in its
  order: A the search policy (capacity strategies without a capacity failure, one search for the
  three goals, foldback hosting on logic for speed, exchange rates: the user's decision); B
  arithmetic by carry lookahead with foldback propagate terms (needs XOR with foldback inputs,
  foldback hosting on cascade helpers, foldbacks in the block assignment); C compares likewise;
  D collapse along the critical path only; E cascade helpers on idle register macrocells.

* ~~**Architecture leftovers** (spec F10.7)~~: the vendor-style collapse and the strategy
  queue went with the scan (2026-12-03, log 10); the `.tt2` path keeps its own preparation.

* ~~`motioncontroller` does not fit~~: fits since 2026-11-24 (De Morgan foldback factoring).
* **Vendor fitter defects** (our fitter avoids all four; how each is known, 2026-12-01):
  1. *Register feedback of an output with an OE routed via the pin*, so the logic breaks while
     the OE is off (prototype `counter` on 3 families, `mix`, the user's `spi_controller_mode0`,
     sample `led32ser` on the 1502, whose JED fails equivalence against its `.tt2` while the OE
     is off; ours refuses it). Evidence: our model of the vendor JEDs (PROVEN with the OE held
     on, FAIL with it off), and **silicon** since 2026-12-03: the vendor's fit of
     `tests/rtl/voecnt.v` counts from the pin the bench drives while the outputs are off, 32 of
     32 rounds; ours from its registers (log 06, `bench/exp_voecnt.py`).
  2. *The `-open_collector` list truncated after 43 entries*: *labelled* (the vendor's `.fit`
     echoes `OUT0, … OUT43, O,`) and the JED sets open-drain on 44 macrocells only. The user's
     `shift-register` board therefore has OUT44–OUT63 push-pull: *inferred* from the fuse, not
     measured; which program truncates (the fitter or CUPL passing the list) is not established.
  3. *`Invert` polarity of `blink.v`'s four LED registers*: no initial state makes the vendor JED
     equal to `blink.v` (SAT, log 04); the bench shows `leds0` = 0 right after programming where
     ours shows 1 (not decisive alone: `blink.v` has no initial value). The cause once given, the
     pass-2 CASCADE refit, is not supported: on 2026-12-01 a pass-1 vendor fit of the same design
     FAILs too; both merge the inverted LED outputs into the counter registers. Decisive: sample
     all four LEDs over ~20 s by boundary scan (log 06).
  4. *Unknown `.tt2` suffixes become signals*: `Y.P` (CUPL's synchronous preset) a new output pin
     `Y_P`, the preset never applied; `Y.dfb` a floating input pin `Y_dfb` (*labelled*: the
     vendor's pin report; F3.4; samples `control`, `ex375`, `cnt10`).
* **Vendor UIM mux choice** with competing sources (main source of 1508 byte differences), and
  the vendor's pad-skipping rule for long cascades: it skips other pads than we do, and its
  20/25-term chains differ from ours only in UIM selections (`tools/fuzzers/fitter-cascade`). A
  workflow that moves one input's pad at a time would show the rule.
* ~~**XOR synthesis** not implemented~~: done 2026-11-24 (F4.6b).
* **1502 GOE invert bits**: vendor vs prjbureau disagree; silicon test needed.
* ~~**Reset vs preset priority, power-up state**~~: reset wins and registers are 0 after
  programming, on silicon (log 06, F2.9); a cold power-up is still untested (log 06).
* ~~**Timing analyser**~~: done (F8.5, `--fmax`, timing targets F8.7). Left: the tPEXP branch of
  the vendor SDF writer never observed (no OR wider than 5 inputs in the corpus); 1502 row names
  for tZX1–3 inferred (no ATF1502AS datasheet at hand).
* ~~**The cut mapper (E5, F4.2a), left**~~: replaced by the mapper (2026-12-03, spec F11,
  log 10).
* ~~**Lender cells as a preference** under `--optimize density`~~: done 2026-12-02 as lender
  compaction (`Options::lend`, spec F4.3: under `Options::density` the fit is made again with
  one-product cells in the helpers' macrocells and the smaller one kept).
* **Config bits 26–31, special bits 0/2/3, mcfg fillers**: never observed non-default.

## Artifacts

* Specs: `docs/architecture/fitter/README.md`, `01`–`08`.
* Crates: `atf15xx-arch` (`src/lib.rs`, `src/decode.rs`, `data/arch.json`, `data/timing.json`),
  `atf15xx-fit` (`src/{tt2,netlist,logic,fit,jed,report,cli}.rs`, `tests/conformance.rs`,
  `tests/vectors/<family>/` — 95 synthetic designs generated by our scripts with the vendor's JEDs),
  `fit1502|fit1504|fit1508`.
* Tools: `tools/fuzzers/` (one workflow per derived fact; `common/` has `fitter_oracle.py`,
  `tt2gen.py`, `verify_tt2.py`), `tools/arch/xcheck_prjbureau.py`.
* Docker: `docker/Dockerfile` (image `open-atf150x-tools`: Ubuntu 24.04, Yosys, python3-bitarray,
  Rust stable with clippy/rustfmt), `docker/run.sh`.
* Scratch (git-ignored, disposable): `.scratch/oracle/` (vendor runs), `.scratch/exp/`
  (experiment outputs), `.scratch/sim/`, `.scratch/user2/`, `.scratch/upstream/prjbureau` (clone,
  untouched since the pause).
