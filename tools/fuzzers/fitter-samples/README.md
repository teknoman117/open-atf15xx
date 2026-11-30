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

## Results (2026-11-29, after the fixes)

Ours fits 153 of the 154 vendor-fitted cases (1502 25/26, 1504 60/60, 1508 68/68). What it took
(spec F3.4, F4.3): reading `.P` (synchronous preset) and `.dfb` (register feedback), which the
vendor itself mis-fits as extra pins (vendor defect, F3.4); keeping a node that reads itself
(roulette); honouring `FOLD` (foldback nodes) and `SOFT_BUFFER` (kept nodes); and, only after a
failing fit, foldbacks off (lookup), logic doubling on, and floating outputs spread by fan-in
(pwm8x4). The one left, led32ser on the ATF1502AS, the vendor fits only through its defect #1
(feedback through the pin while the OE is off): its JED fails equivalence against the `.tt2`
(counterexample: the outputs' stored values lost while Blank = 0); ours refuses it.

Equivalence of the 153 (`tools/sim/check_design.py --no-vendor --budget 60`): **131 PROVEN**.
The other 22: ex375 ×3 BOUNDED 14–15 (simulation PASS). latchsyn ×5, led32ser ×4, pwm8x4 ×4 and
roulette ×3 store state in combinational loops (latches built from logic, through pins or a gate
reading itself); the formal model has no memory for such a loop and FAILs at once, for the
vendor's JEDs exactly as for ours, while simulation (4000 steps) passes for every one (pwm8x4 on
the 1504 TQFP100: SIMULATED 4000 steps, its formal step crashed in Yosys). atf8255n ×3, a bus
peripheral whose data bus feeds back through latches: under the bus assumption (not ALE with RD)
the two 1508 cases pass simulation, the 1504 PLCC44 one oscillates, as the vendor's JED does.
