# 05 — Open Verilog → Yosys → fitter → `.jed` → SVF flow

## Status

**2026-12-05 (the front end checked from outside)** — The Verilog source is now also
simulated as it is, in a second front end, against every fit (sim/03 §E1b). That, and eleven
small designs for the places where Verilog and the device part ways, found four errors that
every proof had passed or that no check had been asked about: a pin assigned from a tri-state
pin was released with it; an inout driven by an inverter was built as its own pin fed back;
an inout assigned an input was left an input; the model's flip-flop with set and reset
simulated wrongly. All fixed; 189 RTL runs, every fit PROVEN and its source simulated
under each goal. Journal 2026-12-05.

**2026-12-03 (queue pruned)** — Three parts of the strategy queue that a trace of full scans
showed to matter to no run are out of the scan (six plain strategies, the unpacked variants,
the density rescue once something fits): the same results in all 489 runs, 5 to 15 % less
build time. Next: the mapper that replaces the scan (log 10). Journal 2026-12-03.

**2026-12-02 (deterministic)** — A build is a function of its input: no clock in the search
(a time limit only with `--fit-time`), `SOURCE_DATE_EPOCH` for the date line. Pinned test
designs are constraint files of the same Verilog, not copies. Journal 2026-12-02.

**2026-12-02 (open issues)** — The fit time became a limit (120 s) that a full scan stays under
(and, the entry above, then no limit at all); all 163 RTL tests pass under every goal;
the setup time is reported; a third adder form over foldbacks is faster than the lookahead
with propagate nodes at 16 bits (`acc16` 46 macrocells at 43.5 MHz for 48 at 38.5). Journal
2026-12-02.

**2026-12-02 (adders over foldbacks)** — A third word-level form for adders (spec F9.15,
forms `FOLD4` and `FOLD8`): the propagate terms as foldbacks, a sum bit one macrocell with
`fold·fold` on the XOR term and the carry in the sum. 162 RTL runs against the same fitter
without it: density 9 better, 6 traded, none worse; area 3, 6, 0; speed 3, 0, 0. The first
design (T flip-flops with the addend on the XOR term) was proven and wrong on the chip: a
model error that had been in the fitter since 2026-11-24 (logs 02, 06); the accumulator
figures of the entry below are affected. Journal 2026-12-02.

**2026-12-02 (arithmetic)** — Adders by carry lookahead as a second word-level form (spec
F9.14): three levels at any width up to 16 bits instead of one per bit, no fitter change.
161 RTL runs: fmax (geometric mean) 67.0 → 71.0 MHz under area, 68.3 → 71.9 under speed;
`add16` 29.4 → 55.6 MHz with fewer macrocells; all fits PROVEN as before. Journal 2026-12-02.

**2026-12-02** — Fitter work of `docs/plan/density-speed.md`, steps A and E plus a timing
correction, on the 143 RTL runs (22 of them mixed designs), all fits re-timed with the
corrected analysis: area 4087 → 4035 macrocells at 44.0 → 54.5 MHz (geometric mean), density
4003 → 3929 at 44.5 → 51.4, speed 4364 → 4098 at 50.4 → 56.5; no run worse than the vendor.
fmax figures in this log before this date are too high where output registers feed logic
(log 04). Journal 2026-12-02.

**2026-12-01** (branch `order-indep`, not merged): a fit no longer depends on the order Yosys
lists its cells in (spec F9.13): 140 of 140 builds give the same JED in every incoming order.
Against `main`: 31 better, 2 one macrocell more but faster, 107 the same, none worse; wall
time one build at a time ×0.96 (area), ×1.08 (density), CPU ×2.1–2.4. Journal 2026-12-01
(three entries).

**2026-11-30**: every build also writes the fitted implementation (`<top>.fitted.v`; plugin
`-write-back`); the accumulators of the benchmark build in seconds (`acc32` 172 s → 8 s, results
unchanged). Journal.

**2026-11-24 (final)**: the flow is done and validated (Results, corpus6). Every design that fits
is PROVEN against its Verilog, including the user's `blink.v` and `spi_controller_mode0.v`.
Every equivalence run is time-bounded.
* `atf15xx-yosys` works with the pinned **Yosys v0.71**. The default logic mapping is now Yosys'
  own gates (`synth -noabc`); the importer builds the covers. `abc -sop` was removed upstream in
  0.69, and the mapping is still available as `--map abc-sop` for older Yosys.
* **The user's Xilinx designs pass end to end** (fit, `equiv.py`, SVF):
  * `spi_controller_mode0.v` on ATF1504AS-PLCC44: 48/64 MCs, **PROVEN**, sim PASS;
  * `blink.v` on ATF1508AS-PLCC84: 32 MCs, **PROVEN** (corpus6; the earlier BOUNDED 40 / 3000 s
    PDR attempt was stopped at the user's request). Re-verified by the main session on 2026-11-24:
    fresh build, `equiv.py` PROVEN by signal correspondence + induction in 1.5 s, sim PASS.
* **OE-PT5-in-sum resolved**: output never enabled, [I]. Rule 13, §F2.3.2. Our fitter no longer
  emits the combination, and decode has an additive `oe_effective()`.
* Fitter placement improvements: UIM repair moves feeder cells, block avoidance is soft, and
  strategies are retried (enables, ties, spreading, shuffled orders) in the flow.
* Byte-identical regression is unchanged on all oracle corpora: feat/gclk3/glob 1633/2421/2045,
  and the other corpora 649/2749/5084, the same as the pre-change build.

Next: Open issues 1 (a real placer), then 3 (logic optimisation).

## Scope and ownership

A flow from Verilog to `.jed` and `.svf` that uses only open-source tools (Yosys, our fitter
crates, `atf15xx-tool`). The vendor fitter and ATMISP are used only as oracles.

Owns:
* the Yosys-JSON front end, the constraints/attributes format and the flow driver
  (`atf15xx-yosys`);
* `docker/yosys/` and `tools/flow/`;
* `docs/architecture/fitter/07-yosys-flow.md` and this log.

May extend: `atf15xx-fit`, `fit150x` and `atf15xx-arch`. Changes to
`atf15xx-arch` decode must be additive only, and are announced here.

Does not touch: `atf15xx-sim`, `tools/sim/`, `docs/architecture/sim/` and `docker/sim/`
(simulator workstream).

## Results

### Final corpus (corpus6, 2026-11-24)

The build ran with the pinned **Yosys v0.71** (default `--map none`). The check used `equiv.py`
against the *source* Verilog, run by `tools/flow/corpus.py` with a hard wall-clock limit
(`--eq-timeout 60`: formal ≤ 60 s, the check killed after 180 s). equiv.py's formal engine is
now signal correspondence + induction (ABC `dprove`, simulator workstream) within a budget,
which proves the wide counters in about 1 s. Simulation is iverilog, 4000 random steps. The
whole check stage took 9 s.

```
X="--extra .scratch/flow/xil/blink.v=ATF1508AS-PLCC84,ATF1504AS-PLCC44 --extra .scratch/flow/xil/spi_controller_mode0.v=ATF1504AS-PLCC44,ATF1508AS-PLCC84 --extra .scratch/flow/xil/blink8.v=ATF1508AS-PLCC84"
docker/yosys/run.sh python3 tools/flow/corpus.py --stage build -j 6 --out .scratch/flow/corpus6 $X
tools/sim/run.sh   python3 tools/flow/corpus.py --stage check -j 6 --eq-timeout 60 --out .scratch/flow/corpus6 $X
```

Table: `.scratch/flow/corpus6/results.md`. MCs = macrocells used.

| design | what it tests | 1502 PLCC44 | 1504 PLCC44 | 1508 PLCC84 |
|---|---|---|---|---|
| counter4 | CE, async reset, tri-state outputs | 5, PROVEN | 5, PROVEN | 5, PROVEN |
| counter16 | up/down, sync load, CE, async reset | 20, PROVEN | 20, PROVEN | 20, PROVEN |
| decoder | 4→16, active-low | 16, PROVEN | 16, PROVEN | 16, PROVEN |
| fsm | Moore FSM, sync reset | 4, PROVEN | 4, PROVEN | 4, PROVEN |
| latchsr | DFF with S/R/S+R, negedge, latches, latch with reset | 7, PROVEN, sim FAIL¹ | same | same |
| mix | latch, preset, bidirectional bus | 5, PROVEN | 5, PROVEN | 5, PROVEN |
| mux16 | 16:1 mux + 8-bit compare, 36 inputs | — | TQFP100: 18, PROVEN | TQFP100: 18, PROVEN |
| parity | 16-bit XOR + registered parity | 10, PROVEN | 10, PROVEN | 10, PROVEN |
| shift32 | 32-bit shift register, shared output bit | no fit (33 > 32 MCs; vendor fails too) | 33, PROVEN | 33, PROVEN |
| spi | port of the user's CUPL `spi.pld` (original pinout) | — | 36, PROVEN | — |
| tribus | 8-bit bidirectional bus + registers | 32, PROVEN | 32, PROVEN | 32, PROVEN |
| twoclk | two clocks, both edges of one GCLK | 9, PROVEN | 9, PROVEN | 9, PROVEN |
| **user `spi_controller_mode0.v`** | Xilinx project | — | **48, PROVEN** | 53, PROVEN |
| **user `blink.v`** | Xilinx project, 28-bit counter | — | 32, PROVEN | **32, PROVEN** |
| blink8 | same RTL, 8-bit counter | — | — | 12, PROVEN |
| counter64 | behavioural 64-bit counter: en, sync clear, async reset (corpus7) | — | — | 87, PROVEN (also TQFP100) |

All simulation runs PASS except latchsr¹. Every fitted design has an SVF from atmisp
(`<top>.svf`, 34/34 checked in corpus4).

¹ The gold model has a race (Open issues 8). The source Verilog gives the same result as our JED
(`.scratch/flow/latchrace/tb.v`).

Earlier: corpus4 used the same flow before the cover-cost cap (`.scratch/flow/corpus4/`), with
PDR as the formal engine. blink was BOUNDED 40 there, and mux16 did not fit within minutes. The
3000 s PDR run on blink was stopped on the user's direction (bounded verification).

### Vendor oracle on the same netlists (corpus5: our `.tt2`, `tools/fuzzers/fitter-conformance/vendor_oracle.sh`)

Macrocells used (vendor: "Total Logic cells used"):

| design | ours | vendor |
|---|---|---|
| counter16 1502 / 1504 / 1508 | 20 / 20 / 20 | **no fit** / 23 / 23 |
| parity | 10 | 13 |
| mix | 5 | 6 |
| spi | 36 | 36 |
| spi_controller_mode0 1504 | 48 | 52 |
| blink 1508 | 32 | 28⁴ |
| shift32 1502 | no fit | no fit |
| all others | equal | equal |

⁴ The vendor puts the 4 inverted LED outputs into the counter registers' macrocells (`Invert`
on a registered pin). That is the configuration the simulator found to be functionally wrong in
the vendor's fit of `blink.v` (worklog 04). We keep separate output cells.

Equivalence of the vendor JEDs (made from the same `.tt2`) against the Verilog
(`.scratch/flow/vendor_equiv.log`):
* PROVEN: counter16, decoder, fsm, parity, shift32, tribus, twoclk, spi_controller_mode0.
* **FAIL**:
  * counter4, mix, spi: the known pin-feedback defect on OE'd outputs;
  * blink: the `Invert` polarity defect of worklog 04;
  * latchsr: simulation only, the gold race.

Our JEDs pass in every one of these cases.

### User `spi` (CUPL), `.scratch/flow/spi/`

| check | result |
|---|---|
| our JED (from `spi.v`) vs `spi.v` | PROVEN, sim PASS |
| **vendor JED** of the original `spi.pld` (WinCUPL) vs `spi.v` | **PROVEN**, sim PASS: the port is faithful |

### Fitter regression

Byte-identical counts against the vendor are unchanged by all fitter changes (GCLK polarity,
PT power-down, UIM repair, soft avoidance, OE code):
* feat/gclk3/glob: 1502 1633, 1504 2421, 1508 2045;
* all other oracle corpora: 649, 2749, 5084.

These are identical to the pre-change build (`verify_tt2.py --bin-dir`). `cargo test --workspace`
is green.

## Evidence levels

* Corpus equivalence: **formal proof** (PDR, unbounded) of the fitted JED against the source
  Verilog, through the simulator's JED model (`atf15xx-sim`, cross-checked with jedsim and
  vendor JEDs, worklog 04). It is not silicon evidence.
* Power-up 0 is **inferred** (worklog 04); the flow makes it explicit (`--init`).

## Decisions

- **Yosys v0.71**, tag commit `b4c586fd37d0ec61bb38fc1a85fd6a2fde48fcd1`, built from source in
  `docker/yosys/Dockerfile` (CMake release preset, no Python; it asserts the commit). Yosys ≥ 0.6x
  builds with CMake only. **`abc -sop` was removed in Yosys 0.69** ("Removed sum of products
  related parameters from abc pass", CHANGELOG), so the importer must not depend on `$sop` (see
  Journal).
- **Direct JSON → `netlist::Design`**, no `.tt2` in the open path (`--emit-tt2` is for debugging
  and the oracle). Mapping rules: §F7.4.2.
- **The importer accepts only the cells the script leaves** (`$sop` or fine-grained gates,
  `$_NOT_`/`$_BUF_`, the legal FF/latch types, `$_TBUF_`). Anything else is an error naming the
  cell.
- **Comb outputs read their own macrocell feedback**, never the pad: this avoids the vendor's
  pin-feedback defect.
- **Initial values**: dfflegalize passes init values through (`01`). `--init error` (default)
  refuses init = 1, `ignore` warns, and `invert` lets dfflegalize store such registers inverted
  (init 0 only). Power-up 0 stays an assumption (worklog 04).
- **Optimisation order**:
  1. toggle recovery (flattened view, CE folded);
  2. CE recovery;
  3. dead-node removal;
  4. limited collapse;
  5. latch reset recovery;
  6. cover splitting;
  7. `absorb_output_registers` and `legalize_special_functions`;
  8. `fit_design`, over a list of strategies (spec §F7.4.3).
- **Limited collapse**: a node is inlined only if:
  * every reader stays within `--max-products` (10 = one macrocell + one cascade neighbour,
    minus special PTs);
  * the macrocell balance does not get worse;
  * a node with several readers does not increase the total product count.

  "Ties" (the node becomes a cascade neighbour) are allowed in the first strategy, not in a later
  one: allowing them is better for parity (6 vs 11 MCs), forbidding them better for
  spi_controller.
- **Gate mapping by default** (`synth -noabc`, the importer builds covers). It works on every
  Yosys version. `abc -sop` duplicated shared logic: spi_controller 91 cells vs 51.
- **Toggle recovery may leave Q in T** (`T = load·(d⊕Q) + …`): needed for sync loads.
- **Latch reset recovery**: Yosys maps `if (r) q = 0; else if (le) q = d;` to `LE = le + r`,
  `D = !r·d`. This races when `r` falls. It is turned into AR = r, `LE = le`, `D = d`.
- **Cover splitting** (`split_large`) into buried OR nodes, because our fitter can cascade from
  one neighbour only.
- **Fitter fix 1: mixed GCLK polarity.** The GCLK invert bit is per network. When one clock pin
  is used on both edges, the majority polarity (cells with CE weighted first) gets the network
  and the rest use a PT clock. Before the fix the invert bits were OR'ed, so negedge `twoclk` /
  `latchsr` registers clocked on the wrong edge. Found by formal (corpus run 1).
- **Fitter fix 2: PT power-down on constant outputs.** `PtPowerOff` was set for any constant
  data cover, which also killed a PT5 output enable (`assign irq_n = irq ? 0 : 1'bz` was never
  driven). It is now set only when the MC uses no PT. Found by formal on `spi` pin 16.

## Journal

* **2026-12-05** (branch `fitter-next`; the user: "continue with what you think should come
  next", after asking what the Verilog front end needs) — **The front end checked from
  outside** (spec F7.4.2 rules 5a and 5b, F7.4.2a "a plain assignment"; sim/03 §E1b, sim/02).
  The fitter is checked against Yosys's reading of the source; nothing checked that reading.
  * **The source simulated** (`tools/sim/srcsim.py`, log 04): the Verilog files in Icarus
    Verilog against the fuse map's model. First full run, dev image, area goal: 170 of 176
    pass, and of the six, four runs were its own error (the flip-flop list came back empty,
    a wrong scope name: every register stayed X, and 168 runs "passed" on undefined
    samples; the count of defined samples is printed for that reason), one design was
    Verilog's own (`latchsr`, below) and one was real.
  * **`assign y = io;` released `y` with `io`** (`ionest`, in the tests since 2026-12-04 and
    PROVEN each time). Yosys makes one net of the two sides of a plain assignment, so `y`
    got `io`'s tri-state buffer. The source drives `y` always, with the level of the pin.
    The reference model read it as Yosys does, so the proof compared two copies of the
    error. Fix: the flow's first Yosys step keeps assignments onto output ports as cells
    (`insbuf -buf atf15xx_buf A Y o:*`, before and after `proc`); `tristate.rs` gives them
    their meaning (a driver that hands a tri-state value on; from a pin, always on); a pin
    that copies a tri-state pin gets an always-enabled buffer that reads it; the importer
    refuses two pins on one tri-state net, where the direction is gone (`fit-json`, the
    plugin). *Dead end on the way:* `insbuf` after `proc` only. `proc` had already moved the
    readers of `io` to the other side of the assignment, and five designs that read a pin
    while it is released failed their proofs against the new reference model. A design
    whose tri-states are regular still builds in one Yosys run: "regular" now sees through
    the one assignment that hands a buffer to its port. On the chip: `exp_vcopy.py`, 48 of
    48 (log 06).
  * **Eleven boundary designs** (`BOUNDARY` in `tests/rtl/Makefile`), written to find what
    the importer does where it has to choose. Seven built and were proven at once (clocks
    and resets made by logic, generate and functions, a memory, multiply and divide, signed
    arithmetic, open drain, latches with logic on their controls). The others:
    * `inout io; assign io = ~a;` was built as `io = io.PIN`, the pin fed back to itself,
      and `a` reported as "unused": the importer resolved an inout's own function to its
      own pin when its driver was an inverter or a buffer (a `$sop` driver worked, which is
      what `ioplain` has). Silent; `equiv.py` did not see it either at first, because the
      reference model then stopped on the unplaced `a`.
    * `inout io; assign io = a;` left `io` an input: one net with `a`, no cell driving it.
    * An output nothing drives is a constant `x` when it reaches the importer and was driven
      low without a word of ours (Yosys warns). Still driven low, now with a warning; the
      checks take that choice and say so.
    * A net with two drivers kept the last (never seen from Yosys): an error now.
    * An initial value of 1 was refused with a clear message already (`--init`).
  * **Yosys's warnings** were shown already (I had assumed they were not; `-q` leaves them),
    once per Yosys run: now once per build, and not the one about the flow's own rule file.
  * **The fuse-coverage audit stopped three of the new designs**, proven and source-simulated
    (a latch with a product-term preset, a flip-flop with product-term reset and preset, an
    output that is constant 0 behind a product-term enable). The vendor's fitter on the same
    netlists uses the same settings: three lines of vendor evidence in `covered.tsv`
    (`vendor_oracle.sh`, then `coverage.py --write-covered`).
  * Result (dev image, snapshot `m22`, Yosys 0.71, Icarus Verilog 12.0): **189 runs** (176
    and the 13 new: `iocopy`, `vcopy`, the eleven boundary designs), 187 fit (the two known
    non-fits), every fit PROVEN and `source: PASS` under each of the three goals. Against
    the baselines of 2026-12-04: no run better or worse under any goal (176 runs, the same
    macrocells and fmax); on the host every fuse map that existed is unchanged except
    `ionest`'s. Against the vendor's fitter on the new designs' netlists: none worse under
    any goal, two smaller (`genfn` 5 for 6, `signed4` 17 for 20 under area), and `mul3`
    fits where the vendor's does not (its exit status 248). Baselines extended by the 13
    rows.
  ```
  docker run --rm -u $(id -u):$(id -g) -v $PWD:/work -w /work open-atf150x-dev \
      cargo test --release -p atf15xx-tool --test rtl -- --ignored
  python3 tools/sim/equiv.py out/ionest.jed --device P1504C44 --verilog tests/rtl/ionest.v --top ionest --fit out/ionest.fit
  python3 tools/silicon/bench/exp_vcopy.py
  ```

* **2026-12-04** (branch `fitter-next`; the user: "also implement inout support",
  unsupervised) — **Tri-states in any shape** (spec F7.4.2a, sim/03 §E1a). One tri-state
  buffer straight on a port worked (`tribus`, `spi`). Ten small designs with the other
  shapes, built and checked: an always-driven inout, a Z from an `always` block, inouts
  through a submodule and a pin read while its registered enable is off built and were
  PROVEN; the rest showed three defects.
  1. **Two drivers on one pin: one was dropped.** The importer kept one `$_TBUF_` per port
     bit in a map, so the second replaced the first; the build said "input a is unused" and
     fitted. The check ended in an error, not a FAIL (the reference model lost the input's
     pin).
  2. **A Z behind another branch** (`s0 ? a : s1 ? b : 'z`): "unsupported cell `$_TBUF_`".
  3. **A Z in a `case`**: built, with the pin driven always. Yosys's `tribuf` reads two-way
     multiplexers only; the `$pmux` kept its constant `'z` until a later pass folded it. The
     reference model lost it the same way, so the check would have passed.
  `atf15xx-yosys/src/tristate.rs`: every net's (data, enable), several drivers OR-ed, a
  multiplexer selecting both, one `$_TBUF_` left on each tri-state port bit; the importer
  refuses a second driver instead of dropping it; a tri-state port read by the design reads
  the pin. For the `case`, a techmap rule (`data/pmux_z.v`).
  **Where the pass runs, found the hard way.** First on the final netlists, before the
  importer: the nine designs were PROVEN on the host under the area goal, and in the dev
  image `iocase` FAILED under density and speed, its pins driven where the source has Z.
  Those goals also fit ABC's LUT mappings, in which the multiplexer that selects the
  tri-state value is inside a LUT and the enable is gone; plain `opt` can do the same
  (`s ? 1 : t` → OR). So the pass moved to right after elaboration, as a Yosys run of its
  own up to `tribuf` whose JSON the pass rewrites and the synthesis script reads back, and
  only for designs with a `'z` literal whose tri-states are not regular already; the other
  designs are built in one run as before (two dead ends on the way: the rule's line in the
  script moved Yosys's automatic name numbers and with them `spi`'s fuse map; a JSON
  written with `-compat-int` came back with a 32-bit reset value and crashed Yosys). The
  netlists that reach the fitter are checked, and `fit-json` and the plugin refuse an
  irregular tri-state. The
  reference model (`tools/sim/vsplit.py`) derives its pairs with its own code and reports a
  possible driver conflict as `no_conflict`, which the formal miter assumes (a PROVEN then
  holds for runs without a conflict, and `equiv.py` says so). Nine designs in the RTL tests
  (`tests/rtl/io*.v`), all PROVEN; the released flow's fit of the two-driver bus FAILs the
  new check in one step. All 165 earlier runs keep their fuse map (host, area goal).
  ```
  target/release/atf15xx-tool build tests/rtl/iobus2.v -d ATF1504AS-PLCC44 -o out/
  python3 tools/sim/equiv.py out/iobus2.jed --device P1504C44 --verilog tests/rtl/iobus2.v --top iobus2 --fit out/iobus2.fit --budget 60
  ```

* **2026-12-03** (branch `fitter-next`; the user: "perform step 1", of the plan to replace
  the strategy scan by a mapper) — **The parts of the queue that never matter, removed.**
  A trace of full scans of every RTL design under the density goal (163 builds; the default
  search no longer has a time limit, so every build is a full scan):
  ```
  ATF15XX_SEARCH_TRACE=1 make -s -C tests/rtl -j5 build GOAL=density OUT=$PWD/.scratch/trace-all 2> .scratch/trace-all.txt
  python3 tools/flow/search_trace.py .scratch/trace-all --cover
  ```
  * 759 strategy runs per build for 26.7 distinct results (macrocells, delay); 60 % of the
    fitting time in fits that fail (14,323 of them: `TooManyCells` 6,130 in 77 s,
    `ChainTooLong` 3,000 in 801 s, `NoMacrocellForNode` 2,582 in 1,153 s, `NoFoldbackHost`
    1,495 in 409 s).
  * One strategy gives 87 to 89 of the 163 builds their best fit under each goal (the cut
    mapper with shared helpers; under area and speed its retimed and flattened variant); 17
    to 19 strategies give every run its best, of 126 to 140 run.
  * By part of the queue (share of the work; runs that end worse without it under density,
    area, speed): cuts 24 % (1, 3, 3), vendor collapse 17 % (0, 2, 2), shuffled 8 % (1, 0,
    0), rescue 8 % (0, 0, 0), retime 6 % (1, 1, 1), plain 5 % (0, 0, 0), flat 3.5 % (7, 5,
    7), wider sums 2.4 % (0, 1, 0), foldback signals 2.2 % (13, 10, 6), unpacked 1.6 % (0,
    0, 0), groups 0.6 % (3, 3, 3).
  * **Removed** (`search.rs`): the plain strategies but the first (the six others now run
    only while nothing fits, with the shuffled orders), the plain strategies with unpacked
    input registers, and the rescue under the density goal when something fits.
  * **Result** (dev image, 163 runs × 3 goals, against the run of 2026-12-02): better 0,
    traded 0, worse 0 under every goal; 4 runs have another fuse map with the same
    macrocells and fmax (cnt16, mux8, shift32 on the ATF1504AS, nco12). Sum of build times
    913 → 868 s (area), 1371 → 1169 s (density), 1253 → 1190 s (speed).
  * The trace's other finding is the reason for what comes next: the scan samples a
    trade-off curve with hundreds of fits because the mapping has no model of delay and
    only a partial one of the cell. Log 10.

* **2026-12-02** (branch `fitter-next`; the user: "runs should be deterministic. rerunning the
  fitter should never produce a different result unless changes have been made to the fitter
  program"; and: no duplicated Verilog for pinned designs) — **A build is a function of its
  input; one source per test design** (spec F10.2; CLAUDE.md).
  * *The clock is out of the search.* The entry below had turned the 25 s budget into a
    120 s limit that the tests stay under. That still left the clock in every decision of
    whether to start another strategy, and inside a fit's retries: on a slower or busier
    machine the result could differ. Now there is no limit unless `--fit-time N` is given
    (`SearchOptions::fit_time: Option<u64>`, `None` everywhere by default): the strategy
    queue is finite and is fitted to its end, and a fit's retries have no deadline. With a
    limit given, a build that reaches it says the result may differ.
  * *What else could differ.* Read through for it: the cell orders' and candidates' searches
    run side by side and share only the netlist passes and the fits by netlist and options,
    both functions of their keys; the random choices (placement restarts, shuffles) are
    seeded; the one standard hash map that is iterated (`cuts.rs`) is sorted first. The date
    line of the files: `--timestamp`, or now `SOURCE_DATE_EPOCH`
    (`atf15xx_arch::isp::timefmt::build_time`, also for `fit` and `config`), makes two builds'
    files the same byte for byte (checked on `uart_rx`: `.jed`, `.svf`, `.pin`, `.map.json`,
    `.timing.rpt`, `.fitted.v`).
  * *Tests.* `atf15xx-yosys/tests/order.rs::a_fit_is_a_function_of_its_input`: a 60-bit
    counter fitted on 1, 3 and 16 threads and once more: the same fuses and summary; the
    default options have no limit. `tools/flow/rtl_compare.py --same A B`: two builds of the
    RTL tests, fuse map by fuse map. The whole suite built twice by the same tools in the
    dev image (163 runs × 3 goals, eight builds at a time): the same fuse map in all 489
    pairs, all 163 tests passing under every goal both times, and the results those of the
    run before (no limit changes nothing: no build had reached the 120 s).
  * *Pinned designs without copies.* The pinned designs had come with eight `NAME_pinned.v`,
    copies of `NAME.v` with the module renamed. They are gone, and at the user's word the
    removal is folded into the commit that introduced the pinned designs, so the history never
    has the copies: a run `NAME_pinned` is `NAME.v` with `NAME_pinned.acf` (`NAME_SRC` in the
    Makefile), and the free run has `NAME.acf`, a constraints file without pins. Checked: with that file `cmp16` has the same fuse map as with none. A run's files
    are named after the top module (`NAME_pinned-PART/NAME.jed`); `rtl_summary.py`,
    `rtl_compare.py`, the RTL test and `check_corpus.sh` find them that way.
  ```
  tools/flow/rtl_compare.py --same target/tmp/rtl other/rtl
  SOURCE_DATE_EPOCH=1764547200 target/release/atf15xx-tool build tests/rtl/uart_rx.v --top uart_rx \
      -d ATF1504AS-TQFP100 -o out/
  ```

* **2026-12-02** (branch `fitter-next`; the user: go after the recorded open issues) — **The
  fit time is a limit; setup time reported; a faster adder over foldbacks** (spec F10.2,
  F8.7, F9.15).
  * *Builds that used up the fit time were not reproducible.* Two runs of the RTL tests with
    no fitter change between them: `alu8_pinned` 62, then 65 macrocells under density. A
    trace of full scans (26 of the largest designs, two builds at a time) showed why the 25 s
    budget was the wrong tool: a scan of every strategy takes at most 27 s; it was the test
    suite's eight builds at once that pushed the largest ones past 25 s, at a different
    strategy each time. The fit time is now a limit of 120 s (`search::DEFAULT_FIT_TIME`) that
    a scan stays well under (at most 54 s with eight at once), and a build that reaches it
    says its result may differ on another machine. A budget in work units instead of seconds
    was considered and not built: with the scan complete there is nothing left to budget.
    RTL tests with the limit: no build reaches it; density 4 runs better than under the 25 s
    budget (`alu8_pinned` 62, `acc32` 83 macrocells at 6.0 → 14.1 MHz, `stepper` on both
    parts), none worse; and the first runs in which all 163 tests pass under every goal.
  * *Failed fits* cost less (log 02); with it the suite's build seconds are back to what they
    were under the budget (area 893 → 911 s with the third adder form, density 1340 → 1371,
    speed 1217 → 1257).
  * *Setup time* is in the summary line (`fmax 100.0 MHz at -10, input setup 7.0 ns`) and in
    the trade-off list where its points differ: `cmp16` under speed, 41 macrocells / 23.0 ns
    (setup 3.0 ns), 42 macrocells / 10.0 ns (setup 7.0 ns). Not ranked without a `tsu` target.
  * *`FOLD12`: the group carry flat over three groups.* The two forms over foldbacks were
    denser and slower than the lookahead with propagate nodes. A carry flat from the
    operands (13 products at bit 12, a chain of three macrocells) makes every sum bit of a
    16-bit adder two levels and a foldback behind the registers; tried before, it came out
    no faster, because two netlist passes took it apart again: the split at the product
    limit, and the factoring of cells that read more than 32 signals, which counted the 12
    foldback hints as inputs. With the carries marked (`Design::kept_wide`, log 02) and
    offered as a third form: under speed `acc16` 48 macrocells at 38.5 MHz → 46 at 43.5 on
    both parts (better in both), `add16` on the ATF1504AS 57 at 32.3 → 58 at 43.5, `acc24`
    70 at 29.4 → 73 at 32.3, `acc32` 104 at 23.8 → 118 at 25.6; under area three trades for
    speed (`acc16` on the ATF1504AS 38 at 25.6 → 46 at 43.5); under density nothing changes
    (the rippled form stays). No run worse under any goal. The form over two groups stays:
    it is the kept fit in 4 builds under area and 3 under density.
  * *The gate caught the new fits, and was wrong about them.* Five fits with the flat
    carries failed the RTL tests for "a foldback host with the XOR term that receives a
    cascade". The macrocell below was a foldback-only host with the idle pattern (`CasMux`
    = 1, an empty sum): nothing arrives, and the vendor's fits have 84 such neighbours. The
    listing now tells that from a cascade (log 06).
  ```
  ATF15XX_FORMS=ripple,lookahead,fold12 target/release/atf15xx-tool build tests/rtl/acc16.v \
      --top acc16 -d ATF1508AS-TQFP100 --optimize speed -o out/
  ```

* **2026-12-02** (branch `fitter-next`; the user: do the foldback form for accumulators) —
  **Adders over foldback propagate terms, at the third attempt** (spec F9.15, F10.2).
  * *First form: the plan's.* Sum bit a T flip-flop, `T = b ⊕ c`, `b` on the XOR's product
    term, the carry flat over propagate foldbacks `a + b`. Built with hints from the front
    end (`atf15xx_fold`, `atf15xx_keep` on the `$sop` cells; `Design::fold_hints`) and the
    fitter's XOR operand absorption (log 02). `acc8` 19 → 16 macrocells and 55.6 → 66.7 MHz,
    `acc16` 46 → 44, all PROVEN. Before committing a new fuse combination: a bench design.
    It added wrongly (8 of 41 checks). A T flip-flop has no product term on its XOR (log 06);
    the lookahead adders' accumulator results of the entry below rested on the same error
    (3 result bits per accumulator were such cells).
  * *Second form: T flip-flops, honestly.* `T = b·!c + !b·c` needs the carry in both
    polarities; both flat over two foldbacks per bit, `p = a + b` and its dual `n = !a + !b`
    (`!c` is the same sum with kill for generate and `n` for `p`). 2(j + 1) products for the
    bit j of a span. Correct, and no better than the lookahead: `acc16` 45 macrocells at
    25.6 MHz against 48 at 38.5; spans of 3, 4, 5 and 8 bits and carries skipping one or two
    spans tried, none wins both ways.
  * *Third form: `a ⊕ b = p·n`.* With both foldbacks the exclusive propagate is one
    product, so a D flip-flop (or a combinatorial cell) can have it on the XOR term and the
    carry, positive literals only, in the sum: one macrocell per bit, no complement of the
    carry, and not only for accumulators. `acc16` 35 macrocells at 25.6 MHz with the group
    carries rippled (`FOLD4`), 39 at 32.3 with a group carry flat over two groups (`FOLD8`),
    48 with one flat over three (left out).
  * *What it needed in the fitter* (log 02): the absorption for a product on the XOR term,
    and the placement keeping a block's foldbacks within its hosts; until then every strategy
    with foldback signals failed on it.
  * *Where it is offered.* For every adder at first: `alu8` then lost a macrocell under
    density and `alu8_pinned` three (the forms are a third larger where the sum feeds a
    result multiplexer, and their candidates took fit time). Now where the sum goes straight
    into registers or pins, at most through a synchronous reset
    (`wordmap::has_direct_adder`): `acc*`, `add*`, `nco12`, `pwm3` of the tests.
  * *Measured* (162 runs, dev image, against the corrected fitter without the forms): area
    3 better (`acc8` 19 → 17 macrocells on both parts, `add16` on the ATF1504AS 62 at 25.6 MHz
    → 57 at 32.3), 6 traded, 0 worse; density 9 better (`acc16` 41 → 35 and 38, `add12`
    42 at 21.3 → 40 at 43.5, `add16` 59 → 52, `add20` 74 → 70), 6 traded, 0 worse; speed 3
    better, 0 worse. A form over foldbacks is kept in 9, 14 and 3 builds. Build times +13 %,
    +10 %, +7 %. Tests `wordmap::tests::{fold_adder_adds, direct_adders_are_told_apart}`;
    silicon 41/41 (log 06).
  ```
  ATF15XX_FORMS=fold4 target/release/atf15xx-tool build tests/rtl/acc16.v --top acc16 \
      -d ATF1508AS-TQFP100 --map words --optimize density -o out/
  python3 tools/sim/equiv.py out/acc16.jed --device P1508T100 --verilog tests/rtl/acc16.v \
      --top acc16 --fit out/acc16.fit --budget 60
  ```

* **2026-12-02** (branch `fitter-next`; `docs/plan/density-speed.md` steps B and C; the user:
  lookahead as an implementation detail of the word mode) — **Adders by carry lookahead**
  (spec F9.14, F10.2).
  * *The design that needs no fitter change.* The plan's form (propagate terms as foldbacks,
    sums as T flip-flops) waits on two fitter changes. A form with a propagate *node* per bit
    does not: `x_i = a_i ⊕ b_i` (also the compares' node), 4-bit groups whose sum bits are
    `x_i ⊕ carry` with the carry flat over the group (at most 4 products: one macrocell by the
    existing XOR synthesis), one flat group-carry node per group. `wordmap::add_lookahead`,
    form `LOOKAHEAD4`, a candidate next to the ripple form.
  * *First version:* generate as `a_i·b_i`. `add16` 73 macrocells at 38.5 MHz (ripple: 71 at
    29.4), `nco12` 25.6 → 38.5 MHz, `acc16` under speed 21.3 → 29.4. Three levels, as designed.
  * *Generate as `a_i·!x_i`:* the carries read two signals per bit instead of three. `add16` 67
    macrocells at 55.6 MHz, `add8` 66.7 MHz, `acc16` 46 at 38.5, `alu8` 59 macrocells for 66.
    The block fan-in was what held the first version back.
  * *Carry span 8 against 12 bits:* 12 the same or faster (`acc24` 29.4 MHz for 23.8).
  * *The whole set* (161 runs, `rtl_compare.py`): area 8 better, 10 traded, none worse (fmax
    67.0 → 71.0 MHz, mixed designs 44.6 → 47.0); density 3 better, 2 traded, 1 worse (`stepper`
    on the 1504, a build that uses up the fit time); speed 12 better, 6 traded, none worse
    (68.3 → 71.9 MHz, 35 macrocells fewer). 156 of 161 checks PROVEN as before. Sum of build
    times: area 695 → 761 s, density 1128 → 1204 s, speed 1015 → 1086 s.
  * *Compares (step C):* they already are flat over the same XOR nodes (F9.12) and reach one
    level behind input registers with retiming. The adders' two-signals-per-bit trick applied
    to them (`!a_i·x_i` for `!a_i·b_i`) made them larger (`cmp16` 49 macrocells for 41) and was
    taken out.
  * Accumulators stay a level slower than adders (their propagate nodes read the result
    register and cannot be retimed): the foldback form would help there (open issue, log 02).

* **2026-12-02** (branch `fitter-next`; the user: for the unconstrained designs, see if pin
  binding speeds up the fitter) — **Bound pins: a fifth faster, and a planner that ignored
  them** (spec F4.5 rule 7c).
  * *Experiment:* the 140 fitting runs without pin constraints (all but `spi` and the bench
    designs), area goal, each built three ways in one harness (dev image, 8 at a time, search
    trace on): free; every port bound to the pin its own best fit chose
    (`tools/flow/pins_to_acf.py`); only the outputs bound.

    | | wall, sum | search work | fits computed | failed fits |
    |---|---|---|---|---|
    | free | 646 s | 2444 s | 18,438 | 4385 (947 s) |
    | all pins bound | 519 s | 1720 s | 12,494 | 2718 (579 s) |
    | outputs bound | 543 s | 1870 s | 12,776 | 3154 (684 s) |

    So yes: 20 % less time with all pins bound (30 % less search work), 16 % with the outputs
    alone. The strategies that only move pins give the same netlist and placement and come
    from the fit cache, and fewer fits fail on routing. Largest: `add16` on the 1504 23 → 7 s,
    the `rnd` designs 17–20 → 6–10 s.
  * *Results with bound pins:* outputs bound: 135 runs the same, 2 better, 2 traded, 1 worse.
    All pins bound: 123 the same, 3 better, 4 traded, **10 worse**, although the pins are
    those of a fit that exists (e.g. `cmp16` on the 1504: 42 macrocells at 66.7 MHz for 41 at
    100, the same strategy and netlist).
  * *Cause:* `plan_shared_helpers` (wide cells above input registers) counted only inputs it
    could still place; with the inputs pinned it planned nothing. Now a helper position may
    also be the macrocell of an input that has its pin already. All pins bound, after the
    change: 131 the same, 2 better, 2 traded, 5 worse (wall 546 s, work 1807 s). The regular
    RTL tests: identical under the three goals (153 runs).
  * *Left* (open issue below): the 5 still worse (`cmp12` and `cmp16` on the 1504 at the same
    macrocells but 15 ns for 10; `acc16`, `acc24` on the 1508 one macrocell; `alu8` on the
    1508 two), and whether the search should bind the outputs itself after its first fits.

* **2026-12-02** (branch `fitter-next`; the user: every design we fit belongs in the RTL
  tests) — **The silicon bench's Verilog designs moved into `tests/rtl`.**
  Checked first: the 69 designs of the day's scans are each a file in `tests/rtl` and each in
  its Makefile (no file without a run, no run without a file). Outside it were the ten Verilog
  designs of the bench (`tools/silicon/designs/v*.v`), which `tools/silicon/check.sh` and the
  bench experiments fit. They are now `tests/rtl/v*.v`, the one copy (group `SILICON` in the
  Makefile, ATF1508AS-PLCC84, pins by their `LOC` attributes), and `check.sh` builds them from
  there; the bench's `.tt2` designs stay in `tools/silicon/designs/`. 79 designs, 153 runs.
  Under the three goals the 10 new runs fit and are PROVEN (150 of 153 tests pass; the 3 that
  fail are `latchsr`'s known check error). `vedges` (a register on each edge of one pin) is
  checked by the formal engine only (`vedges_EQUIV := --no-sim`): both simulation engines
  give a register on an inverted clock net a false first edge (log 04, open issues; the tools
  of 2026-12-01 show the same). The other 143 runs: identical to the run before.
  Not in the RTL tests: the designs under `examples/` (their own builds; `spi` is in), and
  the fitter crates' `.tt2` test designs.

* **2026-12-02** (branch `fitter-next`; the user: try the identical-fuses stop for the `rnd`
  designs) — **The `rnd` designs fitted everything twice; the fit cache is now the build's**
  (spec F10.2).
  * A fresh trace of the pruned scan (313 strategy runs per build, 1704 s of work, the `rnd`
    designs 395 s of it). In a `rnd` scan the first 10 fits of an order (1508) or 19 (1504)
    give identical fuses, then placement variants give other fuses with the same result.
  * *Simulated on all 143 runs:* "the first N fits of an order give the same fuses" with N up
    to 10 triggers in 67 runs and ends 5 worse (`cnt16`, `mux8` ×2, `uart_rx` ×2: netlist
    variants that change nothing first, a later placement variant wins); N = 11 or 12 triggers
    in 5 runs (the `rnd` ones on the ATF1504AS) and loses none; from N = 14 it never triggers.
    "The same result" and "the first fit is still the best after N strategies" were no better
    (the latter always lost runs).
  * *Built and measured* (`ATF15XX_SAME_FUSES=12`, the three goals): no result changed; sum of
    build times area 555 → 518 s (`rnd` 98 → 67 s), density 931 → 871 s, speed 832 → 777 s.
    Left off: 7 % for a rule that holds between 11 and 12.
  * *What the breakdown showed instead:* the two candidate mappings of a `rnd` design (Yosys's
    gates and our word-level lowering) enter as different netlists and leave the netlist passes
    as the same one under every strategy: 45 of 45 netlists, every fit computed twice. The fit
    cache was per candidate. Now one cache for a build's candidates (`search::FitCache`; the
    key carries the part and the base options). Across the set this was 10 % of the work.
  * *Measured* (`rtl_compare.py`, before → after the shared cache): every run identical under
    the three goals; sum of build times area 583 → 555 s, density 1026 → 931 s, speed 915 →
    832 s; builds that use up the fit time: density 8 → 4, speed 6 → 2 (area 0).
  * What still makes a `rnd` build slow: its fits themselves (1.3–1.5 s each on the 1508; on
    the 1504 every spread-pins strategy fails on routing after about 1.5 s).

* **2026-12-02** (branch `fitter-next`; the user: explore the early stop, and whether we
  duplicate work) — **The search's cost measured; a third of it removed; no early stop**
  (spec F10.2).
  * *Instrument:* `ATF15XX_SEARCH_TRACE=1` (a line per strategy run: seconds in the cached
    passes, the `.tt2`, the late passes, the cache key, the fit; cache hit; hashes of the netlist
    and the fuses; the result) and `tools/flow/search_trace.py`. Traced: all 143 runs, area
    goal, `--fit-time 600` (a full scan), dev image.
  * *What the scan does:* 63,071 strategy runs (441 per build), 45 % answered by the fit cache,
    2653 s of work: fits 79 %, cached netlist passes 16 %, late passes 4 %, the rest (cache
    key, `.tt2`, timing) under 1 %. 370 fitted strategy runs per build give 13 distinct results
    (macrocells, delay). Failed fits are 59 % of the fitting time (capacity 690 s, routing
    544 s).
  * *Repeated or unproductive work found:*
    1. 43 candidate searches were of a netlist identical to another candidate of the build
       (15 % of the work): `search_all` now searches equal candidates once.
    2. Shuffled cell orders: 36 % of the strategy runs, 27 % of the work, the best fit of 2
       runs (`uart_rx` and `quadpos` on the ATF1508AS). Now 2 of the 8 seeds in every scan,
       the others only while nothing fits.
    3. The rescue pass: 13 % of the work, half its fits fail; 2 runs a macrocell smaller under
       density (`cmp6`, `cmpreg` on the 1502), none under the other goals. Now only while
       nothing fits, and for the density goal.
  * *Early stop:* simulated on the trace, ending an order's scan after 24 strategies without a
    better fit lost no run under area and speed; built and measured, it made 10 runs worse
    under area and 13 under speed (`cmp16` 41 macrocells at 100 MHz → 44 at 66.7) for a sixth to
    a fifth of the time. **Two mistakes of the analysis, both mine:** the simulation kept the
    end-of-scan refinements of the full scan's best strategy, which a stopped scan never
    reaches; and the first ablation filed the refinements of a shuffled strategy under
    "refinements", which hid that the shuffles mattered for two runs (found when a real run lost
    `uart_rx`). The stop is not used (hook `ATF15XX_EARLY_STOP=N` for experiments); density
    lost 6 runs with it even in the simulation.
  * *Measured* (`tools/flow/rtl_compare.py`, the three goals, before → after): no run worse
    under any goal; area: 2 traded (`alu8` on the 1508, 63 macrocells at 21.3 MHz → 66 at
    23.8, a build that used to end on the fit time; `quadpos` on the 1508, 42 at 43.5 → 39 at
    35.7, the shuffle seed it lost), density and speed: every run the same. 138 of 143 checks
    PROVEN per goal as before. Sum of the builds' times (8 at a time): area 777 → 583 s,
    density 1093 → 1026 s; test wall time area 141 → 113 s, density 178 → 168 s, speed 177 →
    154 s. Builds over 20 s: area 12 → 2, density 20 → 18. Builds that used up the fit time:
    area 6 → 0, density 12 → 8, speed 13 → 6.
  * Still slow: the routing-stress `rnd*` designs (19–28 s): every strategy gives the same
    result and the failing ones fail slowly (0.66 s per routing failure). Open issue below.

* **2026-12-02** (branch `fitter-next`) — **The day's totals, measured the same way.** The
  timing analysis left out paths through an output's pad until today (log 04), so the
  comparisons made earlier in the day (the entry below) used fmax figures that were too high
  on 40 of 141 fits. Re-timed with the corrected analysis (`tools/flow/rtl_compare.py BASE NEW`, which runs
  the current `atf15xx-sim timing` on every JED of both sides), morning baseline → now:

  | goal | macrocells | fmax, geometric mean | mixed designs: macrocells, fmax | runs better / traded / worse |
  |---|---|---|---|---|
  | area | 4087 → 4035 | 44.0 → 54.5 MHz | 941 → 932, 32.3 → 41.6 MHz | 60 / 12 / 0 |
  | density | 4003 → 3929 | 44.5 → 51.4 MHz | 917 → 889, 34.2 → 37.4 MHz | 61 / 9 / 1 |
  | speed | 4364 → 4098 | 50.4 → 56.5 MHz | 1026 → 955, 38.0 → 44.7 MHz | 75 / 2 / 1 |

  The one "worse" under density and speed is `mix` on the ATF1502AS (period 10 → 11 ns for a
  pin-to-pin delay of 21 → 13 ns: a trade by the metric, which ranks by the longer of the two).
  What contributed: the cost-based rank and one scan (step A), input registers packed on every
  package and lender compaction (step E, log 02), and feedback-first routing (log 02).
  Build time for the 143 runs, 8 at a time: area 127 s, density 160 s, speed 162 s (morning:
  83, 97, 97).

* **2026-12-02** (branch `fitter-next`; `docs/plan/density-speed.md` step A; the user: "come up
  with a metric", judge on mixed designs) — **One scan for every goal, ranked by a cost of
  macrocells and delay** (spec F8.7, F10.2, F10.6).
  * Eleven mixed designs added to `tests/rtl` (`MIXED` in its Makefile: a UART transmitter and
    receiver, a timer, PWM, an ALU slice, FIFO control, an oscillator, a stepper controller, a
    CRC, a display clock, a quadrature decoder), 22 runs; baseline of all 143 runs first.
  * The rank: `cost = macrocells × delay^e`, e = 0.1 (density), 0.5 (area), 2 (speed); the delay
    is the longer of the register-to-register period and tPD. Every goal fits every strategy
    within the fit time (25 s once there is a fit, 60 s without one) and reports the trade-offs
    it saw. `Options::density` (foldbacks hosted on logic, the hosting repair) for every goal.
    The capacity strategies and three plain strategies with control terms as foldbacks run in
    every scan.
  * Measured (dev image; `tools/flow/rtl_compare.py` on the runs `base` and `a5`): area 4087 → 4158 macrocells, fmax
    48.2 → 55.0 MHz geometric mean (mixed designs 38.0 → 46.5: +22 % for +10 macrocells of 941);
    density 4003 → 4008, 49.6 → 50.7 MHz; speed 4364 → 4207 macrocells at the same fmax (50 runs
    better: the fits another goal dominated are gone). The three runs that look worse (`parity`
    ×3 area, +1 macrocell; `mix` on the 1502, period 10 → 11 ns) shorten their pin-to-pin delay
    (29 → 21 ns, 21 → 13 ns): trades by the metric.
  * Against the vendor on the same netlists, all three goals: no run worse (area: ours smaller
    on 47, equal on 60, larger on none; 2477 against 2706 macrocells).
  * Time for the 143 runs, 8 at a time: area 83 → 118 s (it scans now), density 97 → 153 s,
    speed 97 → 150 s.
  * Found on the way: (1) the vendor-style collapse computed a node's complement before knowing
    it was needed and without a bound: 65 s on `crc16` (a 16-bit equality after an XOR network);
    now only the polarities read, the complement within 16,384 cubes (else the node is kept): 5 s,
    no result changed. (2) `ATF15XX_FLOW_DEBUG` printed every cell's complement size unbounded
    and stalled the search on such designs; bounded. (3) The vendor fitted our `crc16` netlist in
    48 macrocells at 55.6 MHz with the shared enable `rst | en` as a foldback, ours took 49: the
    foldback-signal conversion only ran with the vendor-style collapse; it now also runs without
    it (`passes::finish`).
  * Correction to the plan's finding "a larger part gives a worse fit": the cause is not the
    capacity strategies but the package: on the ATF1508AS-TQFP100 only 10 of a block's 16
    macrocells have a pin (never more than two in a row), so cascade helpers cannot sit on input
    registers' macrocells as on the ATF1504AS-TQFP100 (every macrocell a pin). Step E.

* **2026-12-01** (branch `fitter-arch`) — **The front end prepares, the fitter decides** (spec
  F10.1; log 02 has the details). `flow::fit_netlists` lowers each mapping's netlist in its
  forms, prepares each candidate (`prepare`: import, power-up check, options, constraints, pins,
  timing targets) and hands them to `atf15xx_fit::search::search_all`; the kept fit alone is
  rendered (`render`). `flow::fit_mappings` adds the goal's fallback mappings when none fits and
  serves both `atf15xx-tool build` and the plugin (their two copies of the loop are gone, and
  with them `flow::better`). Every RTL-test JED unchanged under all three goals; the plugin
  fuse-identical to the CLI on all 119 fits.

* **2026-12-01** (branch `rtl-merge`; the user: merge the corpus and the benchmark "now that they
  are all under test", one Makefile in `tests/rtl`, "driven from cargo test") — **One set of RTL
  test designs, one Makefile, run by `cargo test`.** `tests/rtl/` holds the 58 designs flat (the
  corpus's `mux16`, a combinational 16:1 mux with an 8-bit compare, renamed `mux16cmp8`; the
  corpus's `cmpwide` dropped, the same logic on the same parts as the benchmark's `cmp20`, which
  takes its comment). One non-recursive `tests/rtl/Makefile` lists them with their parts,
  constraints and known no-fits (`shift32` on the ATF1502AS, `add20` on the ATF1504AS: a fit
  there passes, failing to fit elsewhere fails) and builds and checks every run; it brings the
  simulator up to date before the checks and does not keep a crashed check's log (the first
  cargo run reused 119 of them: stale outputs). `atf15xx-tool/tests/rtl.rs` (libtest-mimic,
  `harness = false`) asks the Makefile for its runs and makes one test per design and part,
  ignored by default (they need make, Yosys, Python, a simulator); each runs make with the
  `atf15xx-tool` cargo built, so the tests check the current build. Run in the dev image:
  ```
  cargo test --release -p atf15xx-tool --test rtl -- --ignored --test-threads 8
  RTL_GOAL=density cargo test --release -p atf15xx-tool --test rtl -- --ignored --test-threads 8
  ```
  118 of 121 pass under each goal (38 s and 117 s); the 3 failures are `latchsr`, whose formal
  check ends in a Yosys ERROR (log 04, open issue), now caught by a test. The JEDs equal the
  previous runs' past the header line: 37 of the former corpus's runs, the 60 benchmark runs of
  each goal that the last measurement had. `cargo test --release --workspace`: 92 passed, 121
  ignored; `tools/sim/tests/run_tests.sh 60` ok.

* **2026-12-01** (branch `tests-rtl`; the user: the common test corpus designs "should be under
  tests/rtl" rather than script-generated, and "use makefiles for describing their build") —
  **The RTL test corpora as files with Makefiles.** `tests/rtl/corpus/` holds the 15 end-to-end
  designs and their constraints files (from `atf15xx-yosys/tests/designs/`); `tests/rtl/bench/` the
  44 benchmark designs, generated once by the retired `tools/flow/structures.py` (the 31 used in
  every measurement so far byte-identical, plus the 13 routing-stress `rnd*`). Each corpus's
  `Makefile` lists its designs, parts (the former `.parts` files) and constraints;
  `tests/rtl/rules.mk` builds every design on its parts (`atf15xx-tool build`, a design that
  does not fit is a recorded result) and checks it (`tools/sim/equiv.py`), and
  `tools/flow/rtl_summary.py` writes the table (`results.md`/`.json`) and each run's
  `build.json` (`coverage.py --flow`). `tools/flow/corpus.py` is retired; `run_tests.sh` builds
  its two fixtures with `atf15xx-tool` directly (the `counter64` fixture with the corpus's
  constraints file, which `corpus.py` had applied by name). Checked (dev image, pinned Yosys
  0.71):
  ```
  make -C tests/rtl/corpus -j6 check
  make -C tests/rtl/bench -j4 build
  make -C tests/rtl/bench -j4 build GOAL=density
  ```
  the corpus table equals the last `corpus.py` run's in all 40 rows (`latchsr` ×3 still a formal
  ERROR, log 04, so `make check` exits non-zero); the 120 benchmark builds shared with the last
  measurement give the same JEDs past the header line (the Makefiles stamp a fixed date); the
  `rnd*` designs: 46 builds, all fit but `add20`'s on the ATF1504AS as before. Host:
  `run_tests.sh 60` ok on all its runnable checks.

* **2026-12-01** (branch `order-indep`, third round; the user: "do the helper and foldback
  sharing placement first") — **Foldback hosting repair (spec F4.6a): the last two back.**
  Diagnosis (`atf15xx-sim equations`, macrocells with product terms and no cell): `acc16`'s gate
  netlist on the 1508 had 3 cascade helpers in every fit, and `main`'s order 0 macrocells used
  for foldbacks alone, ours 2–4 (block B: the adder's per-bit `q_i & rx_i` / `!q_i & !rx_i`
  foldbacks, ten of them, more than the block's cells could host on a free PT). Helpers were not
  the problem (lender-first placement changed nothing). Over the 140 final fits only `acc24`
  1508 density had foldback-only macrocells (2), and `acc16` lost through its gates mapping.
  Repair: after a successful fit (`Options::density`), the hosts are read back from the fuses
  (`fold::free_fold_hosts`), and the fit is repeated with one reader of those foldbacks kept out
  of their block (the avoid list), the one reading most of them first; a fit with fewer
  macrocells is kept; ≤ 4 rounds × 6 attempts.
  Measured (dev image, one build at a time, against `main`): 31 better, 2 one macrocell more but
  faster, 107 the same, **none worse**; the repair changed 6 builds, all better (`acc16` 1508
  area 44 at 21.3 MHz as `main`, `acc24` 1508 density 63 as `main`, `cmp16` 1508 area 46 → 45,
  `add12` 1508 area 47 → 46 and faster, `add12` 1504 density 44 → 43, `add8` 1502 density
  faster); wall time unchanged (×0.96 area, ×1.08 density, ×0.80 regression), CPU ×2.1–2.4.
  Every build the same JED in three incoming orders and equal to the timed run; the six and
  `cmp8`, `counter64` PROVEN; Verilog corpus 3 fewer macrocells than `main`, the rest the same;
  92 tests pass. The two with one more macrocell (`cmpreg`, `cmp6` 1504: 16 at 43.5 → 17 at
  55.6 MHz) come from the cut mapper: only `main`'s exact behaviour (signals numbered as first
  met and ties by those numbers) keeps 1 of 27 nodes instead of 2; the costing bound and the
  inlining bound change nothing there (checked with each switched off).

* **2026-12-01** (branch `order-indep`, second round; the user: "win back the builds and the
  build time") — **Two of the four builds won back; wall time back to `main`'s.**
  Changes (spec F9.13): the three placement orders' searches run side by side (rayon) on shared
  netlist passes and a shared fit cache (the rule that later orders skip passes the first had
  not computed is gone: in parallel it would depend on timing); the cut mapper keeps, at its
  per-node cap, the equal-size cuts with the smaller area flow (was: the smaller ids) and costs
  a cut only while it can still be kept (exact; cover sizes cached by truth table); the greedy
  inlining computes a node's complement only for negated readers and rejects, unminimised, a
  substitution of more than 64 × the reader's product limit.
  Measured in the dev image, one build at a time (`JOBS=1`; the 140 builds):
  ```
  docker run --rm -e JOBS=1 -u "$(id -u):$(id -g)" -v "$PWD":/work -w /work open-atf150x-dev \
      bash .scratch/cfg.sh NAME main:X=1 new:X=1      # (scratch script: main's and this build)
  ```
  * 29 better, 2 one macrocell more but faster (`cmpreg` 1504, `cmp6` 1504), 107 the same,
    **2 worse**: `acc16` 1508 area (44 at 9.7 MHz, was 21.3), `acc24` 1508 density (65, was 63).
    `cmp8` 1504 (area and density) won back by the cut mapper's area-flow ties.
  * Wall time ×0.96 (area), ×1.08 (density), ×0.76 (regression builds); CPU ×2.07, ×2.40,
    ×2.10. Largest single increases `mux24` 1502 area 0.6 → 1.5 s (the structural entry order:
    Yosys's order 0.6 s), `acc32` 1508 area 8.9 → 21.7 s (the structural placement order alone
    21.8 s, the others 10–11 s); largest decreases `par24` (1504 and 1502, area
    and density) 4.0–4.7 → 1.1–1.6 s; `cmp20` 1504 area 8.3 → 4.8 s (the inlining bound: one
    substitution of 37,620 products had cost 19 s).
  * Every build the same JED in three incoming orders and equal to the timed run's (cfg with
    shuffles); 12 changed fits PROVEN (`equiv.py --budget 60`: counter64, cmpwide ×2, mux16,
    cmp20 ×2, cmp8, acc16 1504, cmp16, add12, cmp22, acc32); Verilog corpus against `main`: 3
    fewer macrocells (`cmpreg` ×2 18 → 17, `cmpwide` 1504 54 → 52), the rest the same;
    `ATF_COLLAPSE_CHECK` on the 140 builds: no rejected substitution would have fitted;
    `cargo test --release --workspace` 92 passed.
  * Each placement order alone: about `main`'s CPU, 4–6 worse; any two: 2–3 worse; all three: 2.
  Dead ends: more cuts per node (`per_node` 16, 32: ×1.4, ×3.1 time, the same two worse);
  natural or topological (logic-level) entry orders for the netlist passes (no better, as slow);
  orders with registers first and nodes last (acc16 47–49); 32 shuffle seeds (acc24 no
  better); one-product cells into cascade helpers' macrocells first (no change). The two left
  need placement that hosts cascade helpers and foldbacks on macrocells other cells already use
  (`atf15xx-sim stats`: one more foldback-only macrocell and one more cascade than `main`'s
  lucky order); the inlining pass's ×2.4 slowdown on `mux24` comes from the structural entry
  order handing the passes netlists that fail slower.
  Measurement pitfall: builds run 4 at a time each spawn 3 searches, oversubscribing the 32
  cores (one 20-bit compare: 5 s alone, 40 s in the batch); and `ATF_COLLAPSE_CHECK` minimises
  what the bound skips, so its runs are not timings.

* **2026-12-01** (branch `order-indep`) — **Order-independent placement (spec F9.13).**
  Implementation: `atf15xx_fit::order` (`structural_order`: a chain by shared inputs over a
  16-cell window, names only on exact ties; `natural_order`); `search` orders the cells on entry,
  then runs the strategies once per placement order (structural, names', structural reversed)
  on shared netlist passes and keeps the best; the later orders run no netlist pass of their own.
  The cut mapper numbers its signals in their own order (its result and time depended on the
  cell order). Test hooks `ATF15XX_SHUFFLE_CELLS=<seed>`, `ATF15XX_CELL_ORDER=netlist`; test
  `atf15xx-yosys/tests/order.rs` (fails with the netlist order).
  Measured in the dev image (pinned Yosys 0.71; the 18 regression builds and the E5 benchmark's
  61 area and 61 density builds; each with the given order and two shuffles):
  ```
  for s in "" 1 2; do ATF15XX_SHUFFLE_CELLS=$s atf15xx-tool build D.v -d PART -o out$s; done   # one JED
  ATF15XX_CELL_ORDER=netlist atf15xx-tool build D.v -d PART -o old                              # main's order
  ```
  * `main`: 136 of 140 JEDs change with the incoming order, 45 change macrocells or fmax, one
    (`acc24` 1504 area) does not fit in one order. Branch: 0 of 140 change.
  * Against `main`'s figures: 28 better, 5 one macrocell more but faster (`cmpreg` 1504,
    `cmpwide` 1508, `cmp6` 1504, `cmp8` 1502, `cmp20` 1508), 103 the same, **4 worse**: `cmp8`
    1504 area and density (21 macrocells, was 20), `acc24` 1508 density (65, was 63), `acc16`
    1508 area (44 at 9.7 MHz, was 21.3). All four varied with the order on `main` too (its three
    orders: 20/22/21, 63/63/65, 21.3/21.3/9.7 MHz).
  * Build time: area ×1.4, density ×1.6, regression ×1.3; largest single increase `mux24` 1502
    area 0.6 → 4.3 s.
  * Proofs: 10 changed fits (counter64, cmpwide, mux16, cmp24, mux24, add8, cmp16, acc16, cmp22,
    cmp10) PROVEN (`equiv.py --budget 60`). Verilog corpus (`tools/flow/corpus.py -j 6`, dev
    image) against `main` the same day: 40 of 40 fit as before, one changed: `cmpwide` 1508 61 →
    62 macrocells (faster; the vendor does not fit it); all PROVEN except `latchsr` ×3, whose
    formal check ends in a Yosys ERROR on `main` too (log 04, open issue).
  * `cargo test --release --workspace`: 92 passed.
  Dead ends, in order:
  1. The structural order alone (one order): order-independent, but 17 better / 10 worse.
  2. Seven orders, each a full search, best of a few (offline): `chain16` + names' + reversed left
     2 worse; the window size (4, 8, 16, 32) mattered little; a "nodes last" order did not
     recover `acc24`; a "start from the widest cell" variant was a no-op (the first pick has no
     shared inputs, so the narrowest wins anyway).
  3. The other orders only as alternatives of the best strategy (cheap): 25 better, 6 worse; the
     wins of the other orders come from other strategies.
  4. Each order also before the netlist passes: 35 better / 2 worse, but ×2.5–3 time (a
     collapse pass of 20 s on `cmp24` 1508).
  5. Shared passes: ×1.7, still 22 s on `cmp24` 1508 area: the cut mapper (max_products 30) took
     19.5 s in the structural order, 0.8 s in Yosys's, because it numbered signals in cell
     order. Numbered in their own order: 2.7 s in both, build 22.4 → 6.0 s.

* **2026-11-30** (branch `inv-yosys069`) — **Why the plugin's `counter64` fit was better with
  Yosys 0.69 (65 macrocells, 100 MHz, against the CLI's 67, 55.6 MHz): cell order.** The two
  word-level netlists are the same structure; only Yosys's generated numbers differ (the plugin
  runs both mappings in one session, so the counter is higher: `$auto$ff.cc:337:slice$1618…1681`
  against the CLI's `slice$88…151`). The importer keeps cells in a `BTreeMap` (string order), so
  the CLI's numbers, crossing 99 → 100, scramble the registers (`q12…q63`, then `q0…q11`) while the
  plugin's (all four digits) keep bit order. The greedy placement follows that order: with the
  scrambled one, strategy 0 fails UIM routing (block G, 48 inputs) and the search ends at
  strategy 3 (no `vcollapse`): 67, 55.6 MHz; in bit order strategy 0 fits: 65, 100 MHz (the same
  as both under 0.71). Fitting the two JSON netlists directly reproduces both results. Prototype,
  not adopted: registers in the natural order of their names (`q2` before `q10`) gives 65 at
  100 MHz for both under 0.69, but under the pinned 0.71 it is no net gain (18 regression builds:
  8 JEDs change, figures only `cmpwide` 1508, 61 at 38.5 MHz → 62 at 55.6; E5 benchmark, 122
  builds: 65 JEDs change; area better 4 (`add8` ×2, `add12`, `cmp16`: −1 macrocell each), worse 2
  (`cmp20` 1508 +1 but faster, `acc16` 1508 slower); density better 3 (`acc16` 1504 −1, `cmp16`
  −1, `add8` 1504 faster), worse 4 (`acc24` +2, `acc8` 1502 +1, `add16`, `add8` 1502 slower)).
  The finding is the order sensitivity: a fit depends on incidental cell order, which Yosys's
  numbering decides. Open: make it independent and keep the better of orders (e.g. the natural
  and Yosys's order as strategy variants, the best kept, never worse than either).
  **Follow-up: the sensitivity is our fitter's, whatever the Yosys version.** Only the 64 register
  cells of the 0.71 word netlist (pinned image, `.scratch/natreg/base/reg-counter64-…`) renamed to
  impose an order (`.scratch/inv/perm.py IN OUT rot:K|rev|rand:S`), fitted by `fit-json --map
  words` with an empty `PATH` (no Yosys): bit order 65 at 100 MHz (strategy 0); rotated by 12 (the
  0.69 CLI's order) 67 at 55.6 (strategy 3); rotated by 16 or 48, 65 at 100; by 32, or reversed,
  65 at 55.6; six random orders: five 67 at 38.5–55.6 (strategies 3–23), one **no fit** (UIM
  routing, block D, 64 inputs). Under 0.71 the register cells are `slice$17…80` (two digits, bit
  order), which is why neither 0.71 path was hit. Vendor (`vendor_oracle.sh` on our `.tt2` of the
  0.69 builds, 2026-11-30): `counter64` on the 1508 PLCC84 does not fit (`Grouping fail`, pass 2
  `INTERNAL ERROR`, exit 7; the same as the 2026-11-29 corpus run on both packages); `blink` fits
  in 28 macrocells but FAILs against `blink.v` (counterexample at step 1, also with `--power-up
  fuse`: the LED `Invert` defect, logs 04 and 06); ours 32, PROVEN.

* **2026-11-30** (branch `build-docs`) — **Yosys before 0.71 works again; one `docker build`.**
  Building with the host's Yosys 0.69 (the user: the build instructions must not presume Docker)
  failed on every design: the canonical-names round trip (2026-11-29, spec F9.7) wrote
  `write_rtlil -sort -readable`, and `-readable` only exists since 0.71 (twine names); the
  regressions all ran on the pinned 0.71, so nothing showed it. Now the CLI asks the Yosys it
  runs (`help write_rtlil`, once per executable) and passes `-readable` only where it exists;
  the plugin's C++ bridge, which did not compile against 0.69 (`Design::twines()`), picks the
  name API detected from the installed headers (`build.rs`: define `ATF15XX_TWINES`, cfg
  `atf15xx_twines`). With Yosys 0.69 and Verilator 5.052 on the host: `tribus`, `counter64` and
  `latchsr` build; `tribus` PROVEN and `latchsr` SIMULATED 50 M cycles + 50,150 injections
  (`equiv.py --sim-engine verilator`; the pinned image proves `latchsr` formally); the plugin
  builds, passes `-check-json`, and equals the CLI's fuses for `tribus` and for each single
  mapping. Open: with `-map auto` before 0.71 the plugin can keep another fit than the CLI
  (`counter64`: 67 macrocells either way, fmax 100 vs 55.6 MHz): Yosys keeps global name state
  across the mappings of one session (the autoidx counter and the interned names). Dead ends,
  reverted: re-reading the canonical RTLIL per mapping instead of `design -save/-load` (no
  change), and also restoring `autoidx` (macrocells then equal, fits still differ). New root
  `Dockerfile`: one `docker build` makes an image with the pinned Yosys 0.71 (its build stage is
  `docker/yosys`'s, shared cache: Yosys is cloned and built in the image build, not a submodule),
  the tools, the plugin installed (`yosys -m atf15xx`) and OpenOCD 0.12 (Ubuntu's); 37 s with the
  cached Yosys stage; in it, `counter64` through `atf15xx-tool build` and through the plugin give
  JEDs byte-identical to the pinned flow, and on the bench `docker run --device /dev/bus/usb`
  reads the IDCODE and programs the ATF1508AS (`vcount`, JTAG guard checked first: erased,
  programmed and verified in 13.3 s); without `--device` OpenOCD finds no adapter. Regressions (pinned 0.71): the 22 Yosys
  builds identical to `main`; `cargo test` 90 passed.

* **2026-11-30** (branch `acc-toggle`) — **Accumulators build in seconds** (spec F9.8 item 1).
  `acc32`'s 172 s (the open item of the 2026-11-29 entry below) was not the DNF extraction: on
  the gate netlist, bits q24–q31 each rebuilt the same carry node for 20.6 s until it passed the
  2^18-node budget (profiled per cell and per node; the cover extraction took under 0.5 s
  everywhere, and every BDD answer on both netlists was "no small T"). Two changes, results
  unchanged: (1) a node whose BDD exceeded the budget is remembered for the design's other cells
  (`BddNet::blown_nodes`; exact, since a BDD's size depends only on the function and the relative
  order of its variables, sorted the same way in every cell's net), so q25–q31 give up at once;
  (2) each product's AND and each sum's OR stop as soon as their result passes the budget
  (`Bdd::binary_op_with_limit`; exact for the OR, a check on an intermediate for the AND), so
  q24 gives up in well under a second instead of building a product far past it. `fit-json` of
  the gate netlist 171 s → 8.4 s, the words netlist 5.0 s. Regressions against `main`: `cargo
  test` 90 passed; 108 `.tt2` fits, 22 Yosys builds and the E5 benchmark's 61 + 61 builds (density,
  area) all identical. Times (benchmark, `main` → new): `acc32` area 172.2 → 7.8 s, density
  176.4 → 12.7 s; `acc24` 1504 area 18.3 → 7.6 s (still 64 of 64), density 11.4 → 5.3 s; `acc16`
  about 20 % faster; `acc8` unchanged. Correction to the entry below: its dead end "a smaller
  budget loses the low bits' T flip-flops (`acc32` 112 instead of 92)" compared different
  netlists. 112 is the gate netlist's best fit and 92 the words netlist's, with a 2^14 budget as
  with 2^18 (measured today); the gate netlist had failed with the full budget only because the
  BDDs used up the strategy search's deadline. In `acc32` all 4 T flip-flops (q0–q3) come from the
  flattened analysis, none from BDDs. And a better toggle extraction cannot help accumulators:
  bit k's minimum toggle cover is 2^(k+1) − 2 products (carry primes counted exhaustively for
  k ≤ 4; derivation in F9.8), 30 at bit 4 and 62 at bit 5, so the open item is closed without
  computing covers from the carry structure. Reproduce: `ATF15XX_FLOW_DEBUG=1 atf15xx-tool build
  acc32.v --top acc32 -d ATF1508AS-TQFP100 -o OUT` (`tools/flow/structures.py OUT --only acc`),
  then `atf15xx-tool fit-json OUT/netlist.json -d ATF1508AS-TQFP100 -o X --no-svf`.

* **2026-11-30** (branch `write-back`) — **The fitted implementation written back** (HANDOFF item
  6, spec F9.7 item 4). Every build writes `<top>.fitted.v` (`flow::fitted_verilog`): the chip's
  functional model for the fit's fuses (the equivalence harness's emitter, `<top>_atf15xx`) under
  `<top>` with the design's own ports, wired by `pins.json`; the plugin's `-write-back` replaces
  the design with it, so `stat`, `write_verilog` and `sim` see the fitted design (`tribus`: 24
  wrapper cells over the 328-cell model). Checks: the 39 corpus builds' `fitted.v` against their
  JEDs (`.scratch/wbcheck.sh`): 36 PROVEN, `latchsr` ×3 formally PROVEN but iverilog one mismatch
  (step 835 / 493 of 4000, a latch output) where Verilator finds none in 50 million cycles and the
  check is then PROVEN: an event-order effect of latches in the Yosys-processed model, recorded
  as a known limitation (F9.7). The plugin round trip (`-write-back`, then Yosys's own
  `write_verilog`) of `tribus` (an `inout` bus) against its JED: PROVEN. A model that cannot be
  written is a warning, never a failed build; JEDs are unchanged (the model is written after the
  fit). Dead end: the first wrapper used `pN_oe` before declaring it (iverilog refuses).

* **2026-11-29** (branch `bdd-budget`) — **Accumulators no longer hang the build.** The
  `structures.py` benchmark's `acc24` and `acc32` never finished (300 s timeout, `main` too):
  toggle recovery's BDD analysis (`opt::bdd_toggle`, spec F9.8 item 1) keeps the leaves in sorted
  order, all `q*` before all `rx*`, which is exponential for an adder (0.01 s at bit 9, 25.6 s at
  bit 19, tripling per bit; measured with timing in the `ATF15XX_FLOW_DEBUG` line). A BDD beyond
  2^18 nodes now gives that bit up, as a cover over the limit does. Results (area): `acc24` 1504
  fits in 64 of 64 macrocells (18 s), 1508 in 68 (10 s), `acc32` 1508 in 92 (173 s: still over the
  30 s aim, open), all PROVEN; nothing else changed (23 regression builds identical, 58 benchmark
  results the same, 88 tests). Dead ends measured after it (`fit-json` of the benchmark netlists):
  a smaller budget (2^14 to 2^17) is fast (7 s) but loses the T flip-flops of the low bits that the
  2^18 BDDs still find (`acc32` 112 macrocells instead of 92, `acc24` no longer fits the 1504); a
  depth-first variable order keeps the BDDs small and fast too, but `_to_optimized_dnf` then
  extracts larger covers and the result is the same as the small budget. Both reverted; `acc32`'s
  171 s (170 s of it in these BDDs) stays open: what would fix it is computing the toggle cover
  without the BDD's DNF extraction (e.g. from the carry structure directly). (Corrected
  2026-11-30, entry above: the dead end compared two netlists; the 171 s are fixed by stopping
  BDDs at the budget.)

* **2026-11-29** (branch `plugin-modes`) — **The plugin's candidate mappings = the CLI's.**
  Answering the user's question whether to drop the JSON route and be only a plugin "so we get
  word mode all the time": word mode is not plugin-only (the CLI's `netlist-words.json` carries
  the word-level cells; `-check-json` shows the netlists identical), and words alone would lose
  (default builds: words kept on 8 of 39, gates better on 2; density builds: ABC LUT4 kept on 10,
  gates on `spi`). The plugin was the weaker one: `auto` meant gates + words only, and it had no
  `-optimize`. Now `-optimize area|speed|density` and `auto` = `flow::auto_modes(goal)` (spec
  F9.9), the fit time by goal as in the CLI, `-map abc-lut4|6|8` accepted; `check_corpus.sh`
  takes the goal as a second argument. Plugin vs CLI: density 39/39 identical, default 39/39.

* **2026-11-29** (branch `yosys-crate`) — **One command line; `atf15xx-synth` renamed
  `atf15xx-yosys`** (the user's request). The crate is now a library (the synthesis scripts, the
  import, `wordmap`, constraints, the driver, and the plugin behind feature `yosys`); its binary's
  commands moved into `atf15xx-tool`: `build`, `fit-json`, `yosys-script` (was `script`), plus
  `fit` for `.tt2` netlists (the native fitter CLI, moved into `atf15xx_fit::cli_native` and
  shared with the `atf15xx-fit` binary). Layering: `atf15xx-tool` now builds on the flow, which
  writes SVFs, so the ATMISP conversions (`isp`, 2,220 lines) moved from `atf15xx-tool` into
  `atf15xx-arch` (re-exported as `atf15xx_tool::isp`; a new crate was the alternative, not taken:
  the user prefers fewer crates, cf. the configuration model in `atf15xx-arch`). The simulator
  (and with it `equiv.py`) now also takes part names (`ATF1504AS-PLCC44`). Examples and READMEs use
  only `atf15xx-tool ...`; the vendor-compatible command line (`fit1502/1504/1508`) and formats
  (`.tt2`, `--emit-tt2`, vendor-layout `.fit`/`.pin`, ATMISP chain files and SVF) are a section of
  the top-level README. The old name's 141 mentions updated (`.scratch/rename.py`: commands, paths,
  the library name, then prose; journal entries included, so their commands still run). Checks,
  all identical: the 23 regression builds (`main`'s `atf15xx-synth build` vs `atf15xx-tool build`),
  the 40 corpus builds (fuses), the 106 local `.tt2` (`atf15xx-fit`), `atf15xx-tool fit` vs
  `atf15xx-fit` on 30 vectors; plugin = CLI 39/39, plugin path check 15/15; 84 tests pass.

* **2026-11-29** (branch `hygiene`) — **Path-independent plugin results** (HANDOFF item 4, spec
  F9.7). Measured first: the 15 test designs through the plugin, read by absolute path from `/work`
  and by file name from their directory (`.scratch/pathcheck.sh` in the Yosys image), differed on
  `spi`. Renaming alone (the sources' common directory out of private names and `src` attributes,
  `canonical_names` / pass `atf15xx_canonical_names`) still left `spi` different: Yosys 0.71
  interns names as twines with ids in creation order, the renamed names get new ids, and passes
  iterating in id-hash order then diverge (`$auto$ff.cc:337:slice$152` vs `$153`). A round trip
  through the default RTLIL text did not help (it carries the twine pool with its ids); `write_rtlil
  -readable` alone neither (unsorted, so in hash order); `write_rtlil -sort -readable` +
  `design -reset` + `read_rtlil` does: both reads give the same netlist. The CLI does the same
  round trip so that plugin = CLI. Results: plugin path check 15/15 fuse-identical; plugin vs CLI
  39/39 (`check_corpus.sh` on `.scratch/flow/area`); the CLI's own results changed on 8 of 23
  regression builds (same macrocells and fmax, other placements): shift_register, spi ×3,
  latchsr/tribus/twoclk on the 1504 TQFP100 PROVEN, motioncontroller BOUNDED 20 (as before), spm
  BOUNDED 28 (`--single-change --reset p1=0:2`, 4000 simulated steps). Both corpora rebuilt and
  refitted by the vendor: default builds 487 vs 518 macrocells, density builds 471 vs 498, none
  worse than the vendor, all 39 + 39 PROVEN. Dead end on the way: zsh does not split an unquoted
  `$a` holding `-- --optimize density`, so the first density rebuild passed it as one argument.

- **2026-11-29** (branch `coverage`) — **`examples/motioncontroller`, tri-states, pin sources.**
  * Port of the user's CUPL `motioncontroller` to Verilog (user's request; pins as `LOC`
    attributes, options in `.acf`). Built: 60/64 macrocells, fmax 43.5 MHz at -10. Checks
    (`--assume 'not (p41 and not p44)' --depth 20 --budget 300`, each with power-up 0 and with
    `--init free --reset p1=1:2`): our JED vs the Verilog, our JED vs CUPL's `.tt2`, the vendor's
    JED vs the Verilog, the vendor's JED vs its `.tt2`: all **BOUNDED 20** (the address latch /
    data bus and counter-reset loops leave induction inconclusive), simulation PASS 4000 steps.
    One equation follows CUPL's compilation rather than the source text: `QUAD_DIR.D = E0 $ S0 $
    S0 $ S1` became `INPUT_EDGE1 ^ INPUT_SYNC0` in CUPL's `.tt2` (same commit); with the literal
    reading our JED fails against the `.tt2` exactly there (counterexample: D4 on a read of
    address 1). Example README, "Equations".
  * **Bug: tri-state buses lost.** `assign D = rd ? dout : 8'bz` came out as an always-driven bus
    when a latch reads the same `inout` (here the address latch): `proc`'s final `opt_expr` folds
    the constant-`z` mux arm as a don't-care before `tribuf` runs (Yosys 0.33 and 0.71, minimal
    case in the spec). Fix: `tribuf` before `proc` too, in both flow scripts
    (`atf15xx-yosys/data/*.ys`), `tools/sim/synth_atf15xx.ys` and `vsplit.py` (spec F7.4.1). The
    motioncontroller now has 9 `$_TBUF_` (was 1). Regression (`.scratch/synthreg.sh`: the 15 test
    designs on each `.parts` device, the 4 examples): no other build changed.
  * **Pin assignments** (user's request: "ensure we can take pin assignments via LOC or the
    constraints file"): both worked; now tested end to end (`atf15xx-yosys/tests/pins.rs`: `LOC`,
    `PIN`/`CHIP_PIN`, `set_io`, file over attribute). Found and fixed: a `set_io` range whose bounds
    sort differently as text (`q[12:9]`) took its pins in the wrong order (the LSB-first fix-up
    compared strings); now lowest index first, tested. `equiv.py`/`vsplit.py` read `LOC`/`PIN`/
    `CHIP_PIN` attributes and `--acf` too, and stop if a `--fit` placement contradicts them.

- **2026-11-27** (branch `explore/structural`, `docs/plan/structural.md` E2): ABC's cut-based LUT
  mapper with choice networks as extra mapping candidates. The importer reads `$lut` (sum of the
  table's true rows; unit test `lut_cells_become_minterm_covers`), `--map abc-lut4|6|8`, and
  `--map auto` fits LUT4 and LUT6 besides gates and words for `--optimize density|speed`. Gains:
  16-way mux 10 → 7 MCs, parity 8 → 6, 6-bit compare 19 → 17, 40-bit accumulator 60 → 55
  (density), 68-bit accumulator 102 → 94/95, 12 counters 29.4 → 71.4 MHz. The 12 JEDs that
  use a LUT mapping were all PROVEN with `tools/sim/equiv.py`. The scanning goals also try the
  best strategy with input registers unpacked (SELFPROGRAMBOARD 55.6 MHz in both), and their
  default `--fit-time` is now 25 s. Over 372 edge-sweep fits that budget lost one fit (accum64,
  gates, 29 s), and it gave the same result as the 120 s budget on every slow benchmark design.
  Regression: vendor 12,624, corpus, examples and benchmark (area) all byte-identical.

* **2026-11-27** (main session) — Maximum density or maximum performance (user goal: "one can
  either maximize performance or maximize density"). New goal `--optimize density` (`optimize
  density` in the constraints file): fewest macrocells, then fmax, from every strategy within the
  fit time, where the default `area` keeps the first fit and one alternative. The speed goal now
  scans the shuffled cell orders too, and both scans include the 30-term chain as a wider sum
  (`max_products` 15, 20, 25, 30). Measured on the 21 benchmark designs that fit, both mappings
  each: density beats area on 10 (36-bit compare 118 → 98 MCs, 10-bit compare 27 → 25, 20-bit
  and wide compares 54 → 51, `spi` 35 → 34 MCs at 66.7 instead of 55.6 MHz, 20-bit accumulator 31
  → 30 MCs at 62.5 instead of 11 MHz), in at most 55 s (36-bit compare; area 19 s); speed with
  shuffles: 36-bit compare 118 → 98 MCs at the same 32.3 MHz, 40-bit accumulator 64 MCs at 23.8 →
  61 MCs at 100 MHz. Default (area) outputs unchanged: corpus, examples, vendor designs,
  benchmark and 146 refits byte-identical. Tests 63/63 (new `optimize_goals`, density ranking).
* **2026-11-26** (main session) — Missed timing targets rank fits by closeness (F8.7 rule 2,
  user request "at all three levels"): `judge` also returns the worst relative shortfall, and one
  ranking `fit_key` (met, −shortfall, then the goal's order) serves the strategy loop, the
  wide-compare piece forms and `better` across mappings (CLI and plugin). 10-bit registered
  compare on the ATF1502AS: `--fmax 55` / `--fmax 80` now 31 MCs at 52.6 MHz (was 26 MCs at
  41.7 MHz); default and reachable targets unchanged. Corpus (no design sets a target), examples
  and SELFPROGRAMBOARD byte-identical; SELFPROGRAMBOARD with `--fmax 60` or `tpd 8` unchanged
  (52.6 MHz is its fastest fit either way); tests 49/49 (new `missed_targets_rank_by_shortfall`);
  plugin builds.
* **2026-11-26** (main session) — Wide compares from pieces (F9.12, user: "go ahead with
  coarse-level mapping"): `wordmap.rs` builds `$eq/$ne/$lt/$le/$gt/$ge` wider than 8 bits from
  pieces in two forms (XOR nodes + 4-bit pieces, or flat 3-bit pieces); the flow fits both and
  keeps the better. Registered compares: 20 bits now fit the ATF1504AS (54/64) and 34/38 bits the
  ATF1508AS; every fitting size uses 4–20 fewer macrocells than before; all PROVEN. New corpus
  design `cmpwide` (20 bits, TQFP100 parts, PROVEN). Corpus (37), examples, SELFPROGRAMBOARD
  byte-identical (no compare wider than 8 bits), tests 48/48, plugin builds.
* **2026-11-26** (main session) — Typed netlist IR (F9.7 item 1, task #22): `ynet.rs` (serde
  structs for the Yosys JSON schema); the importer, `wordmap` and the flow read it, and the plugin
  fills it straight from RTLIL (`plugin::netlist`; `-check-json` compares typed netlists). No
  `serde_json::Value` walking of the netlist is left. Check: 34 corpus builds + 4 examples
  byte-identical to the previous importer (`.scratch/build_all.sh`, hashes in
  `.scratch/typed-ir/{before,after}/jeds.sha256`; the examples differ only in `Created:`), plugin
  == CLI 34/34 with `-check-json` (`tools/yosys-plugin/check_corpus.sh`), workspace tests 46/46
  (one new: `ynet::tests::reads_the_yosys_schema`).
* **2026-11-25** (main session) — F8.7: SELFPROGRAMBOARD **52.6 MHz** by default (60 MCs; was
  33.3 MHz; WinCUPL + vendor 50 MHz): a capacity strategy with neither foldback signals nor
  toggles (CE functions as macrocell nodes, D flip-flops that doubling pairs), node conversion
  only when the strategy asks, and every capacity strategy fitted with the best kept (MCs, then
  fmax). Proven: BOUNDED 25 + sim vs the Verilog, BOUNDED 22 + sim vs the vendor JED.
  Performance (F9.11): speculative parallel strategies limited to the pending capacity set
  (the first, wider speculation was measured slower), both `--map auto` mappings in parallel
  (CLI Yosys runs and fits; plugin fits). SELFPROGRAMBOARD 26 s → 6.3 s; corpus 396 s → 298 s.

* **2026-11-25** (main session) — Path independence (F9.7): Yosys now runs in the sources'
  common directory and reads them by relative path, so a design gives byte-identical JEDs
  whichever way its path is spelled. `check_corpus.sh` reads the same way in the plugin.
  Strategy knob `fold_one_level` with timing targets; SELFPROGRAMBOARD at `clock CLK 50`
  still misses (one-level runs out of macrocells), documented in F8.7.

* **2026-11-25** (main session) — Tighter integration (F9.9): `--map words` (`wordmap.rs`), `--map
  auto` (default: both mappings fitted, the better kept; in the plugin from one RTLIL with
  `design -save/-load`), a failure-driven strategy loop (`Strategy` struct; capacity failures
  queue the cell-reducing strategies; one post-fit alternative). SELFPROGRAMBOARD fits with
  default options; vblink now 22 MCs / 66.7 MHz by default. Fixed: a parity hang in the fitter's
  collapse (product cap 256; vendor identity unchanged). Timing targets (F8.7) in the
  constraints file and `--optimize`. Vendor comparison on SELFPROGRAMBOARD (F9.10): our fitter on
  CUPL's netlist 60 MCs / 55.6 MHz vs vendor 64 / 50 MHz; our synthesis 60 MCs but 33 MHz.

* **2026-11-25** (main session) — **R4 closed** (F9.8). Toggle recovery now falls back to an
  exact BDD analysis (`biodivine-lib-bdd`) where SOP flattening explodes. New pass
  `opt::factor_wide` turns cells wider than a block's inputs into a shared carry chain. Results:
  counter16 20 → 16 (1502/1508), counter64 70 → 65 / 87 → 65 (fmax 43.5 → 100 MHz on PLCC84);
  corpus 34/34 PROVEN, nothing worse; tests 34/34; equivalence suite all ok. Silicon:
  `vcnt40.v` 36/36 across the 40-bit wrap, read over JTAG. R2's vblink single-level acceptance
  stays unmet (wrap-compare complement), recorded in F9.5.

* **2026-11-24** (main session) — **cxx bridge** (user proposal; F9.7): `atf15xx-yosys`
  replaces the plugin's JSON-text + C-ABI path. Rust drives Yosys (`Pass::call`), reads RTLIL
  as shared structs (JSON-backend-exact bit ids and encoding), fits, and writes `atf15xx_mc` /
  `atf15xx_pin` back onto the design's wires. `-check-json` passes on 34/34 corpus builds and
  on SELFPROGRAMBOARD, and the JEDs are fuse-identical to the CLI's. Found a path dependence
  (Yosys `$`-names carry the source path; identical results need `read_verilog -sv <abs>`).
  Importer: `import_value`, flow: `fit_value` (netlist in memory). Tried stripping directories
  from hidden net names: the corpus stayed identical, but parity still differed by path, because
  the path is also in Yosys's cell names, which order the design. Reverted; F9.7 records the
  real fix (a canonical order).

* **2026-11-24** (main session) — Timing (R5): `atf15xx-sim timing` (F8.5/F8.6), the flow
  writes `<top>.timing.rpt`, prints fmax, and with `--fmax` keeps trying strategies (adding
  wider sums) until one meets it. `vblink`: default 38.5 MHz (fails at 66.6 MHz on silicon, as
  predicted); `--fmax 66.6` picks a 66.7 MHz fit with 22 instead of 31 MCs, which runs on silicon
  (33.5 Hz blink). XOR synthesis (`xor_synthesis` + `xor_split`) on by default.

* **2026-11-24** (main session) — **SELFPROGRAMBOARD Verilog port fits**: 60 of 64 MCs on the
  ATF1504AS-PLCC44 (`--no-toggles --option special_foldback=on`), after the fitter's UIM-aware
  position search (worklog 02). Sim PASS 4000 steps and formal BOUNDED 27 against the Verilog;
  sim PASS and formal BOUNDED against the vendor's hardware-proven JED. Importer fix: bus bit
  names now use the declared range (`input [15:10] A` → `A[10]`…`A[15]`, from Yosys's
  `offset`/`upto`); before, they were numbered from 0 and `A[0]` collided with the port `A0`
  (renamed `A0_1`), which the equivalence harness then compared against the wrong pin. The
  original CUPL declares the field as `A[15:10, 0]`-style non-contiguous bits, hence the port
  split.

* **2026-11-24** (main session) — Dense-design strategies (vendor-style node collapse first when
  cells > macrocells). SELFPROGRAMBOARD Verilog port: 77 → 65 cells (80 → 64 with `--no-toggles`),
  then UIM block A 45 > 40: not yet fitting (the `.tt2` path fits, with block A at 36). Corpus vs
  corpus7: all PROVEN, no new failures; counter64/PLCC84 87 → 70 MCs, counter16/1504 20 → 16,
  spi 36 → 35 (toggle budget, R1).

* **2026-11-24** (main session, from silicon) — `recover_toggles` flattened D with a 64-product
  budget; for a counter with a synchronous wrap (`c == 999999 ? 0 : c + 1`) D contains the
  complement of the compare and exceeds 64 products, so 7 of 20 bits kept Yosys's carry-lookahead
  network (4 array passes: fails at 66.6 MHz on silicon). Budget now 1024: those bits become 1–2
  product T flip-flops (D' 12–26 products, T 1–2), build time 6.4 s → 1.3 s. Corpus (all built-in
  designs, user `blink.v`/`spi_controller_mode0.v`) unchanged: same results and MC counts, all
  PROVEN; workspace 33/33. With `--max-products 15` vblink is single-level and runs at 66.6 MHz.
- **2026-11-24**: **wide functions** (report from the simulator workstream).
  * `Sop::complement()` panicked above 64 signals; a plain 64-bit counter hit it. It now falls
    back to a symbolic Shannon complement and never panics. `Sop::try_complement(max)` is bounded.
  * `fit_design` rejects any cell with more than 40 distinct inputs, the UIM inputs per block
    (`check_support`), with an error naming the cell and its support size, from the flow and the
    fit150x CLIs alike.
  * Root cause: inlining. `opt::MAX_SUPPORT` = 32 bounds `collapse_limited` and the flattened
    analysis views (toggle/enable recovery), so carry chains stay buried nodes. The fitter's
    vendor-style `collapse_comb_nodes` keeps a node whose collapse would exceed 40 inputs.
  * The fitter now places leftover inputs on unused dedicated input pins when the I/O pins run
    out.
  * Result: `tests/designs/counter64.v` (behavioural, enable + sync clear + async reset) fits
    ATF1508AS-PLCC84 (JTAG off, all 64 I/O used) and TQFP100 in 87 MCs: 64 registers + 23 carry
    nodes, 30 T flip-flops.
    * equiv.py `--budget 60`: PROVEN in 2.7 s (dprove).
    * vcompare.py `--budget 60`: SIMULATED 10.8 M cycles + 10 828 state injections, with 64
      register classes matched by name through `counter64.map.json`.
  * Corpus7 (Yosys 0.71) matches corpus6, plus counter64.
  * All oracle corpora are still byte-identical: 2282 / 5170 / 7129 (= 1633+649, 2421+2749,
    2045+5084), and ours-failed is unchanged at 11 / 67 / 69.
- **2026-11-24**: final corpus6 (Results). Every fitting design is PROVEN with the new equiv
  engine, in 9 s in total.
- **2026-11-24**: **`<top>.map.json` / `<stem>.map.json`** (format `atf15xx-map/1`, spec
  F5.4), from `atf15xx-yosys` and `fit150x`. For each cell it gives the netlist name, the source
  (Verilog net) name, the MC/block/node, `invert_fuse`, the storage and the taps; it also lists
  the input pins. Requested for the simulator's register-correspondence engine.
- **2026-11-24**: bounded verification (user direction).
  * Stopped the 3000 s blink PDR run.
  * `corpus.py --eq-timeout` (default 60 s) passes `--timeout`/`--depth 30` to equiv.py and kills
    a check after 2×+60 s (result TIMEOUT).
  * The fitter got `Options::deadline`, and the flow `--fit-time` (default 120 s) bounds all
    strategies.
  * Found that `cost()` complemented wide covers (exponential: mux16 spent minutes there before
    fitting). It now takes the given polarity for > 4 products over > 12 variables. mux16 then
    fits in 0.2 s (18 MCs).
- **2026-11-24**: final corpus4 (Yosys 0.71) and vendor oracle corpus5 (Results).
  * `.tt2` writer: copies for internally read comb outputs (the vendor rejected the output name
    in `.ilb`).
  * `<top>.vendor-cmd` is written for the oracle.
  * `--fit-time` budget added (mux16 strategies took minutes each).
- **2026-11-24**: OE-PT5-in-sum (coordinator request). Scanned 17 193 vendor JEDs with
  `examples/oe_scan.rs` and read the prjbureau PT5 routing table → gated reading [I]
  (02-fuse-map §F2.3.2, rule 13). The fitter now uses code 0 for MCs without an OE whose PT5 is
  in the sum; it emitted the ambiguous combination 5× on rpi-pico/system-controller buried
  registers before. Decode: additive `MacrocellConfig::oe_effective()`; `oe` is unchanged
  (raw). Simulator: its default already gated; only its doc comment changed; `--oe-pt5-ungated`
  unchanged. Regression unchanged.
- **2026-11-24**: CE recovery, MC-cost-aware collapse with a shared-logic product guard, and
  flow strategies (spread pins, shuffled orders, no-cascade). In the fitter: feeders as UIM
  repair candidates, avoidance bounded and soft. `spi_controller_mode0` fits: 48 MCs, PROVEN.
  Gate mapping made the default; `abc -sop` is optional (`--map`).
- **2026-11-24**: mapping study on spi_controller / spi / parity / mux16 (`.scratch/flow/xil/mtry.sh`):

  | mapping | spi_controller | spi | parity | mux16 (1508 PLCC84) |
  |---|---|---|---|---|
  | RTL gates (`synth -noabc`) | 51 cells, no fit (placement) | 36 MCs | 6 | UIM fail |
  | `abc -g` gates | 50 cells, UIM fail | 36 | 6 | UIM fail |
  | `abc -sop -P 4` | 60, no fit | 50 | 11 | 10 |
  | `abc -sop -P 80` | 91, no fit | 42 | 10 | 12 |

  The gate mappings work on Yosys 0.71 and are better except for mux16, where the fitter's UIM
  routing fails. Next: fitter placement.
- **2026-11-24**: the coordinator's targets.
  * `blink.v` fits on 1508/1504 (32 MCs; 27 T flip-flops). Vendor/yosys2tt2 failed it and our
    old path did not fit.
  * `spi_controller_mode0.v`: Yosys failed first (`$_SDFF_PN0_` with init could not be
    legalized under init `x`); init policy changed to `01`. Then the fit failed: 90 cells with
    `abc -sop -P 80`, because ABC duplicates shared logic (shift_edge, load, reset) into every
    bit's SOP.
- **2026-11-24**: corpus run 2/3: all pass except latchsr sim (gold race) and shift32 on 1502.
  Parameter study → `-P 80`.
- **2026-11-24**: corpus run 1: 15/36 pass. Failures:
  * fit: wide covers; parity (16-PT node); a register driving two ports (shift32: importer bug,
    fixed: a port that reads another cell's bit is a copy of its feedback);
  * formal FAIL: twoclk and latchsr (GCLK polarity, fitter fix 1); spi (pin 16, fitter fix 2).

  Added: cover splitting, flattened toggle recovery with CE folding and Q in T, `--init`,
  per-design part lists (`NAME.parts`).
- **2026-11-24**: Yosys image: v0.71 has no Makefile (CMake now); Dockerfile switched to
  `cmake --preset release`. Built.
- **2026-11-24**: crate written (importer, opt, part names, constraints, `.tt2` writer, flow,
  CLI). First run: counter4 PROVEN on 1504.
- **2026-11-24**: workstream started; surveyed the IR, prjbureau prototype and simulator tools.

## Open issues


* **A reference model that knows where the source is undefined** (2026-12-05; log 04 has
  it): a design with `x` don't-cares that the fit uses gets a FAIL from the proof (with a
  note), though the fit is right and the source simulation passes. No test design has one
  for that reason; `default: y = 1'bx;` is common in real state machines.
* **Front end, still to look at** (2026-12-05): `--init invert` and `--init ignore` on
  silicon and in the source simulation; a design in SystemVerilog proper (`always_ff`,
  `logic`, packages: Icarus 12 and Yosys differ in what they take); Yosys versions between
  0.33 and 0.69, which the docs name and nothing runs.
* ~~**Binding output pins during the scan**~~ and ~~**slow failures in the scan**~~: the scan
  is gone (2026-12-03, log 10); the mapper's search has its own costs (log 10).

Gaps for production use:
1. **Placement/UIM routing** is the limit on dense or wide-fan-in designs.
   * The fitter fills blocks in order, and its UIM repair moves one floating cell per retry.
   * The search compensates (since 2026-12-03, spec F11.9): other placements of a fit slower
     than mapped, a price for wide cuts and narrower cuts after a routing failure; without a
     fit, other cell orders and the rescue.
   * ~~Needed: a real placer (fan-in-aware, UIM-checked, e.g. annealing over the
     `node`/`pin` constraints the fitter already honours).~~ Traced 2026-12-04 (log 02,
     `tools/flow/search_lost.py`): what the search lost to the fitter was three rules of the
     existing placement (helpers kept off input pins' macrocells, no repair for a block
     without a foldback host, the second placer's routing failure dropped), now fixed; the
     rest of the list is capacity or inherent to the netlists. No case found that a new
     placer would fit.
2. **Cascade from one neighbour only** (the device's; spec F2): a cover over 30 terms is split
   into buried OR nodes (one extra pass of delay).
3. ~~**Logic optimisation** is greedy~~: the mapper (2026-12-03, log 10) chooses covers by cost
   and delay, with XOR terms, T flip-flops, clock enables, foldbacks and retiming.
4. **Power-up value** unknown on silicon (`--init` is explicit; worklog 04).
5. ~~**Timing**: none~~: static timing, `--fmax` and timing targets since 2026-11-25 (F8.5–F8.7).
6. **Not supported**:
   * memories (Yosys must map them to FFs, which works only for tiny ones);
   * open-drain via attribute only on outputs;
   * `(* KEEP *)` or node-number constraints for buried logic from Verilog;
   * GCLK3/ITD options untested;
   * the BE parts.
7. ~~**Silicon**~~: open-flow JEDs run on the bench (log 06; the periodic check
   `tools/silicon/check.sh`, 19 of 19 on 2026-12-01).
8. **Gold-model race** in `tools/sim/vsplit.py` (simulator workstream): a Verilog latch with reset
   (`always @* if (r) q = 0; else if (le) q = d;`) becomes `if (!(le|r)) … = d & !r` in gold.v.
   iverilog resolves it wrongly when `r` falls (gold 1, source 0); formal is unaffected. Repro:
   corpus `latchsr`, step 3843; `.scratch/flow/latchrace/tb.v` shows the source gives 0.
9. The `.tt2` writer (oracle only) gives combinatorial outputs that are read internally a buried
   copy `<name>_fb`, because CUPL has no name for that feedback.
10. **The Yosys plugin's mapping–placement loop** (F9.7 item 3; the former HANDOFF item 6): re-run
   Yosys passes on a congested block's logic between fit attempts (the cut mapper's capacity
   strategies already re-map after a capacity failure, F4.2a). And a `$__ATF15XX_MC` cell type
   for the write-back that `stat` would count (the write-back itself is done, F9.7 item 4).
11. **Order independence (F9.13), left**: three searches cost ×2.1–2.4 CPU (wall time as before
   on 32 cores; builds run in parallel feel it); `cmpreg` and `cmp6` on the 1504 take one
   macrocell more than `main` did (faster; only the old cut mapper's arbitrary ties kept one node
   fewer); single builds up to 2.5× slower (`acc32` 1508 area 8.9 → 22.6 s: the structural
   placement order alone takes 21.8 s; `mux24` 1502 0.6 → 1.5 s: the structural entry order hands
   the netlist passes netlists that fail slower). The netlist passes are greedy in cell order:
   any canonical order is a different draw. Measured again 2026-12-03 with the mapper (host,
   one build at a time): the slowest RTL builds take 5.6–8.3 s (`acc32` 1508 5.6 s under
   each goal, `acc24` 1504 7.4 s, `counter64` 1508-TQFP100 7.2 s, `add20` 1504 failing in
   8.3 s); no build is near the 30 s mark.

## Artifacts

* `atf15xx-yosys/`: crate, `data/synth_atf15xx.ys`
* `tests/rtl/`: the RTL test designs and their `Makefile`; `atf15xx-tool/tests/rtl.rs` runs them (`cargo test`)
* `docker/yosys/`: pinned Yosys v0.71 image
* `tools/flow/`: `rtl_summary.py` (the table of a `make -C tests/rtl` run), `experiment.py`
* `.scratch/flow/`: corpus runs (`corpus/results.md`), experiments, spi checks, Xilinx designs
  (`xil/`)
* Fitter changes in `atf15xx-fit/src/fit.rs`:
  * GCLK polarity votes;
  * `PtPowerOff` only without PTs;
  * OE code 0 with PT5 in the sum;
  * UIM repair feeders;
  * bounded/soft block avoidance;
  * debug output (`ATF_FIT_DEBUG`).
* `atf15xx-fit/examples/oe_scan.rs`; scans in `.scratch/flow/oe_scan*.tsv`
* `atf15xx-arch/src/decode.rs`: additive `MacrocellConfig::oe_effective()`
* `.scratch/flow/corpus4/` (final table), `.scratch/flow/corpus5/` (vendor oracle),
  `.scratch/flow/xil/` (user Xilinx designs, copies; `out/` = fits and proofs)
