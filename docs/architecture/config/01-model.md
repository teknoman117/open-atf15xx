# C1. The configuration model

A **configuration** is everything a device is programmed with: its fuse array plus the JEDEC
security flag. This chapter gives every fuse a place in a named, typed model, `Config`
(`atf15xx_arch::config::model`), and defines the bijection between the model and the fuse
array. The fuse addresses and the meaning of each bit are F2 ([fuse map](../fitter/02-fuse-map.md));
this chapter adds no new facts about the silicon. Its evidence levels are F2's, cited per group.

## C1.1 The fuse array

`Fuses` (`atf15xx_arch::fuses`) is the array of one family, indexed by JEDEC `L` address:
`bits[a]` is fuse `a` (`true` = 1 = unprogrammed / not connected), plus `security` (the JEDEC `G1`
field, not a fuse; F2.6). Its length is the family's `QF` (F2.1).

## C1.2 The model and its bijection

| part | content | fuses (F2) | type |
|---|---|---|---|
| `family` | ATF1502AS / ATF1504AS / ATF1508AS | (the fuse count, F2.1) | `Family` |
| `device` | the package, optional | none: comments in the text form, `QP` of the JEDEC file | `Option<&Device>` |
| `security` | read-out protection | JEDEC `G1` | `bool` |
| `macrocells[mc-1].pts[k-1]` | product term `k` of macrocell `mc`: the set of **connected** columns (fuse 0) of its 96-fuse row | F2.2 | `Pt` (96-bit mask) |
| `macrocells[mc-1].bits` | the 24 configuration bits (raw fuse values, bit `i` = `McBit::ALL[i]`), read and written through the named fields of C1.3 | F2.3 | `u32` |
| `uim[b][m]` | UIM mux `m` of block `b`: the raw `w`-fuse selector field (fuse `i` = bit `i`) | F2.4 | `u32` |
| `goe[n-1]` | global OE network `n`: the raw selector field | F2.5 | `u32` |
| `cfg` | the 32 device-configuration bits (bit `i` = offset `i`) and the 4 special bits (bits 32–35), through the named fields of C1.5 and the six GOE inversions | F2.6 | `u64` |
| `ues` | the user electronic signature (fuse `i` = bit `i`) | F2.6 | `u16` |
| `fillers[i]` | the `i`-th unlabelled 16-fuse field of the macrocell region (`Family::mc_filler_fields` order), function unknown | F2.3 | `u16` |
| `reserved` | the reserved fuses after the UES (6 / 6 / 2), function unknown | F2.1 | `u8` |

`Config::from_fuses` reads every part from its fuses and `Config::to_fuses` writes every part
back. The parts partition the array (F2.1, unit test `layout_is_a_partition`), and each part is
stored raw, so the two functions are inverse bijections between fuse arrays (with the security
flag) and configurations (without `device`). Tested on every committed JED the reader accepts
(`atf15xx-arch/tests/config_roundtrip.rs`).

**Defaults.** Every field has a default: what the vendor fitter writes for an unused resource or
by default (F2.3.3 "unused", F2.6 "vendor default"). PT rows default to every column connected
(the vendor's all-zero unused row), selectors to unused (all ones), fillers to all ones, reserved
to zeros, the UES to all ones. `Config::new(family)` is the configuration with every field at its
default, the vendor's image of an empty design (*oracle-verified* per field through F2.3.3/F2.6;
test `default_config_is_the_vendor_empty_image`). The text form (C2) lists only what differs from
it.

### Product terms

A PT is the AND of its connected columns (F2.2). In terms of meaning, a column is a **literal**:

| literal | column (F2.2) |
|---|---|
| `fold<l>` (l = 0…15) | `l`: the foldback line of block-local macrocell `l` (the complement of that MC's PT1 when its `pt1_mux` = `foldback`) |
| `uim<m>` (m = 0…39) | `Family::pt_input_column(m, false)`: true literal of UIM mux `m` of the block |
| `!uim<m>` | `Family::pt_input_column(m, true)`: complemented literal (the 1502 swaps the two columns of odd muxes) |

Two masks have names: `all` (all 96 columns connected, the unused row; its value is 0, since it
contains `uim<m>` and `!uim<m>`) and `1` (no column connected, constant 1). A powered-down PT
(`pt_power` = `off`) is 0 whatever its row holds (F2.2, prjbureau [P]); the model keeps the row.

### Selectors

A UIM or GOE selector field is one-cold (F2.4): `Sel::Unused` (all ones), `Sel::Entry(i)` (exactly
one 0, at position `i`, selecting `Family::uim_choices(m)[i]` / `goe_choices(n)[i]`), or
`Sel::Raw` (several 0s; never written by the vendor, kept as is).

## C1.3 Macrocell fields

The 24 bits of a macrocell are 21 fields. A field's **code** is its bits read as an integer, the
first listed bit as bit 0. Every code of every field has a name, so the fields cover all 2^24
bit patterns. The meaning of each bit, and its evidence, is F2.3.1 (oe_mux: F2.3.2). This
table is checked against the code (`model::tests::spec_tables_match`):

| key | bits | values (name=code) | default | meaning |
|---|---|---|---|---|
| `pt1_mux` | `Pt1Mux` | `sum`=0 `foldback`=1 | `sum` | PT1 to the sum, or to the block's foldback line (inverted) |
| `pt2_mux` | `Pt2Mux` | `sum`=0 `xor`=1 | `sum` | PT2 to the sum, or to the XOR's B input |
| `pt3_mux` | `Pt3Mux` | `sum`=0 `reset`=1 | `sum` | PT3 to the sum, or to the asynchronous reset |
| `pt4_mux` | `Pt4Mux` | `sum`=0 `special`=1 | `sum` | PT4 to the sum, or to its special line (clock or clock enable, see pt4_func) |
| `pt4_func` | `Pt4Func` | `ce`=0 `clock`=1 | `clock` | PT4 special line drives the clock (1), or the clock enable with a global clock (0) |
| `pt5_mux` | `Pt5Mux` | `sum`=0 `special`=1 | `sum` | PT5 to the sum, or to its special line (preset or OE, see pt5_func) |
| `pt5_func` | `Pt5Func` | `oe`=0 `preset`=1 | `preset` | PT5 special line drives the asynchronous preset (1) or the OE mux's code 7 (0) |
| `pt_power` | `PtPowerOff` | `on`=0 `off`=1 | `off` | all five product terms powered |
| `cascade` | `CasMux` | `true`=1 | `false` | the sum drives the cascade input of MC+1 (the own XOR A input is then 1) |
| `xor_b` | `XorB` | `pt2`=0 `q`=1 | `pt2` | XOR B input: PT2 / constant (0), register Q (1, T flip-flop) |
| `invert` | `Invert` | `true`=1 | `false` | XOR B enable; without an XOR PT: the output is the complement of the sum |
| `storage` | `Storage` | `latch`=0 `ff`=1 | `latch` | register: flip-flop (1) or latch (0) |
| `d_mux` | `DMux` | `fast`=0 `logic`=1 | `logic` | register D: the XOR output (1), or the fast path (PT2 if o_mux = comb, else the pad) |
| `gclk_mux` | `Gclk0` `Gclk1` | `gclk2`=0 `code1`=1 `gclk3`=2 `gclk1`=3 | `gclk2` | global clock network (code1 never observed) |
| `gclr` | `GclrMux` | `true`=0 | `false` | the global clear resets the register |
| `o_mux` | `OMux` | `reg`=0 `comb`=1 | `comb` | pin output: register Q (0) or the XOR output (1); shared with the fast-path select |
| `fb_mux` | `FbMux` | `reg`=0 `comb`=1 | `comb` | feedback to the UIM: register Q (0) or the XOR output (1) |
| `oe_mux` | `OeMux0` `OeMux1` `OeMux2` | `off`=0 `goe4`=1 `goe2`=2 `goe6`=3 `goe1`=4 `goe5`=5 `goe3`=6 `pt5`=7 | `off` | output enable: off, global OE n, or code 7 (PT5's special line, or always on with pt5_func = preset) |
| `slew` | `Slew` | `fast`=0 `slow`=1 | `slow` | output slew rate |
| `open_drain` | `OpenDrain` | `true`=1 | `false` | open-drain output (else push-pull) |
| `low_power` | `LowPower` | `true`=1 | `false` | reduced-power macrocell |

Combinations whose function depends on several fields are F2.8's business (functional
semantics), not this model's: e.g. `oe_mux` = `pt5` means "PT5" with `pt5_func` = `oe` and
`pt5_mux` = `special`, "always on" with `pt5_func` = `preset`, and "never" (*inferred*, F2.3.2)
with `pt5_func` = `oe` and `pt5_mux` = `sum`. `atf15xx_arch::decode` gives that reading.

## C1.4 Selectors in the text

A selector is named by its input: `MC<n>.pad` (the pad of macrocell `n`), `MC<n>.fb` (its
feedback), `GND`, `GCLK1`, `GCLR`, `OE1`, `OE2` (the dedicated inputs, F2.4); the vendor's names
(`C44fb`, `A3p`, `GCLK`) are accepted on input. An entry whose input has no unique name in its
table is `#<i>`; a field with several 0s is `raw:<fuses>` (fuse 0 first); `unused` is the
default.

## C1.5 Global fields

The 32 device-configuration bits and the 4 special bits are 27 fields plus the six GOE
inversions (`ConfigBit::GoeInvert(n)`, fuse 0 = inverted), which the text form writes with their
selector (`[goe.n] inverted`). Meanings and evidence: F2.6. Fields whose function is unknown are
kept as raw fuse values. Checked against the code like C1.3:

| key | bits | values (name=code) | default | meaning |
|---|---|---|---|---|
| `jtag` | `Jtag` | `true`=1 | `true` | JTAG pins reserved for JTAG (special bit 1) |
| `pin_keep` | `Termination` | `true`=0 | `true` | bus keeper on every I/O pin (else high-Z) |
| `pd1` | `Pd1` | `true`=0 | `false` | the PD1 pin is a power-down input |
| `pd2` | `Pd2` | `true`=0 | `false` | the PD2 pin is a power-down input |
| `gclr_inverted` | `GclrInvert` | `true`=0 | `false` | global clear active low |
| `gclk1_mux` | `GclkMux(1, 0)` `GclkMux(1, 1)` | `gclk3`=0 `gclk2`=1 `code2`=2 `gclk1`=3 | `gclk1` | pin driving global clock network 1 |
| `gclk1_inverted` | `GclkInvert(1)` | `true`=1 | `false` | global clock network 1 inverted |
| `gclk2_mux` | `GclkMux(2, 0)` `GclkMux(2, 1)` | `gclk3`=0 `gclk2`=1 `code2`=2 `gclk1`=3 | `gclk2` | pin driving global clock network 2 |
| `gclk2_inverted` | `GclkInvert(2)` | `true`=1 | `false` | global clock network 2 inverted |
| `gclk3_mux` | `GclkMux(3, 0)` `GclkMux(3, 1)` | `gclk3`=0 `gclk2`=1 `code2`=2 `gclk1`=3 | `gclk3` | pin driving global clock network 3 |
| `gclk3_inverted` | `GclkInvert(3)` | `true`=1 | `false` | global clock network 3 inverted |
| `itd1` | `Itd(1)` | `true`=0 | `true` | input-transition detection on the GCLK1 pin |
| `itd2` | `Itd(2)` | `true`=0 | `true` | input-transition detection on the GCLK2 pin |
| `itd3` | `Itd(3)` | `true`=0 | `true` | input-transition detection on the GCLK3 pin |
| `tms_pullup` | `TmsPullup` | `true`=0 | `false` | TMS pull-up |
| `tdi_pullup` | `TdiPullup` | `true`=0 | `false` | TDI pull-up |
| `power_reset` | `PowerReset` | `true`=0 | `false` | power-on reset hysteresis option |
| `arming` | `Arming` | raw fuse value | `0` | configuration offset 0 (prjbureau: arming switch) |
| `cfg26` | `Unknown(26)` | raw fuse value | `1` | configuration offset 26, function unknown |
| `cfg27` | `Unknown(27)` | raw fuse value | `1` | configuration offset 27, function unknown |
| `cfg28` | `Unknown(28)` | raw fuse value | `1` | configuration offset 28, function unknown |
| `cfg29` | `Unknown(29)` | raw fuse value | `1` | configuration offset 29, function unknown |
| `cfg30` | `Unknown(30)` | raw fuse value | `1` | configuration offset 30, function unknown |
| `cfg31` | `Unknown(31)` | raw fuse value | `1` | configuration offset 31, function unknown |
| `special0` | `Special0` | raw fuse value | `1` | special bit 0, function unknown |
| `special2` | `Special(2)` | raw fuse value | `1` | special bit 2, function unknown |
| `special3` | `Special(3)` | raw fuse value | `1` | special bit 3, function unknown |

The user electronic signature is `ues` (16 bits, fuse 0 = bit 0, default `0xFFFF`).

## C1.6 Programming against the model

`Config` is the interface for anything that writes or reads fuses by meaning (the fitter's fuse
assembly, `atf15xx-fit/src/fit/encode.rs`, builds a `Config` and lowers it):

* `Config::new(family)`, `Config::for_device(dev)`: the empty-design image;
* `mc(mc)`, `mc_mut(mc)` → `Macrocell`: `pts[k-1]` (`Pt::from_lits`, `Pt::lits`), `get`/`set`
  by `McBit`, `code`/`set_code`/`field` by field;
* `set_uim(block, mux, Some(source))`, `uim_source`, `uim_sel`; `set_goe(n, …)`, `goe_sel`;
* `cfg`/`set_cfg` by `ConfigBit`, `global_code`/`set_global_code` by field; `ues`, `fillers`,
  `reserved`, `security` directly;
* `to_fuses`, `from_fuses`, `to_jedec` (C3).
