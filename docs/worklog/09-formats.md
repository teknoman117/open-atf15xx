# 09 — File formats: `.tt2` crate and the configuration model

## Status

**2026-11-29.** `.tt2` is now its own crate, `atf15xx-tt2`, with a normative spec (F3 rewritten).
The reader keeps everything, and the canonical writer reproduces CUPL's files byte for byte.
`atf15xx-fit` uses only this crate: the old `atf15xx_fit::tt2` module is removed. Every fit is
unchanged: 106 of 106 designs give identical results. Next: the human-readable configuration
model and its lowering to fuses and JEDEC.

## Scope and ownership

* Crate `atf15xx-tt2/` (library, CLI `atf15xx-tt2`, tests).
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
* `cargo test --release --workspace`: 72 passed, 0 failed (2026-11-29; 64 before, plus 8 in
  `atf15xx-tt2`).

## Evidence levels

* Canonical layout = CUPL's: *oracle-verified* on the 5 CUPL files (above).
* The vendor fitters accept the layout without the comment lines: *oracle-verified* (all
  `tools/fuzzers/` experiments use `tt2gen.py`'s files, which are in canonical layout).
* F3.5 rules: they encode what our fitter needs. Which of them the vendor fitter also enforces is
  *inferred* (not fuzzed; to confirm: a `tools/fuzzers/` workflow that feeds rule-breaking files
  to `fit150x`).

## Decisions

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

* **2026-11-29** — Surveyed the 5 CUPL files. The header order is CUPL's (TOOL, comments,
  TITLE, PROPERTY…, MODULE, JEDECFILE, DEVICE, PINS, NODES). The spacing is fixed per key (two
  spaces after TITLE/MODULE/JEDECFILE/DEVICE/PINS, one after TOOL/PROPERTY/NODES), every
  declaration and label is followed by one space, `.ilb` has two spaces and `.ob` three, and
  lines end in CRLF. The crate and the CLI were built on that. The fitter's `Pla` was replaced by
  `atf15xx_tt2::Tt2` in `from_pla`, `fit`, the `fit150x`/`atf15xx-fit` CLIs, `fit-partition-bound`
  and the tests; `tt2out` now builds a `Tt2` (`tt2out::build`).

## Open issues

* Which F3.5 rules the vendor fitter enforces (see Evidence levels).
* Suffixes CUPL may write for other devices or features (`.SP`, `.SR`, `.IO`, …) are read as
  `Suffix::Other` and rejected; none appears in the files seen.

## Artifacts

* `atf15xx-tt2/` (crate), `docs/architecture/fitter/03-tt2-format.md` (spec).
* `.scratch/tt2reg/run.sh` (local, git-ignored): the old-vs-new fit comparison over every `.tt2`.
