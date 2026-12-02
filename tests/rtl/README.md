# RTL test corpora

Verilog designs that the open flow is measured and checked on. Each corpus is a directory of
plain Verilog files and a `Makefile` that describes how they are built; the shared rules are in
`rules.mk`.

## Corpora

* `corpus/`: the end-to-end corpus.
  * 15 small designs, each exercising features of the flow: registers with set and reset,
    latches, tri-states, two clocks, wide compares and counters, a user design (`spi`).
  * Each on the ATF1502AS-PLCC44, ATF1504AS-PLCC44 and ATF1508AS-PLCC84 unless its Makefile
    names other parts (40 runs).
  * Constraints files (`.acf`) where a design needs them. `counter64` and `spi` use the JTAG
    pins as I/O: their images must never be programmed on the bench.
* `bench/`: the parametric benchmark.
  * Registered compares, muxes, adders, accumulators, loadable counters, parity trees and
    decoders of several widths, so that the logic between input and output registers is what
    the mapping decides.
  * Routing stress `rnd*`: sums of pseudo-random products over many inputs, so that the blocks
    run short of UIM inputs.
  * Each on the smallest part whose I/O pins hold its ports and the next larger one; fitter
    changes are compared on it under the default goal and under `GOAL=density`.

## Describing a design (in a corpus Makefile)

* `DESIGNS`: the designs; `NAME.v` in the corpus directory, top module `NAME`.
* `NAME_PARTS`: the parts to fit it on (default `DEFAULT_PARTS`).
* `NAME_ACF`: its constraints file, relative to the corpus directory.
* `NAME_EQUIV`: extra `tools/sim/equiv.py` arguments for its check.
* `NAME_SRC`, `NAME_TOP`: another source file (absolute path), another top module.

## Targets

* `check` (the default): build every design on its parts, then check each fit against its
  source with `tools/sim/equiv.py`; fails if a design that fits fails its check.
* `build`: only the builds.
* `NAME`: one design, built and checked on its parts.
* `clean`: remove the output directory.

`build` and `check` end with a table of the runs (`OUT/results.md`, `OUT/results.json`). A design
that does not fit a part is a result, not an error.

## Variables

* `GOAL`: the fitting goal (`area`, the default; `density`; `speed`).
* `OUT`: the output directory (default `.scratch/rtl/<corpus>`, with `-<goal>` appended when
  `GOAL` is set). One run per design and part in `OUT/NAME-PART/`: the build's outputs,
  `build.log`, `build.status`, `check.log`.
* `PARTS`: one part list for every design.
* `DESIGNS`: a subset of the designs.
* `BUILD_FLAGS`: more `atf15xx-tool build` arguments.
* `EQUIV_FLAGS`: `equiv.py` arguments for every check (default `--timeout 60 --depth 30`);
  `CHECK_TIMEOUT`: the wall-clock limit of one check (default 180 s).
* `TOOL`, `PYTHON`: the tool (default `$CARGO_TARGET_DIR/release/atf15xx-tool`, `target/` when
  unset) and the Python interpreter.

## Examples

```
cargo build --release
make -C tests/rtl/corpus -j4                         # build and check the corpus
make -C tests/rtl/corpus -j4 build GOAL=density      # builds only, into .scratch/rtl/corpus-density
make -C tests/rtl/bench -j4 build                    # the benchmark under the default goal
make -C tests/rtl/bench -j4 build GOAL=density
make -C tests/rtl/bench cmp16                        # one design: build and check
make -C tests/rtl/corpus check DESIGNS="spi fsm" OUT=.scratch/rtl/try
make -C tests/rtl check                              # both corpora
```

In the dev image (pinned Yosys 0.71, the version the recorded results come from):

```
docker run --rm -u "$(id -u):$(id -g)" -v "$PWD":/work -w /work open-atf150x-dev \
    sh -c 'cargo build --release && make -C tests/rtl/corpus -j4'
```
