# 09 — File formats: `.tt2` crate and the configuration model

## Status

**2026-11-29.** Both parts are done.
* `.tt2` is its own crate, `atf15xx-tt2`, with a normative spec (F3 rewritten). The reader keeps
  everything, and the canonical writer reproduces CUPL's files byte for byte. `atf15xx-fit`
  uses only this crate.
* The device configuration has a model and a text form (new spec part C1–C3,
  `docs/architecture/config/`), in `atf15xx-arch` (`config`, `fuses`, `jedec`). Every fuse is a
  named field, the model is lossless both ways, and the TOML text lists what differs from the
  vendor's empty-design image. It is lowered to fuses and to JEDEC, and `atf15xx-tool config
  show|build|diff` is the command line. The fitter's fuse assembly now writes a `Config`.
* One `Fuses` type and one JEDEC reader and writer (`atf15xx_arch`), re-exported by fit and sim.
* Every fit is unchanged: 106 of 106 designs give identical results after each step.

Next: the handoff's next steps (§8).

## Scope and ownership

* Crate `atf15xx-tt2/` (library, CLI `atf15xx-tt2`, tests).
* `atf15xx-arch/src/{config/, fuses.rs, jedec.rs}`, `atf15xx-arch/tests/config_roundtrip.rs`,
  `atf15xx-tool/src/cli_config.rs`; spec `docs/architecture/config/` (C1–C3).
* The fitter's fuse assembly (`atf15xx-fit/src/fit/encode.rs`) as a user of the model.
* Spec `docs/architecture/fitter/03-tt2-format.md` (F3).
* The `.tt2` reading and writing in `atf15xx-fit` (`netlist::Design::from_pla`, `tt2out`).

## Results

* **Round trip, CUPL files.** `atf15xx-tt2 check ~/Projects/pld/cpld/*/*.tt2` gives "0 error(s),
  0 warning(s); canonical" for all 5 files CUPL 5.0a wrote for the user's designs: the canonical
  writer reproduces each one byte for byte. The files are referenced, not copied.
* **Round trip, committed vectors.** All 95 `.tt2` in `atf15xx-fit/tests/vectors/` are canonical,
  checked by the test `atf15xx-tt2/tests/vectors.rs`. The 6 hand-written designs in
  `tools/silicon/designs/` are read correctly but are not canonical: they differ only in spacing.
* **No fit changed.** `.scratch/tt2reg/run.sh` fits each of the 106 `.tt2` (95 vectors, 6 silicon
  designs, 5 user designs) with the baseline build (commit 7fec350, `.scratch/target-base`) and
  the new one, then compares the JED, `.pin`, `.map.json` and `.fit` (minus the command-line
  line) and the messages. 106 of 106 are identical. 104 fit; `motioncontroller` (unfinished) and
  `input` (pin 13 is a JTAG pin without `--no-jtag`) fail the same way in both builds.
* `cargo test --release --workspace`: 78 passed, 0 failed (2026-11-29; 64 before; plus 8 in
  `atf15xx-tt2`, 6 in `atf15xx-arch` for the configuration; the fit/sim JED tests now run on the
  moved reader and writer).
* **Configuration round trip.** For every committed JED the reader accepts (the 95 fitter
  vectors, the ATMISP vectors that are valid JESD3), fuses → `Config` → fuses, `Config` → text →
  `Config` (canonical and full listing) and fuses → JEDEC → fuses are identities
  (`cargo test --release -p atf15xx-arch --test config_roundtrip`).
* **Spec tables = code.** The field tables of C1.3/C1.5 are checked against `MC_FIELDS` and
  `GLOBAL_FIELDS` (`model::tests::spec_tables_match`), and the fields partition the 24 macrocell
  bits and the 36 global bits (`fields_partition_the_bits`).
* **The fitter writes through the model.** `encode.rs` builds a `Config` (`set_uim`, `set_goe`,
  `set_cfg`, `Macrocell::set`, `Pt::from_lits`) and lowers it with `to_fuses`. The 106-design
  comparison (`.scratch/tt2reg/run.sh`, baseline 7fec350) gives 106 of 106 identical; the debug
  build of the conformance and cascade tests passes (it asserts that all 24 bits of every
  macrocell are decided).
* **Commands.** `atf15xx-tool config show X.jed [-d DEVICE]` prints the text,
  `config build X.cfg.toml -o X.jed` lowers it, `config diff A B` lists differing fields (e.g. the
  16 fields that separate the T flip-flop vector `ft1508_tff_6` from the constant-1 vector
  `ft1508_vcc_6`).

## Evidence levels

* Canonical layout = CUPL's: *oracle-verified* on the 5 CUPL files (above).
* The vendor fitters accept the layout without the comment lines: *oracle-verified* (all
  `tools/fuzzers/` experiments use `tt2gen.py`'s files, which are in canonical layout).
* F3.5 rules: they encode what our fitter needs. Which of them the vendor fitter also enforces is
  *inferred* (not fuzzed; to confirm: a `tools/fuzzers/` workflow that feeds rule-breaking files
  to `fit150x`).

## Decisions

* **2026-11-29: the configuration lives in `atf15xx-arch`** (user's suggestion, after a first
  draft as a separate crate `atf15xx-config`). The architecture crate already holds the fuse map
  and `decode`; the model is the device's configuration, and keeping it there lets `decode` build
  on it later. Cost: `atf15xx-arch` gains `jedec`, `thiserror` and `toml`. Its command line goes
  into `atf15xx-tool` (`config …`), so the library has no `clap`.
* **2026-11-29: raw storage, named fields.** `Config` stores each fuse group raw (PT masks, the
  24 bits, selector fields, the configuration word) and names it through one table per kind
  (`MC_FIELDS`, `GLOBAL_FIELDS`: key, bits, value names, default, meaning). Lossless by
  construction; the text writer, reader, diff, spec tables and their test all come from the same
  table. The functional reading of combinations stays in `decode` (F2.8).
* **2026-11-29: TOML.** A standard format (editors, Python `tomllib`, Rust `toml` 1.2), so
  scripts can read configurations without our code. The canonical writer is ours (fixed order,
  comments naming pins and routed signals); the reader is the `toml` crate.
* **2026-11-29: defaults = the vendor's empty-design image** (F2.3.3, F2.6), so a configuration
  lists only what a design uses; `--all` lists every field.
* **2026-11-29: `thiserror` in libraries, `anyhow` in binaries** (user's question). Library
  errors are typed (`JedError`, `TextError`, `ParseError`); the command lines carry context with
  `anyhow`. `atf15xx-sim`'s library still returns `anyhow::Result` (crate hygiene, Open issues).

* **2026-11-29: a separate crate, not a module of `atf15xx-fit`.** The format is useful without
  the fitter (checking and reformatting files, other front ends, the vendor oracle wrappers). It
  depends only on `thiserror` and `clap`.
* **2026-11-29: a lossless model.** Header lines are kept in order, comments included, so a
  CUPL file can be rewritten unchanged. Labels and cubes are typed (`Label`, `Suffix`, `Role`,
  `Bit`). The writer normalises only what CUPL itself never varies: spacing, upper-case suffixes,
  `-` for don't-care, counts computed from the contents.
* **2026-11-29: stricter reading.** The old reader ignored wrong `.p` and `#$ PINS` counts,
  declarations without a sign, unknown directives and a missing `.e`. The new one rejects them,
  naming the line. `Design::from_pla` now refuses files with F3.5 errors (e.g. `.Q` of a signal
  without storage, a latch with `.C`) instead of fitting something undefined. No file in the
  corpus is affected.
* **2026-11-29: `tt2out` input columns** keep the order of their label text (as before), so the
  `.tt2` files given to the vendor oracle keep their column order.

## Journal

* **2026-12-03** — **`atf15xx-sim`'s library errors typed** (crate hygiene,
  `docs/plan/open-source.md` §5): `atf15xx_sim::Error` (`thiserror`: I/O, JEDEC, JSON,
  unknown device, family mismatch, invalid argument) and `atf15xx_sim::Result` replace
  `anyhow` in `lib.rs`, `info.rs` and `timing::names_from_map`; the binary keeps `anyhow` for
  its context. Causes from other libraries are the error's `source`, not repeated in its
  message (`reading /nonexistent.jed: No such file or directory (os error 2)`, once).

* **2026-12-03** — **Product terms by signal name** (spec C2.2): on input a PT literal may
  name its source (`pt1 = "!MC2.pad & MC12.fb"`); the reader routes it through the block's
  UIM once the whole document is read: a mux that selects it already, else an unused mux
  chosen by a bipartite matching, so a literal taken first cannot leave a later one without a
  mux (a test builds that case from the ATF1504AS UIM table: greedy would fail, the matching
  routes both). The canonical form stays by mux; `config show` gives the routing back.
  ```
  atf15xx-tool config build named.cfg.toml -o named.jed
  atf15xx-tool config show named.jed -d ATF1504AS-PLCC44
  ```

* **2026-12-03** — **What each macrocell does, in the text form** (spec C2.1, the summary in
  each `[mc.<n>]` comment): `decode::MacrocellConfig::summary` from the decoded fuses, e.g.
  `[mc.8]  # block A, local 7, pin 7: D flip-flop (GCLK1), pin Q on, feedback x`. Writing it
  showed the spec's own example wrong: its flip-flop on GCLK1 left `pt4_func` at the default
  `clock`, which with PT4 in the sum ties the clock high (F2.8 rule 10); the example now has
  `pt4_func = "ce"`, as the fitter writes it, and was checked by `config build` and `config
  show -d ATF1504AS-PLCC44`.

* **2026-12-03** (branch `fitter-next`; the user: the still open issues) — **ATMISP reads our
  JEDEC layout** (spec C3.1, until now inferred). The fitter's JEDs of eight RTL test runs
  (the dev image's runs of that day; ATF1502AS-PLCC44, ATF1504AS-PLCC44 and -TQFP100,
  ATF1508AS-PLCC84 and -TQFP100) through ATMISP 7.3 under wine, program/verify and Load
  JEDEC each, against `atf15xx-tool` on the same files: 16 of 16 MATCH (SVF byte for byte,
  Load JEDEC fuse for fuse). The driver `drive.exe` was rebuilt for the prefix
  (`--build-driver`).
  ```
  python3 tools/fuzzers/atmisp-svf/verify_jeds.py --build-driver --instr pv,load --work .scratch/verify-jeds RUN/*.jed
  ```

* **2026-11-29** — Configuration model. First drafted as a crate `atf15xx-config`; moved into
  `atf15xx-arch` at the user's suggestion before it was committed. The `Fuses` type of fit and sim
  and the JEDEC reader/writer moved into `atf15xx-arch` (fit's `jed` and sim's `parse_jed*`
  re-export them; error messages unchanged). The fitter's `encode.rs` was ported to the model.
  The C2 example in the spec was checked by building it and showing the JED again: its first
  description put MC8 on pin 11 and called MC2's pad its clock; corrected (pin 7; the pad is D).

* **2026-11-29** — Surveyed the 5 CUPL files. The header order is CUPL's (TOOL, comments,
  TITLE, PROPERTY…, MODULE, JEDECFILE, DEVICE, PINS, NODES). The spacing is fixed per key (two
  spaces after TITLE/MODULE/JEDECFILE/DEVICE/PINS, one after TOOL/PROPERTY/NODES), every
  declaration and label is followed by one space, `.ilb` has two spaces and `.ob` three, and
  lines end in CRLF. The crate and the CLI were built on that. The fitter's `Pla` was replaced by
  `atf15xx_tt2::Tt2` in `from_pla`, `fit`, the `fit150x`/`atf15xx-fit` CLIs, `fit-partition-bound`
  and the tests; `tt2out` now builds a `Tt2` (`tt2out::build`).

## Open issues

* ~~Text names for PT literals are by UIM mux (`uim5`); a source-named input form~~: done
  2026-12-03 (spec C2.2; journal).
* ~~A one-line functional summary per macrocell (from `decode`) in the text form's
  comments~~: done 2026-12-03 (spec C2.1; journal).
* ~~That ATMISP reads our JED layout is inferred (C3.1)~~: confirmed 2026-12-03, 16 of 16
  cases (`verify_jeds.py --instr pv,load` on eight fits of the RTL tests, three families;
  journal).
* Crate hygiene (`docs/plan/open-source.md` §5): ~~`atf15xx-sim`'s library returns
  `anyhow::Result`~~ (a typed `atf15xx_sim::Error` since 2026-12-03; journal); `jedec` 0.1.0
  mis-reads default-only files (worked around in `atf15xx_arch::jedec::read_bytes`); fixing
  it upstream needs the user's go-ahead.

* Which F3.5 rules the vendor fitter enforces (see Evidence levels).
* Suffixes CUPL may write for other devices or features (`.SP`, `.SR`, `.IO`, …) are read as
  `Suffix::Other` and rejected; none appears in the files seen.

## Artifacts

* `atf15xx-arch/src/config/` (model, text), `fuses.rs`, `jedec.rs`; `docs/architecture/config/`.

* `atf15xx-tt2/` (crate), `docs/architecture/fitter/03-tt2-format.md` (spec).
* `.scratch/tt2reg/run.sh` (local, git-ignored): the old-vs-new fit comparison over every `.tt2`.
