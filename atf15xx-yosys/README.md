# atf15xx-yosys — the Verilog → ATF15xx flow on Yosys

The library behind `atf15xx-tool build` (until 2026-11-29 this crate was `atf15xx-synth`, with its
own binary) and, with feature `yosys`, the Yosys plugin `synth_atf15xx`
([`tools/yosys-plugin`](../tools/yosys-plugin/README.md)). It is the **front end** only: the
synthesis scripts (`data/`), the netlist import from Yosys's JSON or straight from RTLIL,
word-level lowering (`wordmap`), constraints, and the outputs (`.jed`, `.svf`, reports). It
prepares one candidate netlist per mapping and lowering; `atf15xx-fit` searches them and decides
which fit is kept (spec F10.1).

```
design.v ──Yosys per mapping (data/synth_atf15xx*.ys)──► netlist ──lowering per form──► import
   ──► atf15xx_fit::search::Candidate ... ──atf15xx_fit::search::search_all / best──► the kept fit
   ──► design.jed ──atf15xx_arch::isp::generate──► design.svf (Program/Verify, as ATMISP 7.3 writes it)
```

All open source: Yosys (ISC) and this workspace's crates; the vendor fitter and ATMISP are only
oracles. Spec: `docs/architecture/fitter/07-yosys-flow.md` (§F7.4 mapping rules, §F7.5
constraints) and `09-yosys-integration.md` (F9). Work log: `docs/worklog/05-verilog-flow.md`.

## `atf15xx-tool build`

* `atf15xx-tool build DESIGN.v... -d PART [-c FILE.acf] -o OUT`: Verilog to JED, SVF and reports
  * `-d, --device PART`: `ATF1502AS-PLCC44`, `ATF1504ASV-TQFP100`, an ordering code
    (`ATF1508AS-10JU84`), a fitter name (`P1504C44`) or a CUPL name (`f1504plcc44`)
  * `--top NAME`: top module (default: Yosys's choice)
  * `-c, --constraints FILE`: constraints file (below)
  * `--pin NAME=PIN`: pin of one port bit, e.g. `q[3]=8` (repeatable)
  * `--option KEY=VALUE`: any vendor fitter strategy, e.g. `jtag=off`, `logic_doubling=on` (repeatable)
  * `--fmax MHZ`: register-to-register target
  * `--optimize area|speed|density`: how much delay a macrocell is worth (spec F8.7); every
    goal fits the same strategies and keeps the fit with the lowest `macrocells × delay^e`
    * `area` (default, e = 0.5): balanced; a faster fit is taken when it costs few macrocells
    * `speed` (e = 2): the fastest fit that is worth its macrocells
    * `density` (e = 0.1): the fewest macrocells, unless one more buys much speed
    * the build lists the trade-offs it saw (macrocells / longest delay); `--fmax` asks for one
      by its speed
  * `--grade -7|-10|-15|-20|-25`: speed grade for timing (default `-10`)
  * `--fit-time S`: no further strategy is started after S seconds once there is a fit
    (default 25; without a fit the search goes on for up to 60 s)
  * `--map auto|none|words|abc-lut4|abc-lut6|abc-lut8|abc-gates|abc-sop`: logic mapping (spec F9.9)
    * `auto` (default): the gate (`none`) and word-level (`words`) mappings, each fitted, the best
      kept; for `speed` and `density` also `abc-lut4` and `abc-lut6`; for `area` those two only
      when neither of the others fits
    * `abc-sop` needs Yosys 0.68 or older
  * `--max-products N`: product terms per cell when inlining or splitting (default 10, at most 30)
  * `--no-toggles`: keep counters as D flip-flops
  * `--init error|ignore|invert`: Verilog initial values of 1 (default `error`; `invert` stores such
    registers inverted, assuming power-up 0)
  * `--emit-tt2`: also write the fitted netlist as `.tt2` and the equivalent vendor command line
    (`<top>.vendor-cmd`), for the vendor fitter as an oracle
  * `--no-svf`, `--svf-rev-c`: no SVF, or SVF revision C instead of D
  * `--timestamp TEXT`: the JEDEC `Created:` and SVF `Created on:` text (reproducible output)
  * `--yosys PATH`: the Yosys executable (0.33 to 0.71; default `yosys` on the `PATH`)
  * writes into OUT
    * `<top>.jed`, `<top>.svf`
    * `<top>.fit` (fit report), `<top>.pin`, `<top>.timing.rpt`
    * `<top>.pins.json` (port bit → pin), `<top>.map.json` (cell → macrocell, for the debugger)
    * `<top>.fitted.v`: the fitted implementation with the design's ports (post-fit simulation)
* `atf15xx-tool yosys-script`: print the bundled synthesis script
  * It reads one techmap rule from `atf15xx_pmux_z.v` in Yosys's working directory (a `'z` in
    a `case` statement); `atf15xx-tool yosys-script --pmux-z-rule` prints that file.
* Tri-states: `build` takes `inout` and tri-state `output` ports in any shape (several
  drivers on a pin, a `'z` behind another branch of `?:`, in a `case`, from an `always`
  block; an internal tri-state bus becomes logic). One buffer per pin: with several drivers
  the pin is enabled when any is and drives the OR of the enabled data. `fit-json` and the
  Yosys plugin take the plain shape only (one `en ? d : 'z` straight on a port) and refuse
  the others.
* `atf15xx-tool fit-json NETLIST.json -d PART -o OUT`: fit a netlist made with that script
  (skips Yosys; the same options as `build`)

```
atf15xx-tool build design.v -d ATF1504AS-PLCC44 -c design.acf -o out --fmax 50
```

## Constraints file (`.acf`)

One directive per line, `#` comments. Entries override the Verilog attributes.

* Pins and ports
  * `device PART`: the part (overridden by `-d`)
  * `set_io NAME PIN...`: pin of a port bit; a range takes pins LSB first (`set_io q[3:0] 4 5 6 8`)
  * `fast NAME...`: fast slew rate on outputs
  * `open_collector NAME...`: open-collector outputs
  * `low_power NAME...`: macrocell low-power mode
* Device options
  * `bus_keeper on|off`: pin keeper on all I/O pins (one device-wide fuse; default on)
  * `pullup tms|tdi on|off`: JTAG pull-ups (default off)
  * `input_transition_detect gclk1|gclk2|gclk3|all on|off`: ITD on the clock pins (default on)
  * `power_down pd1|pd2 on|off`: PD pins as power-down inputs (default off)
  * `power_reset on|off`, `security on|off`
  * `jtag off`: JTAG pins as I/O (reprogramming then needs 12 V on OE1)
  * `option KEY VALUE`: any vendor fitter strategy
* Timing (spec F8.7)
  * `fmax MHZ`: register-to-register target
  * `clock PORT MHZ`: target for the registers of one clock
  * `tpd NS`, `tco NS`, `tsu NS`: pin-to-pin, clock-to-output and setup limits
  * `optimize area|speed|density`: the goal, as `--optimize`

* Verilog port attributes: the per-port settings in the design itself
  * `(* LOC = "43" *)`, `(* LOC = "4 5 6 8" *)`: pin, or pins of a vector LSB first
  * `(* FAST *)`, `(* OPEN_COLLECTOR *)`, `(* LOW_POWER *)`

```
# design.acf
device   ATF1504AS-PLCC44
set_io   clk 43
set_io   q[3:0] 4 5 6 8
fast     q[0]
clock    clk 50
optimize speed
```

With the keeper off every unused input-capable pin floats: tie unused dedicated inputs
(GCLK/OE/GCLR) on the board (silicon: floating ones caused intermittent errors, spec F2.9).

## The Yosys plugin `synth_atf15xx`

The same flow inside Yosys, as a plugin (details in [`tools/yosys-plugin`](../tools/yosys-plugin/README.md)).

* built against the installed Yosys (0.71, or older: the bridge detects the name API from the
  headers); the Docker image has it installed (`yosys -m atf15xx`)
* with Yosys older than 0.71, `-map auto` can keep a different, equally valid fit than
  `atf15xx-tool build`: the mappings run in one Yosys session, and Yosys before 0.71 carries
  global name state from one to the next (from 0.71 the two agree fuse for fuse)

* `synth_atf15xx -top NAME -part PART -o DIR`: synthesize, fit and write the outputs into DIR
  * `-c FILE.acf`, `-fmax MHZ`, `-grade G`, `-optimize area|speed|density`, `-option KEY=VALUE`,
    `-no-toggles`: as for `build`
  * `-map auto|gates|words|abc-lut4|abc-lut6|abc-lut8`: as `--map` (`gates` is `build`'s `none`)
  * `-write-back`: afterwards the design is the fitted implementation (`<top>` with its ports over
    `<top>_atf15xx`), for `stat`, `write_verilog` and `sim`
  * `-no-annotate`: no `atf15xx_mc`/`atf15xx_pin` attributes on the synthesized netlist
  * `-check-json`: also build the netlist through Yosys's JSON backend and fail unless both agree

```
# build the plugin against the installed Yosys, then use it
tools/yosys-plugin/build.sh
yosys -m tools/yosys-plugin/atf15xx.so -p 'read_verilog -sv design.v; synth_atf15xx -top design -part ATF1508AS-PLCC84 -o out -write-back; stat'
```

## Tests and debugging

* `cargo test -p atf15xx-yosys`: unit tests
* End to end over the RTL test designs (`tests/rtl`, `tests/rtl/README.md`): each design built on
  its parts and its fit checked against its Verilog, one test per design and part
  ```
  cargo test --release -p atf15xx-tool --test rtl -- --ignored
  ```
* `ATF15XX_FLOW_DEBUG=1`: print the strategies, the per-cell covers and the optimisation decisions
* `ATF15XX_FLOW_TRACE=CELL`: follow one cell through collapse
* `ATF_FIT_DEBUG=1`: the fitter's PT demand, UIM routing failures and placement
