# F11. The mapper (2026-12-03)

The mapper decides **which functions become cells**. It takes a netlist of small nodes (the
gates Yosys writes, the pieces of lowered words: F7.4, F9.12) and returns netlists of cells: for
a bound on the delay, the cover with the least area the mapper finds. It is the one place where
macrocells are traded against delay. Code: `atf15xx-fit/src/map/` (`arch.rs`, `tt.rs`,
`cover.rs`, `mod.rs`); the passes around it: `passes::map_points`.

State (2026-12-03): the mapper's strategies are the search's queue (F11.9); the strategy scan
of F10.2 that it replaced is gone. F11.10 says what the mapper does not do yet. Measurements:
worklog 10.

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
| `delays` | F11.6 | the speed grade's `tIN`, `tRD`, `tUIM`, `tLAD`, `tPEXP`, `tSEXP`, `tCOMB`, `tSU`, and the output buffer of the outputs' slew: `tOD3` (slow, the default) or `tOD1` (every output fast; `PlaArch::atf15xx_outputs`, since 2026-12-04: before, always `tOD1`, 4 ns short of a default fit's pin-to-pin paths at -10) | F8.3 |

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

## F11.3a Structural choices

A netlist can name, for a node or a register, **alternatives**: combinatorial nodes whose
value is the node's (a register's: its next state, `data ⊕ active_low` with its clock enable
merged), each built another way (`Design::choices`). The cuts of a node include those of its
alternatives (`Mapper::cut` with `alt`: the node's value is the alternative's, read through
one of its cuts), so the cover may take the node from any of its structures, or from several
at once in different readers. An alternative comes before its node in the order; it is free
and read by nothing else, so the ones not taken are dropped with the absorbed nodes. The
mapper clears `choices` in its netlist.

**Block-sized groups** (`map::choices::add_groups`): every combinatorial node whose value is
a product of more than `block_cells` literals (a counter's carry, a compare's "all equal",
followed through nodes whose values are products) gets an alternative: the AND of the groups
it contains whole and of its other literals. The groups are the register outputs those
products read, per polarity, in the natural order of their names (a word's bits in order),
`block_cells` at a time, and are shared by every alternative that contains them. A group
reads registers only and can be retimed (F11.5a): a wide carry is then one level behind
registers, and the cells that read it read a few groups in place of dozens of signals (the 40
inputs of a block). This was a fixed pass of the scan (`opt::factor_groups`, F9.8a); as a
choice the mapper takes it where it pays.

**Forms as choices** (`map::choices::merge_structures`, the test hook `ATF15XX_CHOICES=merge`
or `both`; not the default): the front end's lowerings of one netlist (F9.14, F9.15) merged
into one candidate, every combinatorial cell of the other lowerings copied as a free node
(their kept carries opaque: `Design::opaque`), each register's next state and each
combinatorial output of another lowering an alternative of the first lowering's. Measured on
the RTL tests (2026-12-03, host, area goal) against one candidate per lowering: 6 runs better,
14 worse, the suite slower (a mapping of five lowerings at once in place of five mappings).
The losses are the foldback adders (their structure needs foldbacks of propagate terms that a
merged netlist prices against everything else) and the compares (`cmp22` on the ATF1504AS,
30 macrocells at 100 MHz with the separate lowerings, 28 at 55.6 merged). So the candidates
stay separate; the mechanism stays for the block-sized groups and for what comes next.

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

**Retimed cuts through a cover** (`Mapper::retime_through`, 2026-12-05). The retimed cuts
above are made at the enumeration, before any cover exists: per register one of its data's
cuts taken blind (the one with the fewest nodes among its leaves, and the one with the fewest
leaves), and no leaf that is the node itself or a node behind it. Both rules keep out what
matters most. In an accumulator `q <= q + r` the node to retime is the propagate `p = q ⊕ r`
of a bit: the bit's next value is `p ⊕ carry`, so the node's next value reads the node itself
and the carry, a node behind it; and the data cut that goes around the carries is the adder
flat, over the limit from a few bits on. So, before the bounds are swept
(`passes::map_points`), for the cover of each bound that will be swept:

* **Next values.** A register's next value is its data by the cut *that cover* gave it, with
  the cover's cells among its leaves. A combinatorial node's next value is its retimed
  function: the one the cover uses, or the one made in this pass just before (nodes in
  order), whether or not the node ends up a register. So a chain is retimed link by link
  (the "all below are zero" signals of a counter, the carries of an accumulator).
* **The cut.** A node of the cover (not kept, no pin) whose chosen cut reads only signals with
  a next value, all of one clock and reset: its function of those next values, by the
  composition of F11.3, within `max_inputs` leaves and `max_terms` terms; also factored by
  foldbacks. Its leaves may be the node itself and nodes behind it: the new register closes
  the loop, as any register's data may read what reads the register. The value at reset, for
  the polarity of the new register: registers are 0, a leaf that is a node has its own value
  there.
* The new cuts are added to the nodes' retimed cuts (`Node::retimed`, behind the
  `enumerated` ones), twice over all bounds or until a round adds none. The fastest bound is
  taken afterwards: it may have fallen.

**Times around such a loop.** One pass over the nodes in order no longer gives every time: a
retimed node's endpoint reads the arrival of a node behind it.

* A retimed node's output arrives like a register's whatever it reads, so one more pass in
  order makes every arrival final, and the endpoints follow (`Mapper::settle`, after each
  round of F11.7).
* Required times: the retimed nodes' data are endpoints and are required first, before the
  sweep back through the nodes.
* **The fastest cover** is not the node's own affair any more. As a register a node arrives
  at once, and what it costs is its endpoint, the arrival of its data, often through a long
  chain; that endpoint need not be early, only within the design's delay, which depends on
  how the other nodes are built. So the lowest delay `T` is searched (bisection to 0.25 ns)
  for which this holds: with every retimed endpoint allowed up to `T` and each node built
  the way that arrives first, the design's delay is at most `T`. Each trial starts from
  every node as early as it can be (a retimed cut may be taken while the nodes it reads have
  no arrival yet) and repeats the pass until no node changes its way (at most 8 times); a
  bound that works keeps working when raised.

*Tests*: `tests/mapping.rs` (the netlist the flow gives the mapper for `tests/rtl/acc16.v`: a level faster, and the same design, by `map::check`); the mapper's
self-check (`ATF15XX_MAP_CHECK`) on the RTL tests. Test hooks: `ATF15XX_MAP_OFF=through`,
`ATF15XX_MAP_ROUNDS`, `ATF15XX_MAP_TRACE_THROUGH` (why a node got no cut),
`ATF15XX_MAP_CRITICAL` with `ATF15XX_FLOW_DEBUG` (the cells that set the fastest cover's
delay).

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
4a. **Retiming where it pays.** Steps 1 to 4 with every retimed cut; then, at the bound that
   cover reaches, with the retimed cuts of the enumeration alone (if there are others), and
   with none. Of those that meet the bound the one of least area, of equal ones the last (a
   node as a register of its own is the fastest way, not always a smaller one; and more ways
   are more ways for the area steps to go wrong: `nco12` came out a cell larger at the same
   bound with the cuts through the cover in the selection and none of them used).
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
slow, which is where a dense design fits): clock enables merged (F11.4), special functions
flattened (below), the mapper, then latch
resets (`opt::recover_latch_resets`), dead cells removed and sums over the product limit split
(`opt::split_large`: only a node's own function can be over it). The strategy's late passes
(F10.3 passes 8–10: output registers absorbed, special functions legalised, hinted nodes made
foldbacks) and the fit follow as for any strategy.

**Special functions flattened** (`Design::inline_special_nodes`, 2026-12-04). The mapper
covers data functions; the inputs of a clock enable, reset, preset or output enable are
signals that have to exist, so a combinatorial node read only by one of them stayed a
macrocell. Before mapping, such a function takes in the combinatorial nodes it reads (not
kept ones; nodes of nodes too, within 64 products) when the flattened function then stays in
place without a macrocell, by the rules of the legalisation (F10.3): one product, or the
complement of one (a foldback), or for a reset two products of which one is a single literal.
Otherwise it is left as it was. Nodes that nothing reads any more go with the dead cells.
The case that showed it: outputs enabled by decoded conditions of a `case`
(`tests/rtl/iocase.v` on the ATF1504AS: 8 macrocells for the vendor's 6, the comparators
`sel == 0` and `sel == 1` kept for enables that are one product of the two select pins;
5 with this). Of the 174 other RTL runs none changes (host, area goal). Clocks are left
alone. Test hook `ATF15XX_MAP_OFF=specials`; unit test
`map::tests::special_functions_take_in_the_nodes_they_read`.

## F11.9 Strategies

The search's queue (F10.2) is the mapper's strategies: per order (F9.13) `helper` ∈ {1, 0.3
with shared helpers} × foldbacks {off, 0.25} × 5 delay bounds = 20 strategies. Three kinds
of strategy are queued by what the fits say:

* **Macrocells short**: when the queue is done and the best fit takes more than 85 % of the
  device's macrocells, or nothing fits: both `helper` prices with foldbacks at 0.10.
* **Cells past a macrocell's terms**: when a family without foldbacks has run its first
  cover and some cover of the family has cascade helpers or factored sums, the family once
  more with the XOR term on wide cuts (F11.10; `Strategy::wide_xor`, named "XOR terms on wide
  cuts"; the test hook `ATF15XX_NO_WIDE_XOR` leaves them out, `ATF15XX_MAP_WIDE_XOR` gives
  every mapping the mode). The mode takes nothing where every cell fits its macrocell, and
  every gain measured came from the families without foldbacks; each family is a mapping
  more (the RTL tests build in 75 s for 62, host, 6 jobs).
* **A fit slower than mapped** (below), at most three times per cell order.
* **A block that cannot be routed**, or a cell that reads more than a block gets: the same
  netlist with its output pins chosen by their inputs (`search::cluster_pins`: outputs that
  read the same signals into one block, greedy then swaps, against the inputs over 40 and the
  largest block; the fitter's own placement puts outputs on pins in order and moves only
  buried cells between blocks); the same mapping with a price for wide cuts (`Prices::input`: 0.02 and 0.05 cells per leaf beyond
  half a block's inputs, so that cells sharing structure, such as the groups of F11.3a,
  become cheaper than cells that each read everything), and with cuts of at most 30, then
  24, then 16 leaves. A block reads 40 signals for its 16 cells; cells of up to 36 leaves need not
  share them (a 40-bit counter flat is 41 cells of which one block would read 43 signals; at
  30 leaves it is 42 cells and routes; the 64-bit counter routes at 100 MHz with the price).
  Only for the fastest mapping of each price, as it was queued: a routing-stress design fails
  routing in most strategies, and when every failure queued its remedies one build ran 1461
  strategies.
* **Nothing fits**: the smallest covers (with cheap foldbacks and without) again with shorter
  cascade chains (15 and 10 terms), with the cells in other orders and outputs spread, and
  with the fitter's rescue (`Options::rescue`). A design that does not fit fails in seconds
  (the 20-bit adder on the ATF1504AS: 8 s; with the scan 86 s under load).

The best strategy's refinements (the retiming pass and flattening of F4.2b, F4.2c) and the
refits from the best pinout follow as in F10.2. (Until 2026-12-03 the scan's strategies of
F10.2 ran behind the mapper's for a design none of them fitted, and `ATF15XX_MAPPER` chose
between the two; the scan is gone.)

**A fit slower than mapped.** Each mapped netlist comes with the delay the mapper expects.
(The mapper's delay has no floors: the expected delay is taken as at least the smaller of the
grade's `tCNT` and `tPD1`, F8.2.1.)
If its fit is slower by more than 0.5 ns, and at the expected delay it would be the best fit so
far, the same netlist is fitted with other placements: first the slow fit's own pins with its
floating outputs moved where their feedbacks route (below), then outputs spread over the
blocks, another cell order, both, outputs chosen by their inputs. (What makes such a fit slow
is placement's: a register read through its pad where the block's interconnect has no route
for its feedback, F8.5.)

**Outputs where their feedbacks route** (`fit::routable_pins`). Every block's 40
multiplexers reach each macrocell's feedback through a few of them (5 of 40 on the ATF1508AS,
3 on the ATF1504AS, the same for every macrocell), so whether a block's inputs all route as
feedbacks depends on which macrocells hold the signals it reads, taken together. From the slow
fit: what each block reads (its UIM routing) and where each cell is. A floating output (no
pin from the user) may move to another pin of its own block, a free one or swapping with
another floating output, so every block reads the same signals from other macrocells. The
cost of a block: 1 for each feedback of an always-enabled output that a maximum matching
(after every input without a choice) leaves to its pin, 1000 for each input that cannot be
routed at all. Each output in name order moves to the macrocell of its block that lowers the
sum over the blocks most (the lowest macrocell of equal ones), until a pass moves nothing
(at most 8 passes). If the sum fell, the netlist is fitted with every floating output on its
new pin and every floating input on the pin the slow fit gave it; the strategy is named
"outputs where their feedbacks route", and the best strategy's refinements keep those pins.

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

* **Forms as choices** lose against separate candidates (F11.3a). The Yosys mappings (F9.9)
  are not merged at all (their cells have other names).
* **Retiming** of nodes whose registers have different resets is not done, and a node the
  cover absorbs gets no cut through the cover (the late pass of F4.2b still runs on the best
  strategy: on the RTL tests it is still the better fit for `timer16`, where it works on
  pieces of an 8-bit compare that the fastest cover has in one cell).
* **Block-coupled limits.** `block_inputs` bounds a cut, not a block's cells together;
  `foldback.per_block` is not checked. Both are the fit's to refuse, and the search answers a
  refusal with narrower cuts or another price (F11.9); a mapper that knew the blocks would
  not need the refusal.
* **Wide cuts** (over 12 leaves): the XOR-term mode (`MapOptions::wide_xor`: `f ⊕ x` from
  the composed covers, cubes that differ in `x` alone merged) is not the mapper's default: on
  the RTL tests (2026-12-03, area goal) it made 4 runs better (`acc24` on the ATF1508AS 73
  macrocells at 32.3 MHz → 95 at 55.6) and 6 worse (`acc32` 38.5 → 23.8 MHz: the late
  retiming no longer finds what it found). So it is a candidate of the search (F11.9, since
  2026-12-04), which keeps the better fit. Their covers are minimised only where F11.3 says.
* **The late refinements** (F4.2b retiming over feedback, F4.2c flattening) still win on
  `timer16` and `alu8_pinned` (worklog 10, Open issues); for the accumulators what they did
  is the mapper's since 2026-12-05 (F11.5a, cuts through a cover). Flattening after
  selection, for the cuts the enumeration pruned, is not a style yet.
