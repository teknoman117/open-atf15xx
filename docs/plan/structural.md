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
