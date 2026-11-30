# fitter-conformance: our fitter against the vendor's

**Derives:** how closely `fit1502/fit1504/fit1508` (atf15xx-fit) reproduce the vendor fitters: the
fraction of designs fitted to the identical fuse array, the regions where the others differ, and
whether those are functionally equivalent. It is the end-to-end check of everything the other
workflows derived (fuse map, pins, options, foldbacks), because one wrong fact shows up as a
mismatching fuse.

| script | compares |
|---|---|
| `verify_tt2.py` | every `.tt2` under the given paths: the vendor's `.jed` next to it (or a fresh vendor run with `--run-vendor`) against ours with the same arguments; `identical` / `bad-checksum` / `different` with the differing fuses by region; `--hashes FILE` also writes a hash of our JED (or our error) per design, a byte-level snapshot of our fitter to diff between two versions |
| `coverage.py` | `verify_tt2.py --json` results: of the designs the vendor fits, how many ours fits, and the ones it fails grouped by our error (the coverage goal: fit everything the vendor fits) |
| `vendor_oracle.sh` | the open Verilog flow's `.tt2` (`atf15xx-tool build --emit-tt2`) fitted by the vendor, for corpus runs: fit / macrocells / equivalence next to ours |

## Run

```
cargo build --release -p atf15xx-fit
python3 tools/fuzzers/fitter-conformance/verify_tt2.py --bin-dir $PWD/target/release .scratch/oracle/feat .scratch/oracle/ptcol2 .scratch/oracle/pinroles
docker/prjbureau/run.sh sh tools/fuzzers/fitter-conformance/vendor_oracle.sh .scratch/flow/corpus/<NAME-PART>
```

`--bin-dir` must be absolute (the comparison runs in a scratch directory).

## Results (2026-11-29): coverage

Corpora regenerated (`exp_feat`, `exp_ptcol2`, `exp_pinroles`, `exp_cascade`, 2026-11-29) and
compared (`verify_tt2.py --json`, then `coverage.py`): of the 10,316 designs the vendor fits, ours
fits all (ATF1502AS 1370/1370, ATF1504AS 3199/3199, ATF1508AS 5747/5747); 9,945 fuse-identical;
the non-identical ones checked against their `.tt2` (`tools/sim/check_design.py --no-vendor`): all
136 of `feat`/`ptcol2` and 20 random `pinroles` ones PROVEN.
Before the PQFP160 pin-110 fix (`../fitter-pins`), 3 pinroles designs failed. The Verilog corpus
(`tools/flow/corpus.py` + `vendor_oracle.sh`, `coverage.py --flow`): the vendor fits 35 of the 40
runs' `.tt2`, ours all 35 plus 4 more (cmpwide ×2, counter64 ×2). Macrocells, recounted the
same way for both (2026-11-29, `coverage.py --flow`: those holding a cell or with a PT on): ours
fewer on 7 runs, the same on 26, more on 2 (`spi` on the ATF1504AS 36 vs 32, `counter16` on the
ATF1502AS 17 vs 16), 498 vs 518 in total. The first count (never more, 486 vs 520) left our
cascade helpers out and took the vendor's own figure, which counts differently. After
`Options::density` (the same day; corpora rebuilt in `.scratch/flow/area` and `.scratch/flow/density`,
the vendor fitting the same `.tt2`): default builds 12 fewer, 23 the same, none worse (487 vs 518);
`--optimize density` builds 14 fewer, 21 the same, none more (470 vs 497); all PROVEN.
```
docker/yosys/run.sh python3 tools/flow/corpus.py --stage build --out /work/.scratch/flow/density -- --optimize density
docker/prjbureau/run.sh tools/fuzzers/fitter-conformance/vendor_oracle.sh $(ls -d .scratch/flow/density/*-*)
tools/sim/run.sh python3 tools/flow/corpus.py --stage check --out /work/.scratch/flow/density
python3 tools/fuzzers/fitter-conformance/coverage.py --flow .scratch/flow/density --density
```

## Results (2026-11-25)

Fuse-identical: `feat` 1502 1591/1615, 1504 2146/2153, 1508 1777/1915; `ptcol2` 246 / 1003 / 3522;
`pinroles` 180 / 876 / 856. User designs 8/8 golden-equivalent. Synthetic corpus byte-identical
rates 96.8 % / 98.0 % / 91.2 %; non-identical cases sampled are functionally equivalent (59/59,
`atf15xx-sim compare`). The user's designs: `tools/sim/run_designs.sh` (formal + simulation against
the `.tt2`). Worklog: `docs/worklog/02-fitter.md`.
