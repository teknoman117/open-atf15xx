# Plan: where the fitter loses macrocells and speed, and what to change (2026-12-01)

An analysis of the fitting algorithm (spec F10) against the RTL test designs (`tests/rtl`, 121
runs), with proposals. Nothing here is implemented. The user's frame: lower speed is acceptable
for denser designs and more macrocells for faster ones, within reason.

## 1. Measurements

**Correction (2026-12-02):** the fmax figures of this section were taken with a timing analysis
that left out register paths through an output's own pad (log 04). They are too high for
designs whose output registers feed logic (counters, shift registers, state machines: 40 of the
141 fits; e.g. `counter64` 100 → 43.5 MHz). The macrocell figures and the arithmetic findings
stand; the "counters are at the bound, one level" finding does not for wide counters: see
section 3, F.

All with `main` 2eb04d4, pinned Yosys 0.71 (dev image), speed grade -10:

```
cargo test --release -p atf15xx-tool --test rtl -- --ignored              # area (the default)
RTL_GOAL=density cargo test --release -p atf15xx-tool --test rtl -- --ignored
RTL_GOAL=speed cargo test --release -p atf15xx-tool --test rtl -- --ignored
tools/fuzzers/fitter-conformance/vendor_oracle.sh <run directories>       # the vendor on our .tt2
```

### 1.1 Totals (119 of 121 runs fit under every goal)

| goal | macrocells | of them buried logic nodes | cascade helper macrocells | foldback-only macrocells | wall time (8 at a time) |
|---|---|---|---|---|---|
| area | 3146 | 343 | 344 (about 190 not shared with a cell) | 1 | 49 s |
| density | 3086 | 316 | 315 | 0 | 116 s |
| speed | 3338 | 359 | 434 | 76 | 116 s |

* **Mandatory macrocells: 2613** (one per register, 2124, and per combinatorial output, 489). The
  overhead is 533 (area), 473 (density), 725 (speed): 17–22 % of what is used.
* **Against the vendor fitter** on the same netlists (area): the vendor fits 94 of 121, ours 119;
  where both fit, ours is smaller on 41, equal on 53, larger on none (1914 against 2067
  macrocells). The vendor is faster on 5 designs (`cmp10` ×2, `cmp16` and `cmp22` on the 1508,
  `mux32` on the 1504: 44 macrocells at 100 MHz against our 39 at 55.6).
* **More search time buys nothing**: the density goal with a 120 s budget instead of 25 s gives
  the same result on all 119 runs. The strategy space is exhausted; gains need new structures.

### 1.2 Where the overhead and the logic levels are

Timing at -10: a register-to-register path costs tRD 2 + tUIM 1 + tLAD 5 + tSU 2 = 10 ns (100 MHz);
each further level through a buried node adds 8 ns (55.6, 38.5, 29.4, 23.8 MHz …); a foldback
adds tSEXP 5 ns; **a cascade adds tPEXP = 0** (1 ns at -15 and slower).

| family (runs) | mandatory | overhead: area / density / speed | levels on the critical path: area / density / speed | fmax (geometric mean, MHz) |
|---|---|---|---|---|
| compares `cmp` (16) | 504 | 145 / 129 / 187 (29 / 26 / 37 %) | 3.1 / 3.0 / 2.1 | 36 / 36 / 50 |
| accumulators `acc` (7) | 256 | 91 / 72 / 170 (36 / 28 / 66 %) | 10.6 / 9.7 / 5.3 | 15 / 14 / 23 |
| adders `add` (7) | 283 | 69 / 53 / 119 (24 / 19 / 42 %) | 7.7 / 7.3 / 4.6 | 18 / 18 / 26 |
| parity trees `par` (8) | 168 | 44 / 44 / 44 (26 %) | 2.5 | 45 |
| routing stress `rnd` (22, combinational) | 364 | 132 (36 %, all cascade helpers) | 1 | — |
| muxes `mux` (12) | 242 | 31 / 25 / 28 (10–13 %) | 1.3 | 86 |
| counters, decoders, shifters, FSM, tri-state, latches (33) | 714 | 2 / 2 / 13 | 1 | 97–100 |

* Counters, decoders, shift registers and small control logic are **at the bound**: no overhead,
  one level.
* The losses are in **arithmetic**: adders and accumulators run at 4–30 MHz through 5 to 28
  levels of buried carry nodes (`acc32`: 28 levels, 4.3 MHz; the speed goal reaches 15.9 MHz
  with 34 % more macrocells), compares take 2–5 levels and 26–37 % overhead.
* The buried nodes are full: of 343, only 3 are a single product and none is a plain OR of
  signals (the flow already inlines small nodes); they hold 3.7 of 5 product terms on average.
  So no existing node can simply become a foldback: foldbacks pay only with another
  decomposition (section 3, B).
* 707 register macrocells use at most one product term (input registers fed by their pad):
  their other product terms are idle, and usable only as cascade helpers of the macrocell above
  (shared helpers, F4.5 rule 7).

### 1.3 Defects of the search, visible in the results

1. **A larger part gives a worse fit** in 16 design pairs per goal (area: 42 macrocells in
   total, and more levels: `cmp16` 41 macrocells / 3 levels on the ATF1504AS, 45 / 5 on the
   ATF1508AS; `cmp20` 52 → 61; `mux32` 39 → 44; `acc24` 10 → 20 levels). Cause: the cut mapper,
   the vendor-style collapse and the foldback-signal strategies are queued only after a fit
   fails for capacity (F10.2 step 3). On a roomy part nothing fails, so the first plain fit is
   kept.
2. **The speed goal returns fits another goal dominates** in 20 runs (the same fmax with more
   macrocells: `acc16` on the 1508 52 against the area goal's 44 at 21.3 MHz; every counter one
   macrocell more). Causes: foldbacks on macrocells of their own (the hosting preference and its
   repair are `Options::density`, off for speed: 76 foldback-only macrocells), and each goal
   searching alone.
3. **The area goal is dominated by the density goal** in 23 runs (42 macrocells): it stops at
   the first fit and its two alternatives.
4. The ranking is lexicographic: density takes one macrocell for any slowdown (`acc16` on the
   1504: 40 at 12.7 MHz instead of 41 at 21.3), speed takes any number for any gain (`acc8`:
   33 macrocells at 43.5 MHz instead of 19 at 32.3).

### 1.4 History of the totals

| date | change | measured |
|---|---|---|
| 2026-11-24 | first Verilog flow | `counter64` 87 macrocells; corpus PROVEN |
| 2026-11-25 | word-level mapping, both mappings fitted | corpus 579 → 559 macrocells |
| 2026-11-29 | counted like the vendor; `Options::density` | default 487 against the vendor's 518, density 470 against 497 |
| 2026-11-29 | the cut mapper (E5) | benchmark: 31 of 61 better (area), 22 (density), none worse; corpus 477 against 509 |
| 2026-12-01 | order-independent search, foldback hosting repair | 31 of 140 better, none worse; the result no longer depends on Yosys's cell order |
| 2026-12-01 | this measurement | 3146 / 3086 / 3338 macrocells (area / density / speed); against the vendor 1914 to 2067 where both fit |

Each step so far improved the cover of the gates Yosys hands over, or the search. None changed
how arithmetic is built, which is where the remaining loss is.

## 2. An experiment: carry lookahead instead of a carry chain

(Scratch, not in the repository: a generator of the `.tt2` and its fits, in the worktree
`.worktrees/fitter-next/.scratch/cla/` while it exists.)

An 8-bit accumulator written by hand as a `.tt2` (`q_i.T = rx_i ⊕ c_i`, the carry `c_i` flat over
generate `q_j·rx_j` and propagate `P_k = q_k + rx_k`, the T function as a sum of products with
the complement's terms `N_k`), fitted with `atf15xx-tool fit` on the ATF1504AS-TQFP100:

| version | macrocells | fmax | check |
|---|---|---|---|
| the flow today, area / density | 19 / 18 | 32.3 MHz (3 levels) | PROVEN |
| the flow today, speed | 33 | 43.5 MHz (2 levels) | PROVEN |
| lookahead, `P_k` / `N_k` as macrocell nodes, no XOR | 37 | **55.6 MHz** (2 levels, at any width up to a block's inputs) | PROVEN |
| lookahead, `P_k` as foldbacks, sum through the XOR (estimate, not built) | 16–18 | **66.7 MHz** (1 level + a foldback, 15 ns) | — |

The foldback version could not be built: the fitter turned the FOLD nodes back into macrocell
nodes after "no free macrocell for a foldback expander". Block A had 16 free product terms for
13 foldbacks (80 in its macrocells, 64 in the sums), but most were on cascade helpers, which
`fold::host_foldbacks` never uses, and the
XOR decomposition skips cells that read foldbacks and functions of more than 12 signals
(`Design::find_xor_splits`). Both are fitter limits, not chip limits (F4.6a: a cascading
macrocell's PT1 can be a foldback).

The estimate: bit i needs i products for its carry and one XOR term; the first 5 bits fit their
own macrocell, each further 5 products take a helper, which an input register's macrocell can
be (its product terms are idle). A block offers 16 foldbacks and 40 inputs, so the lookahead is
flat up to about 16 bits per group; wider adders take one group-carry node per group (one more
level).

## 3. Proposals

Status (2026-12-02): A, D, E and F (added below) are done (logs 05 and 02). B is done in a
form with a propagate node per bit, which needs no fitter change (spec F9.14: `add16` 29.4 →
55.6 MHz), and in a form over foldback propagate terms (spec F9.15: denser and slower, e.g.
`acc16` 35 macrocells; not the T flip-flop form sketched in B below, which the chip cannot
do: a T flip-flop has no product term on its XOR, spec F2.8 row 6a). C needed nothing: the compares already are flat
over the XOR nodes. The metric is `macrocells × delay^e`,
e = 0.1 / 0.5 / 2 for density / area / speed. E became two general mechanisms: input registers
packed on every package, and lender compaction (one-product registers in helpers' macrocells). Section 1.3 item 1's cause was wrong: it is the package (pins per
block), not the strategies; see E.

Ordered by value for effort. Expected gains are for the designs of section 1; each needs its
measurement.

### A. Search policy (small; no new fitting technique)

1. **Run the capacity strategies without a capacity failure**: in the density scan always, and
   for the area goal as further alternatives when the first fit has overhead. Expected: the 16
   "larger part is worse" pairs disappear (area about −42 macrocells, density −29, fewer levels
   on the ATF1508AS fits). Cost: area build time (today 49 s for the set) moves towards
   density's; bound it by running them only when the fit has buried nodes or helpers.
2. **One search, three selections**: every goal ranks the same set of fits (the area goal's
   fits are candidates of the speed and density searches). Expected: the 20 dominated speed
   fits and the 23 dominated area fits disappear (speed −35 macrocells at equal fmax).
3. **Foldback hosting on logic for the speed goal too**, where it does not change the path
   delays (a host only moves its PT1 product to a free product term): −76 foldback-only
   macrocells in the speed runs.
4. **Exchange rates instead of lexicographic ranks** (a decision for the user): density accepts
   a slower fit only if it saves a set share of macrocells per share of fmax lost, speed accepts
   more macrocells only for a set gain. With the search of item 2 the Pareto front (macrocells
   against fmax) is known; it can also be printed, so the user picks the point.

### B. Arithmetic by carry lookahead with foldback propagate terms (large; the main gain)

For `$add`, `$sub`, `$alu` and the accumulator form (a register adding into itself), from the
word-level netlist:

* sum bit `s_i = x_i ⊕ c_i` through the macrocell's XOR (PT2), or as a T flip-flop for an
  accumulator (`T_i = b_i ⊕ c_i`);
* `c_i` flat over generate products and propagate signals, the propagate signals as foldbacks
  (an OR of two signals is one foldback product);
* groups of up to about 16 bits per block (16 foldbacks, 40 inputs); a group-carry node between
  groups;
* the cascade helpers on input registers' macrocells where there are any.

Needed in the fitter: (1) XOR decomposition for cells that read foldbacks and for wide
functions, given structurally instead of searched; (2) foldback hosting on cascade helpers, and
chain planning that leaves PT1 free where a block needs hosts (also removes the failure of
section 2); (3) the block assignment counting foldbacks (16 per block) next to UIM inputs.
Needed in the front end: the word-level lowering emits this form as one more candidate
(F10.1: the fitter ranks it against today's carry chain).

Expected: adders and accumulators from 4–30 MHz to 43–67 MHz (one level plus a foldback up to
16 bits, two up to 32), with no more macrocells than the area goal uses today (to be measured:
section 2's estimate). A middle step that needs only (1): propagate terms as macrocell nodes,
two levels at any width, about one macrocell per bit more.

### C. Compares by the same means (medium, after B)

`a < b` is a borrow chain: the same lookahead with generate `!a_i·b_i` and propagate
`a_i ≡ b_i`; equality is the product of the per-bit XNORs, each a product of two foldbacks.
Expected: one level plus a foldback up to 8 bits per block, two levels up to 16–24 bits (today
2–5 levels), and the overhead of 26–37 % towards 10–15 %.

### D. Speed: collapse along the critical path only (medium)

At -7 and -10 a cascade costs no time, so any function of up to 30 products and 40 inputs is one
level. Today the speed goal widens every sum (`max_products` 15–25 for the whole netlist), which
is why it pays up to 74 % more macrocells on arithmetic (`acc8`: 33 against 19). Proposal: after a fit, inline the buried
nodes on the critical path into their readers (duplicating a shared node where needed), refit,
and repeat while fmax rises and the macrocell exchange rate of A.4 holds. Also to examine: the
vendor's one-level `mux32` (100 MHz in 44 macrocells against our two levels).

### E. Density: cascade helpers on idle register macrocells by default (small to medium)

707 register macrocells have four or five idle product terms; about 60 cascade helpers outside
the purely combinational designs sit in macrocells of their own. The shared-helper placement
exists (F4.5 rule 7) but only in the cut mapper's strategies. Proposal: use it in every
strategy, and let the placement choose input pins so that a wide cell sits above an input
register. Expected: up to −60 macrocells on the set (2 %), more with B, whose chains need it.

### F. Large structures across logic blocks (the user, 2026-12-02; done)

A wide structure should hand one signal from block to block. Done as two general passes (spec
F9.8a, F4.2b): block-sized groups of register outputs for wide cells, read side by side, and
retiming of nodes that depend on registers only, which turns each group signal into a
register. `counter64`: 67 macrocells at 100 MHz (the chain: 65 at 55.6).

### Not proposed

* More search (seeds, time): measured, no gain.
* Turning existing buried nodes into foldbacks: measured, 3 candidates in 343.
* Parity trees: at their structural bound (a macrocell computes a 4-input XOR: `par16` needs 4
  nodes and has 4).
* The `rnd` designs' helpers: their sums have 6 products and no register to share with.

## 4. Suggested order

1. A.1–A.3 (days): removes the visible defects and gives every later step a sound baseline.
2. B (the fitter's prerequisites first, each useful alone: hosting on helpers, then XOR with
   foldbacks; then the lowering), measured on `acc*` and `add*`.
3. C, reusing B.
4. D and E, and A.4 once the user has set the exchange rates.

Every step: the RTL tests under the three goals before and after (no run worse by the rule of
`CLAUDE.md`), changed fits PROVEN, the silicon check for new fuse combinations (foldbacks on
cascade helpers, XOR with foldback inputs).
