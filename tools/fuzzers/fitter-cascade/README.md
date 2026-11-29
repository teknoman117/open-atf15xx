# fitter-cascade: cascade chains for wide sums

**Derives:** how the vendor fitter implements a sum of more product terms than one macrocell has
(5): how many cascade helpers it takes, where they are, and the longest chain it builds. Spec
F4.3 (`docs/architecture/fitter/04-fitter-algorithm.md`); the fitter's capacity model
(`atf15xx-fit/src/capacity.rs`) is built on it.

**Method:** Y = OR over i < N of (S == i) & D_i with a 6-bit select S and N data inputs: N
products with no common factor and a far larger complement, so the sum needs exactly N terms.
Y combinatorial or a D flip-flop (clock on GCLK1), floating or pinned mid-block (TQFP100 pin 46
= MC38 on the ATF1504AS), N = 6 … 40. The vendor JEDEC file is decoded with our simulator
(`atf15xx-sim stats` / `equations`): the macrocells holding Y's terms and the cascade links. The
same designs check our fitter: `../fitter-conformance/verify_tt2.py` (fuses) and
`tools/sim/check_design.py` (our JED and the vendor's against the `.tt2`, formally).

| script | asks | writes (`.scratch/`) |
|---|---|---|
| `exp_cascade.py [FAMILY]` | N-term sums, 4 variants × 14 widths | `exp/cascade_<fam>.json`, `oracle/cascade/` |

## Run

```
python3 tools/fuzzers/fitter-cascade/exp_cascade.py 1504
python3 tools/fuzzers/fitter-conformance/verify_tt2.py --bin-dir $PWD/target/release .scratch/oracle/cascade
for d in .scratch/oracle/cascade/*/; do n=$(basename $d); \
  tools/sim/run.sh python3 tools/sim/check_design.py /work/$d$n --budget 30; done
```

## Results (ATF1504AS, 2026-11-26)

* Every width 6–40 fits in all four variants.
* **6–30 terms: a cascade chain**, one helper per further 5 terms (6–10: 1 helper, 11–15: 2, 16–20:
  3, 21–25: 4, 26–30: 5), the helpers directly below the cell in its block (12 terms on MC38:
  helpers MC37 and MC36; 16 terms on MC16: MC15, MC14, MC13).
* **31–40 terms: no cascade at all**; the vendor builds the sum from more product terms in
  other macrocells (31 terms: 38 product terms, no cascade link). The longest chain the vendor builds is
  therefore 6 macrocells; the fitter uses the same limit (`MAX_CHAIN_MCS`).
* The layout: products 1, 2, …, n−1, 0 fill the helpers from the deepest up, five each, the cell
  keeps the rest; helpers are registers with OE select 111 (000 when their pad is an input);
  inputs are placed in that order (so D0 last). With that modelled (2026-11-27) our fitter is
  fuse-identical on 36 of the 44 designs it fits (6–16 terms, all variants); the 20- and 25-term
  ones differ in UIM selections. All 44, and every vendor JED, are PROVEN equivalent to their
  `.tt2`. 31–40: ours failed until 2026-11-29 (sums from nodes not implemented in the `.tt2` path);
  now built from 5-term nodes (spec F4.3), all 8 PROVEN and smaller than the vendor's (below).
* **30 terms (2026-11-29).** Re-run (`exp_cascade.py 1504`, 56 designs, all fit at the vendor).
  Before, ours failed all four 30-term variants: 36 input pads in one block, each pad reachable
  through only 2 of the 40 UIM muxes (F2.4), and our lowest-free-pin placement left a group of pads
  sharing too few muxes. Floating inputs now skip a pad that would make a reading block's input
  pads unmatchable (spec F4.5). Now 48 of 56 fit (all 4 at 30 terms; 31–40 still failed then); still 36
  fuse-identical, nothing else changed (`verify_tt2.py` against the baseline build). All 30-term
  JEDs are PROVEN against their `.tt2` (26 and 28 terms too, from our own generator).
  The vendor also skips pads, but different ones: on `cas1504_comb_30` it places S0–S5, D1–D10
  exactly as we do (MC1–7, 9–15, 17, 18), then leaves MC19, MC20, MC23 and MC24 empty and puts
  D11, D12, D15, D16 last (MC42, MC45, MC57, MC62). Those pads are routable by exact matching,
  and its final mux choices are not lowest-free greedy either (pad MC2 → mux 15, greedy gives
  5). Its rule is open (a workflow that varies one input's pad would show it).
* **31–40 terms (2026-11-29).** All 56 fit (`verify_tt2.py`: 36 identical, 20 different, none
  failed); the 8 sums of 35 and 40 terms are built from 5-term nodes and PROVEN against their
  `.tt2` (`check_design.py --no-vendor --budget 60`, with the four 30-term ones). Size
  (`atf15xx-sim stats`, macrocells incl. input pads / product terms), ours vs vendor: 35 terms
  47/36 vs 51/43 (comb), 46/36 vs 51/43 (reg, pin 46); 40 terms 51/41 vs 57/49.
