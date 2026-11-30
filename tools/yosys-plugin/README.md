# Yosys plugin

`atf15xx.so` adds the pass **`synth_atf15xx`** to Yosys. Its implementation is Rust
(`atf15xx-yosys`, feature `yosys`: `src/plugin.rs`, `src/plugin/rtlil.cc`), connected to Yosys through a [`cxx`](https://cxx.rs) bridge rather
than a JSON text interchange (spec F9.7). It works in four steps:

1. **Rust drives Yosys.** The flow's synthesis script (single-sourced in `atf15xx-yosys`) runs
   through `Pass::call`.
2. **Rust reads RTLIL in-process.** Modules, ports, cells and wires cross the bridge as shared
   structs, with the JSON backend's bit numbering and value encoding.
3. **The design is fitted.** The flow fits it and writes `<top>.jed`, `.svf`, `.fit`, `.pin`,
   `.pins.json`, `.map.json` and `.timing.rpt`.
4. **The placement goes back into the design.** Every placed wire gets `atf15xx_mc` and
   `atf15xx_pin` attributes (`atf15xx_mc_<bit>` for a bit of a vector), so
   `select a:atf15xx_mc`, `stat` and `write_verilog` see it.

```
tools/yosys-plugin/build.sh          # against the installed Yosys -> tools/yosys-plugin/atf15xx.so
yosys -m tools/yosys-plugin/atf15xx.so \
    -p 'read_verilog -sv d.v; synth_atf15xx -top d -part ATF1508AS-PLCC84 -c d.acf -o out -fmax 66.6 -check-json'
```

(The root `Dockerfile`'s image has it installed: `yosys -m atf15xx`.)

* `synth_atf15xx -top NAME -part PART -o DIR`: synthesize, fit and write `<top>.jed`, `.svf`,
  `.fit`, `.pin`, `.pins.json`, `.map.json`, `.timing.rpt` and `.fitted.v` into DIR
  * `-c FILE.acf`, `-fmax MHZ`, `-grade G`, `-no-toggles`, `-option KEY=VALUE`: as
    `atf15xx-tool build`'s `-c`, `--fmax`, `--grade`, `--no-toggles`, `--option`
  * `-optimize area|speed|density`: the goal, as `--optimize`
  * `-map auto|gates|words|abc-lut4|abc-lut6|abc-lut8`: as `--map`; `auto` fits the goal's
    candidate mappings (gates and words, plus ABC's LUT4 and LUT6 for speed and density) and keeps
    the best
  * `-write-back`: afterwards the design is the fitted implementation (`<dir>/<top>.fitted.v`:
    `<top>` with its own ports over `<top>_atf15xx`, the chip's functional model for the fit's
    fuses), so that `stat`, `write_verilog` (post-fit simulation) and `sim` see what was fitted
  * `-no-annotate`: no `atf15xx_mc`/`atf15xx_pin` attributes
  * `-check-json`: also build the netlist through Yosys's JSON backend and fail unless the two
    netlists are identical
* `check_corpus.sh CORPUS ["-optimize density"]`: compare the plugin with a corpus the CLI built
  with the same goal

```
yosys -m tools/yosys-plugin/atf15xx.so -p 'read_verilog -sv d.v; synth_atf15xx -top d -part ATF1504AS-PLCC44 -o out -write-back; stat; write_verilog -noattr post.v'
```

Checked (2026-11-24): `-check-json` passes on all 34 open-flow corpus builds and on
SELFPROGRAMBOARD, and every JED is fuse-identical to `atf15xx-tool build`'s
(`check_corpus.sh`). Yosys's internal names embed the source path as given, and the fit follows
names; since 2026-11-29 `synth_atf15xx` removes the sources' common directory from them and
re-reads the design with its names in sorted order (pass `atf15xx_canonical_names`, then
`write_rtlil -sort` / `read_rtlil`, with `-readable` from Yosys 0.71; the CLI does the same), so
the result no longer depends on how the sources were read: absolute or relative paths, from any
directory, give the CLI's fuses (spec F9.7). With Yosys older than 0.71, `-map auto` can keep a
different, equally valid fit than the CLI: the mappings run in one Yosys session, which carries
global name state from one to the next (`counter64` with Yosys 0.69: 67 macrocells either way,
fmax 100 MHz in the plugin against 55.6 MHz from the CLI; each mapping alone gives the CLI's fuses).


## Feasibility probe

`atf15xx_probe.cc` is a minimal Yosys pass, built against the installed Yosys:

```
cd tools/yosys-plugin && yosys-config --build atf15xx_probe.so atf15xx_probe.cc
```

The C++ API follows the Yosys version (0.71 moves names into a "twine" pool:
`design->twines().unescaped_str(id)`; `log_id` is gone). `build.rs` detects the name API from
the installed headers (`ATF15XX_TWINES`, and the Rust cfg `atf15xx_twines` for `write_rtlil
-readable`), so the bridge builds against 0.71 and older (checked with 0.69, 2026-11-30); it must
still be rebuilt and checked (`-check-json`, `check_corpus.sh`) on every Yosys bump.
