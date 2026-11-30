# atf15xx-sim

Functional model, cycle simulator and Verilog emitter for ATF1502AS / ATF1504AS / ATF1508AS
JEDEC fuse maps. It is used to check that a fitted `.jed` implements its source design
(`tools/sim/equiv.py`).

Specification: `docs/architecture/sim/` (model and options: 01, emitter: 02, equivalence
method: 03, limitations: 04, harness guide: 05). Results: `docs/worklog/04-simulator.md`.

## CLI

* `-d DEVICE`, for every command that reads a JED: a part (`ATF1508AS-PLCC84`), a fitter name
  (`P1508C84`) or a CUPL name (`f1508plcc84`)

* `atf15xx-sim timing JED -d DEVICE`: static timing, fmax, tPD, tCO, tSU (spec F8.5), of any JED
  (ours or the vendor's)
  * `--grade -7|-10|-15|-20|-25`: speed grade (default `-10`)
  * `--vccio 5|3.3`: output supply of fast-slew outputs (default 5)
  * `--map FILE.map.json`: name macrocells as the design does
  * `--fmax MHZ`: exit 2 if fmax is below
  * `--limit N`: paths listed per section (default 10)
* `atf15xx-sim run JED -d DEVICE`: simulate
  * `--stim FILE.csv`: stimulus (a header of pin numbers, a row of 0/1 per step), or
    `--cycles N` and `--seed S`: random stimulus
  * `--print`: every pin after each step as CSV; `--print-q`: with the register bits
  * `--vcd FILE`: a waveform
* `atf15xx-sim compare A.jed B.jed -d DEVICE`: simulate both on the same random stimulus; PASS, or
  FAIL (exit 2)
* `atf15xx-sim verilog JED -d DEVICE`: the fuse map as synthesizable Verilog (split
  `pN_in`/`pN_oe`/`pN_out` interface; `--pins-wrapper` adds `inout` pins)
* `atf15xx-sim equations JED -d DEVICE`: the decoded product terms and configuration of every used
  macrocell, and the global networks
* `atf15xx-sim stats JED -d DEVICE`: macrocells with logic, foldback-only macrocells, product
  terms, foldbacks, cascades
* `atf15xx-sim mc JED -d DEVICE --mc N`: one macrocell's bits and product terms
  * `--set MC16.CasMux=1 -o OUT.jed`: set bits in a copy (checksum recomputed)
* `atf15xx-sim device DEVICE`: the pins (I/O pin → macrocell, input-only, dedicated, JTAG)
* `atf15xx-sim fuses FAMILY`: every fuse field of a family and the inputs of each UIM / GOE
  selector position
* Model options (simulation commands): readings of open questions, default the silicon-verified one
  * `--preset-wins`: preset wins when reset and preset are both asserted
  * `--power-up 0|1|fuse`: register power-up value (default 0)
  * `--cascade-without-pts`, `--lender-uses-own-sum`, `--clock-idle-mcs`, `--oe-pt5-ungated`:
    alternative readings of the cascade, clock and OE fuses (`--help` of each command)

```
# timing of a fit against a target, with the design's names
atf15xx-sim timing out/design.jed -d ATF1508AS-PLCC84 --map out/design.map.json --fmax 50
# our fit and the vendor's on the same random stimulus
atf15xx-sim compare out/design.jed vendor/design.jed -d ATF1508AS-PLCC84
# a stimulus file through one fit, as a waveform
atf15xx-sim run out/design.jed -d ATF1508AS-PLCC84 --stim stim.csv --vcd run.vcd
```

## Library

```rust
let model = atf15xx_sim::load(Path::new("x.jed"), "P1504C44", Options::default())?;
let mut sim = atf15xx_sim::sim::Sim::new(&model);
sim.step(&BTreeMap::from([(43, true)]));          // pin 43 high, others unchanged
let drive = sim.outputs();                         // pin -> PinOut { oe, value }
let v = atf15xx_sim::verilog::emit(&model, &EmitOptions { module: "dut".into(), pins_wrapper: false });
```

Depends on `atf15xx-arch` (device database and `decode`) only; it has its own JEDEC reader
(`parse_jed`).

## Tests

* `cargo test -p atf15xx-sim`: every fitter test vector loads, simulates and emits; simulation is
  deterministic; fuse mutations that change the equations change the simulated behaviour; bad
  JEDEC input is rejected
* `tools/sim/`: the cross-checks against iverilog and the formal flow (spec 05-harness.md)
