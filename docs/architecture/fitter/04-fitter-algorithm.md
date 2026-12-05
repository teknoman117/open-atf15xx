# F4. Fitting: what the vendor does, and what our crates do

The fitter turns a netlist of sum-of-products cells into a fuse array. Our implementation
(`atf15xx-fit`) is a back end that both front ends feed with the same IR; F10 is the map of its
levels and passes, in order:

```
.tt2 ──atf15xx_tt2::Tt2──► netlist::Design ─────────────────────► fit::fit_design ──► config::Config ──► Fuses ──► .jed
Verilog ──atf15xx-yosys──► netlist::Design candidates ──► search ──┘   placement · global nets · PT allocation ·
                           (mappings × piece forms)    (passes,      foldbacks · UIM routing · assembly
                                                        orders, rank)
```

## F4.1 The IR (`netlist.rs`)

* `Design { inputs: name → pin?, cells: [Cell] }`
* `Cell { name, is_output, pin?, node?, storage: Comb|Dff|Tff|Latch, data: Sop, active_low,
  clk?, ce?, ar?, ap?, oe?: Sop }`
* `Sop` = OR of products; a product is a sorted list of `(Signal, polarity)`;
  `Signal = Pad(name) | Fb(name, registered) | Fold(key)`.

This is the natural target for Yosys: after `abc -sop` (or `techmap` to SOP cells) and flip-flop
mapping to DFF/DFFE/latch with async set/reset, each Yosys output/flop maps to one `Cell`;
`$_TBUF_`/`$tribuf` gives `oe`; pin constraints come from a constraints file.

## F4.2 Netlist transformations (vendor behaviour reproduced) [O]

1. **Collapse combinatorial buried nodes** into their readers (vendor default; nodes with a node
   constraint are kept). Complements use the minimiser in `logic.rs`.
   **Exception (ours):** a node is kept, with node number 0, if collapsing it would give a
   reader more than 40 distinct inputs (`UIM_INPUTS_PER_BLOCK`), because such a function can never
   be placed. Functions of more than 64 signals are complemented symbolically (Shannon expansion,
   `Sop::complement`); they never panic.
2. **Absorb output registers**: `Y = N.Q` where N is a buried register read only by Y → Y becomes
   the register (the vendor ignores N's node constraint in this case).
3. **`X.PIN` of an always-enabled combinational output whose logic is one literal** is replaced by
   that literal (vendor optimisation observed in `pinfb`).
4. **Feedback of an always-enabled output is routed through its pad** (`Xnp`, not `Xnfb`), for both
   plain and `.Q` references (`combfb`, `regfb`).
5. **Special functions needing more than one PT**: if the complement is a single product, use a
   foldback expander (vendor `FB_5nn` nodes, e.g. `BUS_A0.OE = FB_599` in the user's 1508 design);
   otherwise move the function into a new buried node and read its feedback.

## F4.2a The cut mapper (E5, ours, 2026-11-29)

An alternative to the Verilog flow's greedy inlining of buried combinatorial nodes
(`opt::collapse_limited`), chosen per strategy by the search (`Strategy::cuts`): which nodes stay
macrocells and which are absorbed into their readers is decided over the whole netlist, with the
macrocell's cost (`atf15xx-fit/src/cuts.rs`, plan `docs/plan/structural.md` E5).

1. **Mappable nodes:** buried combinatorial cells without a pin, a node number, a keep mark
   (`node = Some(0)`), an output enable or active-low output. Nodes read by special functions
   (clock, CE, resets, OE) or by netlist foldbacks stay. A cycle among them (a latch from logic)
   leaves the design unchanged.
2. **Cuts:** in topological order, each node's and each other cell's cuts of at most K leaves
   (K = 12): the node's own fanins (always kept, whatever their number), and the unions of one
   choice per fanin (the fanin itself, or one of its cuts). When the unions outnumber 8 × the
   cuts kept per node (8), the smallest and the largest are kept; a wide function needs large
   cuts to fill a macrocell and its helpers.
3. **Cost of a cut:** the truth table of its function over the leaves (evaluated through the
   nodes in between), a Minato–Morreale irredundant SOP of it and of its complement, and from
   the smaller, plus the PTs the cell's special functions take, the macrocells
   `1 + (PTs − 1) / 5`; infinite over the cell's product limit (`opt::data_limit`). A cut is
   weighed `1 + λ · helpers` (λ = `CutOptions::helper_weight`: 1 counts a cascade helper as a
   macrocell, below 1 as cheaper, e.g. when PT-free input registers lend theirs, F4.5).
4. **Area flow:** a cut's weight plus its node leaves' area flow divided by their fanout; then
   2 recovery passes with the cover's own reference counts in place of the fanout.
5. **Cover:** from the roots (cells that are not mappable nodes, and the nodes of step 1 that
   stay), their best cuts and recursively the node leaves; each covered cell's data becomes the
   ISOP of its cut function over the leaves, and unreached nodes are dropped. The greedy
   inlining (`opt::collapse_limited`) runs after it and may still inline a kept node where that
   saves a macrocell; one of the cut strategies also runs the vendor-style collapse on the
   cover (the vendor fits the `mux16` cover in 12 macrocells, the cover alone takes 13).

The search runs it in every scan (put first after a fit fails for lack of macrocells or
product terms), as `λ = 0.3, up to 30 PTs` (with and without spread pins), `λ = 1, the default
limit`, that again followed by the vendor-style collapse, and `λ = 0.3` up to 15 and up to 10
PTs (2026-12-02: chains of two helpers and of one, which also sit on input registers where a
package has no pin on every macrocell, F4.5 rule 7), each with
the shared helpers of F4.5 and the rescue (F4.6a E4b). For the area goal, `--map auto` falls
back to the ABC LUT mappings when the gate and word-level mappings fail (`flow::fallback_modes`).
Result: the 22-bit registered compare fits the ATF1504AS-TQFP100 (62 of 64 macrocells, 23.8 MHz
at -10, LUT4 netlist; PROVEN), which no strategy fitted before; for the rest see log 02.

## F4.2b Retiming of state-only nodes (ours, 2026-12-02)

`retime::retime_state_nodes`, a netlist pass of the Verilog flow chosen per strategy
(`Strategy::retime`, F10.3 pass 8a).

A buried combinatorial node costs every path through it a level of logic (tCOMB + tUIM + tLAD,
8 ns at -10). If the node's value depends on registers alone, it can be computed a clock
earlier and registered: the node's macrocell becomes a D register, and the level is gone.

1. **Eligible:** a buried combinatorial cell (no pin, no output enable, no node number, not a
   node the design asks to keep) whose data reads only register outputs (`X.Q`) of D or T
   flip-flops that share one clock and one asynchronous reset and have no preset.
2. **Its D function:** with `N = f(R)`, the function `f` over the registers' next values: a D
   flip-flop's data (complemented for an inverted cell), a T flip-flop's `Q ⊕ T`, either
   behind its clock enable (`CE·next + !CE·Q`). All registers are substituted at once (each
   renamed first), the sum minimised after each; given up over 512 products on the way or
   16,384 cubes in a complement.
3. **Power-up and reset:** every register of the device powers up at 0 and an asynchronous
   reset clears it, so the new register must hold `f(0…0)` then. If that is 1 it stores the
   complement of the function and its readers read it inverted.
4. **Accepted** when the D function has at most `max(mp, 5)` products (`mp`: the strategy's
   product limit) and at most 32 signals. The cell becomes a D register with the registers'
   clock and reset; its readers read `N.Q`.
5. Repeated until nothing changes: a retimed node is a register, which can make a node behind
   it eligible.

What it catches: terminal counts and "all ones" group signals of counters (F9.8a), decodes of
state registers, and the first level of logic behind input registers, which then reads the
pins (the input setup time of those pins grows by that level; a `tsu` target ranks such a fit
down, F8.7). It does not catch nodes that read an input pin, or whose registers' next-state
logic is itself wide (carry nodes of adders).

Since 2026-12-05 the mapper makes the same registers for its own netlists (F11.5a, retimed
cuts through a cover); this pass still runs on the best strategy and wins where the mapper's
cover has a node in one cell that this pass finds in pieces (worklog 10). Test hook
`ATF15XX_RETIME_TRACE`: each node retimed, its products, what it read and what it reads.

Equivalence: the retimed register equals the node's function of the registers in every cycle;
`tools/sim/equiv.py` proves the builds as before (signal correspondence finds the register
equal to the source's node). Tests: `retime::tests` (a counter's terminal count simulated
against the node; the inverted case; ineligible nodes).

## F4.2c The longest paths flattened (ours, 2026-12-02)

`opt::flatten_critical`, a netlist pass chosen per strategy (`Strategy::flat`: 1 level, or as
many as go; F10.3 pass 8b). Where F7.4's wider-sum strategies inline every node up to a larger
product limit, this inlines only where the levels are.

1. A combinatorial cell's depth is one more than the deepest combinatorial cell its data
   reads; a register's or output's level is the depth in front of its data (or clock enable).
2. While the deepest level is at least 2: every register and output at that level takes the
   deepest nodes its data reads into its own sum (the complement of a node read inverted,
   within 16,384 cubes). Each must then fit its product limit (`opt::data_limit` of the
   longest cascade chain, 30 products, or of `--max-products` when given) and 32 signals.
3. A round in which one of them does not fit, or whose deepest input is a clock enable, is
   undone and ends the pass: the longest path would stay as long, and the others' wider sums
   would be macrocells spent for nothing.
4. The nodes stay for their other readers; a node nothing reads is removed.

The levels are the netlist's, not the fit's delays (a foldback or a pad in a path is not
seen); the fit is then timed and ranked as any other (F8.7). Test `longest_paths_flattened`.

## F4.3 Polarity and product-term allocation [O]

* Target = data (or its complement for `-` outputs). The vendor uses the complement when it needs
  strictly fewer PTs, and sets `Invert` (e.g. `A # B` → one PT `!A & !B`, inverted; the 3-term sum
  in `sum3` → 2 PTs inverted). Ties keep the true form.
* Special PTs: clock → PT4 (`Pt4Func` = 1), CE → PT4 (`Pt4Func` = 0), AR → PT3, AP → PT5
  (`Pt5Func` = 1), OE → PT5 (`Pt5Func` = 0).
* Sum PTs fill PT1, PT2, … skipping specials, in the order of the `.tt2` cubes.
* More than the free PTs → cascade from MC−1 (helper gets `CasMux` = 1; observed direction is
  always MC−1 → MC). Wider sums chain further down: MC−2 into MC−1, and so on, one helper per
  further 5 terms, all in the cell's block, at most 6 macrocells (30 terms); the vendor builds
  wider sums without cascades (*oracle-verified*, `tools/fuzzers/fitter-cascade`, ATF1504AS,
  6–40 terms, 2026-11-26). Our fitter puts sum term k beyond the cell's own free PTs into
  helper MC−h, h = ⌈k / 5⌉, slot (k − 1) mod 5 + 1 (`atf15xx-fit/src/capacity.rs`, shared by
  the netlist passes, placement and the planner).
  **Sums no chain holds** (ours, 2026-11-29). A cell whose sum needs more than 30 PTs, or whose
  functions read more than a block's 40 UIM inputs, can never be one cell. In the `.tt2` path
  (`fit`) such a cell, named by its fit error, has its sum cut into buried combinatorial nodes of 5
  PTs each (`Design::split_wide_sum`, `<cell>_SUM$k`, in cover order), the cell ORing their
  feedbacks, and the fit is repeated. Only those two errors trigger it, so every design that fits
  as given fits as before. On the cascade corpus every 31–40-term sum now fits and is PROVEN against
  its `.tt2`, in fewer macrocells than the vendor (35 terms: 47 vs 51, 36 vs 43 PTs; 40 terms:
  51 vs 57). The vendor's own construction (no cascade link, 38 PTs for 31 terms) is not
  reproduced. The Verilog flow's search does the same through its rescue (`split_sum_keeping`).
  **Retries of the `.tt2` path** (ours, 2026-11-29, `fit`). Each runs only after a fit failed
  with its error, so a design that fits as given fits exactly as before; they accumulate:
  1. *no free macrocell for a foldback expander* → foldback factoring off (sums go to cascades;
     WinCUPL sample `lookup`, the vendor: 9 cascades, no foldbacks);
  2. *no free macrocell* with logic doubling off → logic doubling on (the vendor pairs cells on
     its own when it runs out);
  3. *UIM routing failed* → floating outputs placed widest first, each into the block whose
     distinct UIM inputs stay fewest (`Options::spread_outputs`; sample `pwm8x4`);
  4. *over 40 inputs* or *over a 30-term chain* → the cell's sum built from 5-term nodes (above).
  **Nodes the design names** (`.tt2` properties / `-strategy`): `SOFT_BUFFER = N` keeps node N
  as its own macrocell; `FOLD = N…` / `global_fold N…` builds N as a foldback expander when its
  complement is one product (`Design::node_to_foldback`), else keeps it as a macrocell node, as the
  vendor does ("N is placed at foldback expander node 3nn" / "N is not a foldback";
  *oracle-verified* on the samples `led32ser`, `pwm8x4`, `atf8255n`, `latchsyn`). Designers use such
  nodes as delays that keep latches built from logic free of hazards: collapsing
  `PinLFollowN = !ALE` in `latchsyn` let its pin latches drop their value when ALE fell (found by
  simulation); so these are honoured always, not only on a failure. FOLD nodes are converted
  readers first: a FOLD node reading another (`fbWrPwmC = !WrPwmCN`, `pwm8x4`) becomes a foldback
  of it before it is converted, so the chain stays a chain of foldbacks as the vendor builds it
  (converting the read node first inlined its product into the reader and dropped the delay:
  simulation then failed). When the foldbacks find no macrocell, a retry builds the FOLD nodes as
  macrocell nodes instead (the same chain; `pwm8x4` on the ATF1504AS-TQFP100). A combinatorial node that reads
  itself (an SR latch from logic, `roll = START # roll & !DONE`) is never collapsed either.
  **Layout of a chain** (*oracle-verified*, same corpus, 2026-11-27): the products in the order
  1, 2, …, n−1, 0 fill the h = ⌈(n − free) / 5⌉ helpers completely, the deepest (MC−h) first,
  then the cell's own free PTs in PT order (n = 8: MC−1 holds products 1–5, the cell 6, 7, 0).
  A helper is configured as a register (`Storage` = 1, `Pt5Func` = 0, `CasMux` = 1, its PTs on)
  with OE select 111 when its pad is free and 000 when the pad is an input (108 helpers, no
  exception). Floating inputs are placed in that same order of first use (the chain's products
  from the deepest helper up), and within a product in the source's column order. Only a sum the
  planner will chain is reordered (the estimate needs helpers and foldback factoring does not
  shrink it). Result: 36 of the 44 cascade designs we fit are fuse-identical (the other 8: 20- and
  25-term sums, UIM selections differ); all 44 PROVEN equivalent to their `.tt2`.

  **Lender cells** (ours, 2026-11-29; `PtPlan::lender`, `capacity::lender_cell_ok`). A helper
  still has an output of its own: with `CasMux` = 1 and `Pt2Mux` = 1 its PT2 goes to the XOR and
  the macrocell outputs `x = PT2 ⊕ Invert`, while PTs 1, 3, 4, 5 go to the cascade (F2.8 row 6,
  *silicon*, `tools/silicon/bench/exp_xor_cascade.py`; the vendor never writes this combination). So a cell
  that needs one product and no special PT (no clock enable, preset, reset or PT output enable; a
  clock only from a global network; not a T flip-flop, whose XOR input reads Q) can share a
  helper's macrocell, register and pin included, when the chain has a product term to spare
  (each lender takes its helper's PT2: the chain then has `5·h − lenders` helper PTs, and the
  planner skips PT2 of those helpers when it lays the chain out). Placement uses this only when
  nothing else is left: a buried cell when no macrocell is free (`PlaceState::lender_slot`, the
  block with the fewest UIM inputs), an output when no pin is free; and the `.tt2` path's
  failure-only retry after "no free output pin" places the outputs with the longest chains first,
  so that their helpers' pins are there for the one-product outputs. Fits that succeed without it
  are unchanged (byte-identical: the 106 local `.tt2` designs and 23 Verilog builds; same
  status: the 10,470 corpus and sample designs; 2026-11-29).
  **Lender compaction** (2026-12-02; `Options::lend`, `PlaceState::compact_lenders`): under
  `Options::density`, after a fit of a design with at least one cascade chain, `fit_design` fits
  once more with every buried lender-eligible cell that has a macrocell of its own moved, after
  placement, into a helper's macrocell that can take it (`lender_slot`: a product term to spare
  in the chain, the block's fan-in within the limit, not a cell packed with its input pin, not a
  doubled pair), and keeps that fit if it uses fewer macrocells. A helper then costs no
  macrocell wherever a one-product register (a shift stage, a synchroniser, a pipeline or
  unpacked input register) is at hand. Outputs are not moved. Measured on the 143 RTL runs:
  −26 macrocells under the area goal (22 of them on the 22 mixed runs), none worse; test
  `density_moves_registers_into_helpers`. Encoding: the helper's PT mux bits as for any helper, then `Pt2Mux` = 1, `Invert`
  from the cell, and OE select 000 for a buried cell (PT5 is in the cascaded sum, F2.8 rule 13).
  Test: `atf15xx-fit/tests/lender.rs` (30 cells and 10 helpers on 32 macrocells, simulated).

## F4.4 Global nets [O]

* A clock that is a single literal of an input on the GCLK1 pin, GCLK2/OE2 pin or GCLK3 I/O pin
  uses that network (complement literal → GCLK invert bit). **Floating** clock inputs are moved to
  the GCLK1 pin, then GCLK2 (the vendor did this for `K` and even for a latch-enable `B`).
* Single-literal AR from the GCLR pin → `GclrMux` = 0 (+ invert); floating ones are moved to GCLR.
* Single-literal OE → the first GOE network whose table contains the source (and the same network is
  shared by equal enables); floating OE inputs go to OE1, then OE2.

## F4.5 Placement (vendor order reproduced for small designs) [O]

1. Pinned inputs/outputs, then node constraints (`6nn`) unless the MC already drives a pinned
   output (then the constraint is ignored, as the vendor does for `SPI_STATE0:624` in `spi.tt2`).
2. JTAG pins (if JTAG on) and PD pins (if on) occupy their pads.
3. Floating **outputs**: lowest block first, **highest** free bonded MC of the block first
   (observed: Z goes to MC16, or 15/14 when 16 is taken/unbonded).
4. Floating **buried nodes**: lowest block first, highest MC whose pin is unusable (unbonded or
   reserved JTAG/PD) — 1502 C44 → MC9 (TMS), 1504 T100 → MC8 (TDI), 1508 T100 → MC15 (unbonded);
   then (ours) MCs whose pad is an input, then any free MC; subject to a per-block fan-in budget.
5. Floating **inputs**: cells are visited block by block (outputs before nodes); each unplaced input
   goes to the **lowest** free bonded MC in order of first use (observed `C` before `A`, `B` when
   `Y = N & C` is in block A).
   **Routability (ours, 2026-11-29):** each pad is reachable through exactly 2 of a block's 40
   UIM muxes (F2.4; same table in every block). An input pin's pad has no other route into a block,
   so if the input pads that the already-placed cells of a block read cannot be matched onto
   distinct muxes, the fit fails whatever else happens. An input therefore takes the lowest free
   MC **whose pad keeps every reading block's input pads matchable** (`uim::route_block`), and the
   lowest free MC only if none does. A design whose inputs route under the plain rule keeps its
   placement unchanged; the rule only changes fits that would otherwise fail. Example: the
   26–30-term cascades on the ATF1504AS-TQFP100 (32–36 input pads in one block). For 26 terms
   the plain rule puts the 32 pads on MC1–7, 9–15, 17–31, 33–35, of which at most 31 can be
   matched; with the rule 26, 28 and 30 terms fit (floating, and 30 terms with Y on pin 46) and are
   PROVEN equivalent to their `.tt2` (log 02).
   **Pin search (ours, 2026-11-30, `PlaceState::repin_inputs`):** the rule decides one input at
   a time and can still leave a block's input pads unmatchable when another assignment of the
   pins routes. A pad reaches 2 of a block's 40 muxes on the ATF1502 and ATF1504 (4 on the
   ATF1508) and a dedicated input pin 3 (5), the same muxes in every block (counted from the
   `uim_table`s, F2.4), so the pins decide the matching together. Only when, after the rule, the
   input sources that the placed cells of some block read cannot be matched, and no block reads
   more than 40 of them, a seeded local search changes the pins: simulated annealing
   (ChaCha8, seed 0x153; at most 20 000 moves, stopping 4 000 moves after the last improvement;
   temperature 2 → 0.02 geometrically), each move picked for a block with unmatched sources:
   * a floating input that the block reads to a free I/O pin (rule 5's free pins, less the pins
     planned for shared helpers, rule 7) or to a free **dedicated input pin** (as the vendor's
     fits do: `rnd48x12p6l4` on the ATF1504AS-TQFP100 has 4 of its inputs on pins 87–90 and 4
     I/O macrocells unused), or swapped with another floating input (not one planned for a
     shared helper);
   * a floating output of the block (no pin constraint, its own macrocell: not a lender, not
     hosting a doubled register, no pin feedback, its value read by no cell, no shared helper)
     onto the pin of a floating input, or a free I/O pin, **of another block**; the macrocell
     must be no cell's, no lender, not reserved, and its cascade helpers below it in that block
     free and unreserved (they may lie under an input pin: an input's pad and a helper's PTs share
     a macrocell, as in the vendor's fits); the input takes the output's pin. This changes the
     inputs the two blocks read.
   The cost is the number of sources a maximum matching leaves unmatched, summed over the blocks;
   a move is kept if it does not raise the cost, or with probability e^(−Δ/T). The lowest-cost
   assignment found is kept (also when it is not 0: the repair below continues from it). Fits
   whose input pads match are unchanged. Results (log 02): the 4 routing-stress designs of
   the benchmark (`tests/rtl/rnd*.v`) that failed on the ATF1504AS-TQFP100 fit, as small as
   the vendor's where it fits them (32 and 24 macrocells) and 2 that the vendor fails, PROVEN.
6. Cascade helpers (MC−1…) are reserved before floating placement.
   **Helpers under input pins (ours, 2026-12-04).** An input's pad and a helper's product
   terms share a macrocell (as in the vendor's fits). The greedy placement, which keeps the
   vendor's order, gives a buried cell's helpers only macrocells with nothing placed on them,
   pins included; the placer that follows it when it fails (F4.6a, the partitioner) also takes
   macrocells that hold nothing but an input pin. Without that a design of many inputs had no
   run of macrocells left for a chain once its inputs were on pins: a registered 22-bit compare
   on the ATF1504AS-TQFP100 (44 of 64 macrocells under input pins) failed its 25-macrocell
   netlist with 39 macrocells free of logic, and fitted one of 30.
7. **Shared helpers (ours, 2026-11-29, `Options::share_helpers`; the cut mapper's strategies,
   F4.2a, and a retry without foldback factoring when foldbacks find no macrocell):** a PT-free
   input register (D from its pad over the fast path, a global clock, no CE or preset, reset at
   most from GCLR) packed into its pin's macrocell leaves that macrocell's PTs free for a cascade
   (F2.8, silicon: `exp_inreg_cascade.py`). Before the floating inputs are placed, each wide
   buried cell (widest first) takes the highest free macrocell, lowest block first, whose helpers
   below it are free macrocells with free, usable pins, while inputs of such registers remain for
   them (`PlaceState::plan_shared_helpers`); those inputs then go to those pins first, the other
   inputs elsewhere while there is room, and their registers are packed there. Such a register
   adds no UIM input to its block, so the packing's fan-in check does not apply to it.
   Since 2026-12-02: (a) a chain is also planned where only some of its helpers have a free
   pin (the position with the most; the others are plain helpers); (b) with
   `Options::pack_input_registers`, the phase that fills macrocells without a usable pin (rule
   1) leaves every register fed by an input pin still to be placed (`awaits_input_pin`): it is
   packed once the pin is placed. Before, on a package with pinless macrocells in every block
   (ATF1508AS-TQFP100: 6 of 16, never more than two pinned ones in a row) that phase took the
   input registers first, none was packed, and no chain could sit on them: the same design
   fitted worse on the larger part (a 16-bit compare: 41 macrocells and 3 levels on the
   ATF1504AS-TQFP100, 45 and 5 on the ATF1508AS; now 42 and 2). Test
   `input_registers_packed_on_a_package_with_pinless_macrocells`.
   (c) (2026-12-02) Inputs that already have their pin (a pin constraint) count too: a helper
   position may be the macrocell of such an input whose register will be packed there. Before,
   only inputs still to be placed counted, so a design with a fixed pinout got no planned
   chains at all: bound to the pins of its own best fit a 16-bit compare took 42 macrocells at
   66.7 MHz where the free fit had 41 at 100. Test `atf15xx-fit/tests/pinned_inputs.rs`.
   (d) **Cascade or foldbacks** (2026-12-02, `fit::fit_design`): with shared helpers, a fit
   whose sums were factored with foldbacks (F4.3) is fitted once more without foldback
   factoring, and that fit is kept when it uses no more macrocells and fewer foldbacks. Over
   an input register a cascade costs no macrocell and no delay (tPEXP is 0 at -10), a foldback
   a product term of some macrocell and tSEXP (5 ns). Until then the cascade fit came about
   only when the foldback fit failed for lack of a host: by that accident a 16-bit compare had
   41 macrocells at 100 MHz with its pins free, and 66.7 MHz once its pins were bound and the
   foldbacks found hosts. Test `cascade_over_a_register_instead_of_foldbacks`.

8. **Foldback hosts per block** (ours, 2026-12-02, `place::BlockFolds`; only for netlists
   with foldback signals, `Design::folds`). Every foldback the cells of a block read, also
   through other foldbacks, needs the PT1 of a macrocell of that block (F4.6a); a cascade
   helper and a macrocell with five product terms in its own sum have none to give. A block
   takes a floating output or a buried cell only while
   `foldbacks + cascade helpers + cells with five own product terms <= 16`, counted with the
   new cell; an output that fits no block this way is placed as in rule 3. Before, the blocks
   were filled in order whatever their cells read: a 16-bit adder over foldbacks (F9.15: 7
   foldbacks per group of 4 bits) had the bits of all four groups in block A, 13 foldbacks
   wanted there, and every strategy with foldback signals failed for lack of a host. Test
   `atf15xx-fit/tests/fold_blocks.rs` (three groups of five full cells, five foldbacks each:
   15 macrocells; without the rule the foldbacks fall back to 15 more macrocells).

If routing fails, placement is retried with smaller fan-in budgets (40, 36, …, 20). After
a failure for lack of macrocells only attempts that pair more cells by logic doubling are
made (`fit_design_with`, 2026-12-02): a tighter fan-in budget cannot create macrocells, and on
a device that is not full the further attempts paired nothing and repeated the same
placement. A sum too long for any cascade chain ends the fit at once (without the rescue): no
placement shortens it. Measured on full scans of ten of the largest test designs, with and
without the two rules on the same machine: a failed fit for lack of a macrocell 0.70 → 0.39 s,
for lack of a foldback host 0.68 → 0.26 s, all failed fits together 1000 → 723 s, the scans'
processor time −24 %, every result the same. The UIM
repair (`fit_design_with`) moves one floating node out of the failing block per retry (an `avoid`
entry: that node may not take that block): first the block's buried nodes with the most inputs,
then buried nodes elsewhere that feed it, and last (ours, 2026-11-30) the block's floating
outputs, those with the most inputs that no other cell of the block reads first; a floating
output then takes a pin in the first block of its order that it does not avoid (all avoided: the
order as before).

## F4.5a Clock networks

Each GCLK network n is a (clock pin, polarity) pair: config source select + invert bit (F2.6). The
polarity of a clock pin used by more cells (clock-enable users weigh 1000) gets the pin's own
network. With `share_clock_networks` (fitter `-strategy clock_networks on`; **default on in the
Verilog flow**, off in the vendor-compatible `fit150x` binaries) the other polarity gets a free
network (one whose own pin clocks nothing), sourced from the same pin and inverted, instead of a
PT clock (faster: tCOP vs tACOP, and frees PT4 for a clock enable). Silicon-verified (F2.9).

## F4.6 UIM routing

Per block, the set of sources (pads/feedbacks/dedicated inputs) read by its PTs is matched onto the
40 muxes (augmenting-path bipartite matching, trying each source's candidate muxes in ascending
order). For a single source the vendor also takes the **lowest** candidate mux (1502 184/187,
1504 749/757, 1508 2506/2526 cases). With several sources the vendor's assignment differs (e.g.
1508 `comb_5pt`: C→1, B→7, A→11, E5→21, D→33, not first-fit) — this is the main remaining cause of
non-identical 1508 output (**open**).

## F4.6a Capacity features (dense designs)

* **Foldback factoring (De Morgan).** A foldback is the block-local NAND of one product (the
  host's PT1, inverted), so an OR of literals is one foldback: `r1 + … + rk = !(!r1 & … & !rk)`.
  When a sum does not fit, products that share a common cube C and differ in one literal each are
  factored, `C&r1 # … # C&rk` → `C & FOLD`, `FOLD = !(!r1 & … & !rk)`; C may be any cube (the vendor
  only does |C| = 1: `L&a # L&b # L&!c` → `L & !(!a & !b & c)`), and the grouping that saves the
  most products wins (ties: |C| = 1, vendor-like). **Both polarities** are factored and the smaller
  result is kept (`L&a&(b+c+!d) + !L&(b⊕c⊕d)`: 7 products, complement 6, factored 5). Since
  2026-11-24; this made the user's `motioncontroller` fit (8/8 user designs).
* **Two-level foldback for special functions** (`special_foldback`, `-strategy special_foldback
  on`, off by default): a clock/CE/AR/AP/OE that is an OR of k ≤ 15 products, `p1 + … + pk =
  !(fold(p1) & … & fold(pk))`, becomes one foldback literal whose host's PT1 reads k foldbacks:
  k + 1 foldback PTs of the block instead of a buried node (saves its macrocell and UIM input;
  delay 2·tSEXP instead of tUIM + tLAD). Foldback expanders go on free macrocells, or (with
  `logic_doubling`, `Options::density`, or when none is free) on a macrocell with logic whose PT1
  product is moved to a free PT.
* **Fewest macrocells** (`Options::density`, ours, 2026-11-29; for a `.tt2` fit
  `--set density=on` / `-strategy density on`, 2026-12-02; set by the strategy search for
  every goal since 2026-12-02: it changes no path delay, and the speed goal without it returned
  fits with a foldback on a macrocell of its own, 76 in the 121 test runs):
  foldback expanders on logic before free macrocells (above), and with `logic_doubling` allowed
  every eligible register paired with a host, not only when macrocells run short. The vendor's
  own fits do both where ours did not: it hosts `counter16`'s foldback on a register's macrocell
  (16 macrocells, ours 17), and fits `spi` on the ATF1504AS with 8 doubled macrocells (32, ours
  36; now 30). The `.tt2` path (`fit`) keeps the vendor's order (off).
* **A block without a host** (ours, 2026-12-04). Hosts are found after placement
  (`fold::host_foldbacks`); the placement's own bound on a block's hosts (rule 9a) counts by
  the cells' demand estimates. When a cell's foldback finds no macrocell in its block, that
  cell is kept out of the block (the avoid list of the UIM repairs, unless it would leave the
  cell fewer than two blocks) and the fit is placed again, at most 48 times a fit; before,
  the attempt ended there. (`acc16` on the ATF1504AS 37 → 35 macrocells, `acc24` there 17.2 →
  25.6 MHz.)
* **The second placer's failure.** When the greedy placement finds no macrocell and the
  placer after it places every cell but fails in routing, the routing failure is the one the
  attempt reports: the UIM repair (F4.6) can move a cell out of the block, where a "no
  macrocell" ends the attempt (2026-12-04; a registered 24-bit compare on the ATF1504AS 32 →
  27 macrocells).
* **Foldback hosting repair** (`Options::density`, ours, 2026-12-01, `fold::repair_fold_hosting`).
  A foldback expander lives in PT1 of a macrocell in the block of the cells that read it; when
  no cell there leaves a PT free, it takes a macrocell of its own. Which cells share a block is
  the placement's doing, so after a fit that hosts foldbacks on macrocells of their own, the
  fitter fits again with one reader of those foldbacks kept out of that block (the avoid list of
  the UIM repairs; the reader of the most of them first; a cascade helper's reads count for the
  cell its chain feeds; cells with a pin or node constraint stay) and keeps a fit that uses fewer
  macrocells; up to 4 rounds of 6 attempts, deterministic, only when such a host exists. The
  hosts are read back from the fuses (`fold::free_fold_hosts`: PT1 a foldback, no cell in the
  macrocell). Measured (log 05, 2026-12-01, the 140 benchmark builds): 6 builds change, all for
  the better (`acc24` 1508 density 65 → 63 macrocells, `cmp16` 1508 and `add12` 1504/1508 one
  fewer, `acc16` 1508 area 9.7 → 21.3 MHz at 44, `add8` 1502 density faster), wall time
  unchanged.
* **Logic doubling** (`-strategy logic_doubling on`, the vendor's option name): a buried
  register with a single-product D, a global clock, an optional CE product and AR (global and/or
  one product) shares the macrocell of a combinatorial pin output: D comes from PT2 through the fast
  path (`DMux` = 0), feedback taps the register (`FbMux` = 0), the output stays combinatorial
  (`OMux` = 1). Hosted T flip-flops become `D = !Q`, `CE = T` first (the vendor's conversion, seen
  for `TIMEBASE*`). Registers with the most inputs are paired first.
* **Rescue** (`Options::rescue`, ours, 2026-11-27): only for the scanning goals
  (`optimize density` or `speed`), and only when the usual fit has failed. Two parts:
  1. A cell over the longest cascade chain (30 PTs) moves the rest of its sum into a buried node
     (`split_sum_keeping`), and the fit continues. If the node is still too long, the next round
     splits it again.
  2. A fit that runs out of macrocells for every fan-in limit is repeated with the buried cells
     placed widest cascade chain first (first-fit decreasing, `Placer::WideFirst`). A chain
     needs free macrocells directly below its cell, and narrow cells placed in design order can
     take them (test `wide_first.rs`).

  The area goal leaves the rescue off. Its quick search stops at its first fit, and a rescued
  strategy that fits earlier but larger would replace the later, smaller fit (6 counters 56 → 84
  macrocells when the split ran on every strategy, `docs/plan/structural.md` E4).
* **Routing alternatives.** An always-enabled output can be routed through its pad or its
  feedback (same value); the matcher prefers the pad (vendor choice) and falls back to the feedback.
  With `Options::feedback_first` (ours, 2026-12-02; option `feedback_first on`; set by the
  strategy search for every Verilog build) it is the other way round: a block is routed with
  every such output through its feedback if its multiplexers allow, else feedback first and
  the pad where it has to be. The pad is behind the output buffer (F8.5 item 2: tOD + tIO in the
  path, 5 ns at -10 with slow slew, and the pin's load). Measured on the 143 RTL runs with the
  corrected analysis: fmax +10 % (geometric mean, every goal), 33 runs faster under the area
  goal, none worse. Test `atf15xx-fit/tests/feedback.rs`.
* **Macrocell packing.** The D/Q group (F2.3.1: `DMux`, the shared `OMux`/dfast fuse, `FbMux`)
  lets one macrocell hold two functions:

  | packing | pin | register D | feedback | status |
  |---|---|---|---|---|
  | P1 comb output + buried register | XOR | PT2 (fast) | Q | logic doubling (vendor) |
  | P2 **input register** | input (OE off) | the pad | Q | `pack_input_registers` (`-strategy input_registers on`; default in the flow); silicon-verified |
  | P2+ **input register + PT donor** | input (OE off) | the pad | Q | the macrocell's PTs, sum and cascade still serve another cell: cascade helper (all 5 PTs lent to MC+1) or foldback host (PT1); flow default; **silicon-verified** (`bench/exp_inreg_cascade.py`) |
  | P3 output register + buried node = its D | Q | XOR | XOR | not implemented: **0 occurrences** in the 35 open-flow netlists, the SELFPROGRAMBOARD `.tt2` and the 9 user designs (`tools/flow/packing_scan.py`, 2026-11-24) |
  | P3′ comb output + buried register of the same value | XOR | XOR | Q | not implemented: 0 occurrences (same scan) |
  | P4 buried register + buried node on a free pin | Q (pin driven!) | PT2/XOR | XOR | not implemented (needs an unconnected pin) |

  The D/Q group allows no other independent pairing: D = PT2 forces pin = XOR (`OMux` = 1),
  and D = pad forces pin = Q, so an *output* register always has D = XOR or the pad. P3/P3′ wait
  for a design that needs them, and so do the P1 extensions (a hosted register with a PT5
  preset, or D through a foldback); `packing_scan.py` finds such designs.

  P2 places a D flip-flop or latch whose D is an input pin into that pin's macrocell (D from the
  pad: no PT and no UIM input for D, fast setup tFSU); the macrocell's PTs remain available.

  **Why the combinational stage cannot become a second, independent output** (and why CUPL
  never offers it). The fast path is selected by `DMux` = 0, and *which* fast path by the shared
  `OMux`/dfast fuse: `OMux` = 0 → D = pad, but `OMux` = 0 is also "pin data = Q". So a pad-input
  register forces the pin mux to Q, and the XOR output `x` can only leave through the
  feedback (`FbMux` = 1), which takes it from Q. The two outputs of the macrocell, pin and
  feedback, are both spoken for: one carries Q and the other x. Which of them is useful decides
  the cases:

  * `FbMux` = 0 (Q to the UIM, as P2): `x` has no exit, but everything *before* `x` is free.
    The sum can go to MC+1 through the cascade (`CasMux` = 1) and PT1 can be a foldback
    (`Pt1Mux` = 1). That is P2+: a register that costs no product term, in a macrocell that is
    still a full 5-PT donor. Conditions: the register needs no PT itself (pad D, a clock pin,
    reset at most from GCLR, no CE/preset: `pt_free_input_register`).
  * `FbMux` = 1 (x to the UIM as a buried node): Q reaches only the pin. The pin is the register's
    own input, so Q is useful only on a bidirectional pin whose OE is controlled: while the OE is
    off the register samples the bus, and while it is on the pin drives Q (the pad, and so D,
    then reads back Q: the register holds). That is a bus-hold register plus a free buried node.
    It has a narrow use and is not implemented.
* **XOR synthesis** (F4.6b, 2026-11-24; XOR semantics: F2.8 row 6, silicon). A cell's
  function `f` may be implemented as `g ⊕ p`: `p` one product in PT2 (`Pt2Mux` = 1), `g` in the
  sum, `Invert` = 1 (the XOR's B enable, so there is no free output inversion: an active-low cell
  uses the cover of `!g`, as `!f = !g ⊕ p`). `Design::find_xor_splits`:
  * **vendor pattern** (`-XOR_Synthesis on`, off by default as in the vendor): a combinatorial
    function that is the XOR/XNOR of two literals → PT1 = the first literal, PT2 = the second.
    Byte-identical on 94 of the 95 vendor XOR tests (feat corpus; before: 0). The last one differs
    only in which of two equivalent UIM multiplexers carries a source.
  * **general** (`xor_split`, ours; flow default): for cells of support ≤ 12 whose best plain
    cover has ≥ 3 products, try every literal and every product of the covers of `f` and `!f` as
    `p`; take the `p` minimising `1 + |g|` (`g = f·!p + !f·p`, minimised) if it beats the plain
    cover. The PT-demand estimate uses the split.
  Not with logic doubling (PT2 carries the hosted register's D), fast input registers, foldback
  readers or constants. Silicon: `designs/vxor.v` (16/16, `bench/exp_vxor.py`).
  * **Never on a T flip-flop** (2026-12-02): its Q has the XOR input PT2 would take (F2.8 row
    6a, silicon). `find_xor_splits` skips T flip-flops, the planner does, and the encoder
    refuses the combination. From 2026-11-24 to then the general split was applied to T
    flip-flops as well: 35 macrocells in 15 of the 161 RTL runs per goal, all accumulators'
    and counters' result bits, PROVEN against simulators that had the same wrong reading and
    wrong on the chip. Test `atf15xx-fit/tests/tff_xor.rs`.
  * **XOR operand absorption** (`Design::absorb_xor_nodes`, ours, 2026-12-02; pass 10a of
    F10.3): a cell that is not a T flip-flop and whose function is `P ⊕ N` as it stands, `P`
    one product (`P·!N + !l1·N + !l2·N + …` for the literals `l` of `P`; one literal: a
    two-literal XOR or XNOR) and `N` a buried combinatorial node that only this cell reads,
    takes the node in: the node's products are the sum, `P` is PT2. The node's macrocell and
    its level of logic are gone. The cell's cover becomes the full function (the node's
    complement within 16,384 cubes and 1024 products, else the node stays) and the split is
    recorded (`Design::xor_given`); `find_xor_splits` uses it while the cover is still that
    function, also for cells of more than 12 signals and for cells that read foldbacks, which
    the general search skips. A node later made a foldback (F9.15) is substituted in the
    recorded split too. Test `netlist::tests::xor_operand_absorbed`.
* **Shared foldback signals** (`Design::nodes_to_foldbacks`, from reading the vendor's
  SELFPROGRAMBOARD fit: its `XXL_` nodes). A shared combinatorial node of 2–4 products that
  feeds control functions becomes a foldback signal: `N` = the outer foldback of the products'
  foldbacks, `!N` = the product of those foldbacks; a single-literal product needs no foldback
  (its complement comes from the UIM). Readers keep their other literals in one PT (`CE = N & c0`),
  the node needs no macrocell and no UIM input, and the fitter hosts the foldbacks **in every
  reading block** (the vendor fit replicates `XXL_375` and its four inner foldbacks in all four
  blocks: 20 of its 47 foldbacks). Nodes read by foldback products are inlined into them only when
  the polarity used is one product. Foldback hosts can now be the reading cell itself. A foldback
  line exists in one polarity only: polarity choices never produce an inverted foldback literal
  (the PT encoder rejects one).
* **Partitioning placer** (2026-11-24, spec F9.4). When the vendor-like greedy placement fails
  at a fan-in budget (out of macrocells or UIM inputs), the same attempt is repeated with a block
  assignment for every floating buried cell: capacity per block (free macrocells minus cascade
  helpers), cost = UIM inputs over 40 summed over blocks, then the largest block, then the sum
  (foldbacks are block-local and free); greedy seed (most inputs first, least growth), then 20 000
  deterministic move/swap steps. The greedy placement then picks macrocells inside the assigned
  block, falling back to any block. Fitting designs are untouched (vendor byte identity unchanged
  on the feature, ptcol2 and pinroles corpora). It made the user's SELFPROGRAMBOARD `.tt2` fit
  (vendor: 64/64 MCs), matching the vendor JED and the `.tt2`.
* **UIM-aware positions** (2026-11-24). Which of a block's 40 UIM multiplexers can select a
  source depends on the *macrocell* the source sits in (1504: 3 muxes per feedback, 2 per pad;
  1508: 5 and 4), so a block whose input count is under 40 can still fail to match. In the
  partitioned attempt, after the greedy placement inside the assigned blocks, a local search moves
  and swaps floating buried cells within their blocks (block membership, and so every block's
  signal set, stays fixed) to minimise the unmatched sources summed over blocks (maximum bipartite
  matching per block, re-matching only the blocks that read a moved cell). It stops at zero, after
  500 moves without improvement, or at once if the start averages over 4 unmatched per block, and
  the result is kept **only if every block becomes routable**: otherwise the original positions
  are restored, so it never changes a placement it cannot fix and adds no fit attempt. It made the
  SELFPROGRAMBOARD Verilog port fit (4 → 0 unmatched; 60/64 MCs).
* **Repair loop.** If a block cannot be routed, a floating buried cell is barred from that block
  and placement is redone, up to 96 times; then the fan-in budgets tighten. The candidates are
  the block's own buried cells with the most inputs first, then the floating cells elsewhere that
  feed it (another MC puts their feedback on other UIM multiplexers). A cell is never barred from
  more than all blocks but two. The bars are a preference: the last-resort node placement
  ignores them. `Options::deadline` ends the retries.
* **Support check.** `fit_design` first rejects any cell whose functions use more than the 40
  UIM inputs of a block (`check_support`), naming the cell and its support size.
* **Dedicated inputs as plain inputs.** When the I/O pins run out, a floating input goes to an
  unused dedicated input pin (GCLK1, OE1, GCLR, GCLK2/OE2); its signal reaches every UIM.

## F4.7 Not implemented / open

* Vendor UIM assignment heuristic for multi-source blocks (our assignment differs, the fits are
  equivalent). `motioncontroller` fits with the vendor's options (`compile.bash`: logic doubling
  etc.; since 2026-11-24, see above); only without logic doubling does a block need 47 inputs
  (2026-11-29, log 02).
* `XOR_Synthesis on` (vendor uses PT2 → XOR with `Pt2Mux` = 1, `Invert` = 1).
* Logic doubling, `Global_Fold`, `Soft_Buffer`, `Latch_Synthesis`, `fast_inlatch` options are accepted
  and ignored.
* Cascade chains longer than one helper: built up to 6 macrocells (F4.3); equivalence-checked, not fuse-identical with the vendor.

## F4.6c Block assignment against an exact solver (2026-11-25)

`fit-partition-bound` (a binary of `atf15xx-yosys` behind its `ilp` feature: `cargo run --release -p
atf15xx-yosys --features ilp --bin fit-partition-bound -- partition --netlist X.json -d PART` or
`--tt2 X.tt2 -d DEVICE`) fits a design, takes the block-assignment problem of that fit
(`fit::block_problem`: one item per used macrocell with its cells' UIM inputs as the fitter
counts them, its cascade helpers, the block it is pinned to; per block 16 macrocells minus
foldback-only hosts) and solves it exactly with HiGHS (`good_lp`): minimise the largest number
of distinct UIM inputs in any block. The model ignores UIM mux matching, cascade adjacency and PT
limits, so it is a relaxation: its optimum is a lower bound, and an optimum above 40 would
prove that no fit with these cells exists.

Results (70 open-flow fits in both mappings, SELFPROGRAMBOARD, the 8 user designs through the
vendor-compatible fitter):

* **optimal**: every counter, decoder, FSM, latch, mix and twoclk build; counter64 (39, all
  pinned); SELFPROGRAMBOARD from Verilog (38 = 38, the dense one); motioncontroller (42 = 42,
  the user's densest `.tt2`); blink.
* **headroom on easy designs**: parity (up to 20 inputs above the optimum on the 1508), mux16
  (10), tribus (10–11), shift32/1508 (15–16), spi/tribus/1502 (1), the user's spi (29 vs 20),
  system-controller (33 vs 29), shift-register (27 vs 20), rpi-pico-8088 (20 vs 12), the CUPL
  SELFPROGRAMBOARD (38 vs 36). The greedy placement fills blocks in order and stops at the first
  assignment within 40; it does not balance. That costs nothing while every block routes. It
  would matter only if UIM matching failed in a full block, which is when the partitioner runs.
* No fit we failed was a fit the model allows: the only failure (shift32 on the 1502) is a
  capacity failure (33 cells, 32 macrocells).

(The fan-in measure counts every signal a cell reads, global clocks included, as the fitter's
`fanin_ok` does, so some fits show 41–42 while routing fine.)

