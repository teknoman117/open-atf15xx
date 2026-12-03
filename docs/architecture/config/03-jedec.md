# C3. Lowering to JEDEC

A configuration becomes a JEDEC file in two steps: `Config::to_fuses` (C1.2) and
`atf15xx_arch::jedec::write` (our layout, F5.0); `Config::to_jedec(created)` does both. The
reverse is `atf15xx_arch::jedec::read_bytes` (any JESD3-C file: ours, the vendor fitters',
ATMISP's) and `Config::from_fuses`.

## C3.1 Writer (our layout)

Exactly as F5.0 ([vendor outputs](../fitter/05-vendor-outputs.md)): STX, a title line, `Created:
<text>*`, `QF<n>* QP<pins>* F0* G<0|1>*`, then one `L<addr:05> <fuses>* N <label>*` line per
fuse-map item, in address order, then `C<checksum:04X>*`, ETX and the file checksum `0000`; CRLF
line ends. The items (`jedec::items`) partition the array: each PT row (`MC<n> PT<k>`, 96), each
32-fuse macrocell field (`block <B> macrocell configuration`), each 16-fuse filler, each UIM
selector (`block <B> UIM mux <m>`), each GOE selector (`global OE <n>`), the device
configuration (32), the JTAG special bits (4), the UES (16) and the reserved fuses. Every fuse is
written explicitly, and no field reaches 200 bytes (ATMISP's reader limit, §3.3). `QP` is the
device's pin count (`0` when the configuration has no device; `atf15xx-tool config build` refuses
that). The fuse checksum is the 16-bit sum of the 8-fuse bytes, fuse 0 = LSB.

Evidence: ATMISP 7.3 reads this layout, *oracle-verified* (2026-12-03,
`tools/fuzzers/atmisp-svf/verify_jeds.py --instr pv,load`): eight fits of the RTL tests over
all three families and the PLCC44, PLCC84 and TQFP100 packages (`cmp8` ATF1502AS, `fsm` and
`tribus` and `spi` ATF1504AS-PLCC44, `uart_rx` ATF1504AS-TQFP100, `vblink` ATF1508AS-PLCC84,
`crc16` and `counter64` ATF1508AS-TQFP100), 16 of 16 cases MATCH: ATMISP's program/verify
SVF byte-identical to ours, its Load JEDEC the same fuses. (Before: *inferred* from its
reader's rules, §3, every field under its 200-byte limit.) `atf15xx-tool`, which reads JEDs by
ATMISP's rules (§3), turns them into SVF that programmed and verified on silicon (log 06). The
`jedec`-crate reader (C3.2) gives the same fuses as the reader before it on every committed JED
(`atf15xx-sim/tests/jed_reader.rs`).

## C3.2 Reader

`read_bytes` is the `jedec` crate (0.1, JESD3-C): STX, `*`-terminated fields, ETX; `QF` (whose
value selects the family: 16808, 34192, 74136), `F` default, `L` fields, `G` security; a `C`
fuse checksum and a non-zero file checksum must be right. A file with only `QF` and `F` (every
fuse at the default) is read too (a workaround for `jedec` 0.1.0). ATMISP's more lenient reader
(§3) is a separate implementation in `atf15xx-tool` (`isp::jedec`), used for SVF generation.

## C3.3 Round trips

For every fuse array `fz` and configuration `c` (tested on every committed JED,
`atf15xx-arch/tests/config_roundtrip.rs`):

* `read(write(fz)) == fz`;
* `from_fuses(to_fuses(c)) == c` (up to `device`), `to_fuses(from_fuses(fz)) == fz`;
* the fitter builds a `Config` and lowers it: every fit of the 106 local `.tt2` designs gives the
  same JED as the fitter that wrote fuses directly (2026-11-29, log 09).
