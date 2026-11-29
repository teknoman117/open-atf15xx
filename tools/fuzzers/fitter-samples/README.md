# fitter-samples: the vendor's CUPL sample designs as a coverage corpus

**Derives:** whether our fitter fits every design the vendor fitter fits, on designs we did not
write: the CUPL sample designs that ship with WinCUPL (`Examples/`, generic PALs/GALs, ATV and
ATF15xx designs), retargeted to the ATF1502AS, ATF1504AS and ATF1508AS. The coverage goal (fit
everything the vendor fits, with an equivalent or better result) is measured on them.

**Method:** `run_samples.py` reads each `*.PLD` of the install in place, replaces its `Device`
line with each target (`f1502plcc44`, `f1504plcc44`, `f1508plcc84`, `f1504tqfp100`,
`f1508tqfp100`), removes pin and node numbers so the fitter places every signal, compiles it with
CUPL (`cupl.exe -uabm2`) and fits it with the vendor fitter (default options). Cases CUPL refuses
(features of other device families) are recorded as `cupl-failed`; cases the vendor cannot fit as
`vendor-failed`. Then `../fitter-conformance/verify_tt2.py` fits every vendor-fitted case with our
fitter and compares, and `../fitter-conformance/coverage.py` lists the ones ours fails;
`tools/sim/check_design.py` proves the fitted ones against their `.tt2`.

| script | does | writes (`.scratch/`) |
|---|---|---|
| `run_samples.py [--only NAME ...] [--devices D ...]` | retarget, CUPL, vendor fit | `oracle/samples/<name>_<device>/`, `oracle/samples/summary.json` |

Nothing of this is committed: the samples and everything CUPL and the fitter write from them are
vendor material.

## Run

```
python3 tools/fuzzers/fitter-samples/run_samples.py
cargo build --release -p atf15xx-fit
python3 tools/fuzzers/fitter-conformance/verify_tt2.py --bin-dir $PWD/target/release --json .scratch/samples.json .scratch/oracle/samples
python3 tools/fuzzers/fitter-conformance/coverage.py .scratch/samples.json
```

## Results (2026-11-29, first run)

42 samples × 5 devices = 205 cases (`--workers 4`, a few minutes): the vendor fits 154, fails 36,
CUPL refuses 15 (constructs of other device families). Ours fits 102 of the 154 (1502 18/26,
1504 40/60, 1508 44/68). The 52 gaps, by cause: an output suffix `.P` we do not read (gcount,
gcount_0, join2500, t885, t885_0, mtrafsig, cnt10, control, ex375: 34 cases); no free macrocell
(lookup's foldback expander, led32ser on the 1502); UIM routing (pwm8x4 on 1504/1508); "signal has
no feedback" (roulette). Being closed on branch `coverage` (`docs/worklog/02-fitter.md`).
