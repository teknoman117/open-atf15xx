# F3. The CUPL `.tt2` format

`.tt2` is what CUPL (`cupl.exe` from WinCUPL 5.0a) hands to the fitters `fit1502`/`fit1504`/
`fit1508`: a Berkeley PLA (espresso) file with CUPL-specific `#$` header lines and dotted signal
suffixes. This chapter is the normative definition of the format as our tools read and write it.
Its canonical implementation is the crate **`atf15xx-tt2`** (`Tt2::parse`, `Tt2::to_bytes`,
`Tt2::check`; CLI `atf15xx-tt2`, F3.8). The fitter reads `.tt2` only through that crate.

Evidence:
* *oracle-verified* (CUPL as the oracle): the canonical layout (F3.6) reproduces, byte for byte,
  all 5 files CUPL 5.0a wrote for the user's designs (`~/Projects/pld/cpld/*/*.tt2`: `spi`,
  `input`, `rpi-pico-8088`, `motioncontroller`, `system-controller`) and all 190 it wrote for the
  WinCUPL sample designs retargeted to five ATF150x devices (`tools/fuzzers/fitter-samples`;
  2026-11-29, `atf15xx-tt2 check --canonical`).
* *oracle-verified* (vendor fitter as the oracle): the vendor fitters accept files in this layout
  without CUPL's comment lines (every experiment of `tools/fuzzers/`, written by
  `tools/fuzzers/common/tt2gen.py`; the 95 committed vectors in `atf15xx-fit/tests/vectors/` are
  in canonical layout).
* The meaning of the suffixes (F3.4) is *oracle-verified* through the fitter experiments
  (`tools/fuzzers/fitter-*`, F2) and the equivalence checks of `tools/sim/` (every vendor JED of
  the conformance corpus is equivalent to its `.tt2` read this way).
* Where this chapter says "CUPL never writes …", that is what the 5 CUPL files and the CUPL
  manual's PLA output show; it is *inferred* for CUPL input we have not seen.

## F3.1 Lexical structure

* A file is a sequence of bytes; each byte is one character (Latin-1: CUPL copies the source
  header's `Designer`, `Company` … text into comments unchanged).
* Lines end in CRLF (CUPL) or LF (accepted). A line that is empty or only white space is ignored.
* White space within a line is one or more spaces or tabs.
* A file has a **header** (lines starting with `#`), then a **body** (the PLA). The first line
  not starting with `#` starts the body. A `#$` line in the body is an error; a `#` comment line in
  the body is ignored (and not kept).
* The body ends at `.e` (or `.end`); everything after it is ignored. A body without `.e` is an
  error (a truncated file).

```
file      := header-line* body
header-line := '#$' key [WS rest] EOL      -- F3.2
             | '#' text EOL                -- comment: text is kept verbatim
body      := directive* cube* '.e' EOL
directive := '.' key [WS args] EOL         -- F3.3
cube      := inbits WS outbits EOL         -- F3.3
```

## F3.2 Header lines

| key | form | meaning |
|---|---|---|
| `TOOL` | `#$ TOOL CUPL` | producer |
| `TITLE`, `MODULE`, `JEDECFILE` | `#$ TITLE  name` | design name (CUPL truncates MODULE and JEDECFILE to 8 characters) |
| `DEVICE` | `#$ DEVICE  f1504plcc44` | CUPL device name `f<family><package>` (`plcc44`, `tqfp44`, `plcc68`, `plcc84`, `qfp100`, `tqfp100`, `qfp160`); the fitter's `-device` (`P1504C44` …) overrides it |
| `PROPERTY` | `#$ PROPERTY ATMEL <option> <value…>` | a fitter option, same vocabulary as `-strategy` (e.g. `JTAG = OFF`, `pin_keep OFF`, `security on`, `preassign keep`, `FOLD = A, B`, `SOFT_BUFFER = N`: nodes to build as foldbacks / keep, F4.3); the fitter applies them in file order, before its command line |
| `PINS` | `#$ PINS <n> decl…` | pin signals; `n` MUST equal the number of declarations |
| `NODES` | `#$ NODES <n> decl…` | buried nodes; `n` MUST equal the number of declarations |
| other | `#$ KEY value` | kept verbatim, not interpreted |

A declaration is `name±[:number]`:
* `+` / `-` is the polarity declared in the CUPL source (`PIN 12 = !Y` gives `Y-`). It is
  informational: the body already gives each function in the polarity of its output label (F3.4).
  The sign MUST be present.
* `:number` is the pin number (`PINS`) or node number (`NODES`: `6nn` = the feedback node of
  macrocell `nn`, `3nn` = its foldback node); without it the signal is not constrained.
* CUPL writes `PINS` and `NODES` each on one (possibly very long) line, signals in its own order
  (alphabetical in all files seen), each declaration followed by one space. The value of a key is
  the rest of the line with leading and trailing white space removed. CUPL writes the header keys
  in the order `TOOL`, comments, `TITLE`, `PROPERTY`…, `MODULE`, `JEDECFILE`, `DEVICE`, `PINS`,
  `NODES`; any order is accepted, and the order is kept.
* A key may repeat (`PINS` twice: the declarations add up).

## F3.3 The PLA body

| directive | meaning | rule |
|---|---|---|
| `.i n` | number of input columns | MUST equal the number of `.ilb` labels |
| `.o n` | number of output columns | MUST equal the number of `.ob` labels |
| `.type t` | PLA type: `f` (CUPL; only the ON-set is given) | other types are read, but only the ON-set is used (warning) |
| `.ilb l…` | input labels (F3.4) | |
| `.ob l…` | output labels (F3.4) | |
| `.phase b…` | one `1`/`0` per output | CUPL always writes `1`; `0` (the OFF-set is given) is not supported (F3.5) |
| `.p n` | number of cubes | MUST equal the number of cube lines |
| `.e` | end | |

Each directive appears at most once; an unknown directive is an error. Absent `.i`/`.o`/`.p` are
not checked; absent `.type`/`.phase` are kept absent.

A **cube** is two fields. `inbits` has one character per `.ilb` label: `1` (true literal), `0`
(complemented literal), `-` (absent; `~` and `2` are read as `-`). `outbits` has one character per
`.ob` label: `1` = this product term is in that output's sum (`4` is read as `1`); `0` = not (`-`,
`~`, `2`, `3` are read as `0`). Each output is the OR of its cubes: an output with no cube is
constant 0, a cube with no literal is constant 1. Cubes keep their order (it is the product-term
order the fitter sees).

## F3.4 Labels and suffixes

A label is `name[.SUFFIX][-]`. The suffix is the text after the last `.` (case-insensitive,
written in upper case); a trailing `-` marks an output function as **active low** (the register
or pin gets its complement). Names are taken as written (CUPL names: letters, digits, `_`).

Inputs (`.ilb`):

| label | means | fitter source |
|---|---|---|
| `X` (X an input pin) | pad of X | `Xp` |
| `X` (X a node or output) | combinatorial feedback of X | `Xfb` (the vendor routes the pad instead when X is an always-enabled output) |
| `X.Q` | register output of X | `Xfb` (or the pad, as above) |
| `X.PIN` | pad of output X | `Xp` |
| `X.dfb`, `X.tfb`, `X.lfb` | CUPL's "(T) registered / latched feedback path selection" (*labelled*, CUPLREF.HLP topic names): the storage element's output, on the ATF15xx the same as `X.Q`; CUPL writes them in lower case (*oracle-verified*: `ex375`'s `.DFB` source gives `.dfb`) | `Xfb` |

Outputs (`.ob`):

| label | role | function |
|---|---|---|
| `Y` | data, combinatorial | combinatorial output / node |
| `Y.D`, `Y.REG` | data, D flip-flop | D input |
| `Y.T` | data, T flip-flop | T input |
| `Y.L` | data, latch | latch data |
| `Y.C`, `Y.CK` | clock | flip-flop clock |
| `Y.LE` | latch enable | |
| `Y.CE` | clock enable | |
| `Y.AR` | reset | asynchronous reset |
| `Y.AP` | preset | asynchronous preset |
| `Y.OE` | output enable | |
| `Y.P` | synchronous preset | CUPL's `.SP` ("Synchronous Preset of Flip Flop", *labelled*: CUPLREF.HLP), written `.P` (*oracle-verified* on the samples: `[A9..0].sp = 'b'0` gives `A0.P` with no cube). At the clock edge, if P is true, the register becomes 1. The ATF15xx has no such input; it is logic in front of the D flip-flop: D ∨ P, or, for an active-low data label (the register holds the complement), data ∧ ¬P (polarity *inferred*; CUPL's simulator would confirm it). A constant-0 `.P` (CUPL's output for an unused `.SP`) is a no-op. Supported on D flip-flops; on a T flip-flop or latch only constant 0 |

**Vendor defect (oracle-verified, `tools/fuzzers/fitter-samples`, 2026-11-29).** The vendor fitter
does not know `.P` or `.dfb`: it turns `Y.P` into a new *output pin* `Y_P` driving P's function
(the preset itself is never applied) and `Y.dfb` into a new *input pin* `Y_dfb` (so the feedback
the design reads is a floating pin). Seen on `control` (`A8.P = PRELD` → pin 34 `A8_P`) and
`ex375`. Ours implements the documented meaning instead; its results are compared with the `.tt2`
(F3.4 semantics), not with the vendor's JED.

Any other suffix is read (kept as written) and rejected by the rules of F3.5.

## F3.5 Semantic rules

`Tt2::check` reports these; an *error* makes the file unusable as a fitter input (the fitter
refuses it with the message), a *warning* does not.

Errors:
1. A name is declared twice (in `PINS` and/or `NODES`); two pins have the same pin number.
2. An output label's name is neither a pin nor a node; an output suffix is unknown or an input
   suffix (`.Q`, `.PIN`); a label appears twice in `.ob` or in `.ilb`.
3. A signal has more than one data label (e.g. `Y` and `Y.D`), or control labels but no data
   label.
4. A control label is active low (only data can be).
5. A combinatorial signal has a clock, clock enable, reset or preset; a latch has `.C`/`.CE`;
   a flip-flop has `.LE`; a node has `.OE`.
6. An input label is active low; `X` is neither a pin nor a node, or is a node without logic;
   `X.Q` names a signal without storage; `X.PIN` names a non-pin; an input suffix other than
   `.Q`/`.PIN`.
7. A `.phase` character is `0`.
8. A non-constant `.P` (synchronous preset) on a T flip-flop or a latch (F3.4).

Warnings: no `#$ DEVICE` line; `.type` other than `f`.

## F3.6 Canonical layout

The writer (`Tt2::to_bytes`, `Display`) emits exactly this, with CRLF after every line:

```
<header lines in stored order>          -- see the spacing table
.i <inputs>
.o <outputs>
.type <type>                            -- only if present
.ilb  <label> <label> … <label>␠        -- two spaces after .ilb, one space after each label
.ob   <label> … <label>␠                -- three spaces after .ob, one space after each label
.phase <bits>                           -- only if present
.p <cubes>
<inbits> <outbits>                      -- one per cube, characters 0 1 - and 0 1
.e
```

| header | written as |
|---|---|
| `TOOL`, `PROPERTY`, other | `#$ KEY value` (one space) |
| `TITLE`, `MODULE`, `JEDECFILE`, `DEVICE` | `#$ KEY  value` (two spaces) |
| `PINS` | `#$ PINS <n:3> decl␠decl␠…decl␠`: one space, the count right-aligned in 3 columns (`#$ PINS   8`, `#$ PINS  54`), each declaration followed by one space |
| `NODES` | `#$ NODES <n:2> decl␠…decl␠`: one space, the count right-aligned in 2 columns (`#$ NODES  5`, `#$ NODES 83`) |
| comment | `#` + text |

The counts are written from the contents. Labels are written in canonical spelling (upper-case
suffix), declarations always with their sign. So `write(parse(f)) == f` for every CUPL file, and
`parse(write(t)) == t` for every `Tt2` value. A file in another layout reads to the same value
as its canonical form (`atf15xx-tt2 fmt` rewrites it).

`Tt2::new` starts a file the way CUPL does (`TOOL CUPL`, `TITLE`, `MODULE`, `JEDECFILE`,
`DEVICE`, `.type f`, an all-`1` `.phase`); `add_property` inserts `PROPERTY` lines before the
`PINS`/`NODES` lists; `add_pin`/`add_node` create `PINS` (after the other headers) and `NODES`
(after `PINS`) on first use; `add_input`, `add_output`, `add_product` add columns and cubes.

## F3.7 From `.tt2` to the fitter netlist

`atf15xx_fit::netlist::Design::from_pla` builds the netlist from a `Tt2` that passes F3.5: one
cell per output name (a pin, or a node with its node number), the cover of each output label
becomes the cell's data, clock, clock enable, reset, preset or OE function, and inputs map as in
F3.4. Vendor interpretation quirks (reproduced by our fitter, oracle-verified in
`tools/fuzzers/fitter-conformance`):
* an `.OE` output with no cube (CUPL `Y.OE = 'b'0`) is treated as **always enabled**;
* `X.PIN` of an always-enabled combinatorial output whose logic is a single literal is replaced by
  that literal;
* `-strategy` / `PROPERTY` lists may be comma- or space-separated (`-open_collector OUT0,OUT1` or
  `= OUT0 OUT1`), but the vendor silently truncates long lists (F6.5).

The reverse direction, `atf15xx_fit::tt2out::build` (a netlist as `.tt2`, e.g. for the vendor
fitter as an oracle), writes the canonical layout: pins (inputs, then outputs), nodes, input
columns in the order of their label text, one output label per function.

## F3.8 Tools

```
atf15xx-tt2 check FILE…  [--canonical]   # parse + F3.5 rules; says whether the file is canonical
atf15xx-tt2 fmt FILE [-o OUT]            # rewrite in the canonical layout
atf15xx-tt2 info FILE                    # device, properties, each pin/node with its functions
```

`check` exits 1 if a file has an error (or, with `--canonical`, is not canonical), 2 on an
unreadable file. `tools/fuzzers/common/tt2gen.py` writes the canonical layout for experiments.

## Minimal example

```
#$ DEVICE  f1504plcc44
#$ PINS  3 A+:4 B+ Y+:12 
.i 2
.o 1
.type f
.ilb  A B 
.ob   Y 
.phase 1
.p 1
11 1
.e
```
