# CLAUDE.md: rules for every session and agent in this repository

## Orientation

open-atf150x is an open toolchain for the Microchip/Atmel ATF1502/1504/1508 CPLDs:
Verilog → Yosys → our fitter → `.jed` → SVF → JTAG, with the vendor tools used only as oracles.
- Start at `docs/worklog/00-project.md` (state, whole flow, where things are, environment,
  checks). What is open or next: the **Open issues** of each work log. There is no handoff
  document (the user, 2026-12-01).
- Spec: `docs/architecture/`. Work logs: `docs/worklog/` (conventions in its `README.md`).
- Tools index: `tools/README.md`. Example designs: `examples/`.

## Common commands

```
git submodule update --init           # external/prjbureau (atf15xx-arch generates its tables from it)
cargo build --release
cargo test --release --workspace
target/release/atf15xx-tool build design.v -d ATF1504AS-PLCC44 [-c design.acf] -o out/
python3 tools/sim/equiv.py out/design.jed --device P1504C44 --verilog design.v --top design \
    --fit out/design.fit --budget 60
cargo test --release -p atf15xx-tool --test rtl -- --ignored   # the RTL test designs (tests/rtl/README.md)
docker build -t open-atf150x .        # the toolchain (pinned Yosys 0.71, the plugin, OpenOCD)
docker build --target dev -t open-atf150x-dev .   # + Rust, Verilator, iverilog, wine: the checks
```

## Black box only

- Every fact about the parts comes from what the vendor programs (ATMISP 7.3, the WinCUPL fitters
  `fit1502`/`fit1504`/`fit1508`) write for inputs we generate. Never look inside the vendor binaries.
- Every derived fact has its own workflow directory `tools/fuzzers/<workflow>/` with its scripts, a
  `README.md` (what it derives, method, commands, results) and a `CLAUDE.md` (supervision rules),
  so others can reproduce it. Shared wrappers go in `tools/fuzzers/common/`; follow its `CLAUDE.md`.
- Fuzzing results go to `.scratch/` unless the workflow's README says what is committed.

## Vendor material and user data

- Never commit vendor files: Microchip sample designs, vendor programs or libraries (`atmel.std`),
  vendor-written JEDEC/SVF/report text. The only exception is the recorded test vectors already in
  the repository (ATMISP Load JEDEC rewritten in our own layout).
- Use the user's own designs (outside the repo) by reference only; copy one into the repo only with
  the user's agreement.

## prjbureau

- prjbureau data enters only through `atf15xx-arch`'s build script (`atf15xx-arch/build/`), which
  generates Rust statics from the pinned submodule `external/prjbureau` (branch `atf1508as` of the
  user's fork) and from `atf15xx-arch/data/`. No run-time parsing of JSON tables or BSDL files; no
  prjbureau assets (or JSON copies of them) stored in this repository. Scripts that need the tables
  ask the Rust tools for them (e.g. `atf15xx-sim device`); never commit a JSON export.
- prjbureau changes go on branches of the user's fork, checked out as worktrees in
  `.worktrees/prjbureau/<branch>`; keep `docs/prjbureau/branches.md` current. There must be no
  `patches/` directory.
- Pushing to the user's fork is allowed. Contacting or pushing upstream (whitequark/prjbureau,
  OpenOCD) needs the user's explicit go-ahead.

## Fitter (the user's guidance)

- The goal is to fit every design the vendor fitter can fit (2026-11-29). Our output need not be
  identical to the vendor's, only equivalent (proven) and equal or better: more macrocells only
  with a higher fmax; under `--optimize density` never more.
- The user must be able to maximise performance (`--optimize speed`) or density
  (`--optimize density`). Designs that will never fit should fail fast.
- Revisit algorithmic choices for computational efficiency; avoid runtimes over 30 s where
  possible; use multiple cores only where it measurably wins. When changing a library, add a
  regression test.
- A build is deterministic (the user, 2026-12-02): rerunning the fitter never gives a different
  result unless the fitter program has changed. No clock, machine load, thread count or hash
  order in any decision; a time limit only when the user asks for one (`--fit-time`). Check
  with `tools/flow/rtl_compare.py --same A B` on two builds of the RTL tests.

## Spec first

- `docs/architecture/` is normative and precise enough to implement from. Change the spec with the
  code, and name the chapter/section in the work log.
- Every claim states how it is known: *oracle-verified* (corpus named), *labelled* (vendor's own
  labels, file named), *external* (datasheet/prjbureau, cited) or *inferred* (say what would confirm it).

## Code

- Run `cargo fmt --all` after every set of Rust changes (config: `rustfmt.toml`), before building,
  testing and committing.
- Rust. Use widely used upstream crates (clap, chrono, serde/serde_json, flate2, …) instead of
  hand-rolled code or libc FFI; check the current version before adding one.
- Workspace crates (top-level directories, one version for all: `[workspace.package]` of the
  root `Cargo.toml`, the last release tag's; licence ISC): `atf15xx-arch`,
  `atf15xx-tt2`, `atf15xx-fit`, `atf15xx-yosys`, `atf15xx-sim`, `atf15xx-tool`. Shared and internal
  dependencies go in `[workspace.dependencies]` of the root `Cargo.toml`.
- OpenOCD is used only as a separate process (its Tcl RPC server), never linked (it is GPL).
- Test designs (`tests/rtl`): one Verilog file per design. A variant of a design (a fixed pinout)
  is another constraints file for the same source, never a copy of the source (the user,
  2026-12-02): `NAME.acf` without pins, `NAME_pinned.acf` with them.

## External toolchains

- The host's toolchains build and check everything (the user, 2026-11-30): on this machine
  Yosys 0.69 and Verilator 5.052 (no iverilog: `equiv.py` then simulates with Verilator). Builds
  and docs must not presume Docker.
- Docker is for convenience and automation, with pinned versions (record versions and commits in
  the Dockerfile and the work log), through `docker build` and `docker run`, never wrapper
  scripts (the old ones were retired 2026-11-30). One root `Dockerfile`: the default target is the
  toolchain (Yosys 0.71 with the plugin, the tools, OpenOCD); target `dev` adds Rust, Verilator
  5.054, iverilog, z3, boolector, prjbureau's Python packages and wine (vendor fitters mounted at
  `/vendor`); run it with the checkout at `/work`. Results recorded so far (regression baselines,
  corpora) come from the pinned Yosys 0.71: compare with the same version (the dev image).
- Scripts call the tools from the `PATH` (Rust tools through `$CARGO_TARGET_DIR`, default
  `target/`), so they run unchanged on the host and in the dev image.

## Documentation

- Keep the matching `docs/worklog/NN-*.md` current while working, per `docs/worklog/README.md`
  (dated Status, scope, results with reproduce commands, evidence levels, decisions, journal incl.
  dead ends, open issues, artifacts), and commit it in the same commit as the work.
- Update `docs/STORY.md` (narrative for a blog post: what was tried, surprises, mistakes, numbers)
  at each milestone.
- Record what is left open or next as **Open issues** in the matching work log (project-level
  ones in `00-project.md`), in the same commit; keep each log's Status current. Every tool has
  usage docs.
- Dates are absolute (YYYY-MM-DD).

## Git

- Always work on a branch in a worktree (`git worktree add .worktrees/<topic> -b <topic>`), never
  directly on `main`. Commit there after each milestone, with an informative message (what and
  why). Merge onto `main` only by fast-forward (`git merge --ff-only <topic>`), when the work is
  done and regression-clean (the user's instruction, 2026-11-29).
- Stage with explicit pathspecs (`git add <paths>`), only files you own; never `git add -A` or
  `git add .`. Other sessions may be editing other parts of the tree.
- Do NOT add a `Co-Authored-By` trailer (the user's instruction).
- Remote `origin` is github.com/teknoman117/open-atf15xx (public). Push, force-push, tag or rewrite
  history only when the user asks.
- History before the first public commit (f6e9240, 2026-11-25) is on the local branch `pre`;
  never push it.
- Scratch work goes in the git-ignored `.scratch/`; worktrees in `.worktrees/`. A fresh clone must
  build and pass the tests. In a new worktree run `git submodule update --init` (a symlink to the
  main checkout's `external/prjbureau` is refused by git).

## Verification

- Time-bound every check (e.g. `equiv.py --budget`); no unbounded proofs.
- Report guarantee levels honestly, exactly as `tools/sim/equiv.py` states them: PROVEN,
  BOUNDED n, SIMULATED n cycles + k injections, FAIL. Never round BOUNDED or SIMULATED up to PROVEN.
- Report failures with their output; don't hide or retry them away silently.

## Hardware bench and wine

- Bench: ATF1508AS breakout + FT232H + Arduino Uno (`tools/silicon/README.md`).
- Never program an image that disables JTAG (anything built with `jtag off`; JED special bit 1 = 0):
  recovery needs 12 V on OE1. Use `tools/silicon/program.sh`, which refuses such images. The
  user-facing `atf15xx-tool program` only warns (by design: designs may need those pins), so check
  the image (`atf15xx-tool jtag-guard --jed X.jed`, or `tools/silicon/jtag_guard.py`) before programming with it.
- Never program fuzzing JEDEC files into a device.
- Only one wine job at a time per prefix: check `pgrep -fa 'wine|ATMISP|fit15|drive.exe'` first.

## Privacy

- Never put the user's email or personal details into requests to outside services.
- Don't add absolute local paths (e.g. `/home/<user>/...`) to committed files; use repo-relative
  paths or `~`/`$HOME`.

## Agents

- Don't start subagents unless the user asks. Any agent that is started follows this file.
