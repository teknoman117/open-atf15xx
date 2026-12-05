# Programming real ATF15xx devices

Hardware: an FT232H (USB `0403:6014`) wired AD0 = TCK, AD1 = TDI, AD2 = TDO, AD3 = TMS (the
user's notes: <https://github.com/teknoman117/P80C550-SPM-CPLD#flashing-cpld-without-an-expensive-programmer>,
board: <https://github.com/teknoman117/breakout-atf1508as>). OpenOCD 0.12 on the host.

| tool | what it does |
|---|---|
| `jtag_guard.py --jed X.jed --svf X.svf` | refuses (exit 1) any image that would disable JTAG: JED special bit 1 (fuse 16783/34167/74115 for 1502/1504/1508) must be 1, and every special-register write in the SVF (`SIR 10 TDI (292)` + `SDR 4`) must have bit 2 set |
| `atf15xx-tool jtag-guard --jed X.jed --svf X.svf` | the same guard in Rust (on the `svf` and `jedec` readers; `program.sh` uses it when built); verdicts identical to `jtag_guard.py` on every committed vector |
| `program.sh X.svf [X.jed] [idcode]` | runs the guard, then plays the SVF with OpenOCD (`-irlen 10`, 400 kHz, IDCODE default `0x0150803f` = ATF1508AS) |

```
# read-only: is the chip there and is JTAG enabled?
openocd -f interface/ftdi/um232h.cfg -c "adapter speed 400" -c "transport select jtag" \
  -c "jtag newtap cpld tap -irlen 10 -expected-id 0x0150803f" -c init -c scan_chain -c shutdown
# build, check, program, verify
target/release/fit1508 blink.tt2 -device P1508C84 -preassign keep -strategy jtag on ...
target/release/atf15xx-tool svf -d ATF1508AS:pv:blink.jed -o blink.svf
tools/silicon/program.sh blink.svf blink.jed
target/release/atf15xx-tool svf -d ATF1508AS:verify:blink.jed -o blink-verify.svf   # readback only
```

## The periodic silicon check

`tools/silicon/check.sh` checks in one run that what the current tools build still works on the
chip: it builds every bench design (the Verilog ones, `tests/rtl/v*.v`, also part of the RTL
tests, through the Yosys flow, `vblink` timing-driven for the 66.6 MHz oscillator; the `.tt2`
ones in `designs/` through the fitter), proves each against
its source (`tools/sim/equiv.py`), then programs and exercises them one by one on the bench: the
Verilog flow (`exp_verilog.py`), the 40-bit carry chain over boundary scan (`exp_vcnt40.py`) and
driven over EXTEST (`exp_dbg_seq_vcnt40.py`), XOR synthesis (`exp_vxor.py`), a D and a T
flip-flop under every setting of the XOR's fuses (`exp_txor.py`: PT2 is not on a T flip-flop's
XOR, spec F2.8 row 6a; a lender's register), an accumulator as the fitter builds it and as a
lookahead adder over foldbacks (`exp_vacc8.py` on two builds of `vacc8`, spec F9.15),
foldbacks hosted on fast input registers (`exp_vaccr.py`), a cascade chain through an input
register and a lender and into an XOR cell (`exp_chain.py` on two fits of `chain.tt2`, and
with the lender patched to three more settings), the
output enable from PT5 under its four fuse settings (`exp_oept5.py`), OE1 as
a global output
enable (`exp_oe1.py`), a counter whose outputs OE1 turns off reading its registers, not the
pins the bench drives (`exp_voecnt.py`; the vendor's fit of it reads a pin, spec F2.8 rule 16),
tri-states that are not one buffer on a pin (`exp_vtri.py`: two drivers on one pin and a Z in a
`case`, spec F7.4.2a), a tri-state pin's level assigned to another pin, which stays driven
(`exp_vcopy.py`), an input register lending its PTs to a cascade (`exp_inreg_cascade.py`),
foldbacks (`truth.py` on `fold3`, `exp_fold4.py` for a two-level foldback OE), the lender cells
(`exp_lender.py`) with their negative control (one fuse flipped: exactly one output must go wrong),
and the lender test again, which leaves a correct image on the chip. One line per check, a summary,
exit 1 if anything failed; each experiment's whole output is kept in
`.scratch/silicon/exp_<n>.out` (about 11 minutes). Which experiment vouches for which macrocell
setting, and what the fitter writes that none does: `tools/fuzzers/fuse-coverage`. Needs Yosys, iverilog or Verilator, OpenOCD and the bench: the FT232H shows
up only as USB `0403:6014` (no tty), the Uno as `/dev/ttyACM0`. Known bench effect (2026-11-30,
log 06): `vcount`'s hand-toggled clock (Uno D4 → P81) is now and then counted twice and the counter
now and then clears, with the vendor's image of the same netlist too, so the Verilog-flow check
fails in about half or more of the runs; a failure there that the vendor's image does not show
would be ours (log 06 has the comparison).

**Never program an image built with `jtag off` on the bench** (the vendor examples often are): the
JTAG pins become I/O and the device can only be recovered with 12 V on OE1 (breakout JP2 position
2-3). `program.sh` refuses such images unless `ALLOW_JTAG_DISABLE=1`. (`atf15xx-tool program`, the
general programming command, only warns: a design may need those pins.)

ATMISP-style SVFs use a 10-bit IR; OpenOCD plays the SVF's own lengths, so the `-irlen 3` in the
original notes also works, but `-irlen 10` matches the device. Log: `docs/worklog/06-silicon.md`.

## Bench (Arduino Uno R3)

`bench/` turns an Uno into a test instrument (`make -C tools/silicon/bench flash`): drive/read/
count/pulse on D2–D5, D8, D9, A5, a Timer1 clock on D9 and exact bursts (examples bring their own
Uno firmware where they need more, e.g. the SPI slave in `examples/spi/uno`). Wiring and results:
`docs/worklog/06-silicon.md`. Edge counts (`c`) of firmware 3 are stretched: the window is a busy
loop that the counting interrupts slow down, 9.3 µs per counted edge (2026-12-03), so a count c of
a rate f is f / (1 − k f): 4 % high at 4 kHz, 18 % at 19 kHz; `exp_ring.py` calibrates k from two
taps of a divider. Firmware 4 (`bench.c` since 2026-12-04, on the bench's Uno since 2026-12-05)
times the window with Timer2: 0.01 µs per edge by the same calibration. `bench.py` takes both
(`Bench.version`).

```
make -C tools/silicon/bench flash            # the firmware onto the Uno
python3 tools/silicon/bench/exp_ring.py      # its calibration line reports the stretch per edge
```
 Experiments: `exp_ring.py` (ring oscillators through a feedback and through a pin),
`probe_blink.py`, `exp_state_prio.py`, `exp_verilog.py`,
`exp_lender.py` (a fitter feature end to end: fit, prove, program, drive over EXTEST, with a
negative control),
`truth.py` (exhaustive combinational test). Opening the serial port resets the Uno (all lines float
for ~1.5 s): open the bench and drive the CPLD inputs *before* programming.

**Tie every unused dedicated input** (GCLK2/OE2, OE1, GCLR) or keep `pin_keep on`: floating inputs
made a correct design misbehave (F2.9).

## Boundary scan (reading inputs, outputs and registers over JTAG)

`atf15xx-tool` (spec D1) reads the running device over JTAG: `cargo run -p atf15xx-tool -- sample
--map out/design.map.json` prints inputs, outputs and every register whose macrocell output mux taps
the register (all registers of designs built by the flow: `observable_registers`, the default) by
pin and by Verilog name; `watch`, `capture -o trace.vcd`, `drive` and `seq` do the rest. The cell
maps are generated at build time from the BSDL files (spec D1.2). SAMPLE does not disturb the
device; EXTEST drives the pins from the scan cells until BYPASS. There is no INTEST: registers can be
read, not written. The bench experiments (`bench/exp_vcnt40.py`, `exp_inreg_cascade.py`,
`exp_dbg_seq_vcnt40.py`) call it with `--json`.
