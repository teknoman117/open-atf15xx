# Examples

Verilog designs built with the open flow (`atf15xx-yosys`), each with its constraints, a README and,
where it runs on the bench, the tooling to exercise it.

| example | device | what |
|---|---|---|
| [`spi/`](spi/) | ATF1504AS-PLCC44, ATF1508AS-PLCC84 | an SPI master peripheral for an 8-bit bus (the user's `atf1504as-spi` CUPL design), with a bench variant driven over JTAG and the Uno as SPI slave |
| [`shift-register/`](shift-register/) | ATF1508AS-PLCC84 | the breakout-atf1508as board's example: a 64-bit SPI-fed shift register with 64 open-collector outputs (128/128 macrocells), with the board's Arduino sketch |
| [`spm/`](spm/) | ATF1504AS-PLCC44 | SELFPROGRAMBOARD: the CPLD of the user's P80C550 self-programming board, a dense real design (60/64 macrocells) |
| [`motioncontroller/`](motioncontroller/) | ATF1504AS-PLCC44 | the user's `atf1504as-motioncontroller` CUPL design: an 8051-bus peripheral with address latch, input-change and quadrature flags, a 12 MHz → 50 Hz timebase and 8 outputs; pins as `LOC` attributes |

Build any of them with `atf15xx-tool build ...` (each README has the exact line); the outputs
are `.jed`, `.svf`, `.fit`, `.pin`, `.map.json` and a timing report. `build` runs Yosys: in this
repository, run the command in the pinned Yosys image, e.g.

```
alias atf15xx-tool='docker/yosys/run.sh cargo run -q --release -p atf15xx-tool --'
atf15xx-tool build examples/spi/rtl/spi_master.v examples/spi/atf1508as/spi.v --top spi \
    -c examples/spi/atf1508as/spi.acf -o .scratch/examples/spi-atf1508as
```

Equivalence against the Verilog: `tools/sim/equiv.py` (docs/architecture/sim/05-harness.md).
Programming and driving them on the device: `atf15xx-tool program`, `seq` (top-level README).
