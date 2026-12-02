# atf15xx-fit

Fitter core (back end) for ATF150xAS CPLDs, front-end agnostic:

* `.tt2` input through the crate `atf15xx-tt2` (spec F3, `docs/architecture/fitter/03-tt2-format.md`); `tt2out` writes a netlist back as `.tt2`;
* `netlist::Design` — IR: SOP cells with D/T/latch storage, clock/CE/AR/AP/OE and pin/node
  constraints, plus vendor-like transformations (comb-node collapse, register absorption,
  special-function legalisation, sum splitting);
* `logic` — SOP algebra and a small minimiser; `cuts` — the cut mapper (spec F4.2a);
* `passes` — the Verilog flow's netlist passes in their order (`opt`, `cuts`, the vendor-like
  transformations; spec F10.3); `order` — the cell orders (spec F9.13);
* `retime` — state-only nodes retimed into registers (spec F4.2b); in `opt` also the longest
  paths flattened (F4.2c) and block-sized groups for wide cells (F9.8a);
* `search` — the strategy search the Verilog flow uses and the one ranking of fits (`rank`): a
  front end hands it candidate netlists (`search_all`, `best`) and gets the best fit back;
* `fit::fit_design(device, design, &Options)` — placement, global nets, PT allocation (cascade,
  foldback, logic doubling), UIM routing, fuse assembly → `FitResult`;
* `jed` — JEDEC writer (`write`, region-structured, our own layout) and reader (`parse`);
* `cli` — the shared command line of the `fit1502`/`fit1504`/`fit1508` binaries (below).

Specification: `docs/architecture/fitter/` (the architecture and the passes in order: F10);
status and match rates: `docs/worklog/02-fitter.md`.

## Fitting a `.tt2` netlist

* `atf15xx-tool fit DESIGN.tt2 -d PART [-o OUT/DESIGN]`: a CUPL `.tt2` to `.jed`, `.fit`, `.pin`
  and `.map.json` (default: next to the design); the binary `atf15xx-fit` takes the same arguments
  * `-d PART`: a part (`ATF1504AS-PLCC44`), an ordering code (`ATF1504AS-10JU44`), a fitter name
    (`P1504C44`) or a CUPL name (`f1504plcc44`); the family comes from the device
  * `--preassign try|keep|ignore`: the netlist's pin and node numbers
    * `try`: used where they fit, the rest moved
    * `keep`: used, or the fit fails
    * `ignore`: everything placed freely
  * `--no-jtag`: JTAG pins as I/O (reprogramming then needs 12 V on OE1)
  * `--security`: set the security fuse
  * `--output-fast all|NAMES`, `--open-collector all|NAMES`: output buffers
  * `--observable-registers`: buried registers on their macrocell's output mux, for the debugger
  * `--set KEY=VALUE`: any vendor strategy (repeatable; later settings win), e.g.
    `cascade_logic=off`, `input_registers=on`, `logic_doubling=on`
  * `--created TEXT`: the JEDEC `Created:` text
  * `-q`: quiet
  * defaults are the vendor's; for the same settings the JEDEC file equals `fit150x`'s byte for
    byte (all 95 conformance designs)

```
atf15xx-tool fit design.tt2 -d ATF1508AS-PLCC84 --preassign keep -o out/design
```

## Vendor-compatible command line and formats

For drop-in use where the Microchip tools are expected, and to compare with them (the vendor tools
are oracles only; none is needed for the open flow).

* `fit1502`, `fit1504`, `fit1508 DESIGN.tt2 -device DEVICE [-strategy KEY VALUE]...`: open
  replacements for Atmel's fitters (`src/bin/`, built into `target/release/`); write
  `design.jed`, `.fit` and `.pin` next to the netlist
  * `-device DEVICE`: e.g. `P1502C44`, `P1504C44`, `P1508C84`, or CUPL names (`f1504plcc44`)
  * `-preassign keep|try|ignore`
  * `-strategy KEY VALUE` or `-KEY VALUE`: the first occurrence of a key wins (as in the vendor
    fitter); `#$ PROPERTY ATMEL` lines in the `.tt2` apply first
    * supported: `device`, `preassign`, `JTAG`, `pin_keep`, `output_fast`, `open_collector`,
      `MC_power`, `security`, `pd1`, `pd2`, `power_reset`, `TDI_pullup`, `TMS_pullup`,
      `GCK_ITD`, `Cascade_Logic`, `Foldback_Logic`, `logic_doubling`
    * other vendor keys are accepted and ignored
  * `-created TEXT`: the JEDEC `Created:` text (default: now, ctime format)
* Formats
  * input: CUPL's `.tt2` (spec F3; reader and canonical writer in `atf15xx-tt2`)
  * `.fit` and `.pin`: the vendor's report layouts (spec F5)
  * `atf15xx-tool build --emit-tt2`: also writes the netlist the Verilog flow fitted as `.tt2`,
    with the equivalent vendor command line (`<top>.vendor-cmd`), so the vendor fitter can run on
    exactly the same logic (`tools/fuzzers/fitter-conformance/vendor_oracle.sh`)

```
cargo build --release -p atf15xx-fit
target/release/fit1508 design.tt2 -device P1508C84 -preassign keep -JTAG on -logic_doubling on
```

## Tests and examples

* `cargo test -p atf15xx-fit`: unit tests, `tests/conformance.rs` (95 synthetic designs, fuses and
  checksum identical to the vendor's) and the feature tests (`tests/*.rs`)
* `cargo run --release -p atf15xx-fit --example oe_scan -- FILE.jed... > scan.tsv`: the macrocells
  with OE code 7 and their PT5 routing (the evidence for spec F2.3.2's reading of OE code 7)
