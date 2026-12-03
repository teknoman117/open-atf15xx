# open-atf150x

An open toolchain for the **Microchip (Atmel) ATF1502AS, ATF1504AS and ATF1508AS** CPLDs, from
Verilog to a programmed chip, with no vendor software in the path:

```
design.v ──atf15xx-tool build──► design.jed, design.svf ──atf15xx-tool program──► chip
           (Yosys + our fitter: placement, PTs, UIM, timing)
```

## Building from source

* Requirements
  * Rust (stable)
  * Yosys 0.33 to 0.71 on the `PATH`, for `atf15xx-tool build`; its development files
    (`yosys-config`) for the Yosys plugin
  * optional: Verilator or Icarus Verilog, for the simulation side of the equivalence checks
  * optional: OpenOCD 0.12 or later and a JTAG adapter, for programming
* The architecture tables are generated at build time from the prjbureau submodule and
  `atf15xx-arch/data/`
* `docker build --target dev -t open-atf150x-dev .`: an image with what the repository's own checks
  run on (Rust, Verilator, Icarus Verilog, wine for the vendor fitters), at pinned versions

```
git clone --recurse-submodules https://github.com/teknoman117/open-atf15xx   # with prjbureau
cd open-atf15xx                    # (an existing checkout: git submodule update --init)
cargo build --release              # every tool, in target/release/
cargo install --path atf15xx-tool  # atf15xx-tool on the PATH
tools/yosys-plugin/build.sh        # the Yosys plugin, against the installed Yosys
cargo test --release --workspace
```

## Usage

One command, `atf15xx-tool`, takes a Verilog design to a programmed chip. It needs Yosys (0.33 to
0.71) on the `PATH` for `build`, and OpenOCD (0.12 or later) with a JTAG adapter for `program`;
build it as above, or use the Docker image (below), which has all of them.

* `atf15xx-tool build DESIGN.v -d PART -o OUT`: Verilog to `.jed` and `.svf`
  * `-d PART`: e.g. `ATF1508AS-PLCC84`, `ATF1504AS-TQFP100`, or an ordering code (`ATF1504AS-10JU44`)
  * `-c FILE.acf`: constraints (pins, timing targets, fitter options); pins can also be given as
    `(* LOC = "43" *)` port attributes
  * `--fmax MHZ`: register-to-register target
  * `--optimize area|speed|density`: balanced (default), the fastest fit worth its macrocells,
    or the fewest macrocells; the build lists the trade-offs it saw
  * `--no-retime`: keep every register where the design has it. By default logic behind
    registers may be computed in front of them: fewer macrocells and logic levels, and a
    longer input setup time (the build reports it)
  * writes `OUT/<top>.jed`, `.svf`, the fit report `.fit`, `.pin`, `.pins.json`, `.map.json`,
    `.timing.rpt` and `.fitted.v` (post-fit simulation model)
* `atf15xx-tool program JED --part PART`: erase, program and verify over JTAG
  * `--interface FILE`: OpenOCD interface file of the adapter (default `interface/ftdi/um232h.cfg`,
    an FT232H with AD0 = TCK, AD1 = TDI, AD2 = TDO, AD3 = TMS)
  * `--speed KHZ`: JTAG clock (default 400)
  * the chip's IDCODE must match `--part`; a verify mismatch fails the command
  * an image built with `jtag off` is programmed after a warning: its JTAG pins become I/O, and
    the chip can then only be reprogrammed after a 12 V erase on OE1
* `atf15xx-tool erase --part PART`: erase (no logic, JTAG enabled) and blank-check

```
atf15xx-tool build design.v -d ATF1508AS-PLCC84 -c design.acf -o out
atf15xx-tool program out/design.jed --part ATF1508AS-PLCC84 --speed 4000
```

More in the crates' READMEs:

* [`atf15xx-yosys`](atf15xx-yosys/README.md): every `build` option, the constraints file, the Yosys
  plugin `synth_atf15xx`
* [`atf15xx-tool`](atf15xx-tool/README.md): programming options and adapters, SVF and chain files
  (ATMISP-compatible), the boundary-scan debugger, the configuration as text
* [`atf15xx-fit`](atf15xx-fit/README.md): fitting CUPL `.tt2` netlists, and drop-in fitter command
  lines (`fit1502`/`fit1504`/`fit1508`)
* [`atf15xx-sim`](atf15xx-sim/README.md): timing analysis, simulation and decoding of any JED
* [`examples/`](examples/README.md): complete designs with constraints and bench tooling

## Docker

The image is the whole toolchain, for machines without Yosys, Rust or OpenOCD and for automation.

* `docker build -t open-atf150x .`: build the image from the checkout (with the prjbureau
  submodule); Yosys is cloned and built at the pinned version (0.71) during the build
  * `yosys`, with the plugin installed (`yosys -m atf15xx`)
  * `atf15xx-tool`, `atf15xx-sim`, `fit1502`/`fit1504`/`fit1508`
  * `openocd` (0.12), for programming
* `docker run --rm -u "$(id -u):$(id -g)" -v "$PWD":/work -w /work open-atf150x COMMAND`: run a
  command on the current directory, writing files as the host user
* JTAG commands (`atf15xx-tool program`, `erase`, the boundary-scan debugger) need the USB adapter
  * `--device /dev/bus/usb`: give the container the host's USB devices
  * run them as the container's root (no `-u`): the adapter's device node belongs to a host group
  * without USB access OpenOCD reports `unable to open ftdi device`

```
git submodule update --init
docker build -t open-atf150x .

# build a design in the current directory
docker run --rm -u "$(id -u):$(id -g)" -v "$PWD":/work -w /work open-atf150x \
    atf15xx-tool build design.v -d ATF1508AS-PLCC84 -o out

# program it over the USB JTAG adapter
docker run --rm --device /dev/bus/usb -v "$PWD":/work -w /work open-atf150x \
    atf15xx-tool program out/design.jed --part ATF1508AS-PLCC84

# the same flow inside Yosys
docker run --rm -u "$(id -u):$(id -g)" -v "$PWD":/work -w /work open-atf150x \
    yosys -m atf15xx -p 'read_verilog -sv design.v; synth_atf15xx -top design -part ATF1508AS-PLCC84 -o out'
```

## Repository contents

| crate | what |
|---|---|
| [`atf15xx-arch`](atf15xx-arch) | architecture and fuse-map database, JED decoding, the device configuration model and its text form, the JEDEC reader and writer, and the programming files (chain files, SVF) |
| [`atf15xx-tt2`](atf15xx-tt2) | the CUPL `.tt2` netlist format (a library): reader, canonical writer, semantic checks |
| [`atf15xx-fit`](atf15xx-fit) | fitter library: netlist IR (from `.tt2` via `atf15xx-tt2`, and back), netlist optimisation and the timing-driven strategy search, placement, PT allocation, UIM routing, foldbacks, XOR synthesis, fuse assembly through `atf15xx-arch`'s configuration model; its command line is `atf15xx-tool fit` |
| [`atf15xx-sim`](atf15xx-sim) | functional model, simulator, Verilog emitter and static timing analyser for any ATF15xx JED |
| [`atf15xx-yosys`](atf15xx-yosys) | Verilog → JED/SVF, the Yosys front end: the synthesis scripts, the netlist import (JSON or RTLIL), word-level lowering, constraints, init-value policy, output files (its command line is `atf15xx-tool build`); the fitting itself is `atf15xx-fit`'s; with feature `yosys`, the Yosys plugin `synth_atf15xx` (Rust behind a `cxx` bridge to RTLIL, built against the installed Yosys, [`tools/yosys-plugin`](tools/yosys-plugin/README.md)) |
| [`atf15xx-tool`](atf15xx-tool) | the command line: `build` (Verilog), `fit` (`.tt2`), programming files (`svf`, `chain`, `jed`), `program`/`erase`, the in-circuit boundary-scan debugger, and `config` (the configuration as text) |

Example designs (Verilog, constraints, bench tooling) in [`examples/`](examples/README.md): an SPI master
(ATF1504AS and a bench ATF1508AS variant driven over JTAG, with the Uno as SPI slave), the
SELFPROGRAMBOARD CPLD and the breakout-atf1508as board's 64-bit shift register.

## License

ISC (`LICENSE`), the licence of Yosys and nextpnr, for everything in this repository, including the
example designs ported from the author's MPL-2.0 CUPL sources (relicensed by the author). prjbureau
(submodule) is 0BSD.
