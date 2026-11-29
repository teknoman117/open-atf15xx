# fitter-samples: supervising a run

Read `../common/CLAUDE.md` first.

* One wine job (CUPL and the fitter run serially): check `pgrep -fa 'wine|ATMISP|fit15|drive.exe'`
  first. About 40 samples × 5 devices, a few seconds each.
* The samples are vendor files: read them in place, never copy them (or anything CUPL or the
  fitter writes from them) into the repository. Results stay in `.scratch/oracle/samples/`.
* A case the vendor fits and ours does not is the finding: reproduce it with our fitter
  (`atf15xx-fit DESIGN.tt2 -d DEVICE`) and record it in `docs/worklog/02-fitter.md`.
* A case ours fits must be proven against its `.tt2` before its result is reported
  (`tools/sim/check_design.py DIR/NAME --no-vendor --budget 60`).
