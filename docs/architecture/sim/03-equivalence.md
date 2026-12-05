# 03 — Equivalence method

Driver: `tools/sim/equiv.py JED --device D (--tt2 X.tt2 | --verilog a.v … --top T | --gold-jed Y.jed) [--fit X.fit]`.

## E1 What "equivalent" means

A fitted JED (*gate*) is equivalent to its source (*gold*) if, for every sequence of external
pin levels starting from power-up, after every step and on every pin:

* the two drive the pin at the same time (`pN_oe` equal), and
* when they drive it, they drive the same value (`pN_out` equal; masked, 02-verilog.md §V1);
* a pin the source does not drive (an input, or a pin it does not use) must never be driven by
  the JED: driving it would fight whatever is connected (`--ignore-pin N` to exempt a pin).

Internal state (which macrocell holds what, inverted registers, foldbacks, cascades) is not
compared, so any correct fit is accepted.

## E2 Gold models (all with the split pin interface)

| source | converter | semantics |
|---|---|---|
| `.tt2` (CUPL netlist) | `tools/sim/tt2v.py` | CUPL meaning of `X`, `X.D/.REG/.T/.L`, `.C/.LE/.CE/.AR/.AP/.OE`, `.Q/.PIN` feedback, `-` and `.phase` complements; empty OE cover = always on; open-collector outputs from the `.fit` command line; registers power up 0 |
| Verilog | `tools/sim/vsplit.py` (Yosys `insbuf; tribuf; proc; techmap pmux_z; insbuf; flatten; tribuf; opt; memory`, tri-states by §E1a, with the flow's Yosys 0.71 as atf15xx-yosys reads Verilog; latches written with non-blocking assignments like the JED emitter's) | the Verilog semantics of the source. Each top-level port bit is bound to a pin (from `LOC`/`PIN`/`CHIP_PIN` attributes, `--acf` `set_io`, `--fit`, `--pin`; a `--fit` placement that contradicts a constraint is an error). An input drives `pN_in`. An output gives `pN_oe = 1`. A tri-state (`$tribuf` E, D) gives `pN_oe = E`, `pN_out = E & D`, and readers of the port inside the design see the pad `E ? D : pN_in` |
| another JED | `atf15xx-sim verilog` | the model of that JED (e.g. vendor vs. our fitter, when both use the same pins) |

### E1a Tri-states of a Verilog source (2026-12-04)

`vsplit.py` works out, on the elaborated netlist and with its own code (not the flow's
`tristate.rs`, and not Yosys's `tribuf -logic`, which gives a `'z` behind a multiplexer a
driven value), the pair (enable E, data D) of every tri-state net: one `$tribuf`: its enable
and data; several on one net: E = any enable, D = the OR of the enabled data; a `$mux` of
such values: E and D selected by it, a plain input counting as always enabled. A tri-state
port bit becomes `pN_oe = E`, `pN_out = E & D`, and its readers see `E ? D : pN_in`; a
tri-state net without a pin gives its readers D.

A plain assignment `assign y = x;` is a driver of `y` with `x`'s E and D, and where `x` is a
pin it drives `y` always with the pin's level: Yosys makes one net of the two, which is not
what the source says when `x` is a tri-state pin (F7.4.2a). `vsplit.py` keeps the
assignments onto output ports as cells through elaboration (`insbuf -buf atf15xx_buf`, before
and after `proc`), as the flow does; until 2026-12-05 it read them as Yosys does, and so
agreed with the flow about `assign y = io;` where both were wrong (§E1b found it).

Two drivers of a net enabled at once with different data are a **conflict**: the source's
value is X, and no fuse map can be compared with it. If the netlist has a net that could
have one, gold gets an output `no_conflict` (0 while any net does). The formal miter follows
a trace only while it is 1, like `--assume` (the registers may have loaded an X afterwards),
so a PROVEN then means: equal for every run without a conflict; `equiv.py` prints that note.
The simulation engines compare everything and take the OR of the enabled drivers during a
conflict, which is what the flow's fits drive (F7.4.2a). A design without registers under an
assumption has only the harness's registers in its miter; when ABC's sequential cleanup
leaves none, an UNSATISFIABLE of `dprove` is a proof (PROVEN, "depends on no register").

A `'z` in a `case` statement reaches this as a chain of two-way multiplexers: `vsplit.py`
runs the flow's techmap rule for `$pmux` cells with a constant `'z` (`atf15xx-yosys/data/
pmux_z.v`, F7.4.2a; the one piece the two share: a `case` rewritten as nested `?:`).

An input that the elaborated design reads but that has no pin (the fit report does not place
it: the fitted design does not use it) is an error of `vsplit.py`, not an input left at 0.

Pins: `NAME is placed at pin N` / `NAME assigned to pin N` lines of the fitter's `.fit` report
(the fitted placement), else the `.tt2` `#$ PINS` line, plus `--pin PORT=N` for Verilog. A
vector bit `name[i]` is called `namei`, as `tools/sim/yosys2tt2.py` and the vendor
fitter name it.

Register initial values in gold: `--init zero` (default) gives every register 0 at power-up,
the device's behaviour; Yosys `setundef -zero -init` fills registers that have no `initial`
value. `--init free` leaves gold *and* gate registers unconstrained (formal: free initial
state; simulation: random initial values in gate, X in Verilog gold), for designs that rely on
a reset sequence: combine it with `--reset pN=V:K` (pin N held at V for the first K steps,
outputs compared from step K on) and, for a synchronous reset, `--reset-clock N` (pin N toggles
during those steps). In simulation, source outputs that stay X (registers the reset does not
clear) are skipped and counted. The JED's power-up is a model option (`--power-up 0|1|fuse`,
01-model.md §M7).

### E1b The source itself, simulated (`tools/sim/srcsim.py`, 2026-12-05)

Gold is Yosys's reading of the source, and the flow starts from Yosys too: a reading the two
share is invisible to every check above (a `'z` in a `case` would have been, 2026-12-04; an
assignment from a tri-state pin was, 2026-12-05). So `equiv.py --verilog` also runs the
source files, untouched, in Icarus Verilog (another front end, four values, drive strengths)
next to the fuse map's model, on the simulation's random stimulus, and prints a line
`source:`. `--source-sim auto|on|off` (auto: when `iverilog` is installed; the dev image has
it, this project's host does not).

* **Pins by strength.** Each top-level port bit is a testbench wire. An input carries its
  pin's stimulus; an output or inout bit carries it with *weak* strength, so the design's
  drivers win and a released pin reads the board's level. The source's side of a sample is
  the wire's strength (`%v`): strong 0/1: driven; weak or high impedance: released; strong
  X: undefined (two drivers that disagree, a value never set). An undefined sample leaves
  the fuse map free, as in §E4, and the count of defined samples is reported, over the pins
  the source has: a run that is mostly undefined says so.
* **Power-up.** The device starts with its registers at 0 and its pins steady; Verilog starts
  with X everywhere and nothing run. At time 0 every input goes X → 0 (this runs the
  combinational blocks; it is also a falling edge, which loads registers on a falling clock
  wrongly). At time 1 every flip-flop gets its initial value, the one the source declares
  (as Icarus has it after a first run with the inputs left X) or 0, unless an asynchronous
  control of it is asserted (it then keeps what its block gave it); repeated until nothing
  changes, since a register may clock another. Which variables are flip-flops, and their
  asynchronous controls, is read from the elaboration (`vsplit_pre.json`): names only. One
  that is missed there stays X here and shows as undefined samples.
* **What Verilog simulates otherwise than any synthesis** shows as a difference or as
  undefined samples, and is the source's property: a flip-flop with asynchronous set *and*
  reset (`always @(posedge clk or posedge s or posedge r)` does not run when `r` falls while
  `s` is high: the simulated register stays reset, the synthesized one is set); an
  `always @*` that reads no signal never runs (Icarus warns; its warnings are passed on).
  `--source-assume EXPR` constrains this simulation's stimulus alone, over `pN` or port
  names (`'not (s and r)'` for `tests/rtl/latchsr.v`).
* Not covered: memories (arrays stay X until written), latches before they first open,
  `--init free` (N/A), and an output that nothing drives (high impedance in Verilog, driven
  low by the flow with a warning, F7.4.2 rule 5b: the pin is left out, with a note; gold
  takes it as driven low too).
* **Don't-cares** (`x` in a `default` branch): the source's value is X there and the samples
  are left out. Gold leaves the same places out by its own derivation (§E1c); on
  `tests/rtl/dontcare.v` the two skip the same number of samples (2852 of 24,000).

A difference is `source: FAIL` and the run's `RESULT: FAIL`, whatever the proof says: the
proof is about gold. The guarantee line is unchanged (it names what was proven against
gold); the `source:` line stands next to it. *Oracle-verified* on the RTL tests (dev image,
Icarus Verilog 12.0): see log 04.

### E1c Where the source is undefined: don't-cares (`tools/sim/xrail.py`, 2026-12-05)

A source may leave a value open: `default: y = 1'bx;`, or a branch that assigns nothing where
Yosys extracts a register's enable. Synthesis may put anything there, and the flow does. Gold
is two-valued, and until 2026-12-05 took every `x` as 0: a fit that used the freedom was a
FAIL of the proof and of the simulation, for a correct design (`b_dc`, log 05). Gold now also
says *where* its value means nothing, and those places are not compared.

* **When.** `vsplit.py` keeps the `x` constants through elaboration (`opt -keepdc` does not
  settle them) and counts the ones a cell reads. With none, gold is written as before
  (`setundef -zero -init`: registers without an initial value start at 0). With some, the
  netlist goes to fine gates first: `techmap; dfflegalize` to flip-flops and latches with at
  most a set and a reset (`$_DFF_?_`, `$_DFF_?P?_`, `$_DFFSR_?PP_`, `$_DLATCH_P_`,
  `$_DLATCH_PP?_`, `$_DLATCHSR_PPP_`: enables and synchronous resets become multiplexers), no
  `opt` in between.
* **The second rail.** `xrail.py` builds for every net `n` a net `u(n)`, 1 when the value of
  `n` depends on what an `x` stands for, by three-valued logic gate by gate:

  | gate | `u` of its output |
  |---|---|
  | constant `x`/`z`; a net nothing drives; a combinational loop | 1 |
  | input pin, constant 0/1 | 0 |
  | NOT, BUF | `u(A)` |
  | AND | `(u(A) \| u(B)) & (u(A) \| A) & (u(B) \| B)` (a defined 0 settles it) |
  | OR | `(u(A) \| u(B)) & (u(A) \| !A) & (u(B) \| !B)` (a defined 1 settles it); NAND, NOR, ANDNOT, ORNOT alike |
  | XOR, XNOR | `u(A) \| u(B)` |
  | MUX `S ? B : A` | `S` defined: `u` of the selected input; `S` undefined: `u(A) \| u(B) \| (A ^ B)` |
  | any other gate | the OR of its inputs' `u` |

  A storage element gets a second one for `u(Q)`: it loads `u(D)` where the first loads `D`;
  it is cleared where the first is set or reset (a defined value); it is set, until the next
  load or reset, while the clock, enable, set or reset of the first is undefined. It starts
  at 0: the device's registers are initialised by its power-on reset (01-model.md §M7), so
  no register starts undefined, whatever value it starts with.
* **Sound, and not Verilog's X.** The value rail is the model with every `x` as 0. Where `u`
  is 0 the value is the same for every meaning of the `x` (three-valued simulation never
  calls a net defined that is not), so every correct fit must show it. The rule is at the
  gates: an adder with an `x` in one operand keeps the sum bits the `x` cannot reach, where
  Verilog's `+` makes the whole sum X. So gold may compare a little more than the source
  simulation of §E1b does, never something that is open.
* **Use.** Gold gets an output `pN_x` for every pin whose enable or value can be undefined.
  The miter's mismatch term of that pin is `~pN_x & (...)`; the iverilog simulation writes X
  for it (skipped and counted, as before); the Verilator top takes the fuse map's value as
  the source's there. `no_conflict` (§E1a) is 0 too when a conflict depends on an `x`.
  `equiv.py` names the pins in a note. A cell the pass has no rule for (none seen): the old
  behaviour, with a note that says so.
* **What the note means for most designs.** 23 of the RTL runs have `x` bits after
  elaboration without an `x` in their source: the branch of a register's multiplexer that is
  never loaded once Yosys has made the condition its enable. Their `pN_x` exist and are
  never 1 (no sample skipped in simulation; the source simulation fully defined).
* *Verified* (2026-12-05): `tests/rtl/dontcare.v` (an `x` in a `case` default, behind a
  register, settled by another input, an open state of a state machine) PROVEN under each
  goal, where it failed before; the same fit against a source changed in a *defined* case:
  formal FAIL in one step and simulation FAIL; single-fuse mutants: log 04. The 189 other
  runs as before. *Dead end:* Yosys's `xprop` does the same job and aborts on a latch in
  Yosys 0.69.

## E3 Formal check

1. `miter.v` instantiates gold and gate on shared `pN_in` and computes
   `bad = ok & a & (step ≥ R) & (any pin differs)`, where `a` is the `--assume`
   expression and the reset-sequence constraints of this step, `ok` remembers that `a` held in all
   earlier steps, and R = the reset length or `--skip` (registers on `$global_clock`).
2. Yosys: `read_verilog -formal; proc; flatten; clk2fflogic; opt; techmap; dffunmap; aigmap;
   write_aiger -zinit`. `clk2fflogic` turns every clocked and level-sensitive storage element
   (any clock net, including product-term clocks; async reset/preset; latches) into logic over a
   single global step clock, with edges detected from the previous step's value. So one formal
   step is one simulator step (01-model.md §M5): any set of inputs may change, flip-flops load
   the D from before the step.
3. ABC `dprove` first: signal correspondence (`scorr`: equivalences between the two designs'
   registers and signals, guessed by simulation and proved by induction) plus induction on the
   miter. **PROVEN** when it closes the proof. This settles wide counters in milliseconds
   (28-bit `blink.v`: 0.06 s; 64-bit counter: under 1 s). Then ABC `pdr` (property-directed
   reachability, unbounded): **PROVEN** = `bad` is unreachable from power-up for every input
   sequence. All engines share the `--budget` (06-verilator.md §T5). A reachable `bad` is **FAIL**, then Yosys `sat -seq N`
   replays it to `cex.vcd`, and `cex.txt` / the console summary lists the inputs per step and
   the pins that differ. If PDR times out, `bmc3` gives **BOUNDED** (no difference in the first
   N steps). After a FAIL, the **power-up diagnosis** replays the counterexample's inputs
   (extended to 60 steps) with both sides' registers free and asks SAT for *any* pair of initial
   states with equal pins on every step. No model means the difference is in the logic. A model
   means it may be only the initial state. This query is sound for the "logic differs"
   verdict, because one input sequence with no matching initial state suffices.
4. Combinational loops (AIGER needs an acyclic netlist): if the miter has a structural loop,
   Yosys `sat -tempinduct` is used instead (loop = constraint set). Induction gives PROVEN, a
   base-case failure gives FAIL with `cex.vcd`, and an inconclusive run gives BOUNDED to
   `--depth` steps. A loop is
   functionally harmless only under some input constraint (e.g. an address latch is transparent
   to a bus that the same chip drives only while RD is active: ALE ∧ RD would oscillate);
   `--assume` states that constraint. Without it the solver can resolve a bistable loop
   differently in gold and gate and report a spurious FAIL (see `system-controller`, worklog 04).

## E4 Simulation check

Gold and gate in one iverilog testbench, the same `pN_in`, random single-change stimulus
(`--steps`, `--seed`; stimulus filtered to satisfy `--assume` and `--reset`), all compared pins
written each step (0/1/Z/X) and compared in Python. Power-up is handled as in 02-verilog.md §V4.
The first difference is reported with its step, pin, the stimulus CSV and `sim.vcd`.
Simulation is incomplete by nature: the mutation test found differences that only formal sees.
It is a fast first check and gives a waveform that is easy to read.

## E5 Verdict

`RESULT: PASS` when no engine reports FAIL (formal PROVEN or BOUNDED, simulation PASS, the
source simulation of §E1b PASS or not run);
`FAIL` (exit 1) when either finds a difference; `ERROR` (exit 2) when a tool failed. Always read
the formal line: BOUNDED is weaker than PROVEN.

## E6 Self-checks of the method

* `cosim.py`: emitter vs. Rust simulator (same model, two executions).
* `mutate.py`: single-fuse mutants of a passing JED must FAIL unless formal proves them benign;
  a mutant that formal proves equal but simulation finds different would be a flow bug.
* the corrupted-JED, OE-feedback and counter cases in worklog 04.
