# atf15xx-tool

One command line for ATF1502AS/1504AS/1508AS CPLDs, from Verilog to a programmed and debugged chip.

* `build`, `fit-json`, `yosys-script`: Verilog to JED and SVF (see [`atf15xx-yosys`](../atf15xx-yosys/README.md))
* `fit`: a CUPL `.tt2` netlist to JED (see [`atf15xx-fit`](../atf15xx-fit/README.md))
* `program`, `erase`: the chip over JTAG (below)
* `svf`, `chain`, `jed`, `jtag-guard`: programming files, ATMISP-compatible (below)
* `config`: the device configuration as text (below)
* `part`, `idcode`, `probe`, `sample`, `watch`, `capture`, `drive`, `seq`: in-circuit debugging
  over boundary scan (below)

## Programming the hardware

Needs OpenOCD 0.12 or later and a JTAG adapter wired to the chip. The tool starts OpenOCD itself
and stops it when done.

* `atf15xx-tool program JED --part PART`: erase, program and verify
  * writes the program-and-verify SVF from the JED and plays it through OpenOCD; the SVF's
    read-back is the verify, so a mismatch fails the command
  * the chip's IDCODE must match `--part`
  * `--svf FILE`: also keep the SVF that is played
  * an image built with `jtag off` is programmed after a warning: its JTAG pins become I/O, and the
    chip can then only be reprogrammed after a 12 V erase on OE1
* `atf15xx-tool erase --part PART`: erase every fuse (no logic, JTAG port enabled) and blank-check

Options of every JTAG command (`program`, `erase` and the debugger's):

* `--part PART`: the part, e.g. `ATF1508AS-PLCC84` (default)
* `--interface FILE`: OpenOCD interface file of the adapter
  * default `interface/ftdi/um232h.cfg`: an FT232H with AD0 = TCK, AD1 = TDI, AD2 = TDO, AD3 = TMS
  * e.g. `interface/jlink.cfg`, `interface/cmsis-dap.cfg`
* `--speed KHZ`: JTAG clock (default 400)
* `--openocd-file FILE`: more OpenOCD configuration files (repeatable)
* `--openocd-cmd CMD`: more OpenOCD commands before `init` (repeatable), e.g. `adapter serial
  FT1234` to pick one of several adapters
* `--openocd PATH`: the OpenOCD executable
* `--port N`: Tcl port of the OpenOCD it starts (default 6666)
* `--connect HOST:PORT`: use an OpenOCD that is already running, instead of starting one
  * `--tap NAME`: its TAP (default `cpld.tap`)

```
atf15xx-tool program out/design.jed --part ATF1504AS-PLCC44 --speed 4000
atf15xx-tool program out/design.jed --part ATF1504AS-PLCC44 --interface interface/jlink.cfg
atf15xx-tool erase --part ATF1504AS-PLCC44
```

## Programming files (ATMISP-compatible)

A reference implementation of the conversions of Microchip ATMISP 7.3 (module
`atf15xx_tool::isp`): chain files and JEDEC to SVF, bit for bit as ATMISP writes it (spec §1–§11,
CLI §10; 145 oracle vectors in `tests/vectors`). These commands never touch hardware.

* `atf15xx-tool svf [CHAIN.chn] -o OUT.svf`: a chain to SVF
  * `-d, --device NAME:INSTRUCTION[:JED][:w=WIDTH][:noid]`: build the chain from devices instead
    of a chain file (repeatable); INSTRUCTION is `pv` (program and verify), `erase`,
    `blank-check`, `verify`, `bypass`, `load`, `secure`, …
  * `--drive X=DIR`: map Windows drive `X:` in the chain's JEDEC paths to DIR (repeatable)
  * `--rev c|d`: SVF revision (default d)
  * `--tck US`: TCK period in µs (default 1)
  * `--strict`: correct ATMISP's SVF defects (spec §9.4), which are otherwise reproduced
  * `--timestamp TEXT`: the date text of the SVF and Load JEDEC headers
* `atf15xx-tool chain create -d SPEC... -o OUT.chn`: write an ATMISP chain file
* `atf15xx-tool chain show CHAIN.chn`: print a chain file
* `atf15xx-tool jed info FILE.jed`: what a JEDEC file holds
* `atf15xx-tool jtag-guard --jed FILE.jed [--svf FILE.svf]`: exit 1 if the image would disable JTAG

```
atf15xx-tool svf -d ATF1508AS:pv:design.jed -o design.svf
atf15xx-tool svf design.chn --drive C=$HOME/.wine32/drive_c -o design.svf
atf15xx-tool svf -d UNKNOWN:bypass:w=8 -d ATF1508AS:erase --rev c --tck 10 -o erase.svf
atf15xx-tool chain create -d ATF1502AS:pv:C:\\work\\a.jed -o a.chn
```

## Device configuration as text

The text form names every fuse (spec [C1–C3](../docs/architecture/config/README.md)): each used
macrocell's product terms (`pt1 = "uim0 & !uim3"  # MC12.fb & !MC5.pad`) and its 21 fields, the
UIM and global-OE selections, and the global settings, omitting what is at the vendor's
empty-design value. By hand, a product term can name its signals (`pt1 = "MC12.fb & !MC5.pad"`):
`config build` routes them through the block's UIM and `config show` gives the muxes back.

* `atf15xx-tool config show FILE [-d DEVICE] [--all] [-o OUT]`: a JED (any) or `.cfg.toml` as text
* `atf15xx-tool config build FILE.cfg.toml -o OUT.jed [-d DEVICE] [--created TEXT]`: text to JED
* `atf15xx-tool config diff A B`: field-level differences (e.g. ours against the vendor's JED);
  exit 1 if any

```
# edit a fitted design as text and rebuild its JED
atf15xx-tool config show out/design.jed -o design.cfg.toml
atf15xx-tool config build design.cfg.toml -o patched.jed
atf15xx-tool config diff out/design.jed patched.jed
```

## In-circuit debugging (JTAG boundary scan)

Module `atf15xx_tool::dbg` (feature `jtag`, on by default), through OpenOCD (options above).
Specification: [docs/architecture/debug/01-boundary-scan.md](../docs/architecture/debug/01-boundary-scan.md).
The boundary register of each part comes from the Atmel BSDL files of the prjbureau submodule,
generated into `atf15xx-arch` at build time and checked against its device tables.

What it shows: every pad, and for every macrocell (with or without a pin) its output enable and
its output-mux value, i.e. a register's Q when the output taps it, while the device runs.
Registers cannot be written (the parts have no INTEST); driving pins disconnects the logic from
all pins while it lasts.

* `atf15xx-tool part [--cells]`: the part's JTAG description and cell map (no hardware)
* `atf15xx-tool idcode`: read and check the IDCODE, measure the boundary register
* `atf15xx-tool probe`: auto-probe the JTAG chain, identify devices by IDCODE
* `atf15xx-tool sample`: one SAMPLE snapshot (the device keeps running)
  * `--map OUT/<top>.map.json`: name design signals as in Verilog (the flow writes this file)
  * `--all`: also every macrocell's pad, `oe` and `out`
  * `--json`: JSON output
* `atf15xx-tool watch`: repeated SAMPLE, printing every change with a timestamp
  * `--map FILE`, `--interval MS` (default 100), `--count N` (default: until interrupted)
* `atf15xx-tool capture -o FILE.vcd`: repeated SAMPLE into a VCD file (GTKWave, Surfer, …)
  * `--map FILE`, `--interval MS` (default 0: as fast as possible), `--count N` (default 1000)
* `atf15xx-tool drive --yes-drive-pins ASSIGN...`: EXTEST, drive pins, read the pads back, give
  the pins back; assignments by macrocell, pin or signal (`MC16=1 4=0 led=1`)
  * `--map FILE`: name signals
  * `--allow-inputs`: also drive pins the design uses as inputs
  * `--hold MS`: keep driving before giving the pins back
* `atf15xx-tool seq --yes-drive-pins [SCRIPT|-]`: a scripted EXTEST session, one answer per line
  (spec D1.7), to stimulate a design's inputs, e.g. a bus, step by step while its logic runs
  * script commands: `drive SIG=V ...` (buses as `d=0x5A`), `float SIG ...`, `scan`,
    `print SIG ...`, `expect SIG=V ...`, `wait MS`
  * exits 1 if an `expect` failed
  * `--map FILE`, `--allow-inputs`; `--hold-outputs`: keep undriven pins as they were at the start

```
atf15xx-tool sample --map out/design.map.json
atf15xx-tool capture --map out/design.map.json --count 5000 -o trace.vcd
atf15xx-tool drive --yes-drive-pins --map out/design.map.json rst=1 --hold 10
```

## Library and tests

* Library: `Part` (cell map), `Jtag` (transport trait) with `OpenOcd`, `Scanner` (IDCODE, SAMPLE,
  EXTEST, BYPASS), `design::signals` (naming), `snapshot` (views, changes, VCD), `session`
  (scripted EXTEST sessions), `isp` (programming files)
* `cargo test -p atf15xx-tool`: all 24 BSDL files, the bench map, a simulated TAP, the ATMISP vectors
* `tools/silicon/check.sh`: everything on the bench chip (see [`tools/silicon`](../tools/silicon/README.md))
