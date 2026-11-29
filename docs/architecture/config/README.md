# Device configuration (C1–C3)

The configuration of an ATF1502AS/1504AS/1508AS is its fuse array (F2). This part defines how
our tools name, write and read it:

| # | Document | Contents |
|---|---|---|
| C1 | [01-model.md](01-model.md) | the model: every fuse as a named, typed field (product terms, the 21 macrocell fields, selectors, global fields, raw fuses), defaults, the bijection with the fuse array, the programming interface |
| C2 | [02-text-format.md](02-text-format.md) | the human-readable TOML text form: document, product terms, canonical layout, diff, commands |
| C3 | [03-jedec.md](03-jedec.md) | lowering to JEDEC (our layout) and reading any JEDEC file; round trips |

Implementation: `atf15xx-arch` modules `config` (`model`, `text`), `fuses`, `jedec`; command line
`atf15xx-tool config show|build|diff`. The facts behind each field are F2 (fuse map) with its
evidence levels; the functional reading of field combinations is F2.8 (`atf15xx_arch::decode`).
