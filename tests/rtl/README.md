# RTL test designs

Verilog designs that the open flow is checked and measured on. Each is a plain `NAME.v` in this
directory; the `Makefile` says how each is built (its parts and constraints) and checked.
`cargo test` drives it, one test per design and part.

## The designs

* Features of the flow: registers with set and reset, latches, tri-states, two clocks, wide
  counters, a user design (`spi`).
  * On the ATF1502AS-PLCC44, ATF1504AS-PLCC44 and ATF1508AS-PLCC84 unless the Makefile names
    other parts.
  * `counter64` and `spi` use the JTAG pins as I/O (their `.acf` files): never program those
    images on the bench.
* The parametric benchmark: registered compares, muxes, adders, accumulators, loadable counters,
  parity trees and decoders of several widths, and routing stress `rnd*` (sums of pseudo-random
  products over many inputs, so that the blocks run short of UIM inputs).
  * Each on the smallest part whose I/O pins hold its ports and the next larger one.
  * Fitter changes are compared on it under the default goal and under `GOAL=density`.
* Tri-states in every shape (`TRISTATE` in the Makefile, `io*.v`; spec F7.4.2a): an inout
  that is always driven, two drivers on one inout bus and on one output, a Z behind another
  branch of a conditional, in a `case` and from an `always` block, an internal tri-state
  bus, inouts through a submodule, a pin read while its registered enable is off.
  * On the ATF1504AS-PLCC44 (the two-driver bus on the ATF1502AS-PLCC44 too).
  * The proof of a design with several drivers on a net holds for runs without a driver
    conflict (`tools/sim/equiv.py` says so in its note).
  * A tri-state pin's level assigned to another pin (`iocopy`, and `ionest`'s `y`): that
    pin is driven always and follows the first, whoever drives it.
* Where Verilog and the device part ways (`BOUNDARY` in the Makefile): clocks and resets made
  by logic, a generate loop with parameters and a function, a small memory, multiply and
  divide, signed arithmetic, open drain, latches with logic on their controls, inouts used
  as inputs or always driven, constant and undriven outputs, a set-dominant flip-flop,
  don't-cares (`dontcare`: pins are compared where the source's value does not depend on an
  `x`).
  * On the ATF1504AS-PLCC44.
  * `latchsr` and `setdom` have a flip-flop with asynchronous set and reset, which Verilog
    simulates otherwise than any synthesis when one is released while the other is held:
    their source simulation is told to keep away from it (`NAME_EQUIV`, `--source-assume`).
* Mixed designs (`MIXED` in the Makefile): a UART transmitter and receiver, a 16-bit timer,
  three PWM channels, an ALU slice, FIFO control, an oscillator, a stepper controller, a serial
  CRC, a BCD display clock, a quadrature decoder. Counters, compares, arithmetic, shifters,
  muxes, decoders and control in one design each, as real designs have them.
  * On the ATF1504AS-TQFP100 and the ATF1508AS-TQFP100.
  * Fitter changes are judged on these first: a change that helps one structure and not them
    is suspect.
* The silicon bench's Verilog designs (`SILICON` in the Makefile, `v*.v`): what
  `tools/silicon/check.sh` programs and exercises on the chip, and the designs of the bench
  experiments. Their pins are the bench's wiring (`LOC` attributes), their part the
  ATF1508AS-PLCC84. JTAG stays enabled in all of them. `vacc8` (an 8-bit accumulator) is
  the design on which the chip contradicted a proven fit (spec F2.8 row 6a); `vaccr` has its
  foldbacks hosted on input registers.
* Designs with a fixed pinout (`PINNED` in the Makefile): eight designs above built a second
  time with every port bound to a pin. The Verilog is the same file; the two runs differ in
  their constraints file only: `NAME.acf` without pins (the run `NAME`) and `NAME_pinned.acf`
  with the pinout of a fit of the design (the run `NAME_pinned`; written by
  `tools/flow/pins_to_acf.py`). A board fixes the pins; the fitter must do as well as with the
  pins free. (A run's output files are named after the top module: `NAME_pinned-PART/NAME.jed`.)
* Parts a design is known not to fit (`NAME_NOFIT`): still built, so that fitting there shows up
  as an improvement; failing to fit anywhere else is a regression.

## Tests (cargo)

* One test per design and part, named `NAME-PART`, in `atf15xx-tool/tests/rtl.rs`.
  * It builds the run with the `atf15xx-tool` cargo just built and checks the fit against its
    source with `tools/sim/equiv.py`, through the Makefile.
  * It fails when a design that fits fails its check, or when a design no longer fits a part it
    fitted.
* Ignored by default: the tests need `make`, Yosys, Python and a simulator (iverilog or
  Verilator), and all of them together take minutes.
* With `iverilog` installed (the dev image), every check also simulates the Verilog source
  itself against the fit (`source:` in `check.log`, `tools/sim/srcsim.py`); a difference
  there fails the run whatever the proof says.
* `RTL_GOAL` selects the fitting goal (`density`, `speed`); outputs go to
  `target/tmp/rtl[-GOAL]/NAME-PART/`.

```
cargo test --release -p atf15xx-tool --test rtl -- --ignored              # every design
cargo test --release -p atf15xx-tool --test rtl -- --ignored cmp16        # the runs matching cmp16
RTL_GOAL=density cargo test --release -p atf15xx-tool --test rtl -- --ignored
cargo test --release -p atf15xx-tool --test rtl -- --list --ignored       # the runs
```

## Comparing two builds

* Before and after a fitter change, each goal: build to two directories and compare them.
* Both sides' fmax is taken again from their JEDs with the current timing analyser.

```
RTL_GOAL=density cargo test --release -p atf15xx-tool --test rtl -- --ignored
cp -r target/tmp/rtl-density .scratch/before-density
# ... the change, then the same test again ...
tools/flow/rtl_compare.py .scratch/before-density target/tmp/rtl-density --list
```

* Two builds by the same tools, fuse map by fuse map (a build is a function of its input):

```
tools/flow/rtl_compare.py --same target/tmp/rtl other/rtl
```

* A pinned design against its free twin, within one build:

```
tools/flow/rtl_compare.py --pinned target/tmp/rtl
```

## The regression baselines

* `baseline/area.tsv`, `density.tsv`, `speed.tsv`: every run's macrocells and fmax under each
  goal, from the dev image (Yosys 0.71, the pinned version; a host Yosys gives other
  netlists), with the commit they came from in their first line.
* A fitter change is checked against them under each goal, every fit proven by the tests,
  each run ranked by the goal's own cost (spec F8.7); the command exits 1 if a run is worse.
* A change that moves the results on purpose saves new baselines, in the same commit, and its
  work log says why.

```
docker run --rm -e RTL_GOAL=density -u $(id -u):$(id -g) -v $PWD:/work -w /work open-atf150x-dev \
    cargo test --release -p atf15xx-tool --test rtl -- --ignored
# (the dev image builds into .scratch/docker/target, its CARGO_TARGET_DIR)
tools/flow/rtl_compare.py tests/rtl/baseline/density.tsv .scratch/docker/target/tmp/rtl-density --goal density --list
tools/flow/rtl_compare.py --save .scratch/docker/target/tmp/rtl-density tests/rtl/baseline/density.tsv
```

## The Makefile directly

* Describing a design:
  * `NAME_PARTS`: the parts to fit it on (default `DEFAULT_PARTS`).
  * `NAME_ACF`: its constraints file in this directory.
  * `NAME_NOFIT`: the parts it is known not to fit.
  * `NAME_EQUIV`: extra `tools/sim/equiv.py` arguments for its check.
* Targets:
  * `check` (the default): build every run and check it; ends with a table (`OUT/results.md`,
    `OUT/results.json`) and fails if a design that fits fails its check.
  * `build`: only the builds, and the table.
  * `NAME`: one design on its parts; `OUT/NAME-PART/check.log`: one run.
  * `runs`: one line per run, `NAME-PART fit` or `NAME-PART nofit` (what the tests list).
  * `clean`: remove the output directory.
* Variables:
  * `GOAL`: the fitting goal (`area`, the tool's default; `density`; `speed`).
  * `OUT`: the output directory (default `.scratch/rtl`, `-GOAL` appended with a goal). One
    directory per run, `OUT/NAME-PART/`: the build's outputs, `build.log`, `build.status` (the
    tool's exit status), `check.log`.
  * `DESIGNS`: a subset of the designs; `PARTS`: one part list for every design.
  * `BUILD_FLAGS`: more `atf15xx-tool build` arguments.
  * `EQUIV_FLAGS`: `equiv.py` arguments for every check (default `--timeout 60 --depth 30`);
    `CHECK_TIMEOUT`: the wall-clock limit of one check (default 180 s).
  * `TOOL`, `PYTHON`: the tool (default `$CARGO_TARGET_DIR/release/atf15xx-tool`, `target/` when
    unset) and the Python interpreter.

```
cargo build --release
make -C tests/rtl -j4                              # build and check every design
make -C tests/rtl -j4 build GOAL=density           # builds only, into .scratch/rtl-density
make -C tests/rtl cmp16                            # one design: build and check
make -C tests/rtl check DESIGNS="spi fsm" OUT=.scratch/rtl-try
```

In the dev image (pinned Yosys 0.71, the version the recorded results come from):

```
docker run --rm -u "$(id -u):$(id -g)" -v "$PWD":/work -w /work open-atf150x-dev \
    cargo test --release -p atf15xx-tool --test rtl -- --ignored
```
