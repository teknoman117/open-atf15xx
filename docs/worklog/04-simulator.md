# 04 — JED simulator and Verilog equivalence checking (`atf15xx-sim`)

## Status

**2026-12-05 (don't-cares)**: the reference model knows where the source is undefined
(`tools/sim/xrail.py`, sim/03 §E1c): a fit that uses an `x` of the source is no longer a
FAIL. Journal 2026-12-05, "don't-cares".

**2026-12-05**: a check that does not go through Yosys: the Verilog source in Icarus Verilog
against the fuse map's model (`tools/sim/srcsim.py`, sim/03 §E1b; the `source:` line of
`equiv.py`). It found an error in the reference model that the flow shared. The model's
flip-flop with set and reset simulates as levels now. Journal 2026-12-05.

**2026-12-02**: the XOR model corrected for T flip-flops after the chip disagreed with a
proven fit (F2.8 row 6a; Journal 2026-12-02).

**2026-11-24**: time-bounded Verilator engine done (`tools/sim/vcompare.py`, also
`equiv.py --sim-engine verilator`; docs/architecture/sim/06-verilator.md). Verilator 5.054 is
built from source in `docker/sim/`. Every stage runs under a hard budget (`--budget`, default
60 s for `vcompare.py` and 600 s for `equiv.py`). There is a register correspondence
(`.map.json`, `.fit` names, signatures) with state injection. ABC `dprove` (signal
correspondence + induction) is the first formal engine. The 64-bit counter and the user's
`blink.v` are PROVEN in about 1 s. Their deliberately broken variants are caught within 30 s
(state injection). A pass/fail guarantee line is printed on every run. Earlier state of this log:
deliverables of the first task complete, power-up investigation done (below).

## Scope and ownership

Covers: decoding an ATF1502AS/1504AS/1508AS `.jed` into a functional model, a cycle-based
simulator, a JED → synthesizable Verilog emitter, and a flow that checks a fitted `.jed` against its
source (Verilog via Yosys, or a `.tt2`) formally and by simulation.

Owns: `atf15xx-sim/`, `tools/sim/`, `docs/architecture/sim/`, `docker/sim/`,
`.scratch/sim/`, this log, and the `sim/` section of `tools/README.md`.
Uses read-only: `atf15xx_arch::decode` and the device database, the fuse semantics in
`docs/architecture/fitter/02-fuse-map.md` §F2.8, `tools/sim/jedsim.py` as the reference
behaviour, `fit150x` binaries, and `tools/prjbureau/` for the Verilog → `.tt2` prototype.
Must not edit: `atf15xx-arch`, `atf15xx-fit`, `fit150x`,
`docs/architecture/fitter/`, `tools/sim/jedsim.py`, `external/prjbureau`, existing Docker files.
Problems found in those go to *Open issues* and `.scratch/sim/NOTES.md`.

## Results

All commands run from the repository root; `tools/sim/run.sh` = the `open-atf150x-sim` container.

### Self-checks of the model and emitter

| check | result | command |
|---|---|---|
| Rust simulator vs `jedsim.py`, 95 corpus JEDs (1502/1504/1508), burst stimulus, 1000 steps | 95/95 MATCH | `tools/sim/run.sh python3 tools/sim/xcheck_jedsim.py --corpus --steps 1000` |
| same, single-change stimulus | 95/95 MATCH | `... --corpus --single --steps 1000` |
| same, user vendor JEDs, 5 seeds × 3000 single-change steps | 6/6 MATCH up to the first combinational-loop or invalid-jedsim step (§M6) | `... --single --seed S --steps 3000 --device D .scratch/sim/user/*.jed` |
| emitted Verilog (iverilog) vs Rust simulator, 95 corpus JEDs × 600 steps | 95/95 PASS | `tools/sim/run.sh python3 tools/sim/cosim.py --corpus --steps 600` |
| same, 6 user vendor JEDs × 3000 steps | 6/6 PASS | `tools/sim/run.sh python3 tools/sim/cosim.py --steps 3000 --device D X.jed` |
| crate tests | 5/5; `cargo test --workspace` green | `docker/run.sh cargo test --workspace` |
| corrupted JED (one PT fuse of `spi` flipped) | caught: formal FAIL in 1 step + VCD, simulation FAIL at step 43; `atf15xx-sim compare` FAIL (473 mismatches) | `equiv.py .scratch/sim/t/spi_bad.jed --device P1504C44 --tt2 spi.tt2 --fit spi.fit` |
| mutation test, our `counter` JED vs Verilog, 25 model-visible single-fuse mutants | 10 caught (7 by both, 3 by formal only), 15 proven benign (spot-checked: x∧¬x PTs, always-1 foldback literal, unused GOE), 0 inconsistent | `tools/sim/run.sh python3 tools/sim/mutate.py .scratch/sim/ours/counter.jed --device P1504C44 -n 25 --verilog .scratch/prjbureau-explore/flow/counter.v --top top --fit .scratch/sim/ours/counter.fit` |

### Equivalence: fitted JED vs source

PROVEN = ABC PDR, unbounded; BOUNDED n = no difference in n steps (sat, for designs with a
combinational loop through their own pins); sim = 4000 random single-change steps. Power-up 0
unless stated.

| design (device) | source | vendor JED | our fitter's JED | constraint |
|---|---|---|---|---|
| `spi` (P1504C44) | `.tt2` | PROVEN, sim PASS | PROVEN, sim PASS | — |
| `rpi-pico-8088` (P1504C44) | `.tt2` | PROVEN, sim PASS (with OE-PT5 gating; FAIL on pin 11 without, see Decisions) | PROVEN, sim PASS | — |
| `input` (P1504C44) | `.tt2` | BOUNDED 20, sim PASS | BOUNDED 20, sim PASS | `not (p41 and p44)` (ALE ∧ RD would oscillate) |
| `motioncontroller` (P1504C44) | `.tt2` | BOUNDED 20, sim PASS | BOUNDED 20, sim PASS (2026-11-29; fit failed until 2026-11-24) | `not (p41 and not p44)` |
| `system-controller` (P1508C84) | `.tt2` | BOUNDED 12, sim PASS; FAIL without the constraint (bistable bus loop, Journal) | BOUNDED 12, sim PASS | `not ((p84 == 0 or p80 == 0) and p2 == 0)` (RD/CODE ∧ WR) |
| `shift-register` (P1508C84, CUPL-compiled in `.scratch/user2`) | `.tt2` | **FAIL**: drives open-collector outputs high (pins 4, 10, 11, …), the vendor's truncated `-open_collector` list (known, worklog 02) | PROVEN, sim PASS | — |
| `blink` (P1504C44, CUPL) | `.tt2` | BOUNDED 40, sim PASS | PROVEN (sat induction), sim PASS | — |
| `blink` (P1508C84, CUPL) | `.tt2` | BOUNDED 40, sim PASS | PROVEN (sat induction), sim PASS | — |
| prototype `counter` (P1502C44 / P1504C44 / P1508C84) | Verilog | **FAIL** (pin-feedback bug); PROVEN with `oe` = 1 (pin 44 / 5 / 84) | PROVEN, sim PASS (all three) | — |
| prototype `mix` (P1504C44) | Verilog | **FAIL** (same, via `bus1`); PROVEN with `dir` = 1 | PROVEN, sim PASS | — |
| user `blink.v` (xilinx dir; P1508C84 via `yosys2tt2`) | Verilog | **FAIL**: logic differs, not a power-up question (Journal) | fit fails (`counter10: 11 product terms do not fit`) | — |
| user `spi_controller_mode0.v` (P1504C44) | Verilog | **FAIL**: pin-feedback bug on `spi_out` (Journal); also FAIL vs its own `.tt2` (jedsim agrees) | fit fails (`no free macrocell for node shift_in0`) | after-reset check: `--init free --reset p9=0:6 --reset-clock 43` |
| intermediate `.tt2` of `blink.v` (yosys2tt2) | Verilog | — | — | BOUNDED 30 (synthesis + `yosys2tt2.py` look correct) |

Power-up evidence (`--power-up fuse` = registers start at their `Invert` fuse, prjbureau's `reset`):

| JED vs source | power-up 0 | power-up fuse |
|---|---|---|
| `spi` vendor / ours | PROVEN / PROVEN | **FAIL** (29 steps) / PROVEN |
| `rpi-pico-8088` vendor / ours | PROVEN / PROVEN | **FAIL** / **FAIL** |
| `blink` 1504, 1508 vendor (CUPL) | BOUNDED 40 | BOUNDED 40 |
| `shift-register` ours, prototype `counter` (vendor with `oe`=1, ours), `mix` ours | PROVEN | PROVEN |

Commands:
* `tools/sim/run_designs.sh` (user designs, both fitters; log `.scratch/sim/run_designs.log`);
* prototypes: `tools/sim/run.sh sh .scratch/sim/proto.sh` (log `.scratch/sim/proto.log`), e.g.
  `check_design.py .scratch/prjbureau-explore/flow/ATF1502AS/counter --verilog .scratch/prjbureau-explore/flow/counter.v --top top`;
* user Verilog: `verilog_flow.py .scratch/sim/verilog/X.v --top X --device D --pin clk=N` (ours),
  vendor fit with `docker/prjbureau/run.sh tools/fuzzers/common/fit.sh fit150x X.tt2 -device D -preassign keep`
  in `.scratch/sim/vflow/X/vendor/`, then
  `equiv.py X.jed --device D --verilog X.v --top X --fit X.fit`;
* power-up: `tools/sim/run.sh sh .scratch/sim/pu_real.sh` (log `.scratch/sim/pu_real.log`).

### Time-bounded engines (2026-11-24, `tools/sim/tests/run_tests.sh 60`)

Budget 60 s per check (wall time includes about 1 s of container start). Deep-state designs on
the ATF1508AS; source = Verilog.

| check | engine | result | wall |
|---|---|---|---|
| `counter64` (64-bit counter, open flow, 69 MCs) | equiv `--sim-engine verilator` | PROVEN (dprove) + simulation | 13 s |
| `counter64` broken (MC13 PT1 drops `c[60]`: wrong only near 2^62) | equiv | FAIL (Verilator, from injected state, pin 6, 290 injections) | 31 s |
| `counter64` | vcompare | SIMULATED 1.7·10⁷ cycles + 16 959 injections (time budget) | 60 s |
| `counter64` broken | vcompare | FAIL at step 289 131 | 13 s |
| user `blink.v` (28-bit, open flow) | equiv | PROVEN (dprove) | 12 s |
| `blink.v` broken (MC63 PT1 drops `counter[26]`) | equiv | FAIL (injection) | 30 s |
| `blink.v` vendor fit | vcompare | FAIL at step 0 (power-up; the logic differs too, Journal) | 9 s |
| `spi` vendor (`.tt2`, `.fit` names + 1 signature match) | vcompare | SIMULATED 1.9·10⁷ cycles + 19 006 injections | 60 s |
| corrupted `spi` | equiv | FAIL | 13 s |
| `mix` (tri-state bus, ours) | equiv | PROVEN | 12 s |
| `mix` vendor (pin-feedback bug) | equiv | FAIL | 11 s |
| `input` (combinational loop, `--assume`) | equiv | BOUNDED 12 + SIMULATED 1.3·10⁷ cycles + 13 281 injections | 60 s |
| the Verilog source in Icarus Verilog against every fit of the RTL tests (dev image, three goals; 2026-12-05) | 189 runs, 187 fits: `source: PASS` for every fit under each goal (561 checks); two designs with a stimulus constraint (`latchsr`, `setdom`: `--source-assume 'not (s and r)'`) | `equiv.py ... --verilog X.v` (`source:` line; `tools/sim/srcsim.py`) |

Before: the open flow's `blink.v` reached only BOUNDED 40 in 300 s with PDR. Default-engine
regression (iverilog, no options): `spi` and `rpi-pico-8088` vendor PROVEN in 1.3 s each, the
prototype vendor `counter` FAIL (pin-feedback bug), our `counter` PROVEN in 0.8 s.
Verilator vs the Rust simulator (`cosim.py --engine verilator`): the 95 corpus JEDs and the user
JEDs PASS with two-phase latch evaluation (before it, `input` and `motioncontroller` differed:
latch→flip-flop race, see Decisions).

## Evidence levels

The model inherits its evidence levels from §F2.8 of the fuse-map spec
(`docs/architecture/sim/01-model.md` §M3 lists them per rule). Every rule whose level there is
*inferred*, or where the reading here departs from `decode.rs`, is a configurable option.
Results above are *oracle-backed* to the degree that the model is: the model agrees with jedsim
(validated against vendor `.tt2` files), and the vendor JEDs of 5 real designs prove or bound
equivalent to their `.tt2`.

## Decisions

- **2026-11-24: Formal engine order: ABC `dprove`, then `pdr`, then `bmc3`.** `dprove` computes a
  signal correspondence between the two designs (`scorr`) and proves the miter by induction over
  it. It is the correspondence-based induction the task asked for, with the correspondence found
  automatically, so it also works for vendor fits without names. 28-bit `blink.v`: 0.06 s, where
  PDR had timed out at 300 s. When dprove cannot close the proof, the time goes to the Verilator
  engine and then to PDR/BMC (`equiv.py --sim-engine verilator` stages them in this order).
- **2026-11-24: State injection uses an explicit correspondence**: `.map.json` (primary, our
  fitters), else `.fit` names, else simulation signatures, checked by a calibration run. It is
  applied only when complete. Injected states mix uniform, mostly-ones and mostly-zeros values.
  With uniform states the broken 64-bit counter was not caught in 60 s (its trigger needs a run of
  14 ones); with the mix it is caught after 290 injections. A FAIL from an injected state is
  reported as such (it could involve an unreachable state).
- **2026-11-24: Verilator evaluates each step in two phases** (inputs with latches held, then
  latches open), via a `latch_hold` term added to generated latches (JED model, `.tt2` gold). This
  is the Rust model's step order. Without it Verilator lets a flip-flop sample a latch that opens
  on the same clock edge (`input`: `INPUT_LATCH.LE = CLK`, `INPUT_SYNC.D = INPUT_LATCH` on `CLK`),
  unlike hardware, iverilog (nonblocking latch) and clk2fflogic. Latches of a Verilog source
  (`vsplit.py`) keep Verilator's ordering, which is the source's own Verilog race.
- **2026-11-24: Verilator from source, pinned**: `v5.054` (tag object 76d93f46, commit
  `bbb60a403932a9f695cb6ff001ceb73de6ad9234`, checked in the Dockerfile), the latest release on
  2026-11-24, replacing Ubuntu's 5.020.
- **2026-11-24: Power-up is an explicit, configurable part of every check.**
  * The JED side is set by `--power-up 0|1|fuse` (model). Default 0. `fuse` = each register
    starts at its `Invert` fuse, which prjbureau documents as the shared `reset` ("power-on reset
    value") fuse.
  * The source side is set by `--init zero|free` (zero: registers without an initial value
    start at 0), with `--reset pN=V:K` / `--reset-clock N` for after-reset checks.
  * Every formal FAIL gets a power-up diagnosis: SAT over the counterexample's inputs with both
    initial states free. "No initial state makes the pins equal" means the difference is not a
    power-up question.
  * Evidence for the default 0 [I]: the vendor JEDs of `spi` and `rpi-pico-8088` are PROVEN
    equal to their `.tt2` under 0 and FAIL under `fuse` (CUPL semantics are 0). Since the vendor
    may ignore power-up, this does not exclude `fuse` in silicon. The datasheet and prjbureau hint
    at `fuse` [P]. A silicon power-on test is needed (Open issues).
- **2026-11-24: OE code 7 with PT5 steered into the sum enables nothing** (option
  `oe_pt5_needs_mux`, default on; `--oe-pt5-ungated` restores decode.rs). The spec (§F2.3.2)
  defines code 7 + `Pt5Func` = 0 only for `Pt5Mux` = 1. With the decode reading, the vendor
  `rpi-pico-8088` JED drives pin 11 (MC3, a cascade lender whose PT5 is in the sum) when
  `fb_4 ∧ pad_17 ∧ fb_7`, though the design never uses pin 11 (formal FAIL, 4-step cex,
  `.scratch/sim/equiv/rpi-pico-8088/`). With gating, it is PROVEN. This matches rule 11 (PT3/PT5
  in the sum give 0 to AR/AP) and the vendor writing code 7 on buried cells. [I]
- **2026-11-24: A step settles with latches held, then flip-flops load, then latches open.**
  This is the latch clock-to-output delay: a flip-flop fed by a latch on the same clock gets the
  pre-edge value, and the emitter uses non-blocking latch assignments for the same reason.
  Asynchronous reset/preset and open latches are levels inside the settle (fixpoint), not
  one-shot updates. Earlier variants matched jedsim on the corpus but differed on
  `rpi-pico-8088`, `input` and `motioncontroller`. Investigation showed that the remaining
  differences are jedsim artefacts (Journal), not model questions.
- **2026-11-24: Formal engine = Yosys `clk2fflogic` + AIGER + ABC `pdr`** (unbounded), BMC
  (`bmc3`) when PDR times out, Yosys `sat -tempinduct` for netlists with combinational loops. This
  replaces the plan of `miter -equiv` + `sat -tempinduct` for everything: plain induction cannot
  prove sequential equivalence of differently structured netlists, and PDR can (spi: 7.7 s). The
  miter is our own Verilog (`equiv.py`), because gold and gate have different port sets.
  SymbiYosys is not packaged in Ubuntu 24.04 and is not needed.
- **2026-11-24: Every source becomes Verilog with the split pin interface**: `.tt2` → `tt2v.py`,
  Verilog → `vsplit.py` (Yosys `tribuf -logic` + JSON rewrite), JED → emitter. One engine then
  serves CUPL, Verilog and JED-vs-JED checks, and needs no Python `.tt2` simulator
  (jedsim's `Golden` refuses XOR designs).
- **2026-11-24: A pin the source does not drive must not be driven by the JED** (compared as
  "oe = 0"); `--ignore-pin` exempts a pin. Bus contention is a real failure.
- **2026-11-24: Comparisons between independent models use single-change stimulus**; inputs
  changing in the same step are unordered (as in hardware), so burst stimulus can legitimately
  differ in zero-delay simulators.
- **2026-11-24: The crate has its own JEDEC reader** (`parse_jed`) and derives "clock tied high"
  from the raw bits, so that it does not depend on `atf15xx-fit` or on decode API churn.
- **2026-11-23: Model semantics follow `tools/sim/jedsim.py` where it differs from the prose
  in `decode.rs`** (cascade needs a PT in MC−1; a lender with PTs uses its own sum); both are
  options (`cascade_requires_pts`, `lender_a_is_one`).
- **2026-11-23: Uncertain semantics are options**: reset-vs-preset priority (reset wins [I]),
  power-up value (0 [I]), idle MCs hold their register (jedsim).

## Journal

* **2026-12-05, don't-cares** (the user: "fix the don't-care false FAIL. datasheet says all
  registers reset to 0 at power-on via POR") — **A reference model that knows where it is
  undefined** (sim/03 §E1c).
  * *The problem* (this morning's open issue): gold took every `x` as 0, the flow takes it
    as whatever is cheapest, and the proof compared the two.
  * *What the user's remark settled.* If registers could start undefined, "undefined" would
    be a property of the state from the first step and of everything after it. They are
    initialised by the power-on reset, so the only source of an undefined value is an `x`
    in the logic, and a rail for "depends on an x" can start at 0. (sim/01 §M7 has the
    statement; the datasheet sentence quoted there says "initialized" without the value,
    and the rail needs only the reset.)
  * *How.* The model as fine gates (`techmap; dfflegalize`, no `opt`), and `xrail.py`: a net
    `u(n)` per net by three-valued logic, a second storage element per register and latch,
    an output `pN_x` per pin. The miter masks the pin's mismatch with it; iverilog writes X;
    the Verilator top shows the fuse map's value as the source's there. `setundef -zero`
    moved behind the tri-state rewrite for every design (the `x` have to survive it).
  * *Mistake:* in the Verilator top the masked pins lost the fuse map's side of the
    comparison (a `continue` too early): the first run said "source 0 jed Z" at step 0 for
    a pin that is always driven.
  * *Surprise:* 23 runs of the tests have `x` bits after elaboration with no `x` in their
    source (counters, the UART, the timer): the multiplexer branch a register never loads
    once Yosys has made the condition its enable. They were harmless as 0 and are harmless
    masked; no sample of theirs is ever skipped.
  * *Checks.* `tests/rtl/dontcare.v`: PROVEN under each goal (FAIL before, like `b_dc`).
    The iverilog simulation of gold skips 2852 of 24,000 samples, and the source simulation,
    which gets "undefined" from Icarus's four values on the untouched source, leaves out
    the same 2852. The same fit against a source changed in a defined case: formal FAIL in
    one step, simulation FAIL at step 69. Single-fuse mutants (`mutate.py`, 24 whose equations change): 4 FAIL in formal and
    simulation, 20 PROVEN equal, each looked at: 9 program an unused product term, 5 an
    unused resource (another macrocell's cascade or output enable, a global enable or clock
    multiplexer, PT4's function on a combinational cell), 6 change a product term that is
    active only in an open case (`s` = 3, state 3: the fit's own choice for the `x`).
    Targeted (`make_broken.py`, a literal dropped from a product term of each of the six
    used macrocells, three seeds): 15 of 18 FAIL; the 3 PROVEN are again terms of state 3.
    (`mutate.py` counted no mutant as "proven benign" under the Verilator engine, whose
    status is SIMULATED, not PASS: fixed.) Dev image, three
    goals: 190 runs, 188 fits, all PROVEN and source PASS; baselines unchanged; the suite's
    time unchanged (93, 166 and 173 s).
  * *Dead end* (recorded this morning): Yosys's `xprop`, which aborts on a latch in 0.69.
  ```
  python3 tools/sim/equiv.py out/dontcare.jed --device P1504C44 --verilog tests/rtl/dontcare.v --top dontcare --fit out/dontcare.fit
  python3 tools/sim/mutate.py out/dontcare.jed --device P1504C44 --verilog tests/rtl/dontcare.v --top dontcare --fit out/dontcare.fit -n 24 --seed 3
  ```

* **2026-12-05** — **The source itself, simulated** (sim/03 §E1b; log 05 has the flow's side).
  * *Why.* `gold.v` is Yosys's reading of the source, and the flow starts from Yosys: on
    2026-12-04 a `'z` in a `case` was lost by both in the same way, and only the density
    goal's other mapping gave it away.
  * *How.* `srcsim.py`: the source files in Icarus Verilog 12.0 next to `atf15xx-sim
    verilog`'s model, the simulation's stimulus. Pins by strength: outputs and inouts carry
    the stimulus weakly, `%v` tells driven (St) from released (We, HiZ) and from a conflict
    (StX). Three things had to be settled in a first experiment: strengths pass through
    module ports; an initialiser on a testbench variable is an event under `-g2005` and not
    under `-g2012` (so the inputs are assigned in an `initial` block: the X to 0 kick runs
    the `always @*` blocks, which otherwise wait for a first change); that kick is a falling
    edge, so a register on a falling clock loads at time 0.
  * *Power-up* took the longest. Verilog cannot say "registers 0, pins steady, no edge":
    zeroing every variable makes combinational ones stale (their blocks do not run again),
    and zeroing none leaves X in the state for good. So the flip-flops are named from the
    elaboration (cells with Q and CLK in `vsplit_pre.json`, names only), given the value
    Icarus has for them before anything runs (a first run with the inputs left X) or 0,
    after the kick, unless an asynchronous control is asserted, and again until nothing
    changes. *Mistake:* the first version looked the variables up under the wrong scope,
    found no flip-flop in any design, and 168 of 176 runs passed, most on samples that were
    all X. The line now gives the defined samples over the pins the source has: 162 runs are
    fully defined; the others are tri-state conflicts (`iobus2`: 38 %), a latch before it
    opens, a memory before it is written.
  * *What it found* is in log 05: `assign y = io;`. `vsplit.py` now keeps plain assignments
    as cells through elaboration, as the flow does, and derives their tri-state value
    itself.
  * *What Verilog does otherwise than synthesis.* A flip-flop with asynchronous set and
    reset (`latchsr`, `setdom`): the source's block does not run when the winner is released
    while the other is held. That is the source's simulation, not an error: `--source-assume
    'not (s and r)'`, a constraint on this stimulus alone, over port names.
  * **The fuse map's model had the same weakness** (sim/02): `setdom`, set-dominant, was
    PROVEN and failed both simulations. Set and reset change in one step there (reset is
    `r & !s`), the model's block ran on the rising set and saw the old reset. Icarus now
    gets a second block for the release of the first control. The formal flow reads levels.
  * *The reference model, three more cases* (the boundary designs): an inout that nothing
    drives is an input (it was an output of an undriven net, and the proof stopped); an
    output that nothing drives is driven low, as the flow builds it, and left out of the
    source simulation with a note (high impedance in Verilog); `x` don't-cares are counted
    and named in a note, since gold takes them as 0 (open issue).
  * *Dead end:* Yosys's `xprop` for a reference model that knows where it is undefined. It
    encodes X in two-valued logic and gives every output a mask, which is what the miter
    needs. Yosys 0.69 aborts in it on a design with a latch (`std::out_of_range`).
  ```
  python3 tools/sim/equiv.py X.jed --device D --verilog X.v --top X --fit X.fit [--source-sim on|off] [--source-assume EXPR]
  ```

* **2026-12-04** — **The Verilog reference model's tri-states** (sim/03 §E1a; log 05 has the
  flow's side). `vsplit.py` no longer uses Yosys's `tribuf -logic` (which gives a `'z` behind
  a multiplexer a driven value, and whose merged drivers are a `parallel_case` function that
  stops the simulation when two are on): it derives (enable, data, conflict) of every
  tri-state net itself. New output `no_conflict` where a conflict is possible: assumed by
  the formal miter, noted in the report. A design without registers under such an assumption
  left only the harness's registers in the miter, and ABC's `dprove` answered UNSATISFIABLE,
  which the harness took only for register-free miters: it now asks ABC's sequential cleanup
  whether any register is left (PROVEN "depends on no register"). An input that the design
  reads but the fit does not place is an error (it was left at 0, which hid a dropped
  tri-state driver from the simulation).

* **2026-12-03** (branch `fitter-next`; the user: keep going on the open issues) — **False
  paths through pins** (spec F8.5 item 3a). `tribus` (an 8-bit bus: registers driven onto it
  on `rd & !wr`, loaded from it on `wr`) was reported at 43.5 MHz against the mapper's 10 ns:
  every register's worst path went register → pin → pad → register, which needs the pin
  driven and the register loading in the same cycle, never the case. The analysis now asks,
  per register and per enabled output pin it reads, whether any assignment makes the
  output's enable 1, the register's clock enable 1, and its next value depend on the pin
  (decision diagrams over the UIM signals, combinatorial feedbacks two levels deep, anything
  else free); if none does, that path is not timed and the report lists it. `tribus` on the
  ATF1508AS 43.5 → 100 MHz; the vendor's `voecnt` image (log 06), which does read its own
  register through the pin while driving it, keeps its 15 ns. The RTL tests' fuse maps are
  unchanged (165 of 165, host). Tests `atf15xx-sim/tests/false_paths.rs`, built in the
  configuration text form.

* **2026-12-02** (branch `fitter-next`; the user: go after the recorded open issues) — **Two
  open issues of the equivalence check closed** (sim spec 02 V3).
  * *`latchsr`: the formal check ended in a Yosys ERROR* (open since 2026-12-01). Traced by
    running the formal script step by step and counting undefined constants: none before
    `clk2fflogic`, four after. For a storage element with a set and a clear, `clk2fflogic`
    (Yosys 0.69 and 0.71) writes an undefined value for both asserted at once, a multiplexer
    with a constant x that `write_aiger` then refuses. Verilog's `if (r) … else if (s)` and
    the fuse map's model both give the clear priority, and `proc` builds set and clear so
    that both are never asserted: the x is on a branch never taken. `equiv.py` now sets only
    those constants to 0 (`setundef -zero c:$auto$clk2fflogic*`); an x of the design's own is
    still refused. `latchsr` on the ATF1502AS: PROVEN in 11 s. Negative control, a reset or
    preset fuse of the fit flipped (`GclrMux` of two macrocells, `Pt5Mux` of one): FAIL each
    time. The three `latchsr` runs of the RTL tests pass again.
  * *`vedges`: proven, and failing its simulation at step 0* (open since the bench designs
    joined the RTL tests). The emitter wrote a flip-flop on an inverted global clock network as
    `posedge` of a wire that is the pin's complement. Verilator starts every net at 0, so that
    wire rises in the first evaluation; iverilog starts the pin at X, so the source's
    `negedge pin` fires instead. Now the flip-flop is written `negedge` of the network's
    source: both models see the same net and edge, which settles Verilator. In iverilog the
    X → 0 of the pin at time 0 loads the source's falling-edge register once, while the
    testbench already set the fuse map's registers back after that moment; it now does the
    same for the source's registers that load on a falling edge and have no asynchronous
    control (`equiv.py: negedge_regs`). `vedges` passes with simulation in both engines
    (`--no-sim` removed from `tests/rtl/Makefile`).
  ```
  python3 tools/sim/equiv.py out/latchsr.jed --device P1502C44 --verilog tests/rtl/latchsr.v \
      --top latchsr --fit out/latchsr.fit --budget 60
  cargo test --release -p atf15xx-tool --test rtl -- --ignored latchsr vedges
  ```

* **2026-12-02** (branch `fitter-next`) — **The XOR of a T flip-flop: Q has the input PT2
  would take** (spec F2.8 row 6a, sim spec 01 row 4; silicon, log 06). Both simulators
  (`sim.rs`, the Verilog emitter) computed `x` by row 6 and then `D = x ⊕ Q` for a T
  flip-flop, so a T flip-flop with `Pt2Mux` = 1 toggled on `sum ⊕ pt2`. The chip toggles on
  `sum ⊕ Invert`: PT2 is not on the XOR at all. Changed in `sim.rs`, `verilog.rs` and the
  timing analysis (`timing.rs`: PT2's arrival no longer counts for a T flip-flop). A lender
  (`CasMux` = 1) was already right (`x = P ⊕ Invert`). The emitted Verilog is unchanged for
  every macrocell that is not a T flip-flop with `Pt2Mux` = 1. Test
  `atf15xx-fit/tests/tff_xor.rs::simulator_matches_the_chip_for_a_t_flip_flop`: the bench's
  design with MC16 patched to all 8 fuse combinations, against the chip's table; it fails
  with the old model. What this means for the guarantee levels: PROVEN was and is "equal to
  the model"; 15 of 161 RTL runs per goal were PROVEN and wrong on the chip (log 06).

* **2026-12-02** (branch `fitter-next`) — **Timing: a pad the device drives is not an outside
  input** (spec F8.5 item 2, F8.4.1).
  Found while reading the 64-bit counter's timing report for the fitter work: its carry path
  (63 register outputs → a buried AND node → the upper T inputs) was listed under *input setup*
  as "pad of MC128 → q40, 2 UIM passes", and fmax was 100 MHz. The fitter routes an
  always-enabled output's feedback through its pad, as the vendor does, and `timing.rs` launched
  paths from a pad only as an outside input. So every register read back through its pin was
  missing from the register-to-register paths.
  Fix: a pad driven by its macrocell carries that macrocell's output plus tOD (by slew) plus
  tIO; a pad whose output enable is not always on is also an outside input.
  Effect on the reports (the 141 area fits of the day, re-timed): 40 change, e.g. `counter64`
  100 → 43.5 MHz, `counter16` 100 → 66.7, `quadpos` 100 → 27.8, `fifo_ctl` 100 → 43.5, `tribus`
  100 → 43.5, `crc16` 55.6 → 43.5; `fsm`, `parity`, `twoclk` had "no register-to-register
  path" and have one (62.5–66.7 MHz). **Every fmax in the logs before this date is too high
  for designs whose output registers feed logic.**
  Checked against the vendor's own model: its `.vo` for an 8-bit counter takes the feedback
  from the register's Q before the `TRI` cell (tIN + tUIM), although its fuses select the pad
  (F8.4.1). Evidence for our figure: inferred (datasheet model and fuse semantics).
  The fitter's side (routing the feedback instead): log 02, the same date.

- **2026-11-30** (branch `inv-yosys069`) — **The "blink register conflict" with Yosys 0.69 was the
  test, not the harness or the names.** `run_tests.sh` broke a macrocell by number (`--mc 63`),
  which holds `counter26` in the 0.71 fit (a fault only reachable ~2^26 cycles from power-up,
  which state injection finds) but `counter12` in the 0.69 fit (placement differs). The broken
  `counter12` and the `counter13` it carries into diverge from the source during the calibration
  run (steps 12282 and 12314), `vcompare` counted them as "name conflicts" and disabled injection,
  and the outputs (`leds = ~counter[27:24]`) only differ after ~2^24 cycles: BOUNDED 40 +
  SIMULATED within 60 s instead of FAIL. The unbroken 0.69 `blink` has 0 conflicts (28 classes,
  injection on) and its map's names are right (simulated). Fixes: `make_broken.py --name REG
  --map MAP.json` breaks a register by its name (the test now breaks `counter26` and `top2`,
  whatever the placement); on the 0.69 build it then FAILs from an injected state after 6
  injections, as designed. `vcompare` now names the registers that diverge from the source in
  the calibration run and the step (`registers that diverge …: counter12 at step 12282, …`)
  instead of only counting conflicts.

- **2026-11-30** (branch `retire-wrappers`) — The harness without its image. `tools/sim/run.sh`
  and the sim image are retired: the tools run on the host's Yosys and iverilog or Verilator, or
  in the dev image (root `Dockerfile`, target `dev`, the same pinned versions as before:
  Yosys 0.71, Verilator 5.054). Changes: `equiv.py --sim-engine` defaults to iverilog when it is
  installed, else Verilator; `vsplit.py` elaborates with the `PATH`'s Yosys (the old image had a
  separate pinned one at `/opt/yosys-elab`); `run_tests.sh` reports a check whose inputs are
  absent as `skip` (the recorded vendor fits come from `run_designs.sh` and are in no checkout
  today). Found on the way: (1) the old image ran formal with Ubuntu's Yosys 0.33, and with
  Yosys 0.69 and 0.71 the purely combinational designs (`voe1`, `fold4`) were only BOUNDED 0:
  their miter has no latches, newer ABC's `dprove` answers `UNSATISFIABLE` and PDR and BMC refuse
  combinational networks; `equiv.py` now takes `UNSATISFIABLE` as a proof when the miter has no
  latches (AIGER header): both PROVEN, and a `fold3` with one literal dropped (`make_broken.py`)
  FAILs with a 1-step counterexample. (2) With Yosys 0.69 (host), `blink`'s broken variant is
  BOUNDED 40 + SIMULATED within 60 s instead of FAIL: `vcompare`'s register correspondence for
  the 0.69-built JED has 2 conflicts, so no state is injected (the map's names are right:
  simulating 40 edges, every named counter bit counts; the 0.71-built JED matches); in the dev
  image the suite's six runnable checks are all `ok`. Open: the conflict with 0.69 builds.
  (3) `05-harness.md` held a second, older copy of itself (from a 2026-11-29 edit), removed.

- **2026-11-29** (branch `coverage`) — Harness fixes found while checking the Verilog port of
  `motioncontroller` (`examples/motioncontroller`); each made a correct JED fail:
  1. *Tri-states lost in the gold*: `vsplit.py` ran `proc` before `tribuf`, and `proc`'s
     `opt_expr` folds a constant-`z` mux arm (the same bug as in the flow, log 05): the gold drove
     the data bus always. `tribuf` now runs first.
  2. *Latch with reset as a racing mux*: Yosys 0.33 (the sim image) elaborates
     `if (r) q = 0; else if (e) q = d;` as a plain `$dlatch` (enable r|e) with the reset as a mux
     on D, which captures D when r and e fall together; 0.71 infers `$adlatch`. The sim image now
     carries the flow's pinned Yosys 0.71 (`/opt/yosys-elab`, copied from `open-atf150x-yosys`) and
     `vsplit.py` elaborates with it, as atf15xx-yosys does; formal stays on 0.33.
  3. *Latch ordering*: gold latches were blocking, so a flip-flop clocked by the edge that opens a
     latch could see its new value; they are non-blocking now, like the JED emitter's
     (docs/architecture/sim/06-verilator.md).
  4. *Open latches at time zero*: `always @*` waits for its first input change, so a latch open
     from the start (the vendor's `global_fold` node, enable tied high) showed its initial value.
     The emitter and `vsplit.py` add an `initial #0` evaluation (Icarus only, `__ICARUS__`: Yosys
     rejects it, Verilator evaluates at time zero itself), and the `--init free` testbench no
     longer forces latches that are open.
  Also: `--acf` and `LOC`/`PIN`/`CHIP_PIN` attributes as pin sources (a `--fit` placement that
  contradicts them is an error). Regression: `tools/sim/run_designs.sh` (spi, rpi-pico-8088,
  input, motioncontroller, system-controller; vendor and ours): same verdicts as recorded
  (PROVEN ×4, BOUNDED 20 ×4, BOUNDED 12 ×2); the motioncontroller port: every pairing of {our
  JED, the vendor's} × {Verilog, `.tt2`} × {power-up 0, free + reset} BOUNDED 20, sim PASS.
  `tools/sim/tests/run_tests.sh 60`: 8 of 12 ok (counter64 ×4, blink ×2, spi-vendor,
  input-loop-assume, every broken variant caught); the other 4 lack their inputs since `.scratch/`
  was lost (the vendor fit of blink's `.tt2`, the corrupted `spi_bad.jed`, the `mix` fits of the
  prjbureau exploration), not a verdict. Found by it: `vcompare.py` had no `--acf` and crashed in
  the shared `build_gold`; fixed.

- **2026-11-25**: `jedsim.py` (the Python model) and `xcheck_jedsim.py` retired; the device record the
  scripts need comes from `atf15xx-sim device` (`simlib.device`). Remaining self-checks: the emitter
  against iverilog (`cosim.py`), mutation tests, the formal flow and vendor-JED identity.
- **2026-11-24** — Verilator engine and budgets (user request: "bound the time consumed").
  * Built Verilator 5.054 from source.
  * Wrote `vcompare.py`: generated C++ testbench, VPI state injection, VCD windows, and
    stage/cycle/total budgets.
  * Added to `equiv.py` (interface unchanged, new options only): `--budget`, `--sim-engine`,
    `dprove` first, a `GUARANTEE:` line, and `sat_induct` now honours the budget.
  * Wrote `tools/sim/tests/` (counter64.v, make_broken.py, run_tests.sh).
  * The open flow's fitter panics on a function with more than 64 inputs
    (`atf15xx-fit/src/logic.rs:133` "complement: too many variables"), reported to main. A
    flat 64-bit top bit cannot be routed anyway: 63 inputs > 40 UIM lines per block.
    `counter64.v` therefore uses registered carry-lookahead flags (it is still a cycle-exact
    64-bit counter).
- **2026-11-24** — **Power-up investigation (coordinator request), user `blink.v`.**
  The source drives the LEDs 1 at power-up and the vendor JED 0; the source (`leds = ~counter[27:24]`,
  no reset, no initial value) leaves power-up undefined. Findings, in order:
  1. The four LED macrocells are registered pin outputs with `Invert` = 1, and they are the only
     `Invert` = 1 registers in the JED. Under `--power-up fuse` the step-0 difference disappears,
     but a difference remains after the first clock.
  2. With *both* sides' registers free and the clock forced to toggle, no initial state makes
     the vendor JED equal to `blink.v` over 60 steps (SAT: no model). The same holds against the
     JED's own `.tt2`. Sanity: the same query finds a model for our PROVEN `counter` pair. So the
     difference is in the logic, not in power-up or initial values. jedsim's tt2 check agrees
     independently (`DIFFERENT from tt2`, 10 500 pin mismatches).
  3. The `.tt2` is BOUNDED-30 equal to `blink.v`, so the vendor fit is where it goes wrong. The
     fit came from pass 2 (`CASCADE_LOGIC` retry after "## Warning : Placement fail"). Flipping the
     `Invert` fuse of the four LED macrocells (fuses 61489/61574/61578/61582) turns the difference
     into an initial-state-only one (the existence query finds a model). The discrepancy is the
     polarity of those four `Invert` bits.
  4. Is the model's `Invert` polarity wrong for registers? No: vendor JEDs with `Invert` = 1
     registers in the same configuration are PROVEN/BOUNDED equal to their `.tt2`
     (`rpi-pico-8088`: 8; `motioncontroller`: 8 registered pin outputs with `out=q`). The cascade
     options (`--lender-a-is-one`, `--cascade-without-pts`) and `--oe-pt5-ungated` do not change the
     verdict.
  Conclusion: a vendor fitting discrepancy in a pass-2 cascade fit [formal under the model;
  jedsim agrees], not the power-up semantics, the initial values, or the method.
- **2026-11-24** — User `spi_controller_mode0.v` (vendor fit of our `yosys2tt2` `.tt2`): FAIL after
  reset as well (`--init free --reset p9=0:6 --reset-clock 43`). The diagnosis says the logic
  differs. Cause: `spi_out` (MC16, pin 4, OE = `fold_13`) reads its own register through `pad_16`.
  In the counterexample the OE is off at t=15 with the external pin at 1, so `pad_16` = 1 while
  `q_16` = 0, and the register loads 1. This is the pin-feedback bug again, on real user Verilog.
- **2026-11-24** — All 6 user designs with vendor output and the 3 CUPL-compiled ones checked with
  both fitters (table). Our fitter is PROVEN/BOUNDED wherever it fits; it fails to fit
  `motioncontroller` and the Verilog `blink.v` / `spi_controller_mode0.v` (capacity: wide sums,
  macrocell count), which is for the fitter workstream.
- **2026-11-24** — Prototype Verilog designs (`.scratch/prjbureau-explore/flow*`: `counter` on
  1502/1504/1508, `mix` on 1504) checked against the Verilog source. The vendor JEDs FAIL in 1 step
  on all three families. The cause is the **suspected vendor bug, now confirmed by formal**: the
  counter registers (`q0..3`, outputs with `.OE = oe`) are read back through their pads
  (`pad_1/3/4/5` in `atf15xx-sim equations`) instead of `fb_*`, so with `oe` = 0 the counter
  sees the external pin levels. Counterexample (1504): `oe` = 0, `en` = 1, pins 12/11/9/8 = 1 →
  JED `carry` (pin 6) = 1, source 0. `mix` has the same defect through `bus1` (`y = r & shared`
  reads `r` from pin 4, driven only while `dir`). With the OE held on, all four vendor JEDs are
  PROVEN. Our fitter's JEDs are PROVEN with no constraint.
- **2026-11-24** — 1508 `system-controller` vendor JED vs `.tt2`, investigated independently.
  With the model's tied-high clock (`Pt4Func` ∧ ¬`Pt4Mux`, the vendor's `-global_fold` latch),
  jedsim (`golden`, 2000 cycles) now reports "matches tt2", which agrees with the fitter
  workstream's fix. Formal finds one counterexample (8 steps): pins 17 (`CPU_AD4`) and 49
  (`BUS_D4`) read each other's pins (`CPU_AD = !Sel & BUS_D.IO`, `BUS_D = CYCLE_CPU & CPU_AD.IO`).
  With both outputs enabled (`CPU_RD|CPU_CODE` and `CPU_WR` at once) this is a bistable loop,
  and the solver resolves it to 0 in the source and 1 in the JED. Both are valid states, so
  this is not a fitting error, and an 8088/8051 bus never asserts RD and WR together. With
  `--assume 'not ((p84 == 0 or p80 == 0) and p2 == 0)'`: BOUNDED 12, sim PASS. Conclusion: no
  remaining vendor 1508 mismatch.
- **2026-11-24** — `input` and `motioncontroller`: the address latch (`[A].L = [D].IO`,
  `LE = ALE`) is transparent to the D bus that the chip itself drives while RD is active, so
  ALE ∧ RD oscillates (the simulator flags it; iverilog would spin). Formal uses the sat path
  because of the structural loop. With the ALE/RD constraint, `input` is BOUNDED 20, sim PASS.
- **2026-11-24** — Built `tools/sim/`: `tt2v.py`, `vsplit.py`, `equiv.py` (miter, PDR, BMC,
  sat fallback, cex replay to VCD + text summary, iverilog co-simulation), `check_design.py`,
  `run_designs.sh`, `cosim.py`, `mutate.py`, `simlib.py`. First proof: `spi` vendor JED ≡ `.tt2`.
- **2026-11-24** — jedsim cross-check differences resolved. In all remaining cases jedsim's own
  state is not a fixpoint, and `xcheck_jedsim.py` now detects and reports this:
  - (a) its 30-round settle does not converge (`system-controller`: driven pads ≠ drive);
  - (b) it samples latches once per step, before async resets and register updates
    (`rpi-pico-8088`: GCLR clears MC4/7/10 → MC20 rises → PT-enabled latch MC16 must load;
    `input`: a GCLK1 edge changes pin 5 that a GCLK3 latch is transparent to).
  The Rust model settles to a true fixpoint in both cases.
- **2026-11-23** — decode API changed twice while the simulator was being written
  (`ClockSource::AlwaysHigh` added, then replaced by `clock_tied_high`); the crate now reads the
  raw bits (NOTES.md).
- **2026-11-23** — Crate built: model (`model.rs`), simulator (`sim.rs`), emitter (`verilog.rs`),
  CLI `verilog | equations | run | compare`. First xcheck: 95/95 corpus JEDs match jedsim.
- **2026-11-23** — Surveyed the decode API, the §F2.8 table and jedsim.py. Built
  `docker/sim/Dockerfile` (`FROM open-atf150x-tools` + iverilog 12.0, Verilator 5.020, z3,
  boolector; Yosys 0.33 + yosys-abc come from the tools image): `docker build -t open-atf150x-sim docker/sim/`.

## Open issues

* **The source simulation's gaps** (2026-12-05): memories (arrays are not in a VCD and stay
  X until written: `mem4x2` has 86 % of its samples defined), latches before they first
  open, `--init free`. On this project's host there is no Icarus Verilog: the line is N/A
  there and the dev image is where it runs.
* **Clocks made by logic at the start of a simulation** (2026-12-02): a flip-flop on an
  inverted global network is now written as the other edge of its pin, which settled
  `vedges`. A product-term clock that is 1 with all inputs 0 in the fuse map's model but not
  in the source's (or the reverse) can still give the two models a different first edge in
  the simulation engines; the formal engine is not affected. No design of the tests has it.

* ~~**Pad feedback delay on silicon** (2026-12-02, spec F8.5 item 2)~~: measured 2026-12-03
  (log 06, `exp_ring.py`): the output buffer is in the read-back path, but on an unloaded pin
  it costs no more than the feedback (−0.03 ns slow slew, −0.62 ns fast), where the model's
  35 pF maxima add 5 and 1 ns; the model keeps them as a bound (spec F8.5 item 3).

- **Register power-up value** (0 vs `Invert`/`reset` fuse): inferred; needs a silicon power-on test
  (a JED with `Invert` = 1 registers on pins, read right after power-on). Until then, a design
  that relies on power-up state should be checked under both `--power-up 0` and `--power-up fuse`.
  For our fitter, a power-up-robust choice is `Invert` = 0 on registers without reset or initial value.
- **Vendor `blink.v` fit (pass-2 cascade)**: four LED registers with the wrong `Invert` polarity
  under the model; the bench agrees (log 06, vendor defect 3). Reproduce with
  `equiv.py .scratch/sim/vflow/blink/vendor/blink.jed --device P1508C84 --tt2 .scratch/sim/vflow/blink/vendor/blink.tt2 --fit .scratch/sim/vflow/blink/vendor/blink.fit`.
- **Vendor fitter: register feedback of an OE'd output is routed via the pad** (Journal
  2026-11-24; on silicon 2026-12-03, log 06: the vendor's fit of `voecnt` follows the driven
  pin). Our fitter must keep using `fb`. Byte-compatibility with the vendor here would copy
  the bug; the equivalence check is the arbiter.
- ~~**decode.rs: `OutputEnable::ProductTerm` is returned for code 7 even when PT5 is in the
  sum**~~: `MacrocellConfig::oe_effective` has given the gated reading since 2026-11-24, and
  the rule is confirmed on silicon (2026-12-03, log 06).
- Designs with combinational loops through their own pins get only BOUNDED results (sat
  induction does not converge). A loop-cutting transformation that is sound under the given
  `--assume` would allow PDR.
- ~~`vsplit.py`: Verilog designs with `inout` ports not driven by a tri-state, or multiple drivers,
  are unsupported (04-limitations.md).~~ Supported since 2026-12-04 (sim/03 §E1a).

## Artifacts

- `tools/sim/vcompare.py`, `tools/sim/tests/` (counter64.v, make_broken.py, run_tests.sh),
  `docs/architecture/sim/06-verilator.md`, `atf15xx-sim/examples/mcbit_addr.rs`.

- `atf15xx-sim/` (README), `tools/sim/` (`tools/README.md` §`sim/`),
  `docs/architecture/sim/` (01 model, 02 emitter, 03 equivalence, 04 limitations, 05 harness).
- `docker/sim/Dockerfile`, image `open-atf150x-sim`.
- `.scratch/sim/` — scratch only: `equiv/`, `designs/` (work directories with `cex.vcd`,
  `sim.vcd`), `user/` and `real/` (copies of the user's designs; not to be committed),
  `run_designs.log`, `proto.log`, `NOTES.md`.
