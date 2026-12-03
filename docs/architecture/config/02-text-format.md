# C2. The configuration text form

The text form writes a configuration (C1) so that a person can read and edit it and any TOML
reader can parse it (Rust `toml`, Python `tomllib`). Implementation:
`atf15xx_arch::config::text` (`write`, `write_all`, `parse`, `diff`); command line:
`atf15xx-tool config show|build|diff` (C2.5). Suggested file name: `design.cfg.toml`.

## C2.1 Document

A TOML 1.0 document. Top-level keys, then sections, in this order:

| key / section | content | written |
|---|---|---|
| `format` | `"atf15xx-config/1"` | always; MUST be present and equal |
| `family` | `"ATF1502AS"`, `"ATF1504AS"`, `"ATF1508AS"` (also `"1504"` on input) | always; MUST be present |
| `device` | the package as a part name, e.g. `"ATF1504AS-PLCC44"` (any form `atf15xx_arch::part::parse` accepts on input); MUST be of `family` | if known |
| `security` | `true`/`false` (JEDEC `G1`) | always |
| `[global]` | the fields of C1.5 by key, and `ues` (integer, written `0x` + 4 hex digits) | the named fields always, the raw ones (`arming`, `cfg26`…, `special0/2/3`) when not at their default |
| `[goe.<n>]` (n = 1…6) | `source` (selector, C1.4), `inverted` (bool) | a network with a source or inverted |
| `[uim.<B>]` (B = block letter) | `<m> = "<selector>"` for each used mux `m` (0…39) | a block with a used mux |
| `[mc.<n>]` (n = 1…macrocells) | `pt1`…`pt5` (C2.2), then the fields of C1.3 by key | a macrocell not at its defaults; only its non-default keys |
| `[raw]` | `filler<i>` (integer, `0x` + 4 hex digits), `reserved` (integer, written `0b` + one digit per fuse, most significant = last fuse) | when not at their default |

Values: an enum field is a string (its value name; its integer code is accepted on input), a
flag a boolean, a raw field an integer. Every key not given takes its default (C1.2), so a
document with only `format` and `family` is the empty-design image. Unknown keys, values out of
range, names not in a field's list, and selectors that the mux cannot reach are errors that name
the key path (`mc.3.oe_mux: 'goe9' is not one of off, goe4, …`).

## C2.2 Product terms

`all` (every column, the unused row), `1` (no column), or literals joined by ` & `: `fold<l>`,
`uim<m>`, `!uim<m>` (C1.2). The writer lists foldbacks first, then by mux, true before
complement; the reader accepts any order and white space.

On input a literal may also name a signal, `<source>` or `!<source>`, a selector input name
(C1.4: `MC12.fb`, `MC5.pad`, `GCLK1`, …, or the vendor's `C44fb`, `A3p`), routed through the
UIM of the macrocell's block after the whole document is read: a source that a mux of the
block selects takes the lowest such mux; the others get unused muxes that can reach them, as a
maximum bipartite matching (augmenting paths; sources in the order of first use, macrocells
and PTs ascending; muxes ascending), so that no literal's mux blocks another's. A source no
unused mux can take is an error naming the PT's key (`mc.2.pt1: no unused UIM mux of block A
can take MC40.fb …`). The writer names the muxes (`uim<m>`, the source in the comment), so
`config show` of the result gives the selections back as `[uim.<B>]` entries.

## C2.3 Canonical layout

`text::write` produces exactly:

```
# <family> configuration, open-atf150x <version> (spec docs/architecture/config/)
# fields not listed are at their default (the vendor's unused / empty-design value)
format = "atf15xx-config/1"
family = "<family>"
device = "<family>-<package>"  # fitter name <P…>          (if known)
security = <bool>

[global]
<key> = <value>                                             (C1.5 order, then ues)

[goe.<n>]                                                   (n ascending)
source = "<selector>"
inverted = <bool>

[uim.<B>]                                                   (A, B, …)
<m> = "<selector>"                                          (m ascending)

[mc.<n>]  # block <B>, local <l>, pin <p> | buried: <summary>  (n ascending)
pt<k> = "<pt>"  # <the literals as routed signals>          (when every mux of the PT is used)
<key> = <value>                                             (C1.3 order)

[raw]
filler<i> = 0x<hex>
reserved = 0b<bits>
```

Blank line before each section; one line per key. Comments are informational: the pin of a
macrocell needs `device`; a PT comment resolves each `uim<m>` through the block's `[uim]`
selection (`MC12.fb & !MC5.pad`) and each `fold<l>` to `fold(MC<n>)`. The summary after a
macrocell's pin is what its fuses make of it, as decoded (`decode::MacrocellConfig::summary`,
rules of F2.8): `no logic` (no product term, no driven pin, no pad register); otherwise
`combinatorial`, or the register used by the pin or the feedback (`D flip-flop`, `T
flip-flop`, `latch`) with its clock (`GCLK<n>`, `PT4 clock`, `clock tied high`) and a D
other than the XOR output (`D from PT2`, `D from its pin`); for a macrocell with a pin, `pin
<tap> <oe>` with tap `Q` (register) or `x` (XOR output) and oe `on`, `off`, `OE PT5` or `OE
GOE<n>` (the effective enable, F2.8 rule 13); `feedback <tap>`; then the special uses of its
product terms that carry logic (`hosts a foldback`, `XOR term`, `clock enable`, `reset`,
`preset`, `PT2 to D`), `cascade out`, `open drain`. `text::write_all` writes
every key of every section, defaults included (for listings and comparisons).

Round trip: `parse(write(c)) == c` and `parse(write_all(c)) == c` for every configuration
(tested on every committed JED, `atf15xx-arch/tests/config_roundtrip.rs`).

## C2.4 Diff

`text::diff(a, b)` lists, in canonical order, every key path whose value differs:
`mc.29.gclk_mux: "gclk1" -> "gclk2"`. It compares the `write_all` entries, so a difference in any
fuse appears (raw fields included).

## C2.5 Commands

```
atf15xx-tool config show FILE [-d DEVICE] [--all] [-o OUT]   # .jed or .cfg.toml -> text
atf15xx-tool config build FILE -o OUT.jed [-d DEVICE] [--created TEXT]
atf15xx-tool config diff A B                                 # .jed or .cfg.toml, exit 1 if they differ
```

`show` takes the device from `-d`, else the configuration's own, else the JED's `QP` when exactly
one device of the family has that pin count (ATF1508AS QP84 → PLCC84; ATF1504AS QP44 is
ambiguous: PLCC44 or TQFP44). `build` needs a device (for `QP`). Exit status: 0, 1 (`diff` found
differences), 2 (error).

## Example

MC8 of an ATF1504AS-PLCC44 (pin 7) as a D flip-flop on global clock 1 whose D input is the
complement of MC2's pad (routed by UIM mux 5 of block A); its pin shows the register, always
enabled (`oe_mux` = `pt5` with `pt5_func` at its default `preset`, C1.3). The register is
clocked by the global clock only with `pt4_func` = `ce`: at its default `clock`, with PT4 in
the sum, the clock is tied high and the flip-flop never clocks (F2.8 rule 10). `atf15xx-tool
config build` turns this into a JED; `config show -d ATF1504AS-PLCC44` of that JED gives it
back, with the comments (and the `[global]` section, always written):

```toml
format = "atf15xx-config/1"
family = "ATF1504AS"
device = "ATF1504AS-PLCC44"
security = false

[uim.A]
5 = "MC2.pad"

[mc.8]  # block A, local 7, pin 7: D flip-flop (GCLK1), pin Q on, feedback x
pt1 = "!uim5"  # !MC2.pad
pt4_func = "ce"
pt_power = "on"
storage = "ff"
gclk_mux = "gclk1"
o_mux = "reg"
oe_mux = "pt5"
```
