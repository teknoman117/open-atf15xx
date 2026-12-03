# F11. The mapper (2026-12-03)

The mapper decides **which functions become cells**. It takes a netlist of small nodes (the
gates Yosys writes, the pieces of lowered words: F7.4, F9.12) and returns netlists of cells: for
a bound on the delay, the cover with the least area the mapper finds. It is the one place where
macrocells are traded against delay. Code: `atf15xx-fit/src/map/` (`arch.rs`, `tt.rs`,
`cover.rs`, `mod.rs`); the passes around it: `passes::map_points`.

State (2026-12-03): the mapper's strategies are the search's queue (F11.9); the strategy scan
of F10.2 runs only for a design that none of them fits. F11.10 says what the mapper does not
do yet. Measurements: worklog 10.

## F11.1 The problem

* A **node** is a cell of the netlist (`netlist::Cell`): a sum of products of signals, with a
  register or not.
* A **cut** of a node is a set of signals (its *leaves*) such that the node's value is a
  function of them alone: the node's own fanins, or the leaves of cuts of the nodes it reads,
  merged.
* A **cover** is a set of nodes, each with one cut, that contains every node that must exist
  (registers, pins, the nodes the design keeps, the nodes that special functions read) and the
  node behind every leaf of its cuts that is a node. The nodes not in the cover are *absorbed*:
  their logic is in the cuts' functions.
* A cover's **area** is the sum of what its nodes take of the device (F11.5); its **delay** is
  the longest path through its nodes (F11.6).

The mapper finds, for a delay bound `T`, a cover of delay at most `T` and small area. The
method is the one of cut-based mappers for look-up tables (priority cuts, area flow, exact local
area), with a cell that is not a look-up table: what bounds a cut is not the number of its
leaves but the product terms of its function, and a node can be built in several ways.

## F11.2 The architecture as parameters

Nothing in the mapper is a constant of one family: it reads a `map::arch::PlaArch`.

| Parameter | Meaning | ATF1502/04/08 | Known by |
|---|---|---|---|
| `cell_terms` | product terms of a cell | 5 | F2.2 |
| `block_cells` | cells of a block | 16 | F1 |
| `block_inputs` | signals a block can read | 40 | F1 (UIM) |
| `expansion` | how a cell gets more terms: `None`; `Cells { from, max_cells }` (a neighbour gives its whole sum); `Terms { from, max_terms }` (a neighbour gives single terms). `from`: `Lower` or `Both` neighbours | `Cells { Lower, 6 }` | F4.3, `tools/fuzzers/fitter-cascade` |
| `foldback` | none, or `{ per_block, levels }`: a product term, inverted, as an input of its block's terms | `{ 16, 2 }` | F2.3, F4.6a |
| `invert` | the sum can be inverted | yes | F2.8 |
| `xor_term` | one term can be XOR-ed with the sum of the others | yes | F2.8 row 6 |
| `t_flip_flop` | the register can be a T flip-flop | yes | F2.8 row 6a |
| `clock_enable` | the register has a clock enable from a term of its cell | yes | F2.3 |
| `lender_terms` | terms a cell that gives its sum keeps for a function of its own | 1 | F4.3 |
| `delays` | F11.6 | the speed grade's `tIN`, `tRD`, `tUIM`, `tLAD`, `tPEXP`, `tSEXP`, `tCOMB`, `tSU`, `tOD1` | F8.3 |

From these: `max_terms()` (30), `area(terms, weight)` (F11.5), `helpers(terms)`,
`expand_delay(terms)`.

Two descriptions exist that are **not targets** (nothing places or encodes them): `xc9500xl_like`
(5 terms, 18 cells and 54 inputs a block, single terms from both neighbours up to 90, no
foldbacks; its delays are round numbers, not a datasheet's) and `plain` (a cell with its own
terms and nothing else). The mapper's tests map random netlists for all three and check
function, term limits and the absence of what an architecture lacks, so that a parameter only
one family exercises is noticed. *Inferred* for the other families: that this parameter set
suffices to map for them; a back end for one would confirm it.

## F11.3 Cuts and their functions

Signals get ids in the order of `logic::Signal` (not the cells' order: F9.13). Nodes are
processed in topological order of the combinatorial nodes, then the registers. A cycle of
combinatorial nodes (a latch built of gates) is broken at the node that closes it: it stays a
cell, nobody looks through it, it arrives like a pin.

**Cuts of a node.** Per fanin, the fanin itself or one of the cuts of the node that drives it
(if readers may look through that node: any combinatorial node the design does not keep by
number or name). The merges are built fanin by fanin; a merged set is kept if it has at most
`max_inputs` leaves (default 36, at most 64 and `block_inputs`) and each set of leaves once.
Of more than `4 × cuts` partial sets, thirds are kept: the smallest, the earliest (by the leaves'
arrival), those with the fewest leaves one may still look through. The node's own fanins are
always a cut, the first.

**Function of a cut**: two covers, of the node's value over the leaves and of its complement
(a cover is a list of cubes over at most 64 leaves, `map::cover`):

* up to 12 leaves (`tt::MAX_VARS`): the truth table from the fanins' covers and the node's own
  sum, then the Minato–Morreale irredundant cover of each polarity, at most `2 × max_terms`
  cubes each (memoised by table);
* more leaves: the node's sum composed from the fanins' covers (products of covers, capped),
  its complement by Shannon expansion of that cover or, if the cover is over the cap, by De
  Morgan from the fanins' other covers.

A cut without a cover in either polarity is dropped (the node's own fanins never are).

Of the cuts of a node `cuts` are kept (default 16): its own fanins, and thirds of the rest by
delay, by area flow and by how much they absorb.

A wide cut's composed covers are not minimised (only cubes inside cubes go, and pairs that
differ in one literal merge). Where that matters most, a decision diagram steps in
(`biodivine-lib-bdd`, at most 5,000 nodes, the variables in the leaves' order): for a
register's toggle function when the composed one would need expansion (a counter bit's is one
product, and comes out of the composition as one per bit below it), and for the retimed cuts
(F11.5a), whose function is a product of many small covers, large before it is small.

## F11.4 A register's modes

Before the mapper every register's clock enable is folded into its data
(`Design::merge_enables`: `ce·D + !ce·Q`; a T flip-flop's `ce·T`), so that the mapper sees each
register's whole next-state function `N` and prices its modes itself. Per cut, the product terms
of the cheapest mode count (the special functions' terms added):

| Mode | The sum holds | Terms | Needs |
|---|---|---|---|
| data | `N` or `!N` | the smaller cover | `invert` for the choice |
| toggle | `N ⊕ Q` or its complement, on a T flip-flop | the smaller cover | `t_flip_flop`, Q among the leaves |
| XOR term | `g` or `!g` with `N = g ⊕ x`, `x` a leaf on the XOR term | 1 + the smaller cover | `xor_term`; tried where the data mode needs expansion, cuts of up to 12 leaves |
| clock enable | `D'` with `N = ce ? D' : Q`: with `f0`, `f1` the cofactors of `N` by Q, the state is held where `f1·!f0`; if the complement of that is **one product**, it is the enable, and `D'` (or the toggle function) is free where the enable is off | 1 + the cover of `D'` between its bounds | `clock_enable`, Q among the leaves |

Combinatorial nodes have the data and XOR-term modes. The fitter finds a cell's XOR split
itself (F4.6b); the mapper hands over the one it costed (`Design::xor_given`).

## F11.5 Four ways to build a node, and what they cost

| Style | What it is | Area | Delay through it |
|---|---|---|---|
| cell | the sum as it is; terms beyond `cell_terms` by expansion | `area(terms, helper)` | `route + array + expand_delay(terms)` |
| factored cell | the sum factored by foldbacks down to the cell's terms, as the product-term planner factors (F4.6a; `cover::factor`: products `C·r1 + … + C·rk` become `C·¬(¬r1·…·¬rk)`, the cube that replaces the most products first); also a sum of more terms than any cell has (up to the cap of F11.3), if factored it fits | `area(terms left, helper) + foldbacks × fold` | the cell's, plus `foldback` |
| foldback | the node itself, where its value or its complement is one product (F4.6a: the vendor's `FOLD` nodes) | `fold` | `foldback` (its readers add `route + array`) |

| retimed (F11.5a) | a register that computes the node's value a clock earlier | `area(terms, helper)` of its data | none behind it (a register's output); its data's arrival is an endpoint |

`area(terms, w)`: 1 for the cell, plus `w` per cell that expansion takes (`Cells`) or `w/5` per
term (`Terms`). `helper` and `fold` are **prices** (`map::Prices`): what a mapping pays, in
cells, for what the device has little of. `helper` is 1 at full cost and lower where neighbours
have terms to spare (0.3 with the wide cells placed over PT-free input registers, F4.5 rule 7);
`fold` is 0.25 or none (no foldbacks). A fit that fails for one of them is mapped again at a
higher price (F11.9).

A node whose **value** is one product is a foldback too: the foldback is its complement, and
the literals of its readers turn (a reader of the node itself reads the product's signals).
Foldbacks may read foldbacks up to `foldback.levels`.

The planner must build what the mapper chose. A cell the mapper leaves flat with helpers is
named in `Design::flat_sums`, and the planner does not factor its sum
(`Planner::plan_sum`; placement reserves its helpers by `capacity::pt_demand_flat`): without
that the planner factors every sum that does not fit its cell, and a path the mapper counted
at a cascade's delay (`tPEXP`, 0 ns at −10) has a foldback's (`tSEXP`, 5 ns). A factored cell
comes out of the mapper factored: its sum reads foldback signals, and their products are
foldbacks of the netlist (`Design::folds`, named by their products as the planner names its
own, so that equal products are one foldback), so the planner finds a sum that fits.

## F11.5a Retiming

A combinatorial node `n = f(R)` that reads only registers `R` of one clock and one
asynchronous reset can be a register itself: `n' <= f(D(R))`, with `D` the registers' data.
After every clock `n' = f(R)`, so the readers of `n` read `n'` and lose a level
(*the argument of F4.2b, whose pass this replaces for the mapper's netlists*). In the
mapper it is a style like the others, chosen where it is the fastest or the smallest way:

* **Retimed cuts** of a node (`Mapper::retimed_cuts`): for each of its cuts whose leaves are
  all outputs of registers that can be retimed over (D flip-flops without clock enable or
  preset, the same clock and reset), and for one cut of each of those registers' data, the
  function `f ∘ D` over the data cuts' leaves, by the composition of F11.3. The data cuts'
  leaves must be pins, registers or nodes that come before `n` in the order (no path from `n`
  to its own retimed data); of the combinations of data cuts, the one with the fewest nodes
  among its leaves, then the fewest leaves. Each also with its sum factored by foldbacks (a
  retimed cut of its own). The six with the fewest terms are kept.
* **Reset.** The device's registers power up at 0 and an asynchronous reset clears them. If
  `f(0…0) = 1` the new register stores the complement, and every reader's literal turns
  (the new register gets the clock and reset of the registers it reads the data of).
* **Timing.** The register's output arrives like any register's; its data's arrival plus the
  setup is an endpoint of its own (paths from registers; a data cut that reads pins makes a
  setup path, as any register's does).
* **Registers nothing reads.** With retiming on, a buried register (no pin, not kept, not read
  by a special function) is in the cover only while a cell of the cover reads it. Logic
  retimed over the input registers of a design leaves those registers unread, and they are
  left out: the pins are then sampled by the retimed registers, one logic level later, and
  the **input setup time grows** by that level. The build reports the setup time; a `tsu`
  target bounds it (F8.7), and `--no-retime` (`SearchOptions::retime` off) keeps every
  register of the design where it is.

*Oracle-verified* as every netlist pass is: each fit is proven against its Verilog from reset
(`tools/sim/equiv.py`; the RTL tests, worklog 10).

## F11.6 Delay

Arrival times are in ns, in **two classes**: on paths from registers, and on paths from pins. A
fit is ranked by the longer of its register-to-register period and its pin-to-pin delay (F8.7);
a path from a pin to a register (setup) or from a register to a pin (clock to output) is in
neither, and the mapper leaves both out by keeping the classes apart.

* Sources: a pin arrives at a block's inputs at `pin_in` (class pins), a register's output at
  `reg_out` (class registers).
* A combinatorial cell's value arrives at the next block's inputs at
  `max(leaves) + route + array + expand_delay + comb_out`; a foldback's at `max(leaves) +
  foldback`; a register's data at its D input at `max(leaves) + route + array + expand_delay`.
* Endpoints: a register's D arrival (class registers) plus `setup`; a combinatorial output's
  value (class pins) plus `pad_out`. The design's delay is the largest.

`Mapper::level()` = `route + array + comb_out` is the step of a sweep: one more cell level.

## F11.7 The cover for a delay bound

`Mapper::map(target, prices)`:

1. **Fastest.** Per node, in order, the way (cut and style) that arrives first; of equals the
   one of less area flow. Its delay is the lowest bound (`fastest_delay`); a `target` below it
   is that.
2. **Required times** from the endpoints back through the cover (each class its own).
3. **Area flow**, three rounds: per node the way of least area flow among those that arrive
   within the node's required time; a node's flow is its own area plus its leaves' flows, each
   divided by the number of cells of the cover that read the leaf (in the first round: by its
   fanout in the netlist).
4. **Exact local area**, two rounds: per node of the cover, the way whose own area plus the
   area of the nodes only it needs is the least, among those that arrive in time (reference
   counting, as in `abc`'s `if`). Of equal areas the way that reads fewer nodes which are
   only there while they are read: a node that several cells read costs none of them
   anything, so none would leave it; with the tie broken this way they do, and it goes.
4a. **Retiming where it pays.** Steps 1 to 4 once with retimed nodes and once without; the
   cover without is kept if it meets the same bound with no more area (a node as a register
   of its own is the fastest way, not always a smaller one).
5. **The netlist**: the cover's cells with their functions over their cuts' leaves in the mode
   and polarity that was costed (a register keeps its polarity; the fitter picks the cheaper
   itself); the absorbed nodes removed; `fold_hints` = the nodes built as foldbacks,
   `flat_sums`, `xor_given` as above; and `complements`: with each cell's data the cover of
   its complement, which the mapper has. The planner and the capacity estimate
   (`capacity::pt_demand_mapped`) take it in place of computing one; what they compute
   themselves for an inverted cell is bounded (2026-12-03: an inverted cell with few wide
   products has a complement of thousands, and factoring that took all memory: `crc16`).

Every step is a function of the netlist and the options: no clock, no random numbers, hash
maps only for look-ups (F9.13).

## F11.8 Around the mapper

`passes::map_points(base, arch, …)` gives the netlists of one enumeration, one per delay bound
(the fastest, 3 more a level apart, and none: the smallest cover the mapper finds, however
slow, which is where a dense design fits): clock enables merged (F11.4), the mapper, then latch
resets (`opt::recover_latch_resets`), dead cells removed and sums over the product limit split
(`opt::split_large`: only a node's own function can be over it). The strategy's late passes
(F10.3 passes 8–10: output registers absorbed, special functions legalised, hinted nodes made
foldbacks) and the fit follow as for any strategy.

## F11.9 Strategies

The search's queue (F10.2) is the mapper's strategies: per order (F9.13) `helper` ∈ {1, 0.3
with shared helpers} × foldbacks {off, 0.25} × 5 delay bounds = 20 strategies. Three kinds
of strategy are queued by what the fits say:

* **Macrocells short**: when the queue is done and the best fit takes more than 85 % of the
  device's macrocells, or nothing fits: both `helper` prices with foldbacks at 0.10.
* **A fit slower than mapped** (below).
* **A block that cannot be routed**, or a cell that reads more than a block gets: the same
  mapping with cuts of at most 30, then 24, then 16 leaves. A block reads 40 signals for its
  16 cells; cells of up to 36 leaves need not share them (a 40-bit counter flat is 41 cells
  of which one block would read 43 signals; at 30 leaves it is 42 cells and routes).

The best strategy's refinements (the retiming pass and flattening of F4.2b, F4.2c) and the
refits from the best pinout follow as in F10.2. The scan's strategies (F10.2) run only when
no strategy of the mapper fits. `ATF15XX_MAPPER=off` (a test hook) runs the scan as it was,
`only` the mapper's strategies without the scan behind them.

**A fit slower than mapped.** Each mapped netlist comes with the delay the mapper expects.
If its fit is slower by more than 0.5 ns, and at the expected delay it would be the best fit so
far, the same netlist is fitted with other placements: outputs spread over the blocks, another
cell order, both. (What makes such a fit slow is placement's: a register read through its pad
where the block's interconnect has no route for its feedback, F8.5.)

Test hooks:

* `ATF15XX_MAP_TRACE=CELL[,CELL]`: the cuts of nodes (`Mapper::describe`);
* `ATF15XX_MAP_CUTS`, `ATF15XX_MAP_INPUTS`: the cuts kept per node, the leaves a cut may have;
* `ATF15XX_MAP_OFF=toggle,enable,xor,fold,turned,nand,factored,retime`: modes and styles
  taken out (which of them a result comes from);
* `ATF15XX_MAP_CHECK=1`: every mapped netlist simulated against the mapper's input
  (`map::check`: both from reset, the same random inputs, 400 cycles; the registers the two
  share and every output compared in every cycle), as it comes and with its hinted nodes
  made foldbacks; a difference is printed with the cell in both netlists. Not a proof: an
  answer to "which pass broke it" in seconds.

## F11.10 Not yet

* **Choices.** The front end's alternatives (ripple, lookahead, the foldback adders, F9.15;
  the Yosys mappings, F9.9) are separate candidate netlists, each mapped on its own. As choice
  nodes of one netlist the mapper would pick per word, or per bit.
* **Retiming over several register stages** in one step, and of nodes whose registers have
  a clock enable or different resets, is not done (the late pass of F4.2b still runs on the
  best strategy).
* **Block-coupled limits.** `block_inputs` bounds a cut, not a block's cells together;
  `foldback.per_block` is not checked. Both are the fit's to refuse, and the search answers a
  refusal with narrower cuts or another price (F11.9); a mapper that knew the blocks would
  not need the refusal.
* **Wide cuts** (over 12 leaves) have no XOR-term mode, and their covers are minimised only
  where F11.3 says.
* **The late refinements** (F4.2b retiming over feedback, F4.2c flattening) still win on six
  runs of the RTL tests (`crc16`, the wide accumulators): what they do is not yet a style.
