# F10. The fitter's architecture and passes (2026-12-01)

This chapter is the map: which crate decides what, the levels of a fit from a Verilog design to
fuses, and every pass in the order it runs, each with the function that implements it and the
section that specifies it. The other chapters specify the passes themselves.

## F10.1 Who decides what

| Crate | Role | Decides nothing about |
|---|---|---|
| `atf15xx-arch` | the devices: pins, macrocells, the fuse map, timing data (F1, F2, F8) | fitting |
| `atf15xx-tt2` | the `.tt2` format (F3) | fitting |
| `atf15xx-yosys` | the **Verilog front end**: runs Yosys (one run per mapping, or the plugin in-process), reads its netlist (JSON, or RTLIL through the plugin's bridge), lowers word-level cells (`wordmap`, F9.9, F9.12), imports the netlist as a `netlist::Design` with its ports and source names (`yosys.rs`, F7.4), turns constraints into fitter options, pins and timing targets (F7.5, F8.7), and renders the kept fit (`.jed`, `.svf`, reports, `map.json`, `pins.json`, `fitted.v`) | which fit is better; how a netlist is optimised, placed or routed |
| `atf15xx-fit` | **every fitting decision**: the netlist passes (`passes`, `opt`, `cuts`), the cell orders (`order`), the strategy search and the one ranking (`search`), placement, product-term allocation, foldbacks, UIM routing and fuse assembly (`fit/`), the `.tt2` path (`fit::fit`) | Yosys, Verilog names |
| `atf15xx-tool` | the command line; drives the two | — |

The boundary rule (checked 2026-12-01, F10.7): the front end may produce **alternatives** (a
netlist per mapping, a lowering per piece form), but every netlist pass and every comparison of
fits (`search::rank`) lives in `atf15xx-fit`.

## F10.2 The levels of a Verilog build

```
atf15xx-yosys                                  atf15xx-fit
─────────────                                  ───────────
Yosys per mapping ─► netlist ─► lowering per form ─► import ─► Candidate ─┐
  (gates, words; abc-lut4/6: F9.9)   (F9.12)          (F7.4)    (opts, so) │
                                                                           ▼
                                              search_all: per candidate, side by side
                                                └ search: entry order, then 3 placement orders
                                                    └ strategies (queue per goal, F7.4, F9.9)
                                                        └ netlist passes (F10.3) ─► fit_design (F10.4)
                                              best: the first best by rank (F10.6)
render the kept fit (outputs) ◄─────────────────────────────────────────────┘
```

1. **Candidates** (front end, `flow::fit_netlists`, `flow::fit_mappings`). The mappings of
   `--map auto`: gates and words (`flow::auto_modes`; `density` and `speed` add `abc-lut4` and
   `abc-lut6`); when none fits, the goal's fallback mappings (`flow::fallback_modes`: `abc-lut4`,
   `abc-lut6` for `area`). A netlist with word-level cells is lowered once per form
   (`wordmap::CHUNK_XOR4`; `CHUNK_FLAT3` when it has a wide compare; when it has an adder
   `LOOKAHEAD4`, F9.14, and, where a sum goes straight into registers or pins, `FOLD4`,
   `FOLD8` and `FOLD12`, F9.15). Each lowering is
   imported and prepared (power-up policy, part, options, constraints, pins, timing targets) as a
   `search::Candidate`.
2. **Candidate search** (`search::search_all`): every candidate searched side by side; a
   candidate that cannot fit by its cell and pin counts (`search::check_bounds`) fails at once.
   Candidates that are the same netlist with the same options (two mappings or piece forms
   that came out alike) are searched once and share the outcome. All candidates share one
   cache of fits by netlist and options (`search::FitCache`): two mappings that enter as
   different netlists often leave the netlist passes as the same one under every strategy (the
   routing-stress designs: all 45 netlists of a scan).
   `search::best` keeps the first best by `rank`; per mapping the front end notes its best form.
3. **Strategy search** (`search::search`, F9.13): the cells put into the structural order (the
   passes see it); then three placement orders (structural, the names' natural order, structural
   reversed), each a full search, side by side, sharing the netlist passes and the fits of equal
   netlists; the best by `rank` kept. Per order a queue of strategies (`Strategy`: product
   limit, inlining ties, enable recovery, output spreading, shuffle seed, vendor-style collapse,
   toggles, foldback signals, input-register packing, rescue, the cut mapper, shared helpers):
   * dense designs (more cells than macrocells) first the vendor-style collapse;
   * the plain strategy, then three plain ones with the cells in shuffled orders, 2 seeds
     (the other 6 seeds, and the six other plain strategies, only while nothing fits);
   * wider sums and the cut mapper's strategies;
   * the capacity strategies (below) and three plain strategies with control terms as foldback
     signals (a shared enable or reset term costs a product term per block instead of a
     macrocell and a logic level);
   * after the first failure for capacity, the capacity strategies (foldback signals, D instead of
     T flip-flops, the cut mapper), put first;
   * the level-saving passes (F4.2b, F4.2c, F9.8a) on the first plain strategy and on the cut
     mapper's, right after the first strategy (so that large designs reach them within the fit
     time): retimed; retimed with block-sized groups; retimed and flattened by one level;
     retimed and flattened as far as it goes. At the end the same four on the best strategy
     (these also run past the fit time);
   * at the end the best strategy with its input registers unpacked; and, while nothing
     fits, the strategies that failed for capacity again with the rescue (`Options::rescue`).

   What left the queue on 2026-12-03, by a trace of full scans of the 163 RTL runs
   (`tools/flow/search_trace.py`, worklog 05): six of the seven plain strategies, the plain
   strategies with unpacked input registers, and the rescue under the density goal once
   something fits. No run under any goal ends worse without them (*oracle-verified*: the RTL
   tests under the three goals, equal macrocells and fmax in all 489 runs).

   **Since 2026-12-03 the queue is the mapper's strategies (F11.9)**: per order 20 mappings
   (two helper prices, with and without foldbacks, five delay bounds), more where the fits
   ask for them. The strategies listed above run only for a design that none of the mapper's
   fits. The refinements, the unpacked refit and the refits from the pinout apply as before.

   **Refits from the best fit's pinout** (2026-12-02, at the end of each order's scan): the
   best strategy and its four refinements once more with every floating port bound to the pin
   the best fit gave it; a better fit replaces the best, and the round is repeated once more
   from its pinout. The greedy placement puts floating inputs after the buried cells that read
   them and outputs before either; with the pins there first it takes other decisions, and from
   a good pinout often better ones (measured before it was built in: bound to the pins of
   their own best fit, 3 of 140 runs came out better than the free search, e.g. a 10-bit
   compare 31 → 28 macrocells). `ATF15XX_BIND_ROUNDS=N` (test hook; default 2, 0 = off).

   What each part of the queue costs and brings was measured on a full scan of the 143 RTL
   runs (2026-12-02; `tools/flow/search_trace.py` on builds with `ATF15XX_SEARCH_TRACE=1`): 441
   strategy runs per build, 45 % of them answered by the fit cache, 13 distinct results per
   build; 59 % of the fitting time in fits that fail. From it:
   * the shuffled orders were 36 % of the strategy runs and 27 % of the work for the best fit of
     2 runs: 2 of the 8 seeds stay in the scan;
   * the rescue pass was 13 % of the work, half of its fits fail, and it gives 2 runs a
     macrocell under the density goal and nothing under the others: density and no-fit only;
   * 43 candidate searches (15 % of the work) repeated an identical candidate;
   * **an early stop is not used.** Ending an order's scan after 24 strategies in a row without
     a better fit (the best strategy's refinements still run) saved a sixth to a fifth of the
     remaining time and made 10 runs worse under the area goal and 13 under speed: the
     registered compares at 66.7 instead of 100 MHz, their best fit being a late cut-mapper
     strategy, retimed. (A simulation on the trace had predicted no loss; it kept the
     refinements of the full scan's best strategy, which a stopped scan never reaches.) The
     hook `ATF15XX_EARLY_STOP=N` turns it on for experiments.
   * **An identical-fuses stop is not used either** (`ATF15XX_SAME_FUSES=N`: an order's scan
     ended when its first N fits all gave the same fuses). Built and measured with N = 12: no
     result changed under any goal, a third off the routing-stress designs' time and 7 % off
     the whole set's. But it triggers on 5 runs only, and its margin is thin: simulated with N
     up to 10 it ends 5 other runs worse (their first strategies are netlist variants that
     change nothing, and a later placement variant wins), and from N = 14 it never triggers.

   Every goal fits every strategy of the queue, and **a build is a function of its input**
   (the user, 2026-12-02): the same sources, constraints, part, options and tools give the
   same fuses on every machine and in every run. Nothing in the search reads a clock: the
   queue is finite and is fitted to its end; the searches that run side by side (cell orders,
   candidates) are each a function of the netlist and share only results that are functions of
   their keys (the netlist passes, the fits by netlist and options). The date line of the
   written files is the one thing that changes between two builds (`--timestamp`, or
   `SOURCE_DATE_EPOCH`, fixes it: the files are then the same byte for byte). A time limit
   exists only when asked for (`--fit-time N`): then the clock decides which strategies are
   reached, and a build that reaches the limit says that its result may differ. (Until
   2026-12-02 there was always a limit, 25 s: the largest builds reached it whenever the
   machine was busy, and `alu8_pinned` came out at 62 or 65 macrocells from one run of the
   test suite to the next. A scan of every strategy takes at most 27 s on those designs.)
   Tests: `atf15xx-yosys/tests/order.rs` (the same netlist on 1, 3 and 16 threads and twice
   over: the same fuses; the default options have no limit); `tools/flow/rtl_compare.py --same
   A B` compares two builds of the RTL tests fuse map by fuse map. The goals differ
   only in the rank that picks the fit (F10.6). Per strategy: the netlist passes (F10.3), then
   `fit::fit_design` (F10.4). (Until 2026-12-02 the area goal stopped after its first fit and two
   alternatives, and only `density` and `speed` scanned.)

## F10.3 The netlist passes (Verilog flow)

In this order (`search::search`, `passes`; the cache key of passes 2–7 is `passes::Knobs`):

| # | Pass | Function | Spec |
|---|---|---|---|
| 1 | structural cell order (on entry to the search) | `order::structural_order` | F9.13 |
| 2 | toggle recovery: T flip-flops; dead cells removed; wide carries factored into nodes | `opt::toggle_analysis` (once per search), `opt::apply_toggles`, `opt::remove_dead`, `opt::factor_wide` | F7.4, F9.9 |
| 2a | block-sized groups (strategies with `groups`), before the wide carries are factored: register outputs shared by wide cells as group nodes | `opt::factor_groups` | F9.8a |
| 3 | clock-enable recovery; dead cells removed | `opt::recover_enables` | F7.4 |
| 4 | the cut mapper (strategies with `cuts`): macrocell-cost covers by cuts | `cuts::map_cuts` | F4.2a, F9.13 |
| 5 | greedy inlining of buried nodes (a substitution over 64 × the product limit not minimised) | `opt::collapse_limited` | F7.4, F9.13 |
| 6 | latch resets recovered; dead cells removed | `opt::recover_latch_resets` | F7.4 |
| 7 | sums over the product limit split into buried OR nodes | `opt::split_large` | F4.3 |
| — | (with `--emit-tt2`: the netlist rendered as `.tt2`, the vendor fitter's input) | `tt2out::write` | F3 |
| 8 | vendor-style collapse (strategies with `vcollapse`): nodes that feed control functions kept, with foldback signals made foldbacks first; without the collapse (strategies with foldback signals only) the shared control nodes whose complement is a product become foldbacks | `Design::collapse_comb_nodes`, `Design::nodes_to_foldbacks_with` | F4.2, F4.6a |
| 8a | state-only nodes retimed into registers (strategies with `retime`) | `retime::retime_state_nodes` | F4.2b |
| 8b | the longest paths flattened by one level, or as far as they go (strategies with `flat`) | `opt::flatten_critical` | F4.2c |
| 9 | output registers absorbed into their pins' cells | `Design::absorb_output_registers` | F4.2 |
| 10 | special functions legalised (foldback or helper node) | `Design::legalize_special_functions_with` | F4.2 |
| 10a | toggle flip-flops read off the covers (strategies with toggles); XOR operands absorbed: a cell that is `product ⊕ node` takes the node into its macrocell | `Design::toggles_from_covers`, `Design::absorb_xor_nodes` | F7.4, F4.6b |
| 10b | the front end's foldback hints made foldbacks (strategies with foldback signals), readers first | `Design::node_to_foldback` over `Design::fold_hints` | F9.15 |
| 11 | the placement order of the strategy; its shuffle (seed); output pins spread by fan-in (spread) | `order::*`, `search::spread_pins` | F9.13, F4.5 |

Passes 2–7 are `passes::prepare`, 8–10 `passes::finish` (its knobs for 8a and 8b:
`passes::Late`).

## F10.4 The fitter's passes (`fit::fit_design`)

1. **Outer retries.** With shared helpers and foldbacks, a fit whose foldbacks find no macrocell
   is repeated without foldback factoring; and a fit that succeeds with foldbacks is fitted
   without them too, the one with no more macrocells and fewer foldbacks kept (F4.5 rule 7d). With `Options::rescue`, a fit that fails for a
   fragmentation the order can change is repeated with the buried cells placed widest chain first
   (`Placer::WideFirst`, F4.6a).
2. **`fit_design_with`.** Support check (`check_support`); XOR splits found (F4.6b); the
   fail-fast cell bound (logic doubling is the only sharing, F9.11). Then rounds (at most 200)
   of:
   * the product-term demand per cell (`capacity::pt_demand`);
   * for each (fan-in limit, extra doubling pairs) of (40, 0), (36, 0), (32, 0), (40, 4),
     (36, 8), (32, 12), (28, 16), (24, 24), (20, 32): an attempt with the vendor-like greedy
     placement, then, if it fails for routing or capacity, with the second placer (the
     partitioner, `Placer::Partition`; `WideFirst` for the rescue; the exact solver with feature
     `exact`, F4.6c);
   * on a UIM failure: one movable cell kept out of the congested block (the avoid list) and
     the round repeated, at most 96 repairs (none for a block needing 60 inputs or more);
   * a cell whose cascade neighbour is taken: part of its sum moved into a buried node
     (`Design::split_sum`); with the rescue, a chain over the longest cascade split
     (`Design::split_sum_keeping`); a capacity failure skips the tighter fan-in limits.
3. **After a successful attempt** (`Options::density`): for a design with a cascade chain one
   more attempt with lender compaction (`Options::lend`, F4.3), kept if it uses fewer
   macrocells; then the foldback hosting repair (`fold::repair_fold_hosting`, F4.6a).
4. **One attempt** (`fit_attempt`), its passes:
   1. placement (`place::place_cells`, F4.4–F4.6): pinned inputs, pinned outputs, node
      constraints, the PT-demand estimate, dedicated pins for global clock / clear / OE, pseudo
      inputs, floating outputs (vendor order, or spread), pin feedback marked, logic-doubling
      pairs, shared helpers planned, the block assignment (partitioner placers, F9.4), input
      registers packed, buried cells on unusable pins, floating inputs, input registers packed
      again, buried cells, UIM-aware positions (partitioner placers, F4.6a);
   2. global networks (`nets::global_nets`, F4.4);
   3. product-term plans (`pts::plan_pts`, F4.3): polarity, cascades, lender cells, foldback
      factoring, XOR;
   4. foldback hosting (`fold::host_foldbacks`, F4.6a);
   5. UIM routing (`uim::route_uim`, F4.6);
   6. assembly (`encode::assemble`): the configuration model, then fuses (F2, C1–C3).

## F10.5 The `.tt2` path (`fit::fit`)

The vendor's netlist as written: `Design::from_pla`, kept and FOLD nodes marked, the vendor-style
collapse, output registers absorbed, special functions legalised, FOLD nodes made foldbacks
(readers first). No strategy search and no cell orders: placement follows the file's order, so
that fits stay fuse-identical to the vendor's where they can (F6). Then `fit_design` with the
vendor path's own retries, each only after a failure: foldbacks off; FOLD nodes as macrocell
nodes; logic doubling on; outputs spread; a sum too wide or too long built from buried nodes
(`Design::split_wide_sum`).

## F10.6 One ranking

`search::rank` (F8.7): meeting the timing targets first; of fits that all miss them, the one that
misses by less; then the lower cost `macrocells × delay^e` (`fit_key`; `e` = 0.1 for density, 0.5
for area, 2 for speed; the delay is the longer of the register-to-register period and tPD); then
fewer macrocells. It decides between the strategies of a search, between the placement orders
and between the front end's candidates (`search::best`, the first best on a tie). Macrocells are
counted with their cascade helpers and foldback-only macrocells (`search::macrocells_used`,
F8.7). The search also returns the trade-offs it saw (`Found::front`, `search::pareto`), which
the build prints.

## F10.7 Audit of 2026-12-01

* **Moved out of the front end.** The choice between fits was made in four places: the search's
  own ranking, the front end's `flow::better` (piece forms), and two copies of the mapping loop
  (the CLI's `cli_flow` and the plugin), each fitting every mapping to full outputs (reports,
  SVF) and keeping the better. Now the front end prepares candidates, the fitter searches and
  ranks them (`search::search_all`, `best`, `rank`), one front-end function serves the CLI and
  the plugin (`flow::fit_mappings`), and only the kept fit's outputs are rendered. The
  fail-fast bound (`check_bounds`) is called by the fitter. Results: every JED of the RTL tests
  (121 runs × area, density, speed) unchanged.
* **Named in the fitter.** The netlist passes were a closure inside the strategy search; they are
  `passes::prepare` and `passes::finish` now, in the order of F10.3.
* **Kept in the front end, on purpose.** The importer (`yosys.rs`) translates Yosys cells into
  covers and names, without optimising (the covers are built from the gates as they are). The
  word-level lowering (`wordmap`) builds compares and adders from pieces sized for a block's 40
  UIM inputs: device-aware, but it works on Yosys's word-level cells and has no netlist-level
  counterpart; its forms are candidates, so the fitter decides between them. `fitted_verilog`
  wraps the fit in the source's Verilog ports.
* **Open**: the `.tt2` path's preparation (F10.5) and the vendor-style collapse of pass 8 overlap
  (collapse, absorb, legalise) but differ in what they keep; the strategy queue (F10.2 step 3) is
  data plus a loop of about 300 lines in `search_in_order`.
