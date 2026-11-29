# Motion controller for an 8-bit multiplexed bus

A Verilog port of the user's CUPL design `atf1504as-motioncontroller` (`motioncontroller.pld`,
revision 01, 2022-12-30; MPL-2.0 there, the port here is ISC, copied with the user's agreement,
2026-11-29). The CUPL design is unfinished; the port reproduces it as built, including its
quirk (below).

```
motioncontroller.v     the design; pins as LOC attributes (the original PLCC44 board)
motioncontroller.acf   the original compile.bash options (JTAG off, keeper off, fast outputs, logic doubling)
```

## What it does

A peripheral of an 8051-style bus: ALE latches the low address byte from the data bus onto
A[7:0] (which the board uses as its address bus), RD_n/WR_n are the strobes.

| address (latched A[3:0]) | read | write |
|---|---|---|
| 0 | D[3:0] = the synchronised inputs I[3:0] | a 1 in D[i] clears output O[i] |
| 1 | D[7] timebase interrupt, D[5] quadrature edge seen, D[4] quadrature direction, D[3:0] input-changed flags; the end of the read clears them | – |
| A[3:2] = 11 | SCC_CS_n low (the serial controller's chip select) | |

* Inputs I[3:0] pass a latch (transparent while CLK is high) and two flip-flops; each change sets
  its input-changed flag. I[1:0] are also a quadrature encoder (edge seen, direction).
* Timebase: CLK / 120 / 2000 (12 MHz → 100 kHz → 50 Hz). Each period sets every O[i] and the
  timebase interrupt. Both counters reset asynchronously when they reach their terminal count,
  as in the CUPL design (`.AR = RST # TC_comb`).
* INT_n (open collector) is low while the timebase interrupt or any input-changed flag is set.

## Equations

Every equation is the CUPL one, except one where CUPL's own compilation disagrees with the
source text: `QUAD_DIR.D = INPUT_EDGE0 $ INPUT_SYNC0 $ INPUT_SYNC0 $ INPUT_SYNC1` (which is
`INPUT_EDGE0 ^ INPUT_SYNC1`) was compiled by CUPL 5.0a to `INPUT_EDGE1 ^ INPUT_SYNC0` (the `.tt2`
it wrote from the same commit: `QUAD_DIR.REG`). Both are quadrature-direction functions, of
opposite sign. The port follows CUPL's result, which is what the built board does; for the literal
reading, use `INPUT_EDGE[0] ^ INPUT_SYNC[1]`.

## Build and check

```
docker/yosys/run.sh cargo run --release -p atf15xx-synth -- build examples/motioncontroller/motioncontroller.v \
    -c examples/motioncontroller/motioncontroller.acf -o .scratch/examples/motioncontroller
tools/sim/run.sh python3 tools/sim/equiv.py .scratch/examples/motioncontroller/motioncontroller.jed --device P1504C44 \
    --verilog examples/motioncontroller/motioncontroller.v --top motioncontroller \
    --assume 'not (p41 and not p44)' --depth 20 --budget 300
```

Pins come from the `LOC` attributes (no `--fit` needed). The assumption excludes ALE and RD at
the same time: the address latches are transparent from the data bus that the design drives
during a read, a loop the 8051 bus protocol never closes.

The image disables JTAG (pins 7, 13 and 32 are D[3], A[0] and O[7]): program it only where that
is intended; `tools/silicon/program.sh` refuses it.

Results (2026-11-29): 60/64 macrocells, fmax 43.5 MHz at -10. Our JED and the vendor's (CUPL +
`fit1504` with the original options) are each **BOUNDED 20** (simulation PASS, 4000 steps) against
this Verilog and against CUPL's `.tt2`, with registers at power-up 0 and from any state after a
reset (`--init free --reset p1=1:2`). Induction stays inconclusive because of the address-latch /
data-bus loop and the counters' own asynchronous resets. Details: `docs/worklog/05-verilog-flow.md`.
