# fuse-coverage: what vouches for each macrocell setting the fitter writes

## What it derives

For every macrocell feature combination in our fitter's fuse maps: whether a vendor-written
fuse map has it, whether an image that passed a bench experiment has it, or neither. A fit is
PROVEN against the model (spec F2.8); for a combination the vendor never writes and the bench
has never run, the model is the only evidence. That is how a T flip-flop with a product term
on its XOR was proven and wrong for eight days (spec F2.8 row 6a, log 06, 2026-12-02).

## Method

* `atf15xx-sim combos JED...` prints one signature per macrocell and group. A group is one
  circuit of the macrocell, so a signature is a setting of that circuit:

  | group | spec F2.8 rows | fuses and facts in the signature |
  |---|---|---|
  | `xor` | 6, 6a, 7 | `XorB`, `Pt2Mux`, `CasMux`, `Invert`, whether there is a sum, a PT2, and where the XOR's output goes (D, a combinatorial tap) |
  | `dq` | 8, 12 | `DMux`, `OMux`, `FbMux`, `XorB`, PT2, and `Storage` where a tap reads the register |
  | `clk` | 9, 10 | `Storage`, `Pt4Mux`, `Pt4Func`, `Gclk1`, `Gclk0`, PT4 |
  | `arap` | 11 | which of reset by PT3, reset by GCLR, preset by PT5 act |
  | `oe` | 13, 14 | off, a global network, or code 7 with what PT5 is; `OpenDrain`, `OMux` |
  | `fold` | 3 | what else a foldback host is: logic, `XorB`, `Pt2Mux`, `CasMux`, a fast input register, a cascade receiver |
  | `cas` | 5, lending side | what the macrocell whose sum goes to the cascade is itself |
  | `casin` | 5, receiving side | what the macrocell that receives a cascade is; and a macrocell beside one with `CasMux` = 1 whose sum is empty (a foldback host with the idle pattern: nothing arrives) |

* `coverage.py` runs it over three sets of fuse maps and prints, per group, the combinations of
  our fits that no vendor fit has, marked `bench` or `NEITHER`. A `NEITHER` needs a bench
  experiment, or a reason in `accepted.tsv`.
* `covered.tsv` is the result: every combination with evidence, and which. The RTL tests hold
  every fit against it (`atf15xx-tool/tests/rtl.rs`): a fitter change that writes a new
  combination fails there until the combination has its evidence.

Limits, to keep in mind when reading a `bench` mark:

* the groups are taken as independent circuits; a setting of one group together with a
  setting of another is not looked at;
* a bench image has the combination, and its experiment passed; how closely the experiment
  observes that macrocell depends on the experiment (`tools/silicon/README.md`);
* the vendor set is what is on disk: the vendor fitter's fits of our netlists (the RTL tests'
  `.tt2`, `../fitter-conformance/vendor_oracle.sh`) and the 95 recorded vectors. The feature
  corpus of `../fitter-macrocell` (17 193 fuse maps) is not kept; regenerate it to widen the set.

## Commands

```
cargo build --release
# our fits and the vendor's fits of the same netlists (wine, one job at a time)
cargo test --release -p atf15xx-tool --test rtl -- --ignored
sh tools/fuzzers/fitter-conformance/vendor_oracle.sh target/tmp/rtl/*-ATF*
# the bench images (the bench connected)
tools/silicon/check.sh
# the audit; --exclude leaves out the lender test's negative control (a deliberately broken image)
python3 tools/fuzzers/fuse-coverage/coverage.py --runs target/tmp/rtl target/tmp/rtl-density target/tmp/rtl-speed \
    --vendor atf15xx-fit/tests/vectors --bench .scratch/silicon --exclude patched \
    --write-covered tools/fuzzers/fuse-coverage/covered.tsv
```

## What is committed

`covered.tsv` (signatures and where each was seen: our own listing, no vendor text) and
`accepted.tsv`. The fuse maps stay in `.scratch/` and `target/`.

## Results (2026-12-05, later)

Four combinations more, with vendor evidence: three of the boundary designs of log 05 use
settings no fit had used (a latch with a product-term preset and a product-term latch
enable, a flip-flop with product-term reset and preset, a constant-0 output behind a
product-term enable: open drain). The vendor's fitter on the same netlists makes the same
settings. 130 covered, 0 without evidence over 189 RTL runs under three goals.

```
tools/fuzzers/fitter-conformance/vendor_oracle.sh RUN-DIRS      # the vendor's fits of our netlists
python3 tools/fuzzers/fuse-coverage/coverage.py --ours ... --vendor-runs ... --write-covered FILE
```

## Results (2026-12-05)

One combination more with bench evidence: a cascade receiver with no product term of its own
in the sum and none on the XOR (`vtri`, `tools/silicon/bench/exp_vtri.py`). 126 covered, 0
without evidence over the 176 RTL runs under three goals (log 06).

## Results (2026-12-02)

483 fits of ours (the 163 RTL runs under three goals), 2435 vendor fits, 39 bench images:

| group | combinations in our fits | in no vendor fit | of those in no bench image |
|---|---|---|---|
| `xor` | 21 | 6 | 0 |
| `dq` | 10 | 2 | 0 |
| `clk` | 8 | 0 | 0 |
| `arap` | 6 | 0 | 0 |
| `oe` | 12 | 1 | 0 |
| `fold` | 6 | 3 | 0 |
| `cas` | 10 | 7 | 0 |
| `casin` | 8 | 3 | 1 (accepted) |

The first run of the audit, with the bench as it was, found these with neither. Each got an
experiment, and all passed:

| combination | macrocells in our fits | experiment |
|---|---|---|
| a lender's register: `Pt2Mux` = `CasMux` = 1, the register loads `pt2 ⊕ Invert` (two settings of `Invert`) | 238 | `bench/exp_txor.py`, the D flip-flop half: all 8 settings of `Pt2Mux`/`CasMux`/`Invert` |
| a foldback host that is a fast input register | 237 | `tests/rtl/vaccr.v`, `bench/exp_vaccr.py` |
| an input register in the middle of a cascade chain | 116 | `designs/chain.tt2`, `bench/exp_chain.py` |
| a lender in the middle of a cascade chain | 23 | the same |
| an XOR cell that receives a cascade | 226 | `chain.tt2` fitted with `xor_split`, `bench/exp_chain.py chainx` |
| an XOR cell whose sum is the cascade alone | 33 | accepted (`accepted.tsv`) |

The listing was sharpened once, the same day: the gate failed five fits of the adders with
flat group carries for "a foldback host that uses the XOR term and receives a cascade". The
neighbour below was a foldback-only host with the idle pattern (`CasMux` = 1, PT1 the
foldback, an empty sum): nothing arrives from it, and the vendor's fits have the same
neighbours (84 macrocells). `casin` now tells a cascade from that; `dq` no longer names the
storage element's kind where nothing reads it.

The vendor fits have no macrocell with `Pt2Mux` = 1 at all in this set (the vendor's XOR
synthesis is off by default); every XOR setting of ours rests on the bench.
