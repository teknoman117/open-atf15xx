# Fitter specification: `.tt2` → `.jed` for ATF1502AS / ATF1504AS / ATF1508AS

This part of the specification covers what happens *before* ATMISP: the Atmel fitters
(`fit1502.exe`, `fit1504.exe`, `fit1508.exe`, WinCUPL 5.0a, version 1.8.7.8) that place a CUPL
`.tt2` netlist into a device and write the JEDEC file. With [§5 fuse maps](../atmisp/05-fuse-maps.md) and
[§6 SVF writer](../atmisp/06-svf-writer.md) it gives the complete chain `.tt2 → .jed → .svf`.

| # | Document | Contents |
|---|---|---|
| F1 | [01-chip-architecture.md](01-chip-architecture.md) | blocks, macrocells, PTs, UIM, globals; pin / node / buried-node numbering; per-package pin tables |
| F2 | [02-fuse-map.md](02-fuse-map.md) | every JEDEC fuse: PT array, macrocell bits, UIM, global OE, configuration; evidence levels |
| F3 | [03-tt2-format.md](03-tt2-format.md) | the `.tt2` format: grammar, suffix semantics, semantic rules, canonical layout (crate `atf15xx-tt2`) |
| F4 | [04-fitter-algorithm.md](04-fitter-algorithm.md) | netlist IR, vendor transformations, PT allocation, globals, placement, routing |
| F5 | [05-vendor-outputs.md](05-vendor-outputs.md) | exact `.jed` format; `.fit`/`.pin`/`.io`/`.tt3` |
| F6 | [06-conformance.md](06-conformance.md) | oracle, experiments, `verify_tt2.py` harness, match rates |
| F7 | [07-yosys-flow.md](07-yosys-flow.md) | Verilog → ATF15xx flow and prior art |
| F8 | [08-timing.md](08-timing.md) | Timing: datasheet model, vendor speed-grade tables (all families/grades), vendor SDF composition, model for our tools |
| F9 | [09-yosys-integration.md](09-yosys-integration.md) | Deeper Yosys integration and placement: findings, options, roadmap (exploration) |
| F9.14 (in F9) | adders by carry lookahead: the word-level lowering's second form |
| F9.15 (in F9) | adders by carry lookahead over foldback propagate terms; foldback hints from the front end |
| F10 | [10-architecture.md](10-architecture.md) | The fitter's architecture: who decides what, the levels of a build, every pass in order, the one ranking |
| F11 | [11-mapper.md](11-mapper.md) | The mapper: the architecture as parameters, cuts and covers, a register's modes, the three ways to build a node, delay, the cover for a delay bound |

Implementation:

Implementation (F10.1 says which crate decides what):

* `atf15xx-arch` — architecture database (formulas + tables generated at build time from prjbureau and `data/`), no fitter logic.
* `atf15xx-tt2` — the `.tt2` format (F3): reader, canonical writer, semantic checks.
* `atf15xx-yosys` — the Verilog front end: Yosys, word-level lowering, import, constraints,
  outputs; it prepares candidate netlists and decides nothing about fitting.
* `atf15xx-fit` — every fitting decision: the netlist IR, the netlist passes (`passes`, `opt`,
  `cuts`), the cell orders, the strategy search and the one ranking (`search`), placement,
  product terms, foldbacks, UIM routing and assembly (`fit`), the `.tt2` path, `jed`, `cli`.
* `atf15xx-tool` — the command line (`build`, `fit`, `fit-json`, …); `fit1502`, `fit1504`,
  `fit1508` — the vendor-compatible command-line fitters of `atf15xx-fit` (`fit1504 design.tt2
  -device P1504C44 -preassign keep -strategy JTAG off …`, plus `-created TEXT` to fix the JEDEC
  timestamp).
* `tools/fuzzers/` — the experiments (one workflow per fact), `tools/fuzzers/common/fitter_oracle.py`,
  `tt2gen.py` (oracle wrapper) and `tools/fuzzers/fitter-conformance/verify_tt2.py` (conformance harness).

Build: `cargo build --release --workspace` (or the root `Dockerfile`).

## Prior art and licences

whitequark's **prjbureau** (<https://github.com/whitequark/prjbureau>, 0BSD licence; clone at
commit `8b8a97122ec238b6a09868a4bc7def20acef798c` in `.scratch/upstream/prjbureau`, not vendored)
documents the ATF1502AS/1504AS (and BE) fuse database. We used its `database.json` as a
checklist and cross-check ([F2.7](02-fuse-map.md#f27-cross-check-against-prjbureau-1502as-1504as)):
it agrees with our oracle-derived map on every fuse it covers except the ATF1502AS global-OE invert
bits. No code or data from it is included. The study of its tools and Yosys flow is
[docs/prjbureau/README.md](../../prjbureau/README.md) (checkout `external/prjbureau`).
