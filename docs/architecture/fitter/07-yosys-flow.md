# F7. Verilog → ATF15xx flow

See [docs/prjbureau/README.md](../../prjbureau/README.md) for the study of whitequark's prjbureau
(fuse database for 1502AS/1504AS and BE parts, JED↔SVF tools; no fitter, no nextpnr; its EDIF flow
needs a fitter build with `aprim.lib` that WinCUPL 1.8.7.8 lacks).

## F7.1 The working flow

```
design.v ──yosys: tools/sim/synth_atf15xx.ys──► out.json  ($sop covers, DFF/DFFE ± async R/S, latches, $_TBUF_)
        ──tools/sim/yosys2tt2.py --pin NAME=N──► design.tt2
        ──fit1504 (ours: fit1504, or the vendor's)──► design.jed
        ──atf15xx-tool svf──► design.svf
```

Status on the four prototype designs (`.scratch/prjbureau-explore/flow*`: 4-bit counter with CE,
async reset and tri-state outputs on 1502AS/1504AS/1508AS; a latch/preset/bidirectional mix on
1504AS): **our fitters fit all four and their JEDs match the `.tt2` semantics in simulation**
(random simulation against the `.tt2`, 1000 cycles; now `tools/sim/equiv.py`). The vendor's JEDs for the same `.tt2` do *not*: for
outputs with an output enable (`q0.OE = oe`) the vendor fitter routes the register feedback
`q0.Q` through the **pad** (`A1p`, its own `.fit` says `q0 (MC1 P) : MUX 1 Ref (A1p)`), so the counter
reads its own pins and breaks whenever `oe` is low. Our fitter routes the feedback (`A1fb`) and
only uses the pad for always-enabled outputs (where the two are equal). This is a vendor-fitter
defect, confirmed on silicon (2026-12-03, F2.8 rule 16: the vendor's fit of `tests/rtl/voecnt.v`
counts from the pin the bench drives while the outputs are off; ours from its registers); it is
the reason our JEDs are not byte-identical for these designs.

## F7.2 How the crates fit in

* `atf15xx_fit::netlist::Design` is the natural target of the Yosys JSON above: `$sop` → `Sop`,
  `$_DFF_*`/`$_DFFE_*` → `Storage::Dff` with `clk`/`ce`/`ar`/`ap`, `$_DLATCH_P_` → `Storage::Latch`,
  `$_TBUF_` → `oe`, ports + `--pin` → pin constraints. Today the flow goes through `.tt2`
  (`yosys2tt2.py`); a direct JSON front end in Rust (`netlist::Design::from_yosys_json`) is the
  next step and needs no change to placement, routing or assembly.
* The vendor-exact JEDEC writer lets the output go straight into ATMISP or `atf15xx-tool`.
* The fuse map ([F2](02-fuse-map.md)) is complete enough that the vendor fitter is no longer needed
  as an assembler; it remains the oracle for byte-compatibility.

## F7.3 Missing pieces (as of the `.tt2` prototype; see F7.6 for the current list)

* ~~Rust Yosys-JSON front end; constraint file from Verilog attributes~~ — done, F7.4/F7.5.
* ~~Logic doubling~~ — done in `atf15xx-fit` (worklog 02).
* ~~XOR / T-flip-flop synthesis choices~~ — toggle recovery, F7.4.3.
* Silicon testing of anything not exercised by the vendor (e.g. the 1502 GOE invert question, F2.7).

## F7.4 The open flow: `atf15xx-yosys`

```
design.v ──yosys + atf15xx-yosys/data/synth_atf15xx.ys──► netlist.json
   ──atf15xx_yosys::yosys::import──► netlist::Design ──opt (F7.4.3)──► absorb_output_registers
   ──legalize_special_functions──► fit_design ──► .jed ──atmisp::generate──► .svf
```

No `.tt2` is involved; `--emit-tt2` writes the optimised netlist as one, for the vendor fitter
(oracle) or `fit150x`. Driver: `atf15xx-tool build design.v --device ATF1504AS-PLCC44 -o out/`
(crate README). Any Yosys from 0.33 to 0.71 on the `PATH` runs it (checked with 0.69 and
0.71, 2026-11-30); the Docker images pin v0.71, the version of the recorded results.

### F7.4.1 Synthesis script

`tribuf; proc; tribuf; synth -flatten -noabc -run coarse; synth -flatten -noabc -run fine:;` then
`dfflegalize` to exactly the storage the macrocell has, an optional logic mapping (`--map`), and
`opt_clean -purge`. The first `tribuf` runs before `proc` because `proc`'s final `opt_expr` folds a
mux with a constant-`z` arm as a don't-care (Yosys 0.33 and 0.71): with a latch reading the same
`inout` bus, `assign D = rd ? dout : 8'bz` otherwise becomes `D = dout`, an always-driven bus
(`examples/motioncontroller`, 2026-11-29; the second `tribuf` catches tri-states that processes
build). Table:

| Yosys cell after `dfflegalize` | macrocell |
|---|---|
| `$_DFF_P_`, `$_DFFE_PP_` | D flip-flop, clock = PT or GCLK, CE = PT |
| `$_DFF_PP0_`/`PP1_`, `$_DFFE_PP0P_`/`PP1P_` | + AR / AP (PT or GCLR) |
| `$_DFFSR_PPP_`, `$_DFFSRE_PPPP_` | + both AR and AP (reset wins, as in the macrocell) |
| `$_DLATCH_P_`, `$_DLATCH_PP0_`/`PP1_`, `$_DLATCHSR_PPP_` | transparent latch (LE = clock path) ± AR/AP |
| `$_TBUF_` | output enable (PT or GOE) |
| `$_AND_` `$_OR_` `$_XOR_` `$_XNOR_` `$_NAND_` `$_NOR_` `$_ANDNOT_` `$_ORNOT_` `$_MUX_` `$_NMUX_` `$_AOI3/4_` `$_OAI3/4_`, `$sop`, `$lut`, `$_NOT_`, `$_BUF_` | logic: each gate is a node with its SOP; F7.4.3 builds the covers |

The `dfflegalize` init argument is `01`, so initial values pass through to the importer
(F7.4.2 rule 7). With `--init invert` it is `0`, and Yosys stores init-1 registers inverted.

Logic mapping (`--map`):
* `none` (default): Yosys' own gates from `techmap`. They keep the RTL structure, so a shared
  enable, load or reset stays one net with many readers.
* `abc-gates`: `abc -g AND,NAND,OR,NOR,XOR,XNOR,ANDNOT,ORNOT,MUX`.
* `abc-sop`: `abc -sop -I 40 -P 80`, ABC's two-level covers. These options were **removed in
  Yosys 0.69**, so this mode needs Yosys ≤ 0.68.
* `abc-lut4`, `abc-lut6`, `abc-lut8`: `abc -lut K`, ABC's cut-based LUT mapper on a choice
  network. Each `$lut` is imported as the sum of its table's true rows (minimised later).
* `words`: the word-level mapping (F9.9).
* `auto` (the `build` default): gates and words are both fitted and the better fit is kept.
  With `--optimize density` or `speed`, `abc-lut4` and `abc-lut6` are fitted as well. They win
  on some designs and lose on others (`docs/plan/structural.md` E2), so they are only
  candidates. The area goal leaves them out, because its macrocell-first ranking would pick a
  LUT fit that is 3 macrocells smaller but runs at 6 MHz instead of 100.

Measured (worklog 05): ABC's SOP mapping duplicates shared logic into every reader's cover
(`spi_controller_mode0`: 91 cells against 51 with gates). The gates are equal or better on all
test designs except a 16:1 mux.

Negative-edge clocks and active-low enables/resets appear as an inverter in front of the
positive cell. The importer turns that into an inverted literal, which the fitter maps onto the
GCLK invert bit or the PT polarity. One GCLK pin used on both edges: the invert bit is per
network, so the majority polarity gets the network and the rest use a PT clock.

### F7.4.2 Mapping rules (Yosys JSON → `netlist::Design`)

1. Every bit of an output/inout port is an output cell named after the port bit (`q[3]` → `q3`,
   other punctuation → `_`; the same rule as `yosys2tt2.py` and the vendor `.fit`).
2. A storage element whose Q drives a port bit, directly or through a `$_TBUF_`, lives in that
   port's macrocell (`is_output`, `pin` from constraints). Other storage elements become buried
   register cells.
3. Reading an `input` port is `Pad`; reading an `inout` port, or an `output` port with a
   tri-state driver, is `Pad` (pin feedback: the external level); reading a storage Q is `Fb(cell, true)`; reading the internal value of a combinatorial
   output is `Fb(cell, false)` (macrocell feedback), never the pad, so a tri-stated output reads its
   own logic correctly (cf. the vendor's pad-feedback defect, F7.1).
4. A `$sop` whose output is read only internally becomes a buried combinatorial node; a single
   literal `$sop` is an alias. Constants fold.
5. `$_TBUF_` data is the cell's function, its enable the `oe`: one buffer on a port bit, which
   is what F7.4.2a leaves (a second one on a net is an error here, never dropped; so are two
   output or inout port bits on one tri-state net, see "a plain assignment" there). An inout
   port that nothing drives is a pure input.
5a. An **inout port that is always driven** (no `$_TBUF_`): its function is what drives its
   net, resolved past the port itself; every other reader of the net reads the pin. A net
   that is an input port as well (`assign io = a;`: one net with `a`) reads as that input,
   and the inout is driven with it. (Until 2026-12-05 an inout driven by an inverter or a
   plain signal resolved to its own pin: `assign io = ~a;` was built as the pin fed back to
   itself, with "input a is unused" as the only word, and `assign io = a;` left `io` an
   input. Found by the boundary designs of log 05; `tests/rtl/inoutin.v`, `inoutcopy.v`.)
5b. An **output that nothing drives** (or that is assigned `x`) reaches the importer as a
   constant `x`: it is driven low, with the warning `output NAME has no driver (or is
   assigned x): driven low`. In Verilog such a net is high impedance; the checks take the
   flow's choice and say so (sim/03 §E1b; `tests/rtl/constout.v`).
6. Anything else (memories, `$alu`, `$mul`, multi-bit cells) is rejected with the cell name: the
   synthesis script must run first.
7. Initial values: the macrocell register has no power-up value fuse; this flow assumes power-up 0
   (as the simulator model does). `init` = 0 is accepted, `init` = 1 is an error unless
   `--init ignore` (then a warning). Whether silicon really powers up at 0 is still open (worklog
   04/05); if it does not, designs must reset explicitly anyway.

### F7.4.2a Tri-states in any shape (`atf15xx-yosys/src/tristate.rs`, 2026-12-04)

The device has one tri-state buffer per pin and none inside. A tri-state value in the source
is a pair (data, enable) that has to arrive at a pin, and Yosys's `tribuf` only turns
`en ? d : 'z` into a `$tribuf`. `tristate::normalize` (`$_TBUF_`/`$tribuf` drivers,
`$_MUX_`/`$mux` multiplexers, `atf15xx_buf` assignment cells, bit by bit) derives the pair of
every net and leaves one `$_TBUF_` on each tri-state port bit and no other tri-state driver:

| the source has | data | enable |
|---|---|---|
| one driver `en ? d : 'z` | `d` | `en` |
| several drivers on one net | the OR of `en_i & d_i` | the OR of the `en_i` |
| a multiplexer `s ? x : y` of tri-state values (`s0 ? a : s1 ? b : 'z`; an `always @*` with a `'z` branch behind another) | `s ? data(x) : data(y)` | `s ? enable(x) : enable(y)`; a plain input is always enabled |
| a `case` with a `'z` branch | the same, after the script's rule below | |
| a plain assignment `assign y = x;` (a driver of `y`; several on one net combine like several drivers) | `data(x)`; the level of the pin where `x` is a port | `enable(x)`; always, where `x` is a port or no tri-state value |

* **A `'z` in a `case` statement** leaves a `$pmux` with a constant `'z` among its data
  inputs. `tribuf` looks at two-way multiplexers only, and the passes after it fold the `'z`
  as a don't-care: the pin was driven always, without a word (found 2026-12-04). A techmap
  rule, `techmap -autoproc -map atf15xx_pmux_z.v t:$pmux` between `proc` and `tribuf`
  (`atf15xx-yosys/data/pmux_z.v`), turns a `$pmux` with a constant `'z` data bit into a chain
  of two-way multiplexers, the `case` written as nested `?:`; every other `$pmux` is left
  alone by `_TECHMAP_FAIL_`. Checked with Yosys 0.69 and 0.71.

* **A plain assignment** (`assign y = x;`, a port connected through a module that assigns it,
  an `always @*` that copies) is in Yosys one net with two names: the direction is gone. For
  a tri-state `x` that is a pin, the source and that net part: a continuous assignment
  drives `y` with the *value* of `x`, at its own strength, so `assign y = io;` has the level
  of the pin `io` on the pin `y` whoever drives `io`, and `y` is never released; as one net,
  `y` got `io`'s buffer and was released with it (found 2026-12-05 by the source simulation,
  sim/03 §E1b: `ionest`, whose proofs had passed, the reference model reading it the same
  way). So the first Yosys step keeps the assignments onto output and inout ports of every
  module as cells, `insbuf -buf atf15xx_buf A Y o:*`, twice: before `proc` (which moves the
  readers of one side to the other) and after it (for the assignments `proc` makes of
  `always @*` blocks). The pass gives them the table's meaning: a pin `y` that copies a
  tri-state pin gets a buffer of its own, always enabled, whose data reads that pin (rule
  3); the other cells become what Yosys would have made of them, one net. No `atf15xx_buf`
  leaves the pass. In a netlist that comes another way the direction cannot be had back:
  the importer refuses two output or inout port bits on one tri-state net (rule 5).

**Where it runs: right after elaboration.** A multiplexer of a tri-state value does not
survive synthesis as one: `opt` rewrites `s ? 1 : t` into an OR, and ABC's LUT mappings take
it into a LUT; the enable is then gone. (Run on the final netlist, the pass gave `iocase`
pins that were always driven under the density goal, whose LUT mappings the proof caught.)
So `atf15xx-tool build` (`flow::synth`), when a source file has a `'z` literal
(`flow::has_z_literal`), first runs Yosys up to
`insbuf; tribuf; proc; techmap pmux_z; insbuf; flatten; tribuf; opt_clean; write_json`
(`tristate*.json`, without `-compat-int`: a parameter written as a number is read back 32
bits wide) and looks at the top module there. If every tri-state is one buffer straight on a
pin (or on a net of its own that one assignment hands to the pin and nothing else reads:
`assign io = en ? d : 'z;` as that step leaves it) and no pin copies a tri-state pin,
nothing else changes: the design is built in the one Yosys run it always was (the same fuse maps: all 165
RTL runs that existed before, host, area goal). If not, the pass rewrites that netlist, and
the synthesis script runs on it (`read_json`) for every mapping. The netlists that reach the
fitter are checked again: a tri-state that is not one buffer on a pin is an error there
(`fit-json` and the Yosys plugin take regular tri-states only; the script as printed keeps
the `case` rule, so that such a `'z` arrives as a refusable tri-state rather than as a pin
that is always driven).

* A tri-state net **without a pin** (an internal bus): its readers get the data; `'z` reads
  as a don't-care, as constants `x`/`z` do elsewhere in the flow.
* A tri-state **port read by the design** (`inout` or `output`): its readers read the pin
  (rule 3).
* **Two drivers of a net on at once with different data** are a conflict in the source (X in
  simulation). The fitted pin then drives the OR of the two. The equivalence check proves the
  design for runs without a conflict and says so (sim/03 §E1a).
* Errors, never a silent choice: a net with a tri-state driver and another driver (a plain
  assignment of a value that is always driven is one); a tri-state driver on an input port;
  a tri-state value that depends on itself.

Before this pass the importer took one driver per port bit: of two drivers on a pin the fit
kept one (the build said "input a is unused" and nothing else), and a `'z` behind another
branch of a conditional was an "unsupported cell `$_TBUF_`". A port with one buffer straight
on it is left untouched.
*Oracle-verified* against the Verilog semantics by `tools/sim/equiv.py` (its reference model
derives the pairs separately, sim/03 §E1a): the nine designs `tests/rtl/io*.v` on the
ATF1504AS-PLCC44, all PROVEN; the released flow's fit of `iobus2` FAILs with a one-step
counterexample. Unit tests in `tristate.rs`. *Silicon* (2026-12-05, `tools/silicon/bench/
exp_vtri.py` on `tests/rtl/vtri.v`, an ATF1508AS): two drivers on one pin and a Z in a
`case`, every combination of enables and data, 32 of 32 (log 06); `exp_vcopy.py` on
`tests/rtl/vcopy.v`: a pin that copies a tri-state pin drives the level the board puts on
the released one, 48 of 48. The Verilog semantics of all of it are also checked without
Yosys: the sources in Icarus Verilog against the fits (sim/03 §E1b).

### F7.4.3 Optimisation before fitting (`atf15xx-fit/src/opt.rs`)

In order:
1. **Toggle recovery** (`recover_toggles`). The next-state function is analysed with buried nodes
   substituted (up to 64 products) and the clock enable folded in (`D' = e·D + !e·Q`). Then
   `T = Q ? !D'|Q=1 : D'|Q=0`. If T has fewer products than D′, the cell becomes `Storage::Tff`
   (the macrocell XOR with Q) and loses its CE. T may still read Q (synchronous load:
   `T = load·(d⊕Q) + !load·carry`). counter16: 48 → 16 MCs.
   Nodes with a keep mark (the front end's foldback hints and carries, F9.15) are signals to
   this analysis and to the other analyses that flatten, not logic to substitute: flattened,
   an adder's kept carries are covers of hundreds of products (a 16-bit accumulator's analysis
   took minutes).
   **From the cover** (`Design::toggles_from_covers`, 2026-12-02, pass 10a of F10.3, in the
   strategies with toggles): a D flip-flop whose cover, as it stands after the passes, is
   `Q ⊕ T` (every product has `Q` or `!Q`, the two halves complementary) with `T` in fewer
   products becomes a T flip-flop. The analysis above prices `T` on the flattened function
   and so cannot take `D = Q ⊕ n` with `n` a node the mapper kept; this does, `T = n`. A
   24-bit accumulator fits the ATF1504AS only with it (61 macrocells, 20 such flip-flops).
2. **Clock-enable recovery** (`recover_enables`). `dfflegalize` turns enables and synchronous
   resets into multiplexers in front of a plain DFF, which makes every bit pay for the hold path.
   Take `D0`/`D1`, the cofactors on Q, through the nodes on Q's path only. Q is held where
   `!D0·D1`. If Q never toggles (`D0 → D1`), then `CE = D0 + !D1` and `D = D0`, minimised with the
   hold region as don't-care. A multi-product CE becomes a buried node shared by every register
   with the same enable (used only when at least two share it).
3. **Limited collapse** (`collapse_limited`). A buried node is inlined into all its readers,
   smallest first, only if all of these hold:
   * every reader stays within `--max-products` (default 10: one macrocell plus one cascade
     neighbour, minus the PTs its special functions use);
   * special functions stay single products;
   * the macrocell count does not grow (a reader that outgrows its macrocell needs a cascade
     neighbour);
   * for a node with several readers, the total product count does not grow. Duplicating shared
     logic such as `!load` into every bit would expand its complement in each reader.

   * the reader's support stays ≤ `opt::MAX_SUPPORT` = 32 distinct inputs. A macrocell's PTs see
     only the 40 UIM inputs of its block, so a carry chain stays a chain of buried nodes: a
     64-bit counter is 64 registers + 23 carry nodes. The flattened analysis views of steps 1–2
     obey the same bound.

   What stays is a buried node (node number 0: the fitter must not collapse it either).
4. **Latch reset recovery** (`recover_latch_resets`). Yosys maps `if (r) q = 0; else if (le) q = d;`
   to `LE = le + r`, `D = !r·d`, which races when `r` falls. If LE has a single-literal product `s`
   and the data is constant when `s` is true, `s` becomes AR (or AP) and is removed from LE and D.
5. **Dead-node removal**, then **cover splitting** (`split_large`). Covers that need more than one
   cascade neighbour become buried OR nodes of ≤ `max_products` products, because our fitter
   cascades from one neighbour only.

Strategies: the flow fits with a sequence of strategies and keeps the first that fits:
* with or without enable recovery;
* collapse ties (a node becoming a cascade neighbour) allowed or not;
* unconstrained output pins spread over the blocks by fan-in, or left to the fitter;
* `max_products` 5 (no cascades);
* shuffled cell orders of the structural cell order (F9.13), in which every strategy gets the
  cells: 2 seeds in every scan, 6 more only while nothing fits (F10.2).

Dense designs (more cells than macrocells) first try the fitter's vendor-style collapse of
combinatorial nodes (the flow's own collapse markers are cleared for it), whose wider sums are
then factored with foldbacks (F4.6a). Placement is the fitter's weakness: it fills block A first, and its UIM repair moves one
floating cell at a time.

Cascade, foldback, logic doubling, global clock/clear/OE selection and pin placement are done by
`fit_design` (F4–F6), exactly as for `.tt2` input.

## F7.5 Constraints

Port attributes (Yosys keeps them on the port wire): `(* LOC = "43" *)` (also `PIN`, `CHIP_PIN`;
a list for a vector, lowest bit index first), `(* FAST *)`, `(* OPEN_COLLECTOR *)`, `(* LOW_POWER *)`.
Constraints file (`-c FILE`, conventionally `.acf`), one directive per line, `#` comments:

```
device  ATF1504AS-PLCC44     # part; --device overrides
set_io  clk 43               # port bit as in Verilog (q[3]) or sanitised (q3)
set_io  q[3:0] 4 5 6 8       # ranges take pins lowest index first (q[0]=4), either way round
fast    q[0]                 # vendor -strategy output_fast = q0
open_collector irq_n
low_power q[3:1]             # vendor mc_power
option  jtag off             # any vendor -strategy KEY VALUE (pin_keep, cascade_logic, ...)
```

File entries override attributes; `--pin NAME=PIN` and `--option KEY=VALUE` override both
(tests `atf15xx-yosys/tests/pins.rs`: `LOC`, `PIN`/`CHIP_PIN`, `set_io`, file over attribute).
Until 2026-11-29 a range whose bounds sort differently as text (`q[12:9]`) took its pins in the
wrong order.
Device names: Microchip ordering codes (`ATF1504AS-10JU44`: J = PLCC, A = TQFP, Q = PQFP, or the
package spelled out), the fitter name (`P1504C44`) or the CUPL name (`f1504plcc44`). The variant
(`AS`, `ASV`, `ASL`, `ASVL`) selects the JTAG IDCODE for the SVF; the fuse map is the same.
BE parts are rejected (different architecture). Outputs next to the `.jed`:
* `<top>.pins.json` maps every Verilog port bit to its pin, for test benches and the simulator's
  equivalence checker.
* `<top>.map.json` (format `atf15xx-map/1`, F5.4) maps every netlist cell and its source
  register/net name to its macrocell and `Invert` fuse, for register correspondence.

