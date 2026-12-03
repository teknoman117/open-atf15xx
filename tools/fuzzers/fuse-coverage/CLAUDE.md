# fuse-coverage: supervising a run

Read `../common/CLAUDE.md` first.

* Prerequisites: a release build; the RTL tests' outputs under each goal; for the vendor set
  the vendor oracle's fits of them (wine: one job at a time, `pgrep -fa 'wine|ATMISP|fit15|drive.exe'`
  first); for the bench set a run of `tools/silicon/check.sh` with the bench connected.
* The bench set is every image under `.scratch/silicon` that an experiment passed with. Leave
  out images that are meant to fail (`--exclude patched`: the lender test's negative control)
  and anything left there by hand. Never count an image whose experiment failed or did not run.
* A combination marked `NEITHER` is a finding. Give it a bench experiment (a design in
  `tests/rtl` or `tools/silicon/designs`, a script in `tools/silicon/bench`, both run by
  `tools/silicon/check.sh`), or, only when it is a trivial case of a covered one, a line in
  `accepted.tsv` that says of which. Do not add to `covered.tsv` by hand.
* Never program a fuzzing or vendor-fitted fuse map; the bench images come from our tools and
  go through `tools/silicon/program.sh`.
* When the RTL tests fail with "feature combinations that no vendor fit and no bench image
  has": that is this audit doing its job. Do not regenerate `covered.tsv` to make it pass
  before the new combination has run on the bench.
* Record the run (counts per group, new experiments) in `docs/worklog/06-silicon.md`.
