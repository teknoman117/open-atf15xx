# Work log 10: the mapper

## Status

**2026-12-05 (retimed cuts through a cover)** — What the late retiming pass did for the
accumulators is a style of the mapper now (spec F11.5a): a node's next value composed
through the cells the cover chose, a chain link by link, and a new register that may read
itself and the nodes behind it. Dev image, three goals, 190 runs, every fit PROVEN and its source simulated:
against the baselines 4 runs better under area and 5 under speed, none worse (`acc24` on the
ATF1508AS 82 macrocells for 95 at 55.6 MHz; `acc16` 55.6 MHz for 43.5 on the ATF1504AS and
with the fixed pinout). The late passes stay: `timer16` and
`alu8_pinned` still need them, for other reasons (Open issues). Journal 2026-12-05.

**2026-12-04 (the XOR term on wide cuts, as candidates)** — The mode that was 4 better and 6
worse as the mapper's default is queued beside the others for the families whose covers
expand (spec F11.9). With the day's placement fixes (log 02), dev image, 165 runs per goal,
every fit proven, against the baselines: area 11 runs better, density 8, speed 9, none worse
(`acc24` and `nco12` on the ATF1508AS at 55.6 MHz; `acc16_pinned` under speed 49 macrocells at
38.5 MHz → 48 at 43.5: no run is behind the scan any more). Journal 2026-12-04.

**2026-12-03 (outputs where their feedbacks route)** — A slow fit's floating outputs moved
within their blocks to macrocells whose feedbacks the multiplexers take (spec F11.9). Dev
image, 165 runs under each goal, every fit proven, against the baselines: `counter64` on the
ATF1508AS-TQFP100 better under every goal (area and speed 69 → 65 macrocells at 100 MHz,
density 65 at 66.7 → 100 MHz), no run worse. Against the scan only `acc16_pinned` under the
speed goal is still worse (one macrocell). Journal 2026-12-03.

**2026-12-03 (the scan removed)** — The mapper (`atf15xx-fit/src/map/`, spec F11) is the
Verilog flow's search; the strategy scan and its netlist passes are gone. Dev image, 164 runs
under each goal, every fit proven: against the scan, by each goal's own cost 79, 73 and 79
runs better and 1, 1 and 2 worse (`counter64`, 69 macrocells at 100 MHz for 67;
`acc16_pinned` under speed, 49 for 48); 4545 → 3766 macrocells and 70.2 → 77.0 MHz under the
area goal; the sums of build times 587, 872 and 825 s for the scan's 868, 1169 and 1190.
Silicon check 43 of 43. Against the vendor fitter no run is worse under any goal (the density
goal's exchange rate lowered to 0.07 for that). Structural choices are in the mapper (F11.3a:
block-sized groups; the lowerings as choices measured and not adopted). Open issues below.

## Scope and ownership

* The mapper: `atf15xx-fit/src/map/` (`arch.rs` the parametric architecture, `tt.rs` truth
  tables and irredundant covers, `cover.rs` cube covers and their factoring, `mod.rs` cuts,
  costs, delays and the cover for a delay bound, `check.rs` a netlist against a netlist by
  simulation, `tests.rs`).
* Its place in the flow: `passes::map_points`, the `map` strategies of `search.rs`,
  `Design::merge_enables`, `Design::flat_sums` and the planner's and placement's reading of it
  (`fit/pts.rs`, `fit/mod.rs`, `capacity::pt_demand_flat`).
* Spec: `docs/architecture/fitter/11-mapper.md` (F11).
* The user's brief (2026-12-03): replace the strategy scan by a proper mapper, "gutting the
  middle of the fitter"; change what the foldbacks need; use external crates where it makes
  sense; no stopping for questions, best-effort design decisions, recorded; and make the
  design parametric: other CPLD families have no foldbacks, other cascade structures (the
  XC9500XL takes terms from both neighbours), 18 macrocells a block and 54 inputs.

## Results

Mapper alone against the full scan, every RTL test run (163), area goal, host tools (Yosys
0.69):

```
cargo build --release
make -s -C tests/rtl -j6 build GOAL=area OUT=$PWD/.scratch/h-off
make -s -C tests/rtl -j6 build GOAL=area OUT=$PWD/.scratch/h-only ATF15XX_MAPPER=only
python3 tools/flow/rtl_compare.py .scratch/h-off .scratch/h-only --list
```

| Version of the mapper | fits | macrocells | fmax geo-mean | better / same / worse by the area cost | cost ratio | suite wall time |
|---|---|---|---|---|---|---|
| the scan (default) | 161 | 4545 | 70.2 MHz | | 1 | 138 s |
| cuts, polarity, T flip-flops, delay bounds | 161 | 4596 | 70.3 MHz | not ranked: 20 better, 25 traded, 19 worse | | 76 s |
| + foldback nodes, XOR-term cost | 161 | 4500 | 69.7 MHz | 36 / 107 / 20 | 0.989 | 91 s |
| + clock enable as a register mode | 161 | 4510 | 71.1 MHz | 38 / 111 / 14 | 0.983 | 87 s |
| + factored sums, flat sums named, inverted products as foldbacks | 161 | 4566 | 75.5 MHz | 48 / 104 / 11 | 0.967 | 87 s |
| + other placements of a fit slower than mapped; the factored sums written by the mapper, also beyond a cell's flat limit | 161 | | | 52 / 106 / 5 | 0.963 | 102 s |
| + retiming as a style, unread registers left out | 161 | 3799 | 77.4 MHz | 77 / 84 / 2 | 0.739 | |
| the default: + 16 cuts a node, a point without a bound, prices and cut widths by what the fits say | 161 | 3746 | 76.7 MHz | 78 / 85 / 0 | 0.738 | 80 s |
| the scan removed; group choices, a price for wide cuts, remedies capped | 161 | 3760 | 77.0 MHz | 79 / 83 / 1 | 0.738 | 58 s |

(The cost is the goal's own, `macrocells × delay^0.5`, F8.7; "better" and "worse" by more than
0.05 %. The wall time is the whole suite with six jobs, Yosys included.)

**The default, in the dev image** (Yosys 0.71; the recorded setup), all three goals, with the
proofs, against the scan of the same day (`.scratch/goals.sh` in a snapshot of the tree: the
RTL tests under each goal):

```
docker run --rm -u $(id -u):$(id -g) -v $PWD:/work -w /work open-atf150x-dev sh .scratch/goals.sh
python3 tools/flow/rtl_compare.py SCAN/rtl-GOAL MAPPER/rtl-GOAL --list
```

| Goal | tests | fits | macrocells | fmax geo-mean | better / same / worse by the goal's cost | sum of build times |
|---|---|---|---|---|---|---|
| area | 164 of 164 pass | 161 = 161 | 4545 → 3762 | 70.2 → 76.8 MHz | 78 / 85 / 0 | 868 → 523 s |
| density | 164 of 164 pass | 161 = 161 | 4374 → 3598 | 64.2 → 69.5 MHz | 72 / 91 / 0 | 1169 → 904 s |
| speed | 164 of 164 pass | 161 = 161 | 4638 → 3823 | 72.1 → 78.7 MHz | 78 / 84 / 1 | 1190 → 911 s |

Every fit is PROVEN against its Verilog and passes the audit of macrocell settings. The one
run worse: `acc16_pinned` under the speed goal, 49 macrocells for 48 at the same 38.5 MHz.
The two designs that do not fit took the longest (86 s under the suite's load): they ran the
mapper's strategies and then the whole scan.

**The scan removed** (the same setup, the tree of the commit that removed it):

| Goal | tests | fits | macrocells | fmax geo-mean | better / same / worse by the goal's cost | sum of build times |
|---|---|---|---|---|---|---|
| area | 164 of 164 pass | 161 = 161 | 4545 → 3766 | 70.2 → 77.0 MHz | 79 / 83 / 1 | 868 → 587 s |
| density | 164 of 164 pass | 161 = 161 | 4374 → 3595 | 64.2 → 69.3 MHz | 73 / 89 / 1 | 1169 → 872 s |
| density, exponent 0.07 | 164 of 164 pass | 161 = 161 | 4374 → 3574 | 64.2 → 66.2 MHz | (by its own rate) | 1169 → 925 s |
| speed | 164 of 164 pass | 161 = 161 | 4638 → 3824 | 72.1 → 78.7 MHz | 79 / 82 / 2 | 1190 → 825 s |

The runs worse: `counter64` (69 macrocells at 100 MHz for 67 at 100; under density 65 at
66.7) and `acc16_pinned` under speed. A design that does not fit fails in seconds (the
20-bit adder on the ATF1504AS: 8 s).

The first version (the fifth row above, behind the hook), in the dev image with the proofs
(`cargo test … --test rtl -- --ignored` with `ATF15XX_MAPPER=only`), against the same scan:

| Goal | fits | macrocells | fmax geo-mean | better / same / worse by the goal's cost | cost ratio | test wall time |
|---|---|---|---|---|---|---|
| area | 161 = 161 | 4545 → 4549 | 70.2 → 75.1 MHz | 47 / 108 / 8 | 0.968 | 154 → 123 s |
| density | 161 = 161 | 4374 → 4325 | 64.2 → 67.1 MHz | 41 / 113 / 9 | 0.988 | 197 → 169 s |
| speed | 161 = 161 | 4638 → 4595 | 72.1 → 76.6 MHz | 53 / 104 / 6 | 0.901 | 200 → 166 s |

Every one of the 483 fits is proven against its Verilog. The suite's only failures were the
audit of macrocell settings (4, 1 and 3 runs): three settings the scan's fits never had, all
three since run on the chip (log 06).

With retiming (F11.5a), host tools, area goal, against the scan: 161 = 161 fits, macrocells
4545 → 3799, fmax geo-mean 70.2 → 77.4 MHz; by the area cost 77 runs better, 84 the same, 2
worse; cost ratio 0.739. The mapper's self-check (`ATF15XX_MAP_CHECK=1`) over all 164 runs
under the three goals: no difference.

Unit tests (`cargo test --release -p atf15xx-fit --lib map`, 14): truth tables and covers
against each other; a counter of gates becomes T flip-flops of one term (and, per
architecture, D flip-flops with the XOR term or with a clock enable); a delay bound trades
cells; a hold becomes a clock enable; foldbacks take the place of helpers and convert
(`Design::node_to_foldback`) to an equivalent netlist; an inverted product is a foldback;
random netlists for three architectures keep their function at four delay bounds.

## Evidence levels

* The architecture's parameters (F11.2): each from the spec section the table names
  (*oracle-verified* there).
* The mapper's delays against the fits: measured over the 161 fits of the third version, the
  static timing of the chosen fit minus the mapper's bound: 0 ns in 55 runs; −8 ns in 39 (the
  search's retiming refinement took a level off afterwards); +5 ns in 8 and +13 ns in 3
  (register feedback routed through a pad, or a sum the planner factored: before `flat_sums`).
  *Not* a proof of the model: the fits' timing analysis (F8.5) stays the judge.
* Function: the mapper's own tests compare netlists by evaluation. The RTL suite proves every
  fit against its Verilog; with the mapper alone on the host (2026-12-03, area goal) 139 of
  163 runs pass, no fit fails its proof, and 24 fail otherwise: 12 checks ran out of time (the
  largest designs, host under load; to be repeated in the dev image, where the recorded runs
  are made), and 12 fits are proven but have a macrocell setting that no vendor fit and no
  bench image has (F2.9a), see the journal.

## Decisions

Each with what else was on the table.

* **2026-12-03: covers as cube lists, not BDDs or truth tables alone.** A cell's cost *is* the
  size of a cover, and a cut can have 40 leaves. Truth tables (the earlier cut mapper,
  `cuts.rs`, 12 leaves) cannot hold a decoder or a wide multiplexer; BDDs
  (`biodivine-lib-bdd`, already a dependency) hold them but every cost needs a cover
  extraction, and a sum of p disjoint products can take 2^p nodes in a bad variable order.
  Chosen: both polarities as cube lists over at most 64 leaves, composed from the fanins'
  covers; for cuts of up to 12 leaves the truth table and an irredundant cover (exact enough
  where XOR-like functions need it). Known gap: a wide function whose cover is small only
  after real minimisation (Open issues).
* **2026-12-03: `volute` for the truth tables, own code for the cube covers and the ISOP.**
  Looked on crates.io (`cargo search`: volute, quaigh, eqmap, oxidd, espresso-logic) and read
  `volute` 1.2.1's source. Its `Lut` is a truth table of any size with the operations and
  cofactors the mapper needs: used (`map/tt.rs`, `default-features = false`). It has no
  irredundant cover of a table, and its cubes hold 32 variables (a cut here has up to 40, an
  XC9500XL-like block 54): the Minato–Morreale cover and the 64-variable cube covers
  (`map/cover.rs`) are ours, about 350 lines with their tests. `espresso-logic` (a
  dev-dependency, the oracle of `logic.rs`) is a C library behind FFI: not for one call per
  cut. `quaigh` and `eqmap` map to look-up tables or standard cells, not to sums of products.
  The first version had its own truth tables; replacing them changed no result and no
  measurable time.
* **2026-12-03: two arrival classes** (from registers, from pins) instead of one. The rank of
  a fit (F8.7) counts register-to-register and pin-to-pin paths; one class would make an
  input decoder in front of a register look critical.
* **2026-12-03: a register's mode is a cost, not a pass.** Toggle recovery, enable recovery
  and XOR absorption were netlist passes before the mapping, each with its own heuristics
  (and each a knob of the scan). Now the clock enables are folded into the data first, and
  per cut the mapper prices data, toggle, XOR term and clock enable. The 16-bit loadable
  counter is what showed it: with `load | en` as an enable term it needs a foldback, as a
  toggle function it is 3 terms.
* **2026-12-03: three styles of a node** (cell, factored cell, foldback), and the planner told
  which cells stay flat (`Design::flat_sums`). The planner factored every sum that did not fit
  its cell, so a cell the mapper meant to be fast got a foldback's delay. The alternative, a
  global switch per strategy, cannot keep one path fast and factor the rest.
* **2026-12-03: prices, not constraints, for helpers and foldbacks.** The block-coupled limits
  (16 foldbacks, 40 inputs, where the helpers can go) are placement's; the mapper pays for
  them in cells (`Prices`) and the fit refuses what does not go. Constraints inside the mapper
  would need the placement.
* **2026-12-03: the architecture as a value** (`PlaArch`), with two descriptions that are not
  targets, mapped in the tests. Chosen over a trait: the mapper needs numbers and four small
  functions of them, and a table in the spec is what a new family fills in.
* **2026-12-03: the mapper first as strategies of the existing search**, behind
  `ATF15XX_MAPPER`, so that every version is measured against the scan on all runs before
  anything is deleted. Made the default the same day, when no run of the RTL tests was worse
  than the scan under the area goal on the host; the scan stays behind it for a design that
  no mapping fits, until the other checks say it is never reached.
* **2026-12-03: the factoring is the mapper's own** (`cover::factor`). The first version
  called the planner's (`factor_with_foldback`), which names signals by strings and keeps
  every sum it has seen: fine for the cells of a fit, and gigabytes when asked for every cut.
* **2026-12-03: the mapper hands the planner what it knows** (`Design::flat_sums`,
  `complements`, `xor_given`, the factored sums themselves), and the planner does not derive
  it again. Each was added after a fit differed from its mapping: a foldback where a cascade
  was costed, a complement the planner could not compute, a split it would not find.
* **2026-12-03: retiming changes the input timing, by default.** Logic retimed over a
  design's input registers samples the pins a logic level later, and the registers go. The
  scan's retiming pass already moved logic in front of input registers; leaving the unread
  registers out is new, and is most of the macrocells saved. The build reports the input
  setup time, a `tsu` target bounds it, and `--no-retime` keeps every register. Chosen as
  the default because the goals rank macrocells and fmax, and both gain; a design that needs
  its inputs registered at the pins says so with the option.
* **2026-12-03: decision diagrams in two places only** (a register's wide toggle function,
  the retimed cuts). As the general representation of wide cuts they cost 27 ms a cut for a
  cover that mostly does not exist.
* **2026-12-03: the release tag.** The user asked for `0.0.2`; `v0.1.0` exists (and is on the
  remote) and the workspace version is 0.1.0. Tagged `v0.0.2` as asked, locally, and said so.

## Journal

* **2026-12-05** (branch `fitter-next`; the user: "continue on the mapper styles item") —
  **Retimed cuts through a cover** (spec F11.5a, F11.7 step 4a).
  * *Measured first* (host, Yosys 0.69, `ATF15XX_NO_REFINE=1` against the tree as it was):
    without the late passes 3 runs are worse under area, none under density, 5 under speed:
    `acc16`, `acc24`, `acc32` on the ATF1508AS, `timer16` on both parts, `alu8_pinned`. The
    flattening pass is in none of the density runs' differences any more.
  * *What the late pass does there* (`ATF15XX_RETIME_TRACE`, a new hook, on `acc16`): it
    retimes the propagate and generate nodes of every bit, each 3 to 5 products over four
    signals: the node itself, a carry, another node, and a pin. Two things the mapper's
    retimed cuts could not be. The data of the bit's register is taken as the cover has it
    (through the carry), where the enumeration takes a register's data cut blind and gets
    the adder flat. And the new register's data reads the node itself and a carry that
    comes after it in the order, which the enumeration rules out (a leaf must come before
    the node).
  * *Built:* `Mapper::retime_through`, before the bounds are swept, for the cover of each
    bound: next values by the cover's cuts, a node's retimed function as the next value of
    the node for the nodes behind it, any leaf allowed.
  * **Mistake 1: cuts and no gain.** 29 cuts on `acc16` and the fastest bound unchanged. The
    selection takes for each node the way that arrives first, counting a retimed node's
    endpoint (its data's arrival) as its arrival; a propagate node's data comes through the
    carry chain, so as a register it looked later than as a cell. The endpoint is a
    constraint, not an arrival: it has to be within the design's delay. `Mapper::fastest` now
    searches the lowest delay `T` for which, with those endpoints allowed up to `T`, the
    design has delay `T` (bisection).
  * **Mistake 2: still no gain.** Each trial started from the nodes as cells; a propagate
    node's data is early only if the carries read registers, that is, if the propagate nodes
    are registers. Each trial now starts from every node as early as it can be and repeats
    until nothing changes. `acc16`: 26 ns → 18 ns, 34 → 26, 42 → 34 by family.
  * *Times around a loop:* a pass in order no longer gives every time (`Mapper::settle`; the
    retimed endpoints required before the sweep back).
  * **One run worse, and why** (`nco12`, 55 macrocells → 56 at the same speed under the speed
    goal, and a slower, smaller fit chosen under area): the same bound, no retimed node in
    the cover, one cell more. More ways to build a node are more ways for the area steps to
    go wrong. `map` now also selects with the enumeration's retimed cuts alone and with none,
    at the bound the full selection reaches, and keeps the smallest (the faster of equal
    ones): a point of the sweep is never larger than before at the same delay.
  * *Tried, no gain, removed:* cuts through the cover for the nodes a cover absorbs too
    (`timer16` wants retimed pieces of an 8-bit compare that the fastest cover has in one
    cell; the pieces got their cuts and no reader has a cut over them).
  * *Not the mapper's:* `alu8_pinned`. The mapper maps it for 26 ns and the fits are at 42:
    the zero flag's sum is split by the fit (`z_SUM$0`, two levels more), because its cell
    is pinned between pinned cells and has no room for cascade helpers. The late pass's
    netlist happens to need none there. A mapper that knew a pinned cell's neighbours would
    not offer the wide sum (Open issues, "Blocks in the mapper").
  * Result (dev image, snapshot `m24`, Yosys 0.71; 190 runs, 188 fits, all PROVEN and
    `source: PASS` under each goal; macrocells, MHz):

    | run | area before → now | speed before → now |
    |---|---|---|
    | `acc16` ATF1508AS | 35, 25.6 → 51, 55.6 | 55, 55.6 → 51, 55.6 |
    | `acc16_pinned` ATF1508AS | 35, 25.6 → 51, 55.6 | 48, 43.5 → 51, 55.6 |
    | `acc16` ATF1504AS | the same | 46, 43.5 → 51, 55.6 |
    | `acc24` ATF1508AS | 95, 55.6 → 82, 55.6 | 95, 55.6 → 82, 55.6 |
    | `acc32` ATF1508AS | 103, 38.5 → 102, 38.5 | 103, 38.5 → 102, 38.5 |

    Density: no run changes. No other run's result changes under any goal (the baselines'
    176 others and the 14 new of 2026-12-05). The suite: 106, 169 and 176 s for 93, 166 and
    173 (the selections at each bound are three now, and `fastest` a search). On the host
    (Yosys 0.69) the same five runs, and without the late passes four of the six runs that
    needed them now match or beat them (`acc16`, `acc24`, `acc32`; `timer16` and
    `alu8_pinned` do not). The vendor's fitter on the changed runs' netlists fits none of
    them but `acc16` on the ATF1504AS under area (50 macrocells at 22.7 MHz for our 35 at
    32.3). Two host builds of the suite: 190 identical fuse maps (`rtl_compare.py --same`).
    Only the runs above and `timer16` (two runs, the same result or a macrocell fewer) have
    other fuse maps than before: no design of the bench among them, so the periodic silicon
    check was not run again.
  * Tests: `atf15xx-fit/tests/mapping.rs` on the netlist the flow gives the mapper for
    `acc16` (`ATF15XX_MAP_DUMP`, a new hook, wrote it): a level faster after the refinement,
    the same design by `map::check` for every bound. A hand-built accumulator did not
    serve: with propagate, generate and carry nodes written out, the mapper was at that
    structure's floor without the new cuts, in four variants.
  ```
  ATF15XX_NO_REFINE=1 make -C tests/rtl build GOAL=speed OUT=$PWD/.scratch/noref     # without the late passes
  python3 tools/flow/rtl_compare.py .scratch/ref-speed .scratch/noref --goal speed --list
  ATF15XX_RETIME_TRACE=1 target/release/atf15xx-tool build tests/rtl/acc16.v -d ATF1508AS-TQFP100 --optimize speed -o out/
  ATF15XX_FLOW_DEBUG=1 ATF15XX_MAP_CRITICAL=1 target/release/atf15xx-tool build ...   # what sets the fastest cover's delay
  cargo test --release -p atf15xx-fit --test mapping
  ```

* **2026-12-04** — **Special functions flattened** (spec F11.8). The vendor's fitter on the
  new tri-state designs' netlists (wine, `vendor_oracle.sh`, 10 runs): all ten fit both ways;
  under density ours smaller in two and the same in eight; under the area goal `iocase` on
  the ATF1504AS took 8 macrocells for the vendor's 6 at the same 13 ns (our density build 5,
  from an ABC LUT mapping, which the area goal does not take). The three extra cells were
  the `case` comparators (`sel == 0`, `sel == 1`, and one more) kept only for output enables:
  the mapper covers data, and a special function's inputs just have to exist. Yet the enable
  of the four bus bits is `!(s0·!s1)`: the complement of one product of two pins, a
  foldback. `Design::inline_special_nodes` flattens a clock enable, reset, preset or output
  enable into the nodes it reads when it then stays in place; `iocase` 8 → 5, the other 174
  runs the same fuse maps (host, area goal). The old scan's inlining passes had done this
  for everything; the mapper took over the data and nobody the rest.

* **2026-12-04** — **The mapper's output buffer.** `search_lost.py` listed 45 runs with fits
  "slower than mapped": combinational designs mapped for 9 ns and fitted at 13, registered
  ones mapped for 9 and fitted at 10. The mapper timed outputs with `tOD1` (fast slew, 1 ns
  at -10) where a default fit has slow slew (`tOD3`, 5 ns), and knew no floor (`tCNT`,
  `tPD1`: 10 ns at -10), so every such fit asked for other placements that could not help.
  Now the buffer of the outputs' slew and the floor in the comparison (spec F11.1, F11.9):
  host, area goal, the 165 fuse maps unchanged, strategy runs 59,434 → 56,507, the list's
  "slow" fits 45 → 4 (`cnt24`-1504's feedbacks through pads and three near the limit).

* **2026-12-04** (branch `fitter-next`; the user: the next tasks, unsupervised) — **The XOR
  term on wide cuts as candidates.** `Strategy::wide_xor`, part of the mapping cache's key;
  first as a copy of all 20 base strategies (host, area goal: 4 runs better, 0 worse, the
  suite 62 → 102 s), then only the two families without foldbacks (every winner came from
  them: 80 s), then queued only when a family's covers have cascade helpers or factored sums
  (`map_points` reports it; the mode takes nothing else): the same results, 75 s. Dev image
  with these alone: area 6 better, density 1, speed 5, 0 worse, all proven (`acc24`-1508
  73 macrocells at 32.3 MHz → 95 at 55.6, `nco12` 38.5/29.4 → 55.6 MHz, `alu8`-1508 70 → 61
  macrocells).

* **2026-12-03** (branch `fitter-next`; the user: keep going on the open issues) —
  **Outputs where their feedbacks route.** `counter64` on the ATF1508AS-TQFP100 was the one
  area run worse than the scan (69 macrocells at 100 MHz for 67). The trace: its 65-cell
  netlist (one carry node) is mapped for 10 ns and fits at 15 ns, 14–16 register feedbacks
  through pins; on the PLCC84 the same netlist fits at 10 ns with none. Pinned by hand to the
  PLCC84 fit's macrocells, the TQFP100 fits 65 at 100 MHz: which macrocells hold the outputs
  decides it. Not a few bad macrocells (every feedback has 5 of the 40 multiplexers on the
  ATF1508AS, 3 on the ATF1504AS), but how a block's set of feedbacks collides on them. So
  `fit::routable_pins` (spec F11.9) moves the slow fit's floating outputs within their blocks
  to lower the feedbacks a maximum matching leaves to pins, and the search refits with those
  pins, first among a slow fit's placements. Host, area goal, against the tree before: 1 run
  better (`counter64`-TQFP100 69 → 65 at 100 MHz), 0 worse, same time (61 s). Test
  `atf15xx-fit/tests/repin.rs` (the 65-cell netlist through the `.tt2` path: 7 feedbacks
  through pins before, 2 after).

* **2026-12-03** (branch `fitter-next`; the user: build the mapper) —
  * **First version** (cuts with covers, polarity and T flip-flops, two delay classes,
    area flow and exact area under required times, four delay bounds per enumeration): all
    nine unit tests on the first run, among them the counter of gates as 12 T flip-flops of
    one term. Against the scan: the same 161 fits, 51 macrocells more in all.
  * **Foldback nodes and the XOR term's cost.** A first surprise in the tests: a counter of D
    flip-flops is two terms a bit with the XOR term (its own Q on it, the carry on the sum);
    the test's "flat counter needs helpers" was wrong for this cell. The mapper hands the
    split to the fitter (`xor_given`), whose own search stops at 12 signals.
  * **Clock enables.** `cnt16` on the ATF1504AS came out at 66.7 MHz for the scan's 100: the
    registers kept Yosys' enable `load | en`, a sum, which the late passes made a foldback.
    The scan's toggle pass merges the enable. Now every enable is merged first and found
    again per cut where it is one product. Second surprise: with a clock enable a counter bit
    is `D = !Q` enabled by the carry.
  * **What the fits said about the delays**: 39 runs 8 ns faster than mapped (retiming, a late
    pass), 11 slower by 5 or 13 ns. One cause of the slower ones is in the planner: it
    factors with a foldback before it cascades. Hence `flat_sums` and the factored style.
    The other is routing: a register read through its pad where the UIM has no feedback
    route (`cnt16` on the ATF1504AS: three such signals); another placement avoids it.
  * **Dead end, small**: polarity. A product of sums is two terms in the other polarity; two
    tests that meant to force helpers did not until their functions were XOR-like.
  * **The proofs, first run**: no fit of the mapper fails its proof. The audit of macrocell
    settings (F2.9a) stops 12: (1) a register that always toggles came out as a T flip-flop
    without a product term, whose macrocell then lends its terms to a cascade: 8 runs. The
    mapper no longer makes a T flip-flop of a constant toggle function (`D = !Q` is one term).
    (2) A lender cell in the middle of a chain with its own product inverted into a register,
    or uninverted to a combinatorial output: 4 runs (`timer16`, `alu8`). Both run on the
    chip the same day, 61/61 checks each (log 06, `bench/exp_chain.py chain inv|comb`), and
    are in the audit's list as bench images.
  * **A fit slower than mapped gets other placements** (spec F11.9): `cnt16` on the
    ATF1504AS back at 100 MHz, 12 s more for the suite.
  * **`fifo_ctl`, 55.6 MHz for the scan's 66.7.** `ATF15XX_MAP_TRACE` (new) showed the count
    bits at one level and one register, the threshold compare, at two: its flat sum has more
    terms than a cell with all its helpers, and the factored style was only tried for sums a
    cell could hold flat. Now a sum up to the covers' cap is factored, and the mapper writes
    the factored sum and its foldbacks into the netlist itself (the pass that splits sums
    over the limit would otherwise cut it up first). `fifo_ctl`: 23 macrocells at 66.7 MHz
    (scan: 22). Suite: 52 better, 5 worse.
  * **Tried, no effect**: helpers nearly free (price 0.1) where input registers can host
    them: the compares do not change. **Tried, mixed**: 16 cuts a node instead of 10: `cmp24`
    3 macrocells smaller, six small compares one larger, 9 s more; left at 10.
  * **Retiming as a way to build a node** (spec F11.5a), and buried registers that nothing
    reads left out. The first measurement was a surprise in size: host, area goal, 4545 →
    3826 macrocells over the 163 runs, fmax geo-mean 70.2 → 78.1 MHz. The test designs with
    registered inputs (`cmp*`, `mux*`, `par*`) lose those registers: `cmp16` 42 → 18
    macrocells, `mux32` 41 → 9, `par32` 41 → 11, all at their old fmax or better, each proven
    against its Verilog. What it costs is the input setup time (the pins are sampled a logic
    level later), so there is `--no-retime`, which keeps every register.
  * **Retiming only where it pays.** Ten runs came out a macrocell larger: a node as a
    register of its own is the fastest way, and the area recovery did not always undo it where
    the registers it reads stay anyway. `Mapper::map` now also covers without retimed nodes
    and keeps that cover if it meets the same bound with no more area.
  * **A wrong netlist, found by the proofs** (dev image, density goal: `nco12` on both parts,
    FAIL with a 6-step counterexample). Found in three steps: a hook that switches modes and
    styles off (`ATF15XX_MAP_OFF`): the failure needs foldback nodes of the turned kind and
    factored sums together; a self-check that simulates the mapped netlist against the
    mapper's input (`ATF15XX_MAP_CHECK`, `map/check.rs`): the mapper's own output is wrong,
    first in register `phase7`; its cell printed side by side: a foldback of its factored
    sum reads a turned node with the wrong polarity. Cause: the pass that rewrites the
    netlist's foldbacks for turned nodes also rewrote the foldbacks the factored sums had
    just brought, whose literals were already turned. One line moved. The bug was in the
    commit before (behind the test hook: no default build had it).
  * **The default, and what the first days of it found.** The mapper's strategies became the
    queue, with the scan behind them for a design nothing fits. Then, in the order found:
    * The densest example (`examples/motioncontroller`, 55 of 64 macrocells with the scan)
      came out at 59: the mapper's smallest cover lay outside the four delay bounds, and
      foldbacks at a quarter of a cell were too dear on a full device. A fifth point without
      a bound, and foldbacks at a tenth when the best fit takes over 85 % of the device: 55.
    * `alu8` on the ATF1504AS, 64 macrocells for the scan's 59: with 10 cuts a node the
      mapper did not find the fast covers the old flattening pass found. 16 cuts: 60 at a
      better fmax; the suite 5 s slower.
    * `vcnt40`, the last run worse than the scan (48 macrocells for 42 at 100 MHz), took
      five steps. The 40-bit counter wants one retimed carry and 40 toggle flip-flops. (1)
      The retimed carry over 34 leaves had no cover: a product of 32 small covers. Decision
      diagrams for retimed cuts. (2) The wide flat toggle functions came out of the
      composition with one product per bit: a diagram there too. (3) The cover still kept
      nine carries: each was read by several bits, cost none of them anything, and none
      left. The tie-break of the exact area pass. (4) Now 41 cells, and the fit refused: one
      block would read 43 signals. Narrower cuts after a routing failure. (5) The retimed
      register was built with a foldback the mapper had not asked for: retimed cells were
      not named as flat. 42 macrocells at 100 MHz.
    * **Dead ends on the way**: diagrams for every wide cut that lacks a cover (the suite
      four times slower: 27 ms a cut, 355 cuts of one design, for covers that mostly do not
      exist); the fitter's minimiser on wide covers (two adders lost their fast point);
      every plain cell named flat (adders six macrocells larger: where the planner's own
      factoring costs no speed it is worth having).
    * **All memory, twice** (`crc16`, 46 GB). First guess, half right: the planner's
      factoring keeps every sum it has seen, and the mapper asked it for every cut; the
      mapper got its own factoring on cube covers. The real cause was in the fitter's
      capacity estimate: for an inverted cell it computed the data's complement without a
      bound, then factored the result. The mapper had started to emit inverted cells with
      few, wide products, whose complement has thousands. Bounded in the estimate and the
      planner, and the mapper now passes the complement it already has.
  * **The scan's code removed** (the strategies, `passes::prepare`, `cuts.rs`, the inlining,
    toggle and enable recovery, carry factoring and group passes of `opt.rs`: about 2000
    lines). One run changed: `counter64`, 67 macrocells at 100 MHz with the scan (its
    block-sized groups strategy), now 65 at 66.7: the mapper's fastest cover has 63 cells that
    each read up to 33 signals, the placement routes some through pads, and other placements
    fail. Two steps: **structural choices** in the mapper (spec F11.3a: a node may name
    alternative nodes of the same value, and its cuts include theirs), with the block-sized
    groups as alternatives of every wide AND; and, after a routing failure, a **price for wide
    cuts** before the narrower ones. 69 macrocells at 100 MHz (cost x1.03 of the scan's).
  * **Remedies that ran away.** With the routing remedies queued after every failure, a
    routing-stress design ran 1461 strategies (37 s); with the placement retries of slow fits
    also capped (three per order), 530 and 29 s. The suite: 58 s for the scan's 138.
  * **A panic** in the exact-area pass (`add20` on the ATF1504AS, which does not fit): the
    current way of a node became impossible as the nodes before it changed (a factored sum's
    foldback a level too deep). The fastest possible way is taken then.
  * **Forms as choices, measured and not adopted** (spec F11.3a): the lowerings merged into
    one candidate, 6 runs better, 14 worse. Kept behind `ATF15XX_CHOICES`.
  * **What the late refinements still add** (`ATF15XX_NO_REFINE=1`, host, area goal): two
    runs, `acc32` (38.5 for 29.4 MHz) and `alu8_pinned` (73 macrocells at 38.5 MHz for 61 at
    23.8); `crc16` and the other accumulators no longer need them. They stay (three fits at
    the end of a search).
  * **Silicon check** with the search without the scan: 43 of 43 (`tools/silicon/check.sh`;
    the loop that finds the foldback adder's strategy now runs over the mapper's queue).
  * **Against the vendor fitter** (`tools/fuzzers/fitter-conformance`: the vendor's fitter on
    the `.tt2` of each run's netlist, wine, the dev image's runs of the scan's removal):
    ```
    tools/fuzzers/fitter-conformance/vendor_oracle.sh RUN-DIRS
    python3 tools/fuzzers/fitter-conformance/coverage.py --flow RUNS --bin-dir target/release [--density]
    ```
    area: the vendor fits 123 of 164, we 162; where both fit ours smaller in 53, the same in
    70, larger in 0 (2149 macrocells for the vendor's 2371). Speed: 126 both, ours smaller in
    54, larger in 1 and faster (2252 for 2454). Density: 127 both, ours smaller in 53, **one
    larger**: `add16` on the ATF1504AS, 58 macrocells at 100 MHz for the vendor's 57 at 21.7.
    A density build must not use more than the vendor (CLAUDE.md). The density goal's
    exchange rate took 6 macrocells for a delay 3.9 times shorter; recomputed from the
    trade-off lists of all density runs, 0.07 in place of 0.1 keeps every run at or under the
    vendor (21 macrocells fewer in all, 8 runs slower). The exponent is now 0.07 (spec F8.7).
    Rerun on the final tree (dev image, all goals proven): area and density no run larger
    than the vendor's, speed one larger and faster; 2149 / 2289 / 2252 macrocells for the
    vendor's 2371 / 2617 / 2454 where both fit.
  * **Tried, reverted: retiming over more than one stage** (a retimed cut whose leaves may be
    nodes that have retimed cuts of their own, their next values composed): correct (the
    self-check and the proofs) and it changed no run. What the late pass does for `acc32` it
    does on the mapped netlist, whose carries are wide cells; in the mapper a carry's next
    value composed over the stages below is as wide as the flat cut, and over the limit.
  * **The foldback adders' netlists are fixed structures**: in their lowering every node is
    kept by number, so the mapper maps their registers only (150 cells, 150 cuts for
    `acc32`'s `FOLD` forms). The mapper's own foldback adders would be the forms as choices
    of F11.3a, which lost.
  * **Open issues, the next round** (the user: push, then the still open issues):
    regression baselines committed (`tests/rtl/baseline`, `rtl_compare.py --goal`); output
    pins chosen by their inputs (`cluster_pins`) as a routing remedy and a placement
    variant: one run a macrocell smaller, the rest the same. **Measured, not built**: the
    foldback adder forms offered for every adder, through load and up/down multiplexers too
    (log 02's open issue): no run changed under area or density, 15 % more time. With the
    mapper the plain forms already reach what the foldback forms did there.
  * **Experiments not kept as they are**: each mapper point also retimed, or also with spread
    outputs (`ATF15XX_MAPPER_X=r|s`): one or two runs better each for half as many fits
    again. They say what is missing (retiming as a style; a placement variant when a fit is
    slower than mapped), not how to do it.

## Open issues

* **The late refinements** (`retime.rs`, `flatten_critical`) stay: two designs still need
  them (2026-12-05, host, `ATF15XX_NO_REFINE=1`; the accumulators no longer do, journal).
  * `timer16` under the speed goal (66.7 MHz for 55.6, on both parts): the late passes
    retime two pieces of the compare `cnt[15:8] == cmp` and flatten the zero detect into the
    register behind it, 15 ns with a foldback. The mapper's fastest cover has the compare in
    one cell, 16 leaves, which cannot be retimed (the product of eight next values) and
    whose pieces are absorbed. What it would take: next values for the absorbed nodes (tried:
    they get their cuts) *and* cuts of the readers over those nodes, which the enumeration
    has pruned; that is cut refinement after selection for ordinary cuts, the flattening
    half of this item.
  * `alu8_pinned` under the area goal: a fit slower than mapped for a reason placement
    knows and the mapper does not (a pinned cell without room for helpers; journal).
  * To measure in the dev image again: whether the flattening pass is still in any run's
    best fit (on the host it is in none of the differences).
* ~~**`counter64`** (the RTL test, built with `jtag off`): 69 macrocells at 100 MHz for the
  scan's 67~~: 65 at 100 MHz on the ATF1508AS-TQFP100 since 2026-12-03 (outputs where their
  feedbacks route, F11.9; journal).
* **Forms as choices** (F11.3a) lose to separate candidates: a merged netlist would need the
  foldback adders' structure priced as a whole.
* ~~**`acc16_pinned` under the speed goal**: one macrocell more than the scan (dev
  image)~~: 48 macrocells at 43.5 MHz since 2026-12-04 (the XOR term on wide cuts as a
  candidate). Traced 2026-12-03: every fit at 26 ns is the mapper's 48-cell netlist with 4 cascade
  helpers (49 macrocells, or 50 and 52 with other placements); no strategy reaches 26 ns
  with fewer. The 35-cell foldback-adder netlist fails for want of foldback hosts in 60 of
  675 strategy runs with the pinout, but where it fits it runs at 39 ns: hosting it would
  not make the speed goal's fit smaller.
* **The Yosys mappings as choices**: the mappings' cells have other names, so they are not
  merged (F11.10); the lowerings of one mapping are, behind `ATF15XX_CHOICES` (they lost).
* **Wide cuts**: ~~the XOR-term mode is built and off~~ a candidate of the search since
  2026-12-04 (F11.9); open: a minimiser that does not cost the fast points.
* **Blocks in the mapper**: the 40 inputs of a block are found out by a failed fit now. Traced
  2026-12-03 (area goal, every RTL build): 2425 of 46,360 strategy runs fail routing, 172 of
  734 s of fitting time, spread over the adders, compares and `pwm3`. The mapper's delays
  are exact for 100 of 128 fits it chose and short of the fit's in 9 (`tribus`: its bus is
  read back through the pins; `cnt24` on the ATF1504AS: a feedback through a pad). Output
  pins chosen by their inputs (F11.9) gave one run a macrocell (`timer16` on the ATF1504AS).
  What is left is placement's: which feedback the interconnect can route, a pad otherwise.
  2026-12-03: the slow fit's outputs moved where their feedbacks route (F11.9) gave
  `counter64` on the ATF1508AS-TQFP100 65 macrocells at 100 MHz (was 69); `cnt24` on the
  ATF1504AS stays at 66.7 MHz (its blocks read more than three-of-forty can route).
  Not the router's: an assignment with the most feedbacks (`pathfinding::kuhn_munkres` where
  the feedbacks do not all fit a block's multiplexers) changed 8 fuse maps and no result
  (2026-12-03); `cnt24` on the ATF1504AS keeps its critical paths through pads (and the
  vendor does not fit that run).

## Artifacts

* Code and spec: see Scope.
* Scratch (not committed): `.scratch/h-off`, `.scratch/h-only*` (the runs of the table),
  `.scratch/rank.py` (runs ranked by a goal's cost), `.scratch/trace-all` (the scan's trace,
  log 05).
