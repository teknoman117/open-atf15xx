# Structural methods for mapping and placement: exploration (2026-11-27, branch `explore/structural`)

User request: explore the established alternatives to the fitter's greedy heuristics (cut-based
mapping with the CPLD cost model, choice networks, decomposition by support, exact block
assignment, negotiated congestion, lower bounds). Each is measured on the same cases: the
benchmark's hard and failing mappings (`.scratch/bench-e2e/*/netlist*.json`, `fit-json`, one
thread) against the main-branch fitter (`59b6a2b`).

## E1. Exact block assignment (integer program, HiGHS)

`atf15xx-fit/src/fit/exact.rs` (feature `exact`): the floating buried cells to blocks, minimising
the largest block fan-in (UIM inputs as the fitter counts them), with the placed cells' signals
and capacities fixed, the avoid list respected, under a time limit (`ATF_EXACT_TIME`, 5 s). Used
as a third placer (`Placer::Exact`) after the partitioner fails, once per round (`ATF_EXACT=1`,
log `ATF_EXACT_LOG`). The UIM matching itself is not modelled (a block needing more than 40
inputs cannot be matched in any case, and every failure measured was of that kind).

| mapping | main | with exact placer | solver |
|---|---|---|---|
| 36-bit compare, gates | fails, 18 s | fails, 125 s | 24 solves; fan-in 76–79 after 5 s, never optimal |
| 20-bit compare, gates | fails, 7 s | fails, 11 s | 179 solves, all infeasible (capacity) |
| 12-way mux, words | fails, 5 s | fails, 18 s | 20 solves: 18 infeasible, 2 at fan-in 65 |
| 11-way mux, words | fits (123 MCs), 1.5 s | fails, 120 s (budget spent in the solver) | fan-in 43–70, never optimal |
| 22-bit compare, 7 counters, 10-bit compare, 40-bit accumulator | unchanged | unchanged | not reached (earlier failures) |

**Result: no rescue, much slower; not adopted.** The solver's assignments are no better than the
partitioner's (both 50–95 inputs in the worst block on these netlists), its infeasible answers
are capacity infeasibilities the fitter already reports at once, and HiGHS proves no lower bound
near 40 in the time (the relaxation with fractional `y` is weak). The failures are the mapping's:
cells that read too many signals for the blocks they must share (as `partitioning.md` §5 found
for the repair loop), so the next experiment is on the mapping side.

## E2. Cut-based mapping with choice networks: ABC's LUT mapper as extra mapping candidates

ABC's `if` mapper is the established cut-based mapper, and Yosys's `abc -lut K` script runs it
on a choice network (`dch`): structural variants merged with equivalence points, the mapper
choosing among them, and every cut a K-feasible decomposition by support. The importer now reads
`$lut` cells (each a sum of the truth table's minterms, minimised later), and `--map abc-lut4 /
abc-lut6 / abc-lut8` select it. Its cost model is ABC's (inputs per LUT), not ours (product
terms, chains, block inputs); the fitter's strategies and ranking take it from there.

Alone (`--map abc-lutK` against the default `--map auto`, area goal, 25 benchmark designs that
fit): better on some designs, worse on others, so never the only candidate:

* better: 36-bit compare 118 → 104 MCs at the same 32.3 MHz (K 4), 6-bit compare 19 → 17,
  16-way mux 11 → 9 (K 6), parity 8 → 6, 12 counters 29.4 → 71.4 MHz (K 4), 11-way mux 43.5 →
  55.6 MHz;
* worse: wide, 10- and 20-bit compares (more MCs, slower); SELFPROGRAMBOARD, the 20-bit
  accumulator and the 6/12 counters fail with K 6 or 8; the 68-bit accumulator gets fewer MCs
  but 6–10 MHz instead of 100.

As extra candidates (`--map auto` with the scanning goals fits gates, words, LUT4 and LUT6, side
by side, the goal's ranking picks; the area goal keeps gates and words only, since its
macrocell-first ranking would take the accumulator's 3 macrocells at 6 MHz):

| design | density before → now | speed before → now |
|---|---|---|
| 16-way mux | 10 → **7** MCs | 10 → **7** MCs |
| parity | 8 → **6** MCs | 8 → **6** MCs |
| 6-bit compare | 19 → **17** MCs | 19 → **17** MCs |
| 10-bit compare | 25 MCs, 41.7 MHz (same) | 31 → **30** MCs at 52.6 MHz |
| 40-bit accumulator | 60 → **55** MCs | 61 MCs at 100 MHz (same) |
| 68-bit accumulator | 102 → **94** MCs | 102 → **95** MCs at 100 MHz |
| 12 counters | 29.4 → **71.4** MHz | 29.4 → **71.4** MHz |
| the other 18 | same | same |

The scanning goals also try the best strategy with input registers unpacked at the end
(SELFPROGRAMBOARD 60 MCs at 55.6 MHz in both, as the area goal finds). With `--fit-time 25`
every one of the slowest designs gives exactly the result of the full 120 s scan, in at most
25.4 s (20- and 36-bit compares).
Over the 372 edge-sweep fits (both mappings, `fit-json`), the 25 s budget lost one fit against
120 s (`accum64` gates, which needs 29 s) and changed no other result. The scanning goals now
default to `--fit-time 25`, the area goal keeps 120.

Verified: the 12 JEDs that kept a LUT mapping were all PROVEN against their Verilog
(`tools/sim/equiv.py`). Regression: vendor 12,624, corpus, examples and benchmark (area goal)
all byte-identical. **Kept.**

## E3. Negotiated congestion (PathFinder-style) in the block assignment

`ATF_NEGOTIATE=1` (commit after E2, reverted in the next): the partitioner's restarts run in
sequence, each from the previous result, with each block's overflow weighted by a history count
that grows for every round it overflowed in (24 rounds instead of 8 independent ones). Measured on
the 10 hard or failing benchmark mappings:

| mapping | plain | negotiated |
|---|---|---|
| 36-bit compare, gates | fails, 18.4 s | fails, 37.8 s |
| 36-bit compare, words | 118 MCs, 2.4 s | 118 MCs, 3.6 s |
| 20-bit compare, gates | fails, 6.9 s | fails, 13.4 s |
| 22-bit compare, words | fails, 4.6 s | fails, 9.2 s |
| 12-way mux, words | fails, 5.0 s | fails, 8.6 s |
| 11-way mux, words | 123 MCs, 1.6 s | 123 MCs, 2.6 s |
| 14-way mux, 7 counters, 72/20-bit accumulators | fail, same time | fail, same time |

**No rescue; 1.5 to 2 times slower; not kept.** This is the outcome E1 predicts: the best
assignment the integer program found was as overloaded as the partitioner's, so no reweighting
of the same objective can bring a block under 40. Most of these failures are not routing
failures at all:

* 36-bit compare, gates: of 529 attempts, 106 ran out of macrocells (the carry chain of `<`),
  about 300 had block A at 52–63 inputs, 21 had `eq` at 39 product terms;
* 22-bit compare: every strategy failed with `lt` at 56 (gates) or 178 (words) product terms,
  over the 30-term chain.

## E4. Decomposition of wide cells

The 22-bit compare's `lt` had 24 products after the flow's collapse and split, and 56 after the
vendor-style node collapse that follows, which inlined the carry nodes again; nothing split it
after that. First fix: split the wide cells again when the collapse leaves one over the 30-term
chain. That moved the 22-bit compare to its real limit, macrocells (78 cells for 64, failing
in 0.9 s instead of 4.6 s). But over the edge sweep it made four area fits worse (6 counters 56
→ 84 MCs, 14-bit compare 45 → 52). The demand estimate it used precedes passes (XOR split,
foldback factoring) that can still shrink a cell, so it split cells in strategies that would
have fitted, and the quick area search stopped at that earlier, larger fit. **Replaced** by the
failure-driven rescue below (E4b).

That limit is a mapping question: the 44 input registers and 2 outputs leave 18 macrocells for a
22-bit `==` and `<`. ABC's LUT mapper (`abc -lut K` on the choice network) needs:

| K | 4 | 6 | 8 | 10 | 12 |
|---|---|---|---|---|---|
| cells | 85 | 68 | 65 | 64 | 64 |

At K 10 and 12 it reaches exactly 64 cells, but some of its LUTs need cascade helpers, so it
still does not fit (and K above 12 is refused). ABC minimises LUTs; a macrocell costs product
terms (up to 5, or 30 with helpers) and allows any number of inputs up to 40. A mapper with that
cost is what remains: cuts ranked by the macrocells of their cover (and its complement), the
foldback NANDs as free product terms. That is the E5 proposal.

### E4b. The failure-driven rescue (kept, scanning goals only)

The 22-bit compare also fits the ATF1508 in 57 macrocells (words) and 56 (LUT12), so on the
1504 the logic alone would fit. There, one strategy needed 60 cells plus 15 cascade helpers: 13
of the flat 3-bit compare pieces need 6 PTs (one over a macrocell) and so a helper each. And in
design order the buried cells placed before a chain can take the macrocells below it. Two
rescues, behind `Options::rescue`:

1. a cell over the 30-term chain moves the rest of its sum into a buried node
   (`split_sum_keeping`) when the fit reports it, and the fit continues;
2. a fit whose node found no macrocell, for every fan-in limit, is repeated with the buried
   cells placed widest chain first (first-fit decreasing, `Placer::WideFirst`; test
   `atf15xx-fit/tests/wide_first.rs`).

How they are run decided whether they help:

| variant | edge sweep (372 fits) |
|---|---|
| rescue on every strategy, area goal | 1 new fit, 4 smaller, **4 larger** (6 counters 56 → 84): the quick search stopped at an earlier, larger fit |
| on every strategy, density | 3 new fits, 4 smaller, 2 larger (inside `fit_design` the rescue's fit at the first fan-in limit replaced a later, smaller one) |
| after the whole `fit_design`, density | 8 smaller, **3 lost** (60-, 64- and 68-bit accumulators): its slower failures used up the 25 s before the strategy that fits |
| **a second pass of the search** (kept) | **2 new fits, 5 smaller, 0 worse**; total time 966 → 1,169 s |

In the kept form the scanning goals first fit every strategy as before. Only then do the
strategies whose failure a rescue addresses run again with it: node-without-macrocell
failures first, then over-chain ones. The pass stops after three misses in a row, and it is
bounded by the same budget. Results (density, `fit-json`, one thread):

| design | before | after |
|---|---|---|
| 13-way registered mux, ATF1508 (gates and words) | fails | 116 MCs, 55.6 MHz |
| 6-bit compare, ATF1502 | 19 MCs | 15 |
| 8-bit compare, ATF1502 | 27 | 20 |
| 10-bit compare, ATF1504 | 33 | 27 |
| 14-bit compare, ATF1504 | 45 | 39 |
| 16-bit compare, ATF1504 | 54 | 46 |

All 7 JEDs PROVEN against their Verilog (`tools/sim/equiv.py`). The area goal is unchanged:
vendor 12,624, corpus, examples and benchmark all byte-identical. What the second pass gives up
is the inner variants' gains on designs whose first pass already takes the whole budget (38-bit
compare 127 → 104 MCs, 64-bit accumulator fail → 98). It costs up to the rest of the budget on
designs where every rescue misses (68-bit accumulator 14 → 26 s, the same fit).

## E5. Proposal: a mapper with the macrocell cost model

E2 and E4 show where the remaining density is: in the mapping's cost model. ABC minimises LUTs
and the word mapper picks one piece form for all chunks. The macrocell's cost is a step
function: up to 5 PTs is one macrocell, then each further 5 PTs one helper (up to 30), with up to
40 inputs free. A cut-based mapper with that cost would need:

* cuts enumerated over the gate netlist (priority cuts, K up to ~16, a truth table per cut);
* a cut's cost = macrocells of the smaller of its cover's ISOP and its complement's (with the
  foldback factoring the planner already does), infinite over 30 PTs or 40 inputs;
* area flow for density, depth (logic levels = UIM passes) for speed;
* the existing strategies, placement and timing ranking downstream, unchanged.

Concrete targets from these measurements: the 22-bit compare on the ATF1504 (13 pieces at 6 PTs:
re-cut to ≤ 5 PTs or to fill 10), the 12-way mux, and the compares above 20 bits on the 1504. The
macrocell count it reaches can be checked against the per-design lower bound of E1's integer
program.

**Second version (2026-11-29, merged).** What made it work, in the order found: (1) the merged
partial cuts kept from both ends of the size range (the first version kept only the smallest, so
the large cuts wide pieces need never reached the costing: 17 nodes kept on the 22-bit compare,
now 12–13); (2) area recovery (2 passes); (3) a helper weight λ: with λ = 0.3 a cascade helper
counts a third of a macrocell; (4) the helpers made cheap for real: a PT-free input register's
macrocell lends its PTs to a chain (F2.8, silicon), so placement now puts the wide cells above
the pins of such registers (`Options::share_helpers`, `PlaceState::plan_shared_helpers`, spec
F4.5 rule 7) and packs the registers there without the fan-in check, which counted their pad
although the fast path bypasses the UIM; (5) the dense strategies' vendor-style collapse no
longer undoes the cover; (6) for the area goal, the ABC LUT mappings as a fallback when gates and
words fail (`flow::fallback_modes`); (7) a no-foldback retry for the shared-helper fits (foldbacks
cost macrocells, chains over input registers do not). The strategies (spec F4.2a): λ 0.3 up to
30 PTs (with and without spread pins), λ 1 at the default limit, and that followed by the
vendor-style collapse; with shared helpers and the rescue; in the capacity strategies (after a
capacity failure, every goal) and at the end of the density/speed scans.

Results on the final build:

| set | result |
|---|---|
| 22-bit compare, ATF1504AS-TQFP100 | fails before; **62 of 64 MCs, 23.8 MHz** (area, density, speed), PROVEN |
| `tools/flow/structures.py` benchmark, 61 design/part pairs, area goal | 31 better, 0 worse, 30 the same (new fits: `cmp12` and `mux24` on the 1502, `cmp22` on the 1504; e.g. `cmp20` 1504 62 → 54 MCs, `mux32` 1504 48 → 39) |
| the same, density goal | 22 better, 0 worse, 39 the same |
| Verilog regression (23 builds, area) | 17 identical, 6 fewer MCs: `cmpreg` 19 → 16 (38.5 → 43.5 MHz), `cmpwide` 1504 62 → 54, 1508 65 → 61, `mux16` 14 → 13 (both parts), `parity` 8 → 7 |
| corpus, area | 39/39 PROVEN; against the vendor 12 smaller, 23 same, 0 worse, 477 vs 509 MCs |
| corpus, density | 39/39 PROVEN; 14 smaller, 22 same, 0 worse, 526 vs 555 MCs |

**First version (2026-11-29).** `atf15xx-fit/src/cuts.rs`:
priority cuts (K = 10, 8 per node) over the imported netlist's buried combinatorial nodes, truth
tables through the node cone, Minato–Morreale ISOP of the function and its complement, cost =
macrocells of the smaller (one per 5 PTs, infinite over the cell's product limit), area-flow
cover from the roots (outputs, registers, nodes read by special functions or netlist foldbacks),
the covers rebuilt from the cuts; `opt::collapse_limited` still runs after it. A strategy knob
`cuts` in the search, forced on by `ATF_CUTS=1` (off by default: no result changes). Measured on
the 15 test designs and the 22-bit compare, `--optimize density`, cuts forced on for every
strategy vs off:

| design | without | with cuts |
|---|---|---|
| 13 of the 15 test designs | n | the same macrocells and fmax |
| `cmpwide` (20 bits), 1504 TQFP100 | 58 MCs, 25.6 MHz | 59, 29.4 MHz |
| `cmpreg`, 1504 PLCC44 | 17, 55.6 MHz | 17, 38.5 MHz |
| 22-bit compare, 1508 TQFP100 | 64, 38.5 MHz | 64, 23.8 MHz |
| 22-bit compare, 1504 TQFP100 | fails | fails |

On the 22-bit compare (gates) it keeps 20 of 107 nodes and estimates 66 macrocells for the 1504's
64: the 44 input registers and 2 outputs leave 18, the cover needs 20. With the word-level netlist
it keeps 27 of 34 (est. 72–74). What the first version lacks, in the order to try: (1) area
recovery after area flow (exact local area, the standard second and third passes), (2) larger
cuts at the compare's carry nodes (K = 12–16: the 2- and 3-bit pieces it finds waste half a
macrocell each), (3) the cost of a cut's leaves to the block's UIM (40 inputs) and of special
functions it changes, (4) a cover that may duplicate a cheap node into several readers instead of
keeping it (area flow divides it by its fanout, the cover then keeps it whole), (5) checking the
covers against E1's lower bound to know how far off they are.

## Summary

| experiment | result | kept |
|---|---|---|
| E1 exact block assignment (ILP) | no rescue; slower; never proves infeasibility in time | feature `exact`, off |
| E2 ABC LUT mapping (cuts, choice networks) as candidates | 7 designs smaller or faster under density/speed; all proven | yes |
| E3 negotiated congestion | no rescue; 1.5–2× slower | reverted |
| E4 wide-cell split, wide-first placement | as a second search pass: 2 new fits, 5 smaller, 0 worse; proven | yes |
| E5 macrocell-cost mapper | 22-bit compare fits the ATF1504AS; benchmark 31 (area) / 22 (density) of 61 better, 0 worse; proven | yes (capacity strategies, scans) |

Every failure analysed here, in E1, E3 and the hard cases of E4, was a mapping or macrocell
failure and not a placement one. Placement methods (exact, negotiated) find assignments no
better than the partitioner's.

