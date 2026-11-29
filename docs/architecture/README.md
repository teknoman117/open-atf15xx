# open-atf150x specification

This directory is the normative specification of the toolchain and of the facts about the
Microchip/Atmel ATF1502/1504/1508 CPLDs that it rests on. It is precise enough to implement from.
Every claim states how it is known: *oracle-verified* (corpus named), *labelled* (the vendor's own
labels, file named), *external* (datasheet or prjbureau, cited) or *inferred* (with what would
confirm it). The work that produced each part is in `docs/worklog/`.

The flow, and the part that specifies each step:

```
design.v ─Yosys─► netlist ─fitter─► configuration ─► fuse array ─► .jed ─► .svf ─► JTAG
                     ▲                (C1, C2)        (C1, F2)      (C3)     (§1–§11)  (D1)
CUPL .tt2 (F3) ──────┘
```

| Part | Directory | Contents |
|---|---|---|
| §1–§11 | [atmisp/](atmisp/README.md) | ATMISP 7.3, the vendor's programming tool: chain files, its JEDEC reader, device database, fuse-array → programming-row maps, SVF writer, programming algorithms, the `Load` JEDEC writer, validation and defects, the `atf15xx-tool` CLI, conformance testing |
| F1–F9 | [fitter/](fitter/README.md) | The chip and the fitters: architecture (F1), the complete fuse map and its functional semantics (F2), the `.tt2` format (F3), the fitting algorithm (F4), output files incl. our JEDEC layout (F5), conformance (F6), the Yosys flow (F7, F9), timing (F8) |
| C1–C3 | [config/](config/README.md) | The device configuration: every fuse as a named field (C1), its human-readable text form (C2), lowering to JEDEC (C3) |
| sim | [sim/](sim/README.md) | Simulation of a fitted `.jed` and equivalence checking against the source design |
| D1 | [debug/01-boundary-scan.md](debug/01-boundary-scan.md) | In-circuit debugging over JTAG boundary scan |

Section numbers: ATMISP chapters are `§n` (e.g. §8.2), fitter chapters `Fn` (e.g. F2.8), the
debugger `D1`, the configuration `C1`–`C3`. Within each part the conformance language (MUST, SHOULD, MAY) follows RFC 2119.
