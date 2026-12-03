# F9 Deeper Yosys integration (exploration, 2026-11-24)

**Status: exploration and plan, not normative.** Written at the user's request ("explore how to
have deeper integration with yosys to enable better placement") after silicon tests showed what the
current flow gets wrong. Measurements below are reproducible with the commands given.

## F9.1 Today's interface

```
Verilog ─ Yosys (generic `synth`, flatten, dfflegalize) ─► fine-grained JSON ($_AND_/$_OR_/… + FFs)
        ─ Rust importer (atf15xx-yosys: SOP covers, collapse ≤ 32 inputs / ≤ max_products,
          toggle and clock-enable recovery) ─► netlist ─ fitter (placement: fill block A first, then
          repair; PT allocation, cascade/foldback, UIM matching) ─► .jed
```

Yosys knows nothing about the ATF15xx; everything CPLD-specific happens after the JSON.

## F9.2 Findings

1. **Upstream Yosys has no CPLD support any more.** v0.71 has no `synth_coolrunner2`, no
   `synth_greenpak4`, no `abc -sop` (removed in 0.69) and no `flowmap`. Removed 2026-08-17..20 (PRs #6126,
   #6132, #6135, first release without: 0.69) as part of upstream's move to `abc9`, with the
   original authors' agreement (docs/research/yosys-cpld-removal.md). What remains: `extract_counter`
   (up/down counters, plain or async-reset only, no sync reset or load; nothing maps its cells any
   more), `$sop` cells with `read_blif -sop`, `yosys-abc`'s `cover` (incl. `cover -x`, XOR of
   products), `extract_fa`, `abc9` (LUT/box-oriented), `dfflegalize`.
   Deeper integration therefore means **our own code**, on either side of the Yosys boundary.
2. **Plugins work.** `tools/yosys-plugin/atf15xx_probe.cc` builds with `yosys-config --build`
   against the installed Yosys and loads with `yosys -m`. The C++ API tracks the Yosys version (0.71 changed
   module names to `OwnedId`), so a plugin is pinned with Yosys. `pyosys` is not built in our image.
3. **The coarse netlist carries exactly the structure the CPLD mapper needs, and the fine netlist
   has lost it.** After `synth -run :fine`, `vblink` is 6 word-level cells (`$alu`, `$eq`, `$mux`,
   `$not`, `$adff`, `$adffe`) and `spi_controller_mode0` is 64. After fine mapping the counter is a
   Brent–Kung carry-lookahead gate network that our importer must collapse back. Our JSON keeps only
   `src` attributes (122/123 cells) and `LOC` on nets; flattening drops the hierarchy.
4. **Depth is a mapping decision, and it fails on silicon.** The Verilog blink kept 16 carry nodes
   (4 array passes) and **did not run at 66.6 MHz**, while 1- and 2-pass versions did (log 06).
   For a counter bit the right encoding is per bit and CPLD-specific: T = carry (1 product),
   T = carry ⊕ wrap (the macrocell XOR with PT2), or T = carry + c·wrap (2 products). The importer's
   toggle analysis budget (64 → 1024, 2026-11-24) recovers all but one bit; with
   `--max-products 15` the design is single-level and runs at 66.6 MHz. XOR synthesis (PT2) would
   remove the remaining 3-cell cascade.
5. **Placement has large headroom.** `tools/flow/placement_headroom.py` (decode a fitted JED, then
   move only buried cells between blocks by local search, 16 MCs per block):

   | design | worst-block UIM inputs, ours | after local search | blocks used |
   |---|---|---|---|
   | `spi_controller_mode0`, ATF1504AS | 29 (29/27/27/27) | 25 (25/25/25/25) | 4 → 4 |
   | `spi_controller_mode0`, ATF1508AS | 33 (33/25/25/23/11) | 22 (22/16/15/15/14/14/14/13) | 5 → 8 |

   (Approximate: ignores PT capacity, cascade adjacency and foldback hosts.) The placer's
   "fill block A first" leaves blocks empty and overloads A. That is also why `motioncontroller`
   doesn't fit: block A needs 36–38 inputs, the vendor 34.

## F9.3 Options

| option | what | for | against |
|---|---|---|---|
| A. Smarter Rust behind the fine JSON (today) | better collapse/encoding in the importer | no Yosys coupling; already paid off (finding 4) | word structure must be rediscovered from gates; budgets |
| **B. Cut at the coarse level** | Yosys runs `proc; opt; fsm; memory; wreduce; alumacc; share; opt` and writes coarse JSON; our Rust maps `$alu/$add/$sub` (counters → T/XOR per bit), `$eq/$ne` (one wide product), `$mux/$pmux`, `$reduce_*`, `$logic_*`, `$shift*` with the macrocell cost model, and asks Yosys to `techmap` only the cells it does not handle | keeps word structure (counter = counter, compare = one PT); words and `src` give placement clusters; no C++ | a Rust mapper for each coarse cell type; must match Yosys semantics exactly (equivalence-checked anyway) |
| C. Yosys plugin `atf15xx` | `synth_atf15xx` inside Yosys: counter extraction for up-counters with enable/wrap/load, SOP mapping with 5-PT/40-input limits (the removed `abc -sop`, CPLD-shaped), and optionally `atf15xx_place` calling our Rust fitter through a C ABI so synthesis and placement iterate in one process | deepest integration: re-collapse or duplicate a node when a block overflows its 40 inputs; usable by other Yosys users | C++ against an API that changes per release; Rust FFI; more build machinery |
| D. pyosys | drive passes and read RTLIL from Python | quick experiments | not built here; slow; still not a mapper |
| E. ABC9 / custom ABC library | depth-optimal Boolean restructuring | good restructuring | LUT cost model cannot express "≤ 5 products, ≤ 40 inputs per macrocell" |
| F. nextpnr-generic | reuse its SA/HeAP placer with a custom UIM cost | mature placer | PT allocation/cascades don't fit its model; heavy for a 2–8-block problem |

## F9.4 Placement plan

Placement on ATF15xx is a **partitioning** problem: assign cells to 2/4/8 blocks of 16 macrocells
so that every block needs at most 40 distinct UIM inputs (hard) and the UIM matching succeeds,
subject to pin locks, cascade adjacency, foldback hosts in the reading block, and PT counts.

1. Replace "fill block A, then repair" with a partitioner: seed by clustering (cells of one Yosys
   word / `src` location together, since counter bits read each other; then by shared fan-in), then
   Fiduccia–Mattheyses or annealing on the per-block distinct-input counts (max, then sum), then the
   existing exact UIM matcher per block. Headroom in F9.2 says this alone should fit
   `motioncontroller`.
2. Feed Yosys structure into it: with option B the importer knows words and source locations; with
   hierarchy kept (`hierarchy` without `flatten`, or `flatten -wb`/`hdlname`), module boundaries are
   natural clusters.
3. Close the loop between mapping and placement: when a block overflows, ask the mapper for an
   alternative (keep a node instead of collapsing it, or duplicate it into the reading block). This
   needs the mapper in-process (option B or C).
4. Make it timing-driven with spec F8: a static timing report per register path, a `--fmax` target,
   and depth-vs-area choices (cascade vs node vs XOR) by slack.

## F9.5 Recommended roadmap

| step | change | acceptance |
|---|---|---|
| R1 (done 2026-11-24) | toggle-analysis budget 1024 | vblink single-level with `--max-products 15`, runs at 66.6 MHz on silicon; corpus unchanged |
| R2 (done 2026-11-24, F4.6b) | XOR synthesis (PT2 ⊕ sum) in netlist, fitter and importer | vendor oracle met: its XOR tests 94/95 byte-identical. **Not met:** vblink single-level at the default `--max-products`: its wrap compare's complement is ~20 products, which no XOR split removes; `--fmax` finds the wider-sum fit instead (F8.6) |
| R3 (done 2026-11-24, F4.6a) | partitioning placer (F9.4.1) + UIM-aware positions | `motioncontroller` fits; `spi_controller_mode0`/1508 worst block ≤ 25 inputs; corpus PROVEN, MC counts not worse |
| R4 (done 2026-11-25, F9.8) | coarse-level cut (option B) for `$alu`/`$eq`/`$mux`/`$pmux` — done instead as exact BDD analysis of the gate netlist + carry-chain factoring | **met:** no carry-lookahead nodes left in the counters (counter16 20 → 16 on 1502/1508, counter64 70 → 65 and 87 → 65), corpus 34/34 PROVEN, 40-bit chain on silicon 36/36 |
| R5 (done 2026-11-24, F8.6) | static timing report + `--fmax` (F8.5) | predicts the vblink 4-pass failure and the 1-pass success; silicon check with the 66.6 MHz oscillator and Timer1 clocks |
| R6 (done 2026-11-24, F9.7) | Yosys plugin (option C) once R2–R5 show what must live inside Yosys | `yosys -m atf15xx.so -p synth_atf15xx` produces the same netlist as the Rust path |

Recommendation: **B before C**. The cut at the coarse level gives most of the benefit (structure,
depth, clustering) without C++ coupling. A plugin becomes worthwhile once mapping and placement
must iterate inside Yosys, or to offer `synth_atf15xx` to other Yosys users.

## F9.6 What a Yosys plugin would bring (2026-11-24, with a working proof of concept)

**Proof of concept:** `tools/yosys-plugin/atf15xx.cc` adds `synth_atf15xx` to Yosys. It runs the
flow's synthesis script (obtained from Rust through a C ABI crate, `atf15xx-ffi`, removed 2026-11-25), serialises the netlist
with Yosys's JSON backend *in memory*, and calls the Rust fitter in-process. Its JED equals the CLI
flow's byte for byte (except the timestamp) and is PROVEN against the Verilog. The plugin is a thin
C++ shell (≈ 90 lines); everything CPLD-specific stays in Rust.

Benefits, roughly by value:

1. **One command in standard Yosys flows**: `yosys -m atf15xx.so -p 'synth_atf15xx -part …'`, like
   `synth_ice40`; users and other tools (FuseSoC, Edalize, SpinalHDL/Amaranth backends) can target
   ATF15xx without a separate driver. Upstream removed the CPLD flows; a plugin is the supported way
   to add one back without upstreaming C++.
2. **Mapping with structure**: the pass sees RTLIL before fine mapping: word-level `$alu`, `$eq`,
   `$mux`, `$pmux`, FSMs, memories, hierarchy and attributes. It can hand the Rust mapper the
   coarse netlist (F9.3 option B) without a second JSON dialect, and keep `src`/`hdlname` for
   placement clustering.
3. **Mapping–placement iteration in one process**: when a block overflows (UIM matching, foldback
   hosts), the fitter can ask for a different mapping (keep a node, duplicate it per block, use a
   foldback signal) and retry in milliseconds, without re-running Yosys. This is the loop the
   SELFPROGRAMBOARD Verilog port needs. **Status 2026-11-30:** the mapping side runs inside the
   fit (the plugin and the CLI share it): the strategy search re-maps after capacity failures
   (the cut mapper's capacity strategies, F4.2a; `fallback_modes`), and the placement side of a
   UIM overflow is the pin search and the UIM repair (F4.5 rule 5 and the repair after F4.5's
   list), which fitted every routing failure of the stress family `tests/rtl/rnd*.v`
   (log 02). Not done, for want of a design that needs it: choosing a different mapping for a
   block whose routing still fails (duplicate a node per block, F9.4 item 3).
4. **Yosys's own engines on demand**: SAT/`equiv_*` to prove a local rewrite correct before using
   it, ABC (`cover -x` for XOR-of-products, `abc9` with box delays for timing-driven restructuring),
   `opt`/`share` after our rewrites.
5. **Back-annotation into Yosys**: the pass can write the mapped netlist back as RTLIL cells
   (macrocells, PTs, foldbacks with LOC attributes), so `stat`, `write_verilog` (post-fit
   simulation) and `sta`-style reports work on the real implementation.
6. **Distribution**: one `.so` per Yosys version, alongside a crates.io package.

Costs: the C++ API changes between Yosys versions (seen in 0.71: `OwnedId`), so the plugin is
built and tested per pinned Yosys; two languages and an FFI boundary (kept to a C ABI with owned
strings; `catch_unwind` at the boundary); larger binaries (10 MB with the fitter linked in).

Recommendation (unchanged): keep the Rust core authoritative and the plugin thin; do option B (the
coarse cut) **through the plugin** rather than a second JSON format, and add the
mapping–placement loop (item 3) when the position-aware placer lands.

## F9.7 Deep integration through `cxx` (2026-11-24, implemented)

The user's proposal: integrate with Yosys through the [`cxx`](https://cxx.rs) crate instead of a
JSON interchange. The F9.6 proof of concept had a thin C++ pass that serialised the netlist with
the JSON backend and handed the *text* to Rust over a C ABI. Rust could only receive, never act
on the design. `atf15xx-yosys`'s `plugin` module (feature `yosys`, built as a `staticlib` against the
Yosys headers by `tools/yosys-plugin/build.sh`) replaces that with a `#[cxx::bridge]`.

| direction | what crosses the bridge | used for |
|---|---|---|
| Rust → Yosys | `run_pass(design, "…")` (`Pass::call`) | Rust runs `hierarchy` and the synthesis script line by line (the script stays single-sourced in `atf15xx-yosys`) |
| Yosys → Rust | `read_design(design) -> Vec<ModuleRec>`: ports, cells (type, parameters, attributes, port directions, connections), wires, as shared structs | the netlist without a text round trip; `netlist_value` rebuilds the Yosys JSON *schema* in memory, so the existing importer (`yosys::import_value`) is reused unchanged |
| Rust → Yosys | `annotate(design, module, Vec<Annot>)` | the placement written back: `atf15xx_mc` / `atf15xx_pin` (`…_<bit>` for vector bits) on every placed wire |
| C++ → Rust | `synth_and_fit(Pin<&mut Design>, &FitArgs) -> Result<String>` | the pass body; a Rust `Err` becomes a C++ exception and then `log_error` |

`read_design` mirrors `backends/json/json.cc` exactly: `design->sort()`, a per-module `SigMap`,
bit ids from 2 assigned in the order ports → cell connections → wires, constants `0 1 x z`, and
`write_parameter_value`'s encoding with `-compat-int` (strings that look like bit patterns get a
trailing space). `synth_atf15xx -check-json` builds the netlist both ways in the same process
and fails unless they are equal.

**Checked:** `-check-json` passes on all 34 open-flow corpus builds and on SELFPROGRAMBOARD.
Every JED is fuse-identical to the CLI's (`tools/yosys-plugin/check_corpus.sh`). The annotations
are queryable (`select -list a:atf15xx_mc`: 88 attributes on SELFPROGRAMBOARD).

**Why `cxx` rather than the C ABI:** typed shared structs instead of hand-encoded strings, no
manual `free`, `Result` ↔ exceptions at the boundary, and `Pin<&mut Design>` makes the
mutation explicit. It is also two-way, which the R4 loop needs. Costs: the crate compiles C++
against one Yosys version (0.71's twine API differs from earlier ones), so it is a standalone
crate outside the main workspace, built in the Yosys image. The plugin is 12.7 MB with the flow
linked in.

**Open issue found:** results depend on the path a source was read by. Yosys's internal net
names contain it (`$/work/d.v:4$xor$4_Y`), and the importer's name choice and the fitter's
order follow names. Identical results need `read_verilog -sv <absolute path>` as the CLI uses.
Stripping the directory from the importer's names is not enough (tried 2026-11-24: parity still
differs). The path is also in Yosys's *cell* names (`$…/d.v:91$and$76`), which set
`design->sort()`'s order, and with it the bit numbering and which wire name `opt_clean`
keeps. **Fixed at the source (2026-11-25):** the order flips because path-carrying names
(`$/work/…`, `$crates/…`) sort against Yosys's path-free ones (`$auto$…`) differently depending
on the path's first character, and that sort happens inside Yosys. So the CLI now runs Yosys in
the sources' common directory and reads them by relative path (`flow::synth`). The same design
named by an absolute or a relative path gives byte-identical JEDs.
**Plugin, fixed 2026-11-29 (canonical names).** A plugin cannot choose how the user read the
sources, so `synth_atf15xx` makes the design path-independent itself, right after `hierarchy`:
1. `canonical_names` (`src/plugin/rtlil.cc`, also the pass `atf15xx_canonical_names`) removes
   the sources' common directory (from the files named by `src` attributes) from the private
   names of wires, cells and processes and from every `src` attribute (also on processes' case
   and switch rules). Alone this is not enough: Yosys 0.71 interns names as *twines* with ids in
   creation order, a renamed object gets a new id, and passes that iterate in id-hash order then
   run in another order (seen on `spi`: `$auto$ff.cc:337:slice$152` vs `$153`, other fits).
2. The design is written out and read back: `write_rtlil -sort -readable` (plain names, sorted;
   the default RTLIL output carries the twine pool with its ids, so reading it back keeps them),
   `design -reset`, `read_rtlil`. Every name is then interned in one order, a function of the
   design's text alone. Yosys before 0.71 has no twines and no `-readable` (it rejects the
   option, and writes plain names anyway): the CLI asks the Yosys it runs (`help write_rtlil`),
   the plugin's build detects the name API from the headers (`build.rs`: `ATF15XX_TWINES` and the
   cfg `atf15xx_twines`, 2026-11-30). Before 0.71 Yosys also keeps global name state across the
   mappings of one session, so the plugin's `-map auto` can keep another, equally valid fit than
   the CLI, whose mappings each run in their own Yosys (`counter64`, Yosys 0.69: 67 macrocells
   either way, fmax 100 against 55.6 MHz; each mapping alone gives the CLI's fuses).
The CLI does step 2 too (its names are already path-free), so plugin and CLI stay identical: the
round trip leaves no trace on a relative read's netlist for `spi`, but changes the fits of 8 of
23 regression builds (same macrocells and fmax, other placements; all PROVEN or, for the
loop-bound `motioncontroller` and `spm`, BOUNDED 20 and 28 as before). Result: the 15 test
designs through the plugin read by absolute path from elsewhere and by file name from their
directory give fuse-identical JEDs (`.scratch/pathcheck.sh`; before, `spi` differed), and the 39
corpus builds are fuse-identical between plugin and CLI (`check_corpus.sh`). The CLI writes the
round-tripped design as `rtl.il` (`rtl-words.il` for the word-level mapping) in its output
directory, the plugin as `rtl.il` in `-o`.

**What it enables next (R4 and beyond), in order:**

1. **Typed netlist IR** (done 2026-11-26). `atf15xx-yosys/src/ynet.rs` holds the Yosys netlist
   schema as structs (`Netlist`, `Module`, `Port`, `Cell`, `NetName`, `Bit`, `Const`), filled by
   `serde::Deserialize` from a JSON file or directly from RTLIL by the plugin (`plugin::netlist`,
   replacing `netlist_value`). The importer (`yosys::import_netlist`), the word-level lowering
   (`wordmap`) and the flow (`flow::fit_netlist`) read only these types; `-check-json` compares the
   two producers' typed netlists. Maps are `BTreeMap`s, the iteration order `serde_json`'s default
   map had, so results are unchanged: the 34 corpus JEDs and the four examples are byte-identical
   to the `Value`-walking importer's (apart from the examples' `Created:` date), and the plugin is
   fuse-identical to the CLI on all 34 with `-check-json` passing.
2. **Coarse cut (R4).** `read_design` already carries any cell type and its parameters. Call it
   after `synth -run coarse` and map `$alu`/`$eq`/`$pmux`/FSM cells in Rust with their structure
   (carry chains as cascades and XOR, comparators as single wide products), instead of after
   gate-level flattening.
3. **Mapping–placement loop.** Rust can now run Yosys passes between fit attempts (re-run
   `abc`/`opt` on a block's logic, keep or duplicate a node) without leaving the process.
4. **Write back the implementation** (done 2026-11-29, as a functional model). Every build writes
   `<top>.fitted.v` (`flow::fitted_verilog`): the chip's functional model for the fit's fuses
   (`atf15xx_sim::verilog::emit`, module `<top>_atf15xx`, the model the equivalence checks use and
   the silicon checks confirmed, docs/architecture/sim/02-verilog.md) under a module `<top>` with
   the design's own ports, each port bit wired to its pin by `<top>.pins.json`: an input bit
   drives its pin; an output bit is `pN_oe ? pN_out : 1'bz`, its pad reading back the driven value
   (0 while not driven); an inout both; pins without a port are tied to 0; registers power up at 0.
   The module carries `atf15xx_device` and `atf15xx_macrocells` attributes. The plugin's
   `synth_atf15xx -write-back` replaces the design with it (`design -reset`, `read_verilog`,
   `hierarchy`, `proc`, `opt_clean`), so `stat`, `write_verilog` and `sim` see what was fitted
   (without it, the synthesized netlist stays and gets the placement attributes). Checked: every
   `fitted.v` of the corpus against its JED (results in log 05), and the plugin's round trip
   (`-write-back`, then Yosys's own `write_verilog`) against the JED, PROVEN. Known limitation:
   iverilog can order latch events in the Yosys-processed model differently (`latchsr`: formal
   PROVEN, iverilog one mismatch in 4000 steps, Verilator none in 50 million cycles). Not done:
   a macrocell cell type (`$__ATF15XX_MC` with the PT covers as parameters) that `stat` would
   count as macrocells.

## F9.8 R4: word structure recovered exactly instead of cut out of Yosys (2026-11-25)

**Problem.** R4 asked for counters and compares without Yosys's carry-lookahead (`$lcu`)
nodes. The lookahead nodes survived because toggle recovery (`opt::recover_toggles`) analyses
the next-state function as a flattened sum of products. For an up/down counter bit that cover
is exponential: counter16's bits 12–15 did not flatten within 1024 products, though their
toggle functions are 3 products (load, count up, count down). The bits stayed D flip-flops on top of a
lookahead tree (counter16: 4 extra nodes). Wider counters also exceed a block's UIM inputs
(bit 40 of counter64 toggles on 40 lower bits), which the lookahead tree "solved" with 6–23 nodes.

**Instead of a coarse cut**, the structure is recovered exactly from the gate netlist:

1. **BDD toggle analysis** (`opt::BddNet`, `opt::bdd_toggle`, crate `biodivine-lib-bdd`). When the
   SOP flattening exceeds its budget, the next state is built as a BDD through the buried nodes
   (linear in size for carry and compare chains), with the clock enable folded in
   (`D' = e·D + !e·Q`). The toggle function is `T = D' ⊕ Q`, and its cover comes from the BDD's
   optimised DNF, made irredundant by `Sop::minimize`. It is used only where flattening fails,
   so every design that converted before is unchanged. The variables are in sorted order, which
   is linear for a counter but exponential for an adder whose operands sort apart (an
   accumulator: `q*` before `rx*`); a BDD beyond 2^18 nodes (`opt::BDD_NODES`) gives up that bit,
   as a cover over the limit does (2026-11-29: a 24-bit accumulator's analysis took 25 s at bit 19,
   tripling per bit, so the build never finished; now 14 s in all, 73 macrocells). Each product's
   AND and each sum's OR stop as soon as their result exceeds the budget
   (`Bdd::binary_op_with_limit`; for the OR exactly the former check after it, for a product's
   AND a check on an intermediate result), and a node that exceeded it is remembered for the
   other cells of the design (`BddNet::blown_nodes`): a BDD's size depends only on its function
   and the relative order of its variables, the same sorted order in every cell's net, so a cell
   whose cone contains such a node gives up at once instead of rebuilding it (2026-11-30: a
   32-bit accumulator spent 165 s rebuilding one node per bit for bits 24–31). Accumulators gain
   nothing from a better extraction: bit k's toggle function is `rx_k ⊕ c_k` (c_k the carry into
   bit k), every product of a cover holds `rx_k` or its complement, so a minimum cover is the
   minimum covers of `c_k` and `!c_k` together; the carry is monotone, so its minimum cover is
   all its prime implicants, 2^k − 1 of them (counted exhaustively for k ≤ 4), and `!c_k` is the
   carry of the complemented operands. So 2^(k+1) − 2 products: 30 at bit 4 (a whole cascade
   chain, 6 macrocells, against one for the D form over carry nodes) and 62 at bit 5. The
   flattened analysis's irredundant covers have 18 and 38 products at bits 3 and 4 (minimum 14
   and 30); it makes bits 0–3 of `acc32` T flip-flops.
2. **Carry-chain factoring** (`opt::factor_wide`). A cell reading more than `MAX_SUPPORT` (32)
   signals has its longest product split. Its most widely shared literals (up to 31) become a node
   (`carryN`), substituted into every product that contains them; this repeats until all cells
   fit. For a counter this is a chain, `carry0 = en·!clr·q0…q28`, then `T_n = carry0·q29…q(n-1)`,
   instead of a lookahead tree.

   **F9.8a Block-sized groups** (`opt::factor_groups`, 2026-12-02; strategies with `groups`,
   before the chain factoring). A wide structure spread over several logic blocks should hand
   one signal from block to block, not all its bits. For the cells that read more than 20
   signals (half a block's inputs), the up to 16 register outputs (a block's macrocells) shared
   by the most products of all cells become a node `group<n>`, a product of registers only, and
   every product that contains them reads the node. Repeated: a 64-bit counter gets
   `G0 = q0…q15`, `G1 = q16…q31`, `G2 = q32…q47`, and its top bit toggles on
   `en·G0·G1·G2·q48…q62`. The groups are read side by side (lookahead), so the depth is two
   levels whatever the width, each block reads its own bits and one signal per block below, and
   every group node depends on registers alone: the retiming pass (F4.2b) makes it a register
   (`G1` next: all of `q16…q31` set and no carry in, or `q16` clear, the others set and a
   carry in: 3 products), and the counter has one level. Measured: `counter64` on the
   ATF1508AS, 67 macrocells at 100 MHz (64 T flip-flops and 3 group registers), PROVEN; with
   the chain 65 macrocells at 55.6 MHz. A group is made only of 4 or more registers shared by 3
   or more products. Test `counter_bits_in_block_sized_groups`.

**Results** (open-flow corpus, all 34 builds PROVEN, nothing worse):

| design | part | before | after | fmax (-10) |
|---|---|---|---|---|
| counter16 | ATF1502AS-PLCC44 | 20 | **16** | 100 MHz |
| counter16 | ATF1508AS-PLCC84 | 20 | **16** | 100 MHz |
| counter64 | ATF1508AS-PLCC84 | 70 | **65** (64 + 1 carry node) | 43.5 → **100** MHz |
| counter64 | ATF1508AS-TQFP100 | 87 | **65** | 23.8 → **55.6** MHz |

Silicon: `tests/rtl/vcnt40.v` (40-bit counter, 41 MCs: 39 T flip-flops, 2 output
registers, 1 carry node), loaded just below the 40-bit wrap and counted across it: all 40
registers read back over boundary scan, 36/36 checks (`bench/exp_vcnt40.py`).

**Why not the coarse cut after all.** Reading `$alu`/`$eq` cells (possible now through
`read_design`, F9.7) would need a mapper per coarse cell type, matching Yosys's semantics exactly.
The BDD route reaches the same covers from any netlist, Yosys-generated or not, and is checked by
the same equivalence proofs. The coarse cut remains available for structure the gate netlist
cannot show, such as word grouping for placement clusters.

**Follow-ups** (not part of R4): the typed netlist IR (F9.7 item 1, done 2026-11-26), the mapping–placement loop
inside the plugin (F9.7 item 3), and a canonical cell order so results do not depend on the
source path (F9.7 open issue; done 2026-11-29, canonical names above).

## F9.9 Tighter integration: word-level mapping, both mappings in one process, a failure-driven loop (2026-11-25)

The user asked what tighter integration with Yosys would bring if the plugin skipped the gate
netlist, whether the fitter and flow stages should merge, and whether fitter primitives should
move into a library. The vendor-interchange modes stay as they are: our frontend → `.tt2` →
vendor fitter (`--emit-tt2`, `<top>.vendor-cmd`), and CUPL `.tt2` → our fitter (`fit150x`).

**Where the gate netlist loses** (measured on the corpus before changing anything). Time is not
the issue: everything fits at strategy 0 in under 2 s, apart from one infeasible build. Macrocells
are. Yosys's techmap turns `$reduce_xor` into a tree of 2-input XORs (parity: 10 MCs, about 6
achievable), and `$eq`/`$lt` into `$alu`/`$lcu` structure that hides the per-bit `a_i ⊕ b_i`
both share (mux16: 18 MCs).

**Word-level mapping** (`--map words`; `atf15xx-yosys/src/wordmap.rs`, script
`data/synth_atf15xx_words.ys`). Yosys stops at its coarse cells. Rust lowers `$eq/$ne/$lt/$le/$gt/$ge`
(shared `a_i ⊕ b_i` nodes, single products against constants), `$add/$sub/$neg` (carry *products*
for `+1`, majority ripple otherwise), `$reduce_*` (XOR trees of 4-input groups: one macrocell each
with XOR synthesis), `$mux`, `$pmux`, `$shiftx` (one product per case), bitwise and logic
operators, into `$sop` cells. These are the fine-cell form the importer already reads, so
storage, tri-states, names and every later pass are reused. Cell types it does not lower go to
Yosys's techmap, named in `wordmap::UNSUPPORTED`. Corpus (34 builds, all PROVEN): mux16 18 → 11
(1504 and 1508), parity 10 → 8 (all three parts); counter64/TQFP100 65 → 67 and spi 35 → 36; total
579 → 562 macrocells. latchsr's simulation, which fails in gate mode, passes.

**Both mappings, the better fit kept** (`--map auto`, the new default for the CLI and the
plugin; corpus 579 → **559** macrocells, nothing worse, every fitting build PROVEN, the plugin
fuse-identical to the CLI on all 34). Neither mapping wins everywhere, so both are fitted and the better kept (since 2026-12-01 by
the fitter: `search::search_all`, `search::best`, F10.6): the timing target first, then fewer
macrocells, then fmax. The candidates are
`flow::auto_modes(goal)` in both front ends: gates and words for `area`, and also ABC's LUT4 and
LUT6 for `speed` and `density` (the plugin had only gates and words until 2026-11-29, when it also
got `-optimize`; density builds plugin = CLI 39/39 since, where the LUT mappings win 10 of 39).
Measured 2026-11-29 on the 39 corpus builds: default builds keep words on 8 (`mux16` 14 vs 19
macrocells, `parity` 8 vs 10, `cmpwide` only fits on the ATF1504AS with words, and higher fmax
on `cmpreg`, `counter64`) and gates on the rest (`cmpreg` on the 1504/1508: 19 vs 20); words
alone would lose those. The plugin does this in one process from the same RTLIL: `design -save` after `hierarchy`, each mapping's script from
`design -load`, each result saved, and the kept design reloaded for the annotations. The CLI
runs Yosys once per mapping.

**Merging the flow and the fitter: a failure-driven strategy loop.** They already run in one
process, so what merging adds is acting on the fitter's reasons. Strategies are now a struct
(`Strategy`, with toggle recovery and special foldbacks as knobs, which the old 6-tuple could
not hold). A fit that fails for lack of macrocells, pins or product terms moves the
cell-reducing strategies to the front of the queue: vendor-style collapse with foldback signals,
with and without toggle recovery. After the first successful fit, one alternative (the
vendor-style collapse, if not tried yet) is fitted and the smaller fit kept. Effect:
SELFPROGRAMBOARD fits **with default options** (60 MCs, 33 s). It used to need
`--no-toggles --option special_foldback=on`, and with defaults it failed after 133 s.

**A bug found on the way:** the alternative ran the vendor-style collapse on parity, and
`Design::collapse_comb_nodes` flattened the 16-input XOR into 2^15 products, hanging the fitter.
The collapse now keeps a node when a reader's cover would exceed 256 products; a macrocell with
cascades holds at most about 80, so no placeable result is lost. Vendor byte identity is unchanged
(feat 1591/2146/1777, ptcol2 246/1003/3522, pinroles 180/876/856; user designs 8/8). Separately,
`timeout` around `docker run` does not stop the container; long jobs now put the timeout inside
the container.

**Fitter primitives as a library: not needed yet.** The integration so far calls the whole
`fit_design`; nothing in the plugin needed a finer fitter API. Two changes would make one
worthwhile, in this order: (1) typed fit errors instead of the string matching the strategy
loop used (**done 2026-11-26**: `FitError { kind, msg }`, the kind set where the error is raised:
`Capacity`, `InputPins`, `Routing`, `Cascade`, `Netlist`, `Other`; `is_capacity()` covers the first
two; the flow queues its capacity strategies on `Capacity`; corpus and examples byte-identical;
since 2026-11-29 also `FitError::reason`, a `Reason` with what the failure is about, which the
fitter's own retries match instead of the message text they used to parse: `NoMacrocellForNode(cell)`,
`TooManyCells` (the fail-fast bound), `NoFoldbackHost(cell)`, `NoOutputPin(cell)`,
`ChainTooLong(cell)`, `TooManySignals(cell)`, `CascadeBlocked(cell)`, `Uim { block, movable }` (the
UIM repair loop's block and the nodes it may move), `Other`; messages unchanged, test
`atf15xx-fit/tests/errors.rs`); (2) cost queries for mapping decisions (block
fan-in of a candidate cell set: `uim_unmatched`; PT demand of a cover: `pt_demand`) exposed from
`atf15xx-fit`, once a mapper wants placement-aware choices. `atf15xx-fit` is already a library
crate, so this is an API, not a new crate.

## F9.10 Against the vendor on the dense design (SELFPROGRAMBOARD, 2026-11-25)

The user's request: compare our synthesis and fitter with WinCUPL + the vendor fitter on the
dense SELFPROGRAMBOARD (ATF1504AS-PLCC44). All four combinations were measured with the same
tools (`tools/flow/jed_stats.py`: resources decoded from the JED, timing by `atf15xx-sim timing`
at -10) and proven against a reference:

| synthesis + fitter | MCs with logic (+ foldback-only) | PTs | foldbacks | fmax | worst tPD | time | equivalence |
|---|---|---|---|---|---|---|---|
| WinCUPL + vendor fitter | 64 | 191 | 47 | 50.0 MHz | 14.0 ns | ~5 s + 1.5 s | the reference (works in the user's hardware) |
| WinCUPL + our fitter (`fit1504`) | **60** | **180** | 1 | **55.6 MHz** | **10.0 ns** | 3.3 s | BOUNDED 22 + sim 4000 vs the vendor JED |
| Verilog + our flow (`--map auto`, gates kept) | 60 (+3) | 183 | 20 | 33.3 MHz | 10.0 ns | 62 s | BOUNDED 25 + sim 4000 vs the Verilog |
| Verilog + our flow (`--map words`) | 61 (+2) | 186 | 23 | 32.3 MHz | 10.0 ns | not timed | BOUNDED 25 + sim 4000 vs the Verilog |
| Verilog + our synthesis + **vendor fitter** (`--emit-tt2`) | does not fit (block fan-in 40/40 in all four blocks) | | | | | 1.3 s | |

What this says:

* **Our fitter beats the vendor's on the vendor's own netlist**: 4 macrocells fewer, 11
  product terms fewer, 46 foldbacks fewer (the vendor replicates its foldback networks per
  block), faster (55.6 vs 50 MHz, tPD 10 vs 14 ns: foldbacks cost tSEXP).
* **Our synthesis is not yet as good as CUPL's**: the same fit size (60 + 3 foldback hosts), but
  slower (33 MHz): the gate-level netlist has 289 products before fitting against CUPL's 132,
  and our fitter recovers the area (foldback signals, placement) but not the depth. The
  hand-written CUPL equations are flatter.
* **The vendor fitter cannot fit our netlist**: our `.tt2` is written before our own
  collapse/foldback conversion (which `.tt2` cannot express) and is too wide for it. The
  vendor-interchange mode still works where the netlist is less dense.

## F9.11 Execution performance (2026-11-25)

Profiled first (`perf record` on a release build with debug symbols, SELFPROGRAMBOARD through
`fit-json`, 16 cores). At the start the fit took 26 s, of which 25.2 s were 26 complete fit
attempts of about 1 s each, single-threaded: 78% in `logic::tautology` (the irredundant pass's
containment check scanned all 64 bit positions over all cubes at every recursion step) and
about 30% (on another sample group) in SipHash over `Signal` names, from the partitioner's
per-block `HashMap<Signal, usize>` counts, updated on every one of 8 × 20 000 moves.

| change | SELFPROGRAMBOARD fit | fuses |
|---|---|---|
| start | 26.0 s | |
| `tautology`: binate variables from whole-word masks, only those scanned | no wall-time change on its own (its share of samples 78% → 33%: the partitioner then dominated) | identical |
| partitioner: signals interned once, dense per-block count arrays, no clone per move | **8.9 s** | identical |
| strategies speculatively in parallel (rayon), first try: the next 16 of the queue | 18.0 s wall, 175 s CPU: slower (the batch waits for its slowest strategy, mostly ones the search never needs) | identical |
| speculation limited to strategies known to be needed (the pending capacity strategies of a dense design, all of which are fitted) | 7.5 s | identical |
| typed failures (`FitError::kind()`); after a capacity failure the fitter skips the budget levels that only lower the fan-in limit (a tighter limit cannot create macrocells) | 6.8 s | identical |
| partitioner's cell → block map a `Vec` instead of a `HashMap` | 6.3 s | identical |
| memoised covers: `Sop::minimize` / `complement` cached per thread (`rustc-hash` keys; hit rate 50–65%) | 6.1 s | identical |
| `fanin_ok` (run for every candidate macrocell) from memoised UIM inputs as interned ids and a reusable bitset, instead of rebuilding string sets from every placed cell | **2.6 s** | identical |
| strategy transforms cached: the netlist passes up to the split depend only on (max products, toggles, enables, ties), computed once per key and shared between strategies and threads (`OnceLock`) | **2.3 s** | identical |

Also:

* **Fail fast** (`fit_design`): inside the fitter only logic doubling makes cells share a
  macrocell, and each pair needs an eligible register and a combinational output host, so
  `cells − min(eligible registers, hosts)` macrocells are needed at least. If that exceeds the
  device, the attempt fails at once. shift32 on the ATF1502AS (33 cells, no doubling possible:
  every bit's D has two products through the load mux) now fails in 10 s end to end (Docker and
  two Yosys runs included), instead of 75 s.
* **Both `--map auto` mappings concurrently**: two Yosys processes side by side in the CLI, and
  the two fits in parallel (rayon) in the CLI and in the plugin (Yosys itself stays sequential:
  it is not thread-safe).
* The strategy loop's decisions are unchanged: the driver is sequential and consumes cached
  outcomes, so the chosen fit is the same as without parallelism. The only exception is the
  wall-clock fit-time budget.

Whole regression: vendor byte identity unchanged on all three corpora, user designs 8/8, the
open-flow corpus unchanged (559 macrocells, 34 PROVEN) at 298 s of flow time against 396 s
(builds run four at a time, so the per-build gain is partly hidden), the plugin fuse-identical
to the CLI on all 34.

Whole corpus after these: flow time 298 s → **47 s** (396 s at the start of F9.11), every
result identical.

Measured split after these (`ATF15XX_FLOW_TIMING=1`): netlist passes 0.01–0.4 s per strategy,
successful fits 0.2 s, failing fits about 0.9 s. Overall SELFPROGRAMBOARD 26 s → 2.3 s (11×). An
ILP pre-check of block feasibility for dense designs remains possible; the cheap bound already
catches the corpus's only infeasible build.

## F9.12 Wide compares from pieces (2026-11-26)

**Problem.** The word-level mapping lowered `a < b` as one flat cover `Σ_i !a_i·b_i·Π_{j>i}(a_j ≡ b_j)`
over an XOR node per bit pair, and `a == b` as one product of them. Such a cell reads 3 signals per
bit, so beyond about 13 bits no block can deliver its inputs (40 UIM inputs). Measured on
registered compares (`.scratch/mploop/edge.py`): the placement failures were blocks 10 or more
inputs over 40 (`docs/plan/partitioning.md` §5), not a partitioning weakness.

**Form.** Compares wider than `WIDE_COMPARE` = 8 bits (`wordmap.rs`) are built from pieces: per
piece c a less-than `l_c` and an equality `e_c`, then `a < b = Σ_c l_c·Π_{d>c} e_d` and
`a == b = Π_c e_c` (the `e_c` shared when both compares read the same operands). Two piece forms
(`ChunkForm`):

* `CHUNK_XOR4`: XOR nodes per bit pair, 4-bit pieces (`e_c` one product, `l_c` four);
* `CHUNK_FLAT3`: no XOR nodes, 3-bit pieces flat over the operand bits (`e_c` 8 products, `l_c` 7,
  each one cascade helper; input-register macrocells lend their free PTs).

Neither wins everywhere (word mapping alone, 8–38-bit registered compares, MCs): flat pieces save
a macrocell per bit and fit 20 bits on the ATF1504AS (XOR4 does not); XOR4 fits 38 bits on the
ATF1508AS (flat pieces do not). So the flow lowers a netlist with wide compares in both forms,
fits both (in parallel, each under the fit budget) and keeps the better (the fitter's
`search::rank`, F10.6; the first on a tie); designs without wide compares take the single path unchanged (corpus byte-identical).

**Results** (full flow, both mappings, every fit PROVEN against its Verilog):

| registered compare | before | now |
|---|---|---|
| 10 bits, ATF1502AS-PLCC44 | 31 MCs | 27 MCs (flat) |
| 16 bits, ATF1504AS-TQFP100 | 54 MCs | 44 MCs (flat) |
| 18 bits, ATF1504AS-TQFP100 | 60 MCs | 49 MCs (flat) |
| 20 bits, ATF1504AS-TQFP100 | does not fit | 54 MCs (flat) |
| 26 / 30 bits, ATF1508AS-TQFP100 | 87 / 101 MCs | 71 / 81 MCs (flat) |
| 34 / 38 bits, ATF1508AS-TQFP100 | does not fit | 112 / 127 MCs (XOR4) |

Regression design: `tests/rtl/cmp20.v` (until 2026-12-01 `cmpwide`; 20 bits, both TQFP100 parts, 54 MCs,
PROVEN). fmax is lower than the flat cover's where that fitted (two logic levels: 35–43 MHz vs
38–55 MHz); a timing target (`fmax` / `--fmax`) makes `better` prefer the faster fit.


## F9.13 The flow's cell order (2026-11-30)

The fitter places in cell order: unconstrained outputs fill the blocks in that order (the
vendor's lowest-block-first, the first strategy) or are spread by fan-in with ties in that order,
and buried cells follow it. A block holds at most 40 distinct UIM inputs, so which cells come
together decides whether a strategy fits and how fast the fit is. The order the importer produces
is the string order of Yosys's cell names, and those carry Yosys's generated numbers
(`$auto$ff.cc:337:slice$88`): another Yosys version, the plugin's second mapping in one session,
or any change upstream in the script renumbers them, and a counter whose numbers cross 99 → 100
arrives as bits 12…63, 0…11. Measured (log 05, 2026-11-30): the same `counter64` netlist with only
its register names changed fitted in 65 macrocells at 100 MHz, in 67 at 38.5–55.6 MHz, or not at
all; over 140 builds, 136 JEDs changed with the incoming order and 45 changed macrocells or fmax.

**Rule.** The flow's search (`atf15xx_fit::search`) makes the result a function of the netlist's
structure and names only:
1. On entry the cells are put into the structural order (below); the netlist passes run on it.
2. The strategies (F7.4, F9.9) run once per **placement order**, each a full search over the
   same netlist passes: (0) the structural order, (1) the natural order of the names (`q2`
   before `q10`), (2) the structural order reversed. The best fit of the three is kept, ranked as
   each search ranks its strategies (F8.7). The three searches run side by side (rayon) and share
   the netlist passes and the fits of equal netlists (computed once, by whichever search needs
   them first: deterministic either way); each honours the fit time (`--fit-time`) from the start
   of the search.
3. The strategies with a seed shuffle the order they run in (seeded, so still deterministic).

The `.tt2` path (`fit`, `fit150x`) keeps the file's order: there the order is the source's, and
the vendor's fits follow it (F6).

**The structural order.** A chain: the first cell is the one with the fewest inputs; each next
cell is the one that adds the fewest signals not read by the last 16 cells of the chain (a
block's macrocells), then the one that shares the most with them, then the one with the fewest
inputs; the natural order of the names decides only between cells equal in all of these. Inputs
are all signals a cell's functions read (data, clock, enable, reset, preset, OE). On a counter the
chain is the bit order (bit i+1 adds one signal, bit i).

**The netlist passes, made independent of the order and cheaper** (they decided results and time
through arbitrary choices):
* The cut mapper (`cuts::map_cuts`, F4.2a) numbers its signals in their own order, not in the
  order the cells first read them, and at its per-node cap of partial cuts it keeps, of cuts of
  equal size, those with the smaller area flow (the node leaves' best cost shared among their
  readers), the ids deciding only after that. It costs a cut (a truth table, two covers) only
  while the cut can still be among the kept ones: in the order of the area-flow bound (cost
  weight ≥ 1 plus the leaves' share), it stops once `per_node` cuts have a cost and the next bound
  exceeds the largest of their area flows; the kept cuts are those of costing every cut. Cover
  sizes are cached by truth table.
* The greedy inlining (`opt::collapse_limited`) computes a node's complement only when a reader
  reads the node negated, and does not minimise a substitution of more than 64 × the reader's
  product limit (`RAW_EXPANSION`): such a substitution is rejected. Measured: a 20-bit compare's
  carry into `lt` expanded to 37,620 products and took 19 s to minimise to the same 37,620. On the
  140 benchmark builds the check hook (`ATF_COLLAPSE_CHECK`, which minimises those substitutions
  anyway) found no rejected one that would have fitted.

**Measured** (log 05, 2026-12-01; pinned Yosys 0.71; the 18 regression builds and the E5
benchmark's 61 area and 61 density builds, against `main` before the change):
* every build gives the same JED in three incoming orders (the given one and two shuffles);
* 31 better, 107 the same, 2 with one macrocell more but faster (`cmpreg` and `cmp6` on the
  ATF1504AS: 16 at 43.5 MHz → 17 at 55.6 MHz; `main`'s cut mapper, signals numbered as first met
  and ties by those numbers, happened to keep one node fewer), none worse. The last two that
  were worse (`acc16` 1508 area, `acc24` 1508 density) came back with the foldback hosting repair
  (F4.6a): their extra macrocells were foldbacks hosted on macrocells of their own;
* build time, one build at a time (32 cores): wall ×0.96 (area), ×1.08 (density), ×0.80
  (regression builds); CPU ×2.1–2.4 (three searches). Single builds range from 3.6× faster (a
  24-bit parity, 4.0 → 1.1 s; a 20-bit compare 8.3 → 4.8 s, the inlining bound) to 2.5× slower (`mux24` 0.6 → 1.5 s, `acc32` area 8.9 →
  21.7 s: the structural order makes their netlist passes or their first strategies' fits
  slower);
* Verilog corpus (40 builds): 3 fewer macrocells, otherwise the same.

**Checks.**
* `atf15xx-yosys/tests/order.rs`: a 32-bit counter netlist with its flip-flops numbered from 88
  and from 1618 gives the same fuses (it fails with the netlist order).
* Test hooks (environment): `ATF15XX_SHUFFLE_CELLS=<seed>` shuffles the cells on entry to the
  search (another order, as another Yosys run might give); `ATF15XX_CELL_ORDER=netlist` keeps
  the given order and runs one placement order (the flow before 2026-11-30, apart from the
  netlist passes' changes above); `ATF15XX_ORDERS=0,1,2` chooses the placement orders;
  `ATF_COLLAPSE_CHECK` reports a substitution the inlining bound rejected that would have fitted;
  `ATF15XX_SEARCH_TRACE=1` writes a line per strategy run (its time by part, cache hit, result;
  read by `tools/flow/search_trace.py`); `ATF15XX_EARLY_STOP=N` ends an order's scan after N
  strategies without a better fit, `ATF15XX_SAME_FUSES=N` when its first N fits gave the same
  fuses (F10.2: both measured, not used); `ATF15XX_FORMS=ripple,lookahead,fold4,fold8,fold12` keeps
  only the named word-level forms among the candidates (F9.14, F9.15) and
  `ATF15XX_ONLY_STRATEGY=N` fits only the scan's strategy N: together they show what one form
  or one strategy yields by itself (the silicon check builds its foldback adder with them).

## F9.14 Adders by carry lookahead (2026-12-02)

`wordmap::add_lookahead`, the word-level lowering's second form for `$add`, `$sub` and `$neg`
(form `LOOKAHEAD4`): one more candidate netlist for the mappings that keep word-level cells,
ranked by the fitter with the others (F10.2). The ripple form (F9.9) has a carry node per bit,
so a level of logic per bit; this one has a fixed number of levels.

1. **Per bit** a propagate node `x_i = a_i ⊕ b_i`: two product terms through the macrocell's
   XOR (F4.6b), shared with the compares of the same operands. Generate and kill need no node
   and no `b_i`: `a_i·b_i = a_i·!x_i`, `!a_i·!b_i = !a_i·!x_i`. So a carry reads two signals per
   bit, where `a_i·b_i` with `x_i` would read three (a block has 40 inputs).
2. **Groups of 4 bits.** The carry into a group is one node, flat over the bits below it:
   `C_s = Σ_m a_m·!x_m·x_(m+1)…x_(s-1) + x_base…x_(s-1)·C_base`, a product per bit and one more.
   It is flat over at most 12 bits (24 signals, 13 products: a cascade chain of three
   macrocells); a group further up starts from the group carry 12 bits below (`C_base`).
3. **A sum bit** is `x_i ⊕ c_i`, the carry into the bit flat over the lower bits of its group
   and the group carry (at most 4 products). It is written out as `x_i·!c_i + !x_i·c_i`, with
   `!c_i` the same sum with kill for generate and `!C` for `C` (at most 8 products, 9 signals);
   the fitter's XOR synthesis puts `x_i` on the XOR's product term and `c_i` in the sum: one
   macrocell. The first bit of a group is the 3-input XOR of `a_i`, `b_i` and the group carry.
4. **Depth:** propagate nodes, group carry, sum: 3 levels up to 16 bits, one more per further
   12. Where the operands are registers of input pins, retiming (F4.2b) turns the propagate
   nodes into registers: 2 levels.
5. `x + 1` keeps its own form (products of the lower bits, F9.8), and adders of 1 or 2 bits the
   ripple.

**Measured** (the 161 RTL runs, the form added to the candidates, every fit PROVEN as before):

| goal | better | traded | worse | fmax, geometric mean | macrocells |
|---|---|---|---|---|---|
| area | 8 | 10 | 0 | 67.0 → 71.0 MHz (mixed designs 44.6 → 47.0) | 4582 → 4593 |
| density | 3 | 2 | 1 | 61.7 → 62.4 MHz | 4408 → 4407 |
| speed | 12 | 6 | 0 | 68.3 → 71.9 MHz (mixed 47.8 → 50.2) | 4640 → 4605 |

E.g. (area) `add16` on the ATF1508AS 71 macrocells at 29.4 MHz → 67 at 55.6; `add12` 38.5 →
55.6 MHz at the same 52; `alu8` on the ATF1508AS 66 → 59 macrocells; `acc16` 40 at 21.3 MHz → 46
at 38.5; `acc32` 97 at 15.9 → 98 at 23.8; `nco12` 46 at 25.6 → 48 at 38.5. The one worse run
(`stepper` on the ATF1504AS under density, 50 at 23.8 MHz → 51 at 22.7) is a build that uses up
the fit time, where one more candidate leaves the others less of it. Sum of build times +9 %.
Test: `wordmap::tests::lookahead_adder_adds` (14 bits against integer addition).

**Tried and left out.** (a) A carry span of 8 bits instead of 12: the same or slower (a 24-bit
accumulator 23.8 MHz for 29.4). (b) Generate as `a_i·b_i`: three signals per bit; a 16-bit adder
73 macrocells at 38.5 MHz for 67 at 55.6. (c) The compares' per-bit term `!a_i·b_i` written as
`!a_i·x_i` likewise: larger (a 16-bit registered compare 49 macrocells for 41), the mapper can
then no longer take the XOR nodes into the pieces. The compares (F9.12) already are flat over
the XOR nodes and reach one level behind input registers with retiming; they are unchanged.

## F9.15 Adders over foldback propagate terms (2026-12-02)

`wordmap::add_fold`, the lowering's third form for `$add`, `$sub` and `$neg` (forms `FOLD4`,
`FOLD8` and `FOLD12`): three more candidate netlists. The lookahead form (F9.14) spends a macrocell per
bit on the propagate node `a_i ⊕ b_i`; here the propagate terms are foldbacks, which cost a
product term of some macrocell in the block and tSEXP.

**Offered where** an adder's or subtractor's result goes straight into registers or to output
pins, at most through the multiplexer of a synchronous reset (`wordmap::has_direct_adder`:
most of the result's bits). Where the sum feeds other logic (an ALU's result multiplexer, an
up/down counter's, a loadable counter's) it is inlined into that logic and the form came out
a third larger than the others, while its two candidates took fit time from them: offered for
every adder, an 8-bit ALU lost a macrocell under density (60 for 59) and three when bound to
pins (65 for 62). Test `wordmap::tests::direct_adders_are_told_apart`.

1. **Two nodes per bit whose complement is one product**, so each can be a foldback:
   `p_i = a_i + b_i` (the foldback of `!a_i·!b_i`) and `n_i = !a_i + !b_i` (the foldback of
   `a_i·b_i`). Then `a_i ⊕ b_i = p_i·n_i` is **one product**, and a carry needs positive
   literals only: `c_i = Σ_m a_m·b_m·p_(m+1)…p_(i-1) + p_s…p_(i-1)·C_s`.
2. **Groups of 4 bits**, the carry into a group a node, as in F9.14. `FOLD4`: a group carry
   reads the group below it and that group's carry (5 products, one macrocell: a ripple of
   group carries). `FOLD8`: it is flat over the two groups below (9 products; half the carry
   levels). `FOLD12` (2026-12-02): flat over the three groups below (13 products, a cascade
   chain of three macrocells), so that up to 16 bits every sum bit is two levels and a
   foldback behind the operands. For that the carries are listed in `Design::kept_wide`: the
   pass that splits sums at the product limit leaves them whole up to what a chain holds, and
   the pass that factors cells of more than 32 inputs counts what their foldback hints read
   instead of the hints (a foldback takes no UIM input of its own). Without the two a 12-bit
   carry was split and factored back into three levels (test
   `opt::tests::kept_wide_nodes_stay_flat`).
3. **A sum bit** is `(p_i·n_i) ⊕ c_i`, the carry into the bit (at most 4 products) a node of
   its own, written `p_i·n_i·!c_i + !p_i·c_i + !n_i·c_i`. The fitter's XOR operand absorption
   (F4.6b) takes the carry node into the sum bit's macrocell: `p_i·n_i` on the XOR's product
   term, the carry's products in the sum. So a sum bit is **one macrocell**, with no node in
   front of it but its group's carry, and it needs neither the carry's complement nor an XOR
   node. A group's first bit is the 3-input XOR of `a_i`, `b_i` and the group carry.
4. **A registered sum stays a D flip-flop.** A T flip-flop (`T = b_i ⊕ c_i` for an
   accumulator) cannot have a product term on its XOR (F2.8 row 6a), so it would need the
   carry in both polarities in its sum.
5. **Hints.** The front end marks the `$sop` cells of `p_i` and `n_i` with the attribute
   `atf15xx_fold` and the carries with `atf15xx_keep`. The importer keeps both kinds as nodes
   (no pass inlines or flattens them) and lists the first in `Design::fold_hints`; pass 10b of
   F10.3 turns the hinted nodes into foldback signals (`Design::node_to_foldback`, readers
   first) in the strategies with foldback signals. In the other strategies they stay
   macrocells and the form loses to the others. The placement keeps a block's foldbacks within
   its hosts (F4.5 rule 8): a group of 4 bits has 7.
6. **Cost.** Per group of 4 bits: 4 sum bits and a group carry, 5 macrocells (F9.14: 9), and
   7 foldbacks to host, on the sum bits with a free product term, on input registers (which
   use none) or on free macrocells. Slower than F9.14 by tSEXP and, with `FOLD4`, by the
   ripple of group carries.

**Measured** (the 162 RTL runs, dev image; against the same fitter without the two forms,
which is the corrected one of F4.6b; every fit PROVEN as before, 157 of 162 per goal):

| goal | better | traded | worse | fmax, geometric mean | macrocells |
|---|---|---|---|---|---|
| area | 3 | 6 | 0 | 70.5 → 69.7 MHz | 4607 → 4534 |
| density | 9 | 6 | 0 | 61.5 → 63.5 MHz | 4408 → 4371 |
| speed | 3 | 0 | 0 | 71.4 → 71.5 MHz | 4623 → 4614 |

A form over foldbacks is the kept fit in 9 builds under area, 14 under density, 3 under
speed (`acc8` to `acc24`, `add8` to `add20`, `nco12`); `FOLD4` in 4, 11 and 2 of them. E.g.
`acc8` 19 → 17 macrocells at the same 43.5 MHz under every goal (8 result bits, 8 input
registers that host the foldbacks, one group carry); under density `acc16` on the ATF1508AS
41 at 21.3 MHz → 35 at 25.6, `add12` 42 at 21.3 → 40 at 43.5, `add16` 59 at 18.2 → 52 at
25.6, `add20` 74 at 15.9 → 70 at 21.3; under area the trades go the other way round (`acc16`
48 at 38.5 MHz → 35 at 25.6, `add12` 52 at 55.6 → 40 at 43.5): the area metric (F8.7) takes
a quarter fewer macrocells for a third less fmax, the speed goal keeps F9.14. Sum of build
times +13 % (area), +10 % (density), +7 % (speed); builds over 20 s 10 → 12, 24 → 33, 22 → 27.

Test: `wordmap::tests::fold_adder_adds` (14 bits against integer addition; the hinted nodes
are two-literal ORs, a sum bit is three products). Silicon: `tests/rtl/vacc8.v` built in this
form, D flip-flops with `fold·fold` on the XOR term and foldbacks in the sum, 41/41
(`bench/exp_vacc8.py`, in `tools/silicon/check.sh`).

**How it came about, and what was wrong first.** The first design had the sum bit as a T
flip-flop with `b_i` on the XOR's product term and the carry in the sum: one macrocell per
bit and one foldback per bit. It was PROVEN, measured (an 8-bit accumulator 16 macrocells at
66.7 MHz for 19 at 55.6) and wrong on the chip: 8 of 41 checks right. The chip has Q on that
XOR input (F2.8 row 6a); both simulators had it wrong, and so had the fitter since 2026-11-24
(F4.6b). The second design, T flip-flops with the carry in both polarities over `p` and `n`
(2(j + 1) products for the bit j of a group), was correct and no better than F9.14 (a 16-bit
accumulator 45 macrocells at 25.6 MHz for 48 at 38.5). The third is the one above.

**Tried and left out.** (a) (Until `FOLD12` above: a group carry flat over 12 bits came out
at 48 macrocells and no faster, because the passes split it again.) (b) Foldback
hosts on macrocells whose PT1 product reads a foldback, or that have a cascade helper
(`fit::fold_movable`): no run different once the placement kept the foldbacks within the
hosts.
