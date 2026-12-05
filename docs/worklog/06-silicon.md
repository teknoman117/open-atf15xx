# 06 — Silicon: programming real devices

## Status

**2026-12-05 (a pin that copies a tri-state pin).** `assign y = io;` on the chip, after the
flow's fix of the same day (log 05): P5 drives the level the board puts on the released P4,
48 of 48 (`exp_vcopy.py`, now in the periodic check: 49 of 49).

**2026-12-05 (the bench back).** What was built without it on 2026-12-04, on the chip:
the periodic check on that fitter **47 of 47**; tri-states with two drivers on a pin and a
Z in a `case` 32 of 32 (`exp_vtri.py`, now part of the check); bench firmware 4 flashed, its
count window no longer stretched (0.01 µs per edge for 9.30). The fuse-coverage audit has no
combination without evidence (one new, from `vtri`'s image). Journal 2026-12-05.

**2026-12-03 (vendor pad feedback).** The vendor fitter's register feedback through the pad
of an OE'd output (vendor defect 1) is confirmed on silicon: its fit of `tests/rtl/voecnt.v`
counts from the pin the bench drives while the outputs are off, ours from its registers (32
of 32 rounds each). Periodic check of the branch with that test added: **45 of 45**.
Journal 2026-12-03.

**2026-12-02 (what vouches for each setting).** Every macrocell setting our fits use is in a
vendor fit or in an image a bench experiment passed with, checked by the RTL tests
(`tools/fuzzers/fuse-coverage`); five kinds that were in neither got experiments. Periodic
check with the day's final tools: **36 of 36** (14 images proven, 22 bench checks; the
hand-clocked counter reported one bench clock glitch and no wrong count). Journal 2026-12-02.

**2026-12-02 (T flip-flop XOR).** The chip showed a model error that every proof had passed:
a T flip-flop has no product term on its XOR (the register's Q is on that input; spec F2.8 row
6a, `bench/exp_txor.py`, 8 fuse combinations). The fitter had used the combination since
2026-11-24. Simulators and fitter corrected; an accumulator built three ways is 41/41 each.
Periodic check with the corrected tools: 27 of 27 (11 images proven, 16 bench checks, the
T flip-flop experiment and two accumulator builds among them). Journal 2026-12-02.

**2026-12-02.** Periodic check 19/19 with retimed counters (`vcnt40`: two group registers) and
feedback-first routing on the chip. Journal 2026-12-02.

**2026-11-24 (bench).** With the user's Arduino Uno bench (wiring below) every check is automatic.
Settled on silicon: reset beats preset (PT and GCLR), registers are 0 after programming regardless of
`Invert`, GCLR polarity, foldback polarity, T flip-flops / carry chains / cascades, OE1 as an input,
the open Verilog flow (`vcount`, `vcnt20`, `vblink_slow`: exact). Found: floating dedicated inputs
cause intermittent errors; our Verilog flow's 4-level counter (`vblink`) fails at 66.6 MHz while the
1-/2-level CUPL/vendor versions work (timing). Next: depth-aware synthesis (single-level T
counters), Yosys integration (user request).

**2026-11-24.** First real device programmed with the open toolchain: the user's ATF1508AS-PLCC84
on the `breakout-atf1508as` board, via FT232H + OpenOCD 0.12. Image: the user's CUPL `blink`
(`~/Projects/pld/cpld/atf1508as-blink`, `.tt2` from WinCUPL) fitted by **our** `fit1508`, SVF by
`atf15xx-tool`. Programming and an independent readback verify passed; JTAG still answers after
programming. **Pending: the user's visual confirmation that the LED on pin 4 blinks, and an IDCODE
scan after a power cycle.**

## Scope and ownership

Owns `tools/silicon/` and this log. Uses `fit1508`, `atf15xx-tool`, `tools/sim/equiv.py`.

## Bench

Arduino Uno R3 (`tools/silicon/bench/`: firmware `bench.c`, `make flash`; host `bench.py`). Wiring
(user, 2026-11-24): D2–P4, D3–P5, D4–P81 (GCLK3), D5–P80 through 1 kΩ; D8–P1 (GCLR); D9–P2
(GCLK2/OE2; Timer1 OC1A: `f <hz>` free-running clock up to 8 MHz, `b <n>` exact 1 MHz bursts);
A5–P84 (OE1). 66.6 MHz oscillator on P83 (GCLK1). The part is an ATF1508AS-10JU84 (speed
grade -10, per the user): the timing analyser's default grade. Edge counting uses interrupts: keep counted
signals ≤ ~20 kHz (user note).

## Results

| check | result | reproduce |
|---|---|---|
| chain scan before programming | IDCODE `0x0150803F` (ATF1508AS), IR length 10 accepted | `openocd … -c scan_chain` (tools/silicon/README.md) |
| JTAG-enable fuse identified | special bit 1 = JED fuse 74115 (1508); `1` = JTAG on | vendor fit `-strategy JTAG on/off` diff (below) |
| our JED vs the user's `.tt2` | BOUNDED 40 + SIMULATED 33.5 M cycles (≈ 33 wraps of the 10⁶ counter), PASS; also PASS vs the vendor JED | `equiv.py blink.jed --device P1508C84 --tt2 blink.tt2 --fit blink.fit [--sim-engine verilator]` |
| guard | blink: JED 1111 / SVF `f f` → safe; negative controls (user `shift-register.jed`, single-bit-flipped SVF, `spi.jed`) refused | `tools/silicon/jtag_guard.py` |
| programming | `svf file programmed successfully for 3569 commands with 0 errors` (13 s, 400 kHz; includes the SVF's own verify) | `tools/silicon/program.sh blink.svf blink.jed` |
| readback verify (separate verify-only SVF) | 0 errors; after programming the IDCODE still reads `0x0150803F` | `atf15xx-tool svf -d ATF1508AS:verify:blink.jed` + OpenOCD |
| blink (our fitter) measured | P4 driven, 33.5 Hz (66.6 MHz / 2·10⁶), held low in reset, recovers; same as the vendor's JED | `bench/probe_blink.py` |
| state after programming | A (`Invert`=0) and B (`Invert`=1) both 0, twice; set to 1 then reprogrammed → 0 | `bench/exp_state_prio.py` |
| reset vs preset | both asserted → 0 for PT/PT and GCLR/PT, either order; GCLR pin high clears | same |
| Verilog flow `vcount` (4-bit, bench clock on GCLK3, enable, async reset) | 500 random steps, 0 mismatches | `bench/exp_verilog.py` |
| Verilog flow `vcnt20` (20-bit on GCLK2, OE1 as select input) | 48 exact bursts (incl. 2¹⁶ ± 1, 10⁶), 0 wrong | inline script (journal) |
| Verilog flow `vblink_slow` (vblink logic on a bench clock), with and without foldback | toggles exactly at clock 1,000,000, 4/4 each | inline script (journal) |
| Verilog flow `vblink` at 66.6 MHz | **fails** (no toggling); 4 array passes per register path vs 1 (our CUPL fit) and 2 (vendor fit) | `.scratch/silicon/depth.py` |
| `vblink` after the toggle-analysis fix (`opt.rs` budget 64 → 1024) + `--max-products 15` | **33.40 Hz at 66.6 MHz**, reset OK: 1 array pass per register (3-stage cascades, silicon-verified) | `.scratch/silicon/vblink_b1024_mp15` |
| OE1 as global output enable (`designs/voe1.v`, Verilog flow) | PASS: driven while OE1 = 1, Z while 0 (4 passes of the table); bus keeper observed | `bench/exp_oe1.py` |
| GCLK network source mux + invert (`designs/vpol.v`, `patch_jed.py`) | GCLK3 network re-sourced from the GCLK2 pin follows its rising edges; inverted, its falling edges (8 edges each, OK) | `bench/exp_gclk_polarity.py` |
| dual-edge on one pin with network sharing (`designs/vedges.v`, flow default) | rise → a, fall → b, ×8, twice; no start-up edge (b = 0 after programming) | inline (journal) |
| cascade lender XOR (`lender`, `lender2` + `patch_jed.py`) | A = 1 with `CasMux` = 1, also with a sum PT: model default changed in both simulators | inline (journal) |
| vendor `blink.v` fit polarity | vendor JED: leds0 = 0 right after start (source 1) ×3; ours: 1 ×3; both 2.00 Hz → vendor defect 3 confirmed | inline (journal) |
| vendor fit of a counter with OE'd outputs (`tests/rtl/voecnt.v`, OE1 off, P4/P5 driven by the bench, one clock) | vendor JED: the counter follows the driven P4 (its `q[0]` fed back as `MC16.pad`), 32/32 rounds; ours (`MC16.fb`): the source, 32/32 → vendor defect 1 confirmed; a disabled output's pad reads the external level (F2.8 rule 12) | `bench/exp_voecnt.py` |
| ring oscillators: through the macrocell feedback (MC50) and through an enabled, unloaded pin (MC37, P30), each into a 13-stage ripple counter on P4/P5; the count's stretch calibrated from the 66.6 MHz oscillator (two taps) | feedback ring 83.4 MHz (half period 6.00 ns; model 8); pin ring 83.8 MHz slow slew (−0.03 ns), 92.9 MHz fast (−0.62 ns); model +5 / +1 ns (35 pF maxima) | `bench/exp_ring.py` |
| tri-states that are not one buffer on a pin (`tests/rtl/vtri.v`: two drivers on P4, a Z in a `case` on P5) | every combination of the two enables and two data inputs, twice: released or driving the source's value, 32/32; both drivers on with different data: the OR | `bench/exp_vtri.py` |
| a tri-state pin's level assigned to another pin (`tests/rtl/vcopy.v`: `assign io = oe ? d : 1'bz; assign y = io;`, io = P4, y = P5) | enabled: both pins drive `d`; released: P4 is high impedance and P5 drives the level the bench puts on P4 (0, 1, 1, 0), for both values of `d`, twice: 48/48. P5 is never released | `bench/exp_vcopy.py` |
| bench firmware 4 (count window by Timer2) | two taps of a divider on the 66.6 MHz oscillator count 16,265 and 8132 per second (ratio 2.0000; firmware 3: 19,182 and 8805); stretch 0.01 µs per edge for 9.30; oscillator 66.61 MHz; rings as before (feedback 85.5 MHz, pin −0.01 / −0.57 ns) | `bench/exp_ring.py` |
| two-level foldback OE (`designs/fold4.tt2`), common-cube De Morgan (`fold3.tt2`) | 64/64 each | `bench/truth.py`, inline |
| input register packing (`designs/vinreg.v`) | 0/200 random steps wrong | inline (journal) |
| 40-bit carry chain (`vcnt40.v`, R4: 39 T flip-flops + 1 carry node), counted across the 40-bit wrap | 36/36, all registers read over JTAG | `bench/exp_vcnt40.py` |
| timing-driven fit (`vblink.v --fmax 66.6`: 66.7 MHz predicted) at 66.6 MHz; the 38.5 / 32.3 MHz fits fail | blink 33.5 Hz, reset OK | `bench/probe_blink.py` |
| XOR synthesis from Verilog (`designs/vxor.v`: 4-input parity, registered inverted 3-input parity) | 16/16 | `bench/exp_vxor.py` |
| XOR inputs: every (`Pt2Mux`, `CasMux`, `Invert`) on MC16 (`xorcas.tt2` patched by `mcbits.py`) | A = CasMux ? P : sum, B = Invert ∧ (CasMux ? 1 : P); old model wrong for `Pt2Mux` = 1, `Invert` = 0 | `bench/exp_xor_cascade.py` |
| P2+ input register + cascade helper in one MC (`inreg_cascade.tt2`) | 32/32 (pins and scan cells) | `bench/exp_inreg_cascade.py` |
| boundary scan map (`bscan_map.py`, `bench/exp_bscan.py`) | BSR 352 cells (= the PQFP100 BSDL); every bench input, a fast input register, comb outputs and EXTEST writes of P4/P5 correct | `bench/exp_bscan.py` |
| registers over JTAG (`vcount` with `observable_registers`) | all 4 counter bits (2 buried) read correctly after 12 random clock bursts | inline (journal) |
| foldback, exhaustive | 64/64 (5 inputs, two orders) | `bench/truth.py fold.svf fold.jed …` |
| floating dedicated inputs | P2 + P84 floating: 1/5 runs miss the 10⁶ toggle; driven: 5/5 | inline script (journal) |
| verify negative control | verify against the vendor's fit of the same design (3,289 fuses differ) **fails**, so the verify really compares | same with the vendor JED |
| lender cells from our fitter (2026-11-29; 8 one-product nodes on cascade helpers' macrocells, 4 with `Invert`; 116 cells + 20 helpers on 128 macrocells), inputs driven and 36 outputs read over EXTEST | 72/72 vectors right; negative control (`--patch N73.Invert=0`): exactly the output reading N73 wrong, 6/72 | `bench/exp_lender.py` |
| periodic check of `main` 243cda2 (2026-11-30): every bench design rebuilt, proven, programmed, exercised | 18 of 19 checks pass (all 8 images PROVEN; vblink 33.3 Hz at 66.6 MHz; vcnt40 36/36; seq 18/18; vxor 16/16; OE1; inreg_cascade 32/32; fold3 64/64; fold4 64/64 incl. 40 high-impedance; lender 72/72 and its negative control 6/72); `vcount` intermittent, a bench clock-line effect (next row) | `tools/silicon/check.sh` |
| periodic check of `main` 70210a4 (2026-12-01: order-independent placement, cut-mapper and inlining changes, foldback hosting repair): every bench design rebuilt, proven, programmed, exercised | **19 of 19 checks pass** (all 8 images PROVEN; vblink and vcount on silicon; vcnt40 36/36; seq 18/18; vxor 16/16; OE1; inreg_cascade 32/32; fold3 64/64; fold4 64/64 incl. 40 high-impedance; lender 72/72, negative control 6/72 as designed, correct image back); 7 min | `tools/silicon/check.sh` |
| periodic check of branch `fitter-next` 605946d + `voecnt` (2026-12-03: the mapper, output pins by their inputs, the counter with OE'd outputs added) | **45 of 45 checks pass** (17 images PROVEN, 28 bench checks incl. `exp_voecnt.py`), 20 min | `tools/silicon/check.sh` |
| periodic check of branch `fitter-next` 382f519 + `vtri` (2026-12-05: the fitter of 2026-12-04, bench firmware 4) | **47 of 47 checks pass** (18 images PROVEN, 29 bench checks incl. `exp_vtri.py`), 21 min | `tools/silicon/check.sh` |
| periodic check of branch `fitter-next` (2026-12-05, later: the flow with plain assignments kept, the importer's inout rules, `exp_vcopy.py` added) | **49 of 49 checks pass** (19 images PROVEN, 30 bench checks), 23 min | `tools/silicon/check.sh` |
| `vcount` miscounts (2026-11-30): the counter gains a count (8 of 11 bursts) or clears (3) on about 0.1–0.4 % of hand-clocked steps (Uno D4 → P81); the **vendor's fit of the same netlist fails the same way** (7 and 8 bursts per 3,000 steps against ours 4 and 4, alternating, same stimulus) | bench, not fitter: both images PROVEN equal to `vcount.v`; the same image passed 500/500 hours earlier | `.scratch` scripts in the journal entry |

## Evidence levels

* JTAG fuse 74115 [O]: vendor `fit1508 -strategy JTAG on` vs `off` on one design (pins locked,
  TQFP100) differ in fuse 74115 plus 24 fuses in the macrocell-config region (the four JTAG-pin
  macrocells' pad configuration); all 10 vendor JEDs of the user's designs have fuse 74115 (resp.
  34167 on the 1504) equal to their `-jtag` option.
* SVF bit [O, atmisp = ATMISP byte-identical]: flipping only fuse 74115 changes only the
  special-register writes (`SIR 10 TDI (292)`, `SDR 4 TDI (f)` → `(b)`), i.e. SVF bit 2, at the
  program step (line 1900) and the verify step (line 4013).
* Erased fuses are 1, so erase leaves JTAG on and programming (which writes zeros) cannot clear it
  unless the JED says so [E: blank devices ship with JTAG enabled; consistent with the above].
* 1502/1504 SVF bit position: assumed identical (same 4 special bits), not checked on silicon [I].
* The design's function on silicon: not yet observed (needs the user; or boundary-scan SAMPLE with
  the ATF1508AS BSDL, which is not in the reference directory).

## Decisions

* 2026-11-24: First silicon image = the user's own blink for this board (pins chosen by the user;
  LED pin 4, CLK pin 83 = on-board oscillator, RST pin 1), fitted by our fitter, rather than a new
  design whose outputs could contend with whatever is wired to the breakout.
* 2026-11-24: Every programming run goes through `jtag_guard.py` (refuses JTAG-disabling images).
* 2026-11-24: OpenOCD `-irlen 10` (ATMISP's SVF uses 10-bit SIR; the original notes' `-irlen 3` also
  works because OpenOCD plays the SVF's own lengths).

## Journal

* **2026-12-05, later** (branch `fitter-next`) — **A pin that copies a tri-state pin** (spec
  F7.4.2a, "a plain assignment"). The source simulation had found that the flow released
  `y` with `io` for `assign y = io;` (log 05). After the fix, `tests/rtl/vcopy.v` on the
  bench's wiring (io = P4, y = P5, oe = P81, d = P80; 2 macrocells, PROVEN): with the
  enable on both pins drive `d`; with it off P4 is high impedance (the bench's 1 kOhm moves
  it both ways) and P5 follows whatever the bench puts on P4, driven (the bench cannot move
  it). 48 of 48. Not run: the fit of the flow before the fix as a negative control (its
  proof against the corrected reference model fails in one step, which is where the error
  shows). `exp_vcopy.py` is in `check.sh`, and the periodic check with it, on the flow as
  it is at the end of the day (the importer's inout rules, the model's set and reset):
  **49 of 49**, 23 minutes.
  ```
  python3 tools/silicon/bench/exp_vcopy.py
  ```

* **2026-12-05** (branch `fitter-next`; the user: "bench is available again. verify the
  things we've worked on") —
  * **Firmware 4** flashed (`make -C tools/silicon/bench flash`, 2904 bytes) and checked with
    `exp_ring.py`: the divider taps 16,265 and 8132 per second, a ratio of 2.0000, the
    oscillator 66.61 MHz, the stretch 0.01 µs per counted edge (firmware 3: 9.30). The rings
    again: feedback 85.5 MHz (half period 5.84 ns), pin 85.8 MHz slow slew and 94.7 MHz fast
    (−0.01 and −0.57 ns): the measurement of 2026-12-03, corrected then by calculation, comes
    out the same uncorrected.
  * **Tri-states on the chip** (spec F7.4.2a had only proofs): `tests/rtl/vtri.v`, P4 with
    two drivers and P5 with a Z in a `case`, the enables and data on the bench's four input
    lines. All 16 input combinations twice, high impedance detected as in `exp_oe1.py`: 32 of
    32. With both drivers on and different data the pin drives 1, the OR, as the spec says.
  * **The audit stopped the new design first**: its fit has a macrocell that receives a
    cascade and has no product term of its own in the sum without the XOR's term (`casin:
    receives XorB=0 Pt2Mux=0 Pt1Mux=0 CasMux=0 own_sum=0`), which no vendor fit and no bench
    image had; the RTL test failed on it, PROVEN or not. After `exp_vtri.py` had passed with
    that image, `coverage.py` (our fits of the dev image's runs, the vendor's fits still on
    disk, the 95 vectors, the bench images without the ring and vendor-fitted ones): 0
    combinations without evidence, 126 covered. One line added to `covered.tsv`, from the
    tool's output; the committed lines kept as they were (two would have changed from
    `vendor` to `bench` only because part of the vendor corpus of 2026-12-02 is no longer on
    disk).
  * **Periodic check** on the fitter of 2026-12-04 (placement rules, wide XOR candidates,
    special functions flattened, tri-states), with `exp_vtri.py` added: 47 of 47, 21 minutes.
  ```
  make -C tools/silicon/bench flash
  python3 tools/silicon/bench/exp_ring.py
  python3 tools/silicon/bench/exp_vtri.py
  tools/silicon/check.sh
  ```

* **2026-12-04** (no bench: the user, "the bench is currently unavailable") — **Firmware 4,
  unflashed.** The count command's window by Timer2 (CTC, 1 ms compare matches, the flag
  polled) in place of `_delay_ms`, which the pin-change interrupts stretched. `bench.py`
  accepts versions 3 and 4. Compiles; not on the Uno (open issue).

* **2026-12-03** — **A pin read back, timed with ring oscillators** (log 04's open issue, spec
  F8.5 item 3). Images written in the configuration text form (`exp_ring.py`): a ring through
  the macrocell feedback (MC50, `x = !fb`) and one through its own enabled pin (MC37, pin 30,
  not wired on the bench, `x = !pad`), each clocking a 13-stage ripple counter (PT4 clocks)
  whose last stage the Uno counts on P4/P5. The first calibration failed: the bench's 66.6 MHz
  oscillator through the same counter counted 69.3 MHz. Taps after 12 and 13 stages counted
  19,182 and 8805 per second, not a ratio of 2: the Uno's one-second window is a busy loop
  (`_delay_ms`) that its pin-change interrupts stretch, 9.3 µs per counted edge, so a count c
  of a rate f is f / (1 − k f). Solved from the two taps (no assumption about the
  oscillator): 66.67 MHz, as `vblink` has it. Corrected: the feedback ring 83.4 MHz (half
  period 6.00 ns, the model 8 at -10); the pin ring 83.8 MHz with slow slew (5.97 ns) and
  92.9 MHz with fast (5.38 ns). So the output buffer is in the path (the slew fuse changes
  it), but on an unloaded pin it is no slower than the feedback, where the model adds 5 ns
  (slow) and 1 ns (fast), the datasheet's maxima at 35 pF. The model keeps them as a bound.
  Bench counts above a few kHz need that correction (the README says so).
  ```
  python3 tools/silicon/bench/exp_ring.py
  ```

* **2026-12-03** (branch `fitter-next`; the user: the still open issues) — **The vendor's pad
  feedback, on silicon (vendor defect 1).** `tests/rtl/voecnt.v`: a 2-bit counter on P4/P5
  whose outputs OE1 enables, built by our flow (`--emit-tt2`) and fitted from the same `.tt2`
  by `fit1508` (wine, the flow's vendor command line; both images keep JTAG). The vendor feeds
  `q[0]` back as `MC16.pad`, ours as `MC16.fb`; `equiv.py`: ours PROVEN, the vendor's FAIL
  (step 1988, pin 4). On the bench (`exp_voecnt.py`): clear, count to q with the outputs on,
  OE1 off, the bench drives the pins to w, one clock, outputs on, read. All 16 (q, w) twice:
  the vendor's image gives `!w0` and `q1 ⊕ w0` in 32 of 32 rounds (it counts from the pin),
  ours `q + 1` in 32 of 32. So the defect is real on the chip, not a reading of the model,
  and the pad entry of a disabled output reads the external level (spec F2.8 rules 12 and 16,
  F7.1 now *silicon*). `voecnt` joins the silicon designs and the periodic check (ours only).
  ```
  target/release/atf15xx-tool build tests/rtl/voecnt.v --top voecnt -d ATF1508AS-PLCC84 --emit-tt2 -o .scratch/silicon/voecnt/ours
  (cd .scratch/silicon/voecnt/vendor && sh ../../../../tools/fuzzers/common/fit.sh $(cat ../ours/voecnt.vendor-cmd))
  python3 tools/silicon/bench/exp_voecnt.py .scratch/silicon/voecnt/vendor .scratch/silicon/voecnt/ours
  ```

* **2026-12-03** (branch `fitter-next`; the mapper's proofs in the dev image, worklog 10) —
  **A clock enable on the third global clock.** One more fit stopped by the audit:
  `vblink_slow` with a register enabled through its clock-enable product term and clocked
  from GCLK3 (P81). The vendor corpus has that enable with the other two clock codes only.
  New bench design `tests/rtl/vce3.v` (q loads d·g when e1·e2; the enable is the cheapest
  mode by construction), proven, programmed, 300 random steps: 68 loads, 232 holds, none
  wrong. The register only loads or holds, so the bench clock line's double edges cannot
  disturb the check.
  ```
  target/release/atf15xx-tool build tests/rtl/vce3.v --top vce3 -d ATF1508AS-PLCC84 -o .scratch/silicon/vce3
  python3 tools/silicon/bench/exp_vce3.py
  ```

* **2026-12-03** (branch `fitter-next`; the mapper's first proofs, worklog 10) — **A lender in
  the middle of a chain, two more settings.** Four fits of the mapper (`timer16`, `alu8`) were
  proven but stopped by the audit of macrocell settings (F2.9a): a lender cell with cascade in
  and out whose product goes inverted into its register (`Invert` = 1), or to its
  combinatorial feedback. The scan's fits never had them. `bench/exp_chain.py` now takes
  `inv` or `comb`: it patches the lender's macrocell of the `chain` image, checks that the
  image has the setting (`atf15xx-sim combos`), programs it and runs the same 60 steps: 61/61
  each.
  ```
  python3 tools/silicon/bench/exp_chain.py chain inv
  python3 tools/silicon/bench/exp_chain.py chain comb
  ```
  * A third setting the same day, from the next run of the mapper's proofs (`timer16` on the
    ATF1504AS): the product inverted on the combinatorial feedback (`chain ncomb`), 61/61.
  * Two wrong starts. Variants of the design (`s` declared active low; `s` combinational)
    did not give the settings: the `.tt2` path fitted the first without `Invert` and
    collapsed the second into Y. Patching the image does.
  * The first `inv` run failed its first check, and the cause was the experiment: the
    boundary-scan sample of `s` is the macrocell's XOR output (its product), which equals the
    register only after a clock with unchanged inputs. With `Invert` it reads 1 before the
    first clock while the register is 0. The register is compared from the first clock on.

* **2026-12-03** (branch `fitter-next`; the user: keep going on the open issues) — **The
  output enable from PT5 with PT5 in the sum: never enabled, on silicon** (spec F2.8 rule 13,
  F2.3.2; inferred since 2026-11-24). `designs/oept5.tt2`: Y on P4 = b, enabled by PT5 = e·d.
  `bench/exp_oept5.py` patches MC16's `Pt5Mux` and `Pt5Func` to their four settings, programs
  each and reads the pin as 0, 1 or high impedance for the 8 inputs (the bench drives the
  line to 0 and to 1 through its 1 kΩ and releases it: an undriven line reads what the bench
  drove). With `Pt5Func` = 0 and PT5 in the sum the pin is high impedance for every input,
  which rules out the two other readings (enabled by PT5 anyway; always enabled). The other
  three settings as modelled: enabled by PT5; always enabled; always enabled with PT5 in the
  sum (the pin is b ∨ e·d). 4/4. The simulator and `decode`'s `oe_effective` already had it;
  the experiment is in `tools/silicon/check.sh`.
  ```
  target/release/atf15xx-tool fit tools/silicon/designs/oept5.tt2 -d P1508C84 -o .scratch/silicon/oept5/oept5
  python3 tools/silicon/bench/exp_oept5.py
  ```

* **2026-12-02** (branch `fitter-next`; the user: go after the recorded open issues) — **The
  Verilog-flow check that failed every other run: it was `vcount`'s clock line.** The check
  keeps each experiment's output since the last entry; at the next failure
  `.scratch/silicon/exp_1.out` showed `vblink` right (33.3 Hz, reset) and `vcount` one count
  ahead of the model from step 167 on, 42 mismatches until the next reset: the known effect
  of the hand-toggled clock (Uno D4 → P81, 2026-11-30: 0.1 to 0.4 % of the steps, the
  vendor's fit of the same netlist alike). With about 330 enabled clock steps per run that
  fails about every other run, as seen (2 of 4, then 1 of 2). `exp_verilog.py` now reads all
  four bits over boundary scan on a mismatch: one count too many or a cleared counter right
  after an enabled clock step is reported as the bench's and the model follows the chip;
  anything else is a wrong count; more than 6 such steps in 500 fail the check as well.

* **2026-12-02** (branch `fitter-next`; the user: go after the recorded open issues) — **Every
  macrocell setting the fitter writes, against vendor fits and the bench** (spec F2.9a, F2.9;
  `tools/fuzzers/fuse-coverage`).
  * *The tool.* `atf15xx-sim combos` lists a fuse map's macrocell feature combinations by
    circuit (8 groups). `coverage.py` compares three sets: our fits (480: the 162 RTL runs
    under three goals), vendor fits (2435: the vendor fitter on those runs' `.tt2`, and the 95
    vectors), bench images (the ones `check.sh` runs).
  * *First result.* 85 combinations in our fits, 22 in no vendor fit. The vendor fits of
    our netlists never use the XOR term, so all XOR settings rest on the bench alone. With
    neither a vendor fit nor a bench image: a lender's register (238 macrocells: on the bench
    only as a combinatorial output), a foldback host that is a fast input register (237: the
    adder over foldbacks relies on it), an input register in the middle of a cascade chain
    (116), a lender in the middle of one (23), an XOR cell receiving a cascade (226, covered
    only by an ad-hoc build), an XOR cell whose sum is the cascade alone (33).
  * *Experiments, all passed.* `exp_txor.py` extended to D flip-flops: 16/16 settings as
    modelled (the D half is row 6 through a register, the lender's register included).
    `tests/rtl/vaccr.v` with `exp_vaccr.py`: 41/41, two foldbacks hosted on the input
    registers of P4 and P5. `designs/chain.tt2` with `exp_chain.py`: a 16-product parity
    whose chain runs MC13 → MC14 (input register) → MC15 (lender) → MC16: 61/61; the same
    design with `xor_split`, MC16 an XOR cell fed by the lender's cascade: 61/61. The last
    kind is accepted with a reason. (`.tt2` fits can now be given `density`, which the chain
    design needs for its lender.)
  * *Made a rule.* `covered.tsv` lists the 120 combinations with evidence; the RTL tests fail
    a fit with any other. Checked on the accumulator runs (10 pass).
  * *First catch, the same day, and a correction of the listing.* The adders with flat group
    carries (log 05) failed the gate in five fits: "a foldback host that uses the XOR term
    and receives a cascade". Reading the macrocells: the one below was a foldback-only host
    on an input pin's macrocell with the idle pattern (`CasMux` = 1, PT1 the foldback, no
    product term in the sum), so nothing arrives. The vendor's fits have 84 macrocells
    beside such a neighbour. `casin` now lists that as its own case and counts a cascade
    only when the lending macrocell's sum has something in it; `dq` leaves out the storage
    element's kind where no tap reads it. `covered.tsv` regenerated from the same sets.
  ```
  python3 tools/fuzzers/fuse-coverage/coverage.py --runs RTLOUT... --vendor atf15xx-fit/tests/vectors \
      --bench .scratch/silicon --exclude patched
  python3 tools/silicon/bench/exp_txor.py
  python3 tools/silicon/bench/exp_vaccr.py
  python3 tools/silicon/bench/exp_chain.py chain
  python3 tools/silicon/bench/exp_chain.py chainx
  ```

* **2026-12-02** (branch `fitter-next`; the user: do the foldback form for accumulators) —
  **A T flip-flop has no product term on its XOR** (spec F2.8 row 6a, F2.9).
  * *How it showed.* The new accumulator form put the addend bit on the XOR's product term of
    a T flip-flop (`T = b ⊕ carry`). It was PROVEN against the source. As a new fuse
    combination it got a bench design before being committed: `tests/rtl/vacc8.v`, an 8-bit
    accumulator whose addend is made of two pins, all registers read back over boundary scan
    (`bench/exp_vacc8.py`). On the chip: 8 of 41 checks right.
  * *Narrowing it down.* 60 single steps recorded; the wrong bits were always the same two,
    both T flip-flops with `Pt2Mux` = 1. For the one whose terms were all visible (MC15:
    PT2 = b0, sum = b1·q0) the next state over (sum, pt2, Q) was `Q ⊕ !sum` whatever PT2 was:
    the chip toggled as if PT2 were 1.
  * *The experiment.* `designs/txor.tt2`: MC16 a T flip-flop with PT1 = e·a, PT2 = d·b on
    GCLK2; `bench/exp_txor.py` patches `Pt2Mux`, `CasMux` and `Invert` to all 8 combinations
    (`atf15xx-sim mc --set`), programs each and clocks it through 96 random input steps,
    tabulating the next state over (pt1, pt2, Q). All 8 are
    `next = (CasMux ? P : sum) ⊕ Invert ⊕ Q` (P = PT2 if `Pt2Mux` else 1): the register's Q has
    the XOR's B input, where row 6 has `Invert ∧ P`. `Pt2Mux` = 1, `CasMux` = 0, `Invert` = 1
    rules out the simulators' reading (row 6, then `⊕ Q`). prjbureau says it (`xor_b_mux`,
    values `VCC_pt12` and `ff_qn`: whether the XOR's second input is driven by the storage
    element), and the fitter's own lender rule did ("not a T flip-flop, whose XOR input reads
    Q", F4.3, 2026-11-29); the XOR split of 2026-11-24 did not ask.
  * *What had been wrong, and for how long.* Since 2026-11-24 the general XOR split was applied
    to T flip-flops too. In the day's RTL runs: 35 macrocells in 15 of 161 runs per goal
    (`acc8` to `acc32`, `fifo_ctl`, `nco12`, `quadpos` and their pinned versions), every one
    PROVEN, because both simulators had the same reading. None of the bench designs had the
    combination, so no silicon check had seen it. With the corrected model the earlier
    `acc8` image is FAIL against its source, as on the chip. `.tt2` fits were not affected
    (the general split is the Verilog flow's default only).
  * *After the correction* (log 02, log 04): `vacc8` as the fitter builds it (8 T flip-flops,
    6 foldbacks), as D flip-flops with the XOR term, and as a lookahead adder over foldbacks
    (spec F9.15: D flip-flops, `fold·fold` on the XOR term, foldbacks in the sum, 13
    foldbacks): 41/41 each. `tools/silicon/check.sh` now runs `exp_txor.py` and two of the
    `vacc8` builds, and checks that no T flip-flop of `vacc8` has PT2 on its XOR.
  * *Periodic check*, the final tools: 27 of 27.
    ```
    tools/silicon/check.sh
    python3 tools/silicon/bench/exp_txor.py
    ```
  * *Lesson for the process.* PROVEN means equal to the model. A fuse combination the vendor
    never writes and the bench has never seen is *inferred* however many proofs pass; such
    combinations get a bench experiment before the fitter may use them.

* **2026-12-02** (branch `fitter-next`, the day's final tools: lookahead adders, pinout
  refits, cascade-or-foldback choice) — **Periodic check: 19 of 19**, after a run with 18
  (the Verilog-flow check again; run directly three times right after, it passed three times).
  That check has now failed inside the full check in 2 of 4 runs of the day and in none of 5
  direct runs, always the known hand-toggled-clock effect or something that only shows in the
  full sequence; the check threw the experiment's output away, so it could not be told. The
  check now keeps every experiment's output (`.scratch/silicon/exp_<n>.out`) and names the file
  on a failure. On the chip in this run: `vcnt40` with two retimed group registers, `vblink`
  with three retimed nodes.

* **2026-12-02** (branch `fitter-next`) — **The bench's Verilog designs are `tests/rtl/v*.v`
  now** (also RTL tests; log 05), and `check.sh` builds them from there. The check after the
  move, with the shared fit cache and the pruned scan: 18 of 19; the one failure is
  "Verilog flow (vblink at 66.6 MHz, vcount)", which passed twice when run directly on the
  same images right after (`exp_verilog.py`: `vblink` 33.3 Hz on both outputs, `vcount` 500
  random steps without a mismatch): the known intermittent effect of `vcount`'s hand-toggled
  clock (2026-11-30). The check does not keep that experiment's output, so which of its two
  parts failed in the run is not recorded.

* **2026-12-02** (branch `fitter-next`) — **The periodic check with the day's fitter:
  19 of 19 pass.** `tools/silicon/check.sh` (7 min). What it put on the chip that is new:
  `vcnt40` built with block-sized groups and retiming (39 T flip-flops and 2 group registers,
  42 macrocells; spec F9.8a, F4.2b): 36/36 over boundary scan and 18/18 driven over EXTEST;
  `vblink` with 3 retimed nodes at its 66.6 MHz oscillator; `vxor` with its longest path
  flattened (F4.2c); every build with outputs routed through their feedback
  (`Options::feedback_first`) and with lender compaction. The lender test and its negative
  control as before.

* **2026-11-30** (branch `retire-wrappers`) — `tools/silicon/check.sh` without Docker: it builds
  with the host's Yosys (0.69) and proves with the host's Yosys and Verilator. First run: 16 of 19,
  `voe1` and `fold4` only BOUNDED 0 (the harness did not take newer ABC's answer for latch-free
  miters, fixed: log 04) and the Verilog-flow check (`vcount`'s clock line, below). Second run:
  **18 of 19**, all 8 images PROVEN, every bench experiment right, the lender negative control
  as expected; the one failure again `vcount` (a separate run of `exp_verilog.py` just before:
  `vblink` 33.3 Hz, `vcount` 0 of 500 wrong).

* **2026-11-30** — **Periodic silicon check of `main` (243cda2)**, at the user's request, now one
  command: `tools/silicon/check.sh` builds every bench design with the current tools (Verilog
  through the Yosys flow, `vblink` with `--fmax 66.6`; `.tt2` through the fitter, `inreg_cascade`
  with `input_registers=on`, which its experiment needs), proves each with `equiv.py` (8/8
  PROVEN), programs and exercises them (11 experiments incl. the lender negative control) and ends
  with a correct image on the chip; one line per check. New `bench/exp_fold4.py` (the two-level
  foldback OE, high impedance detected as `exp_oe1.py` does; before it was an inline check),
  `exp_dbg_seq_vcnt40.py` now exits nonzero on failure. Result: 18 of 19 checks pass (Results).
  Found on the way:
  1. **`atf15xx-tool sample --json` and the all-macrocells view dropped the 36 macrocells without
     an input cell** on the ATF1508AS (no pad on the die, or a JTAG pin's), with their `oe`/`out`
     cells, which spec D1.1 says every macrocell has: `snapshot::macrocells` required the input
     cell. `exp_inreg_cascade.py`, ported to `sample --json` on 2026-11-25 and never rerun (log
     00), reads MC127, one of those, and failed. Fixed (`McState::pad` is optional; JSON `"pad":
     null`), test `jtag_mock`; on the bench `sample` lists all 128 and the experiment passes
     32/32 again. Named signals (`sample --map`) were not affected (they read the `out` cell).
  2. **`vcount` miscounts on the bench, with the vendor's image too.** `exp_verilog.py` passed
     (500/500) in the first run and failed 5/500 in `check.sh` an hour later, with the same image
     (the flow is deterministic: a rebuild gave the same JED). Longer runs: 10–34 mismatches per
     2,000 steps, in bursts that end at the next reset, the same with the unused dedicated inputs
     (P2, P84) driven low. Reading all four counter bits over boundary scan at each burst's first
     step: 8 bursts are one extra count (an edge counted twice), 3 a cleared counter, all on
     enabled clock steps. The vendor's fit of the same netlist (our `--emit-tt2` `.tt2`, pins
     kept; PROVEN equal to `vcount.v`) programmed in turn with ours, same stimulus seed: vendor 7
     and 8 bursts per 3,000 steps, ours 4 and 4, at different steps every run. So it is the
     bench's hand-toggled clock line (Uno D4 → P81 by a direct wire, `pulse` from firmware) and
     the reset/supply, not the fuses (*inferred*: ringing or ground bounce; a series resistor on
     D4, as D5 has, or a cleaner ground would confirm). The clock tests on D9 (Timer1 bursts,
     `vcnt40`, the `seq` session) were clean. `exp_verilog.py` stays strict; at these rates (4 to 11 bursts
     per 3,000 steps) a 500-step run passes in a sixth to a half of the runs.
  Also: no `/dev/ttyUSB*` is normal on this host (the FT232H has no tty; OpenOCD uses libftdi;
  the Uno is `/dev/ttyACM0`): an earlier report today wrongly called the bench disconnected.

* **2026-11-29** — Silicon check of the fitter's new lender cells (spec F4.3), at the user's
  request to check on real silicon now and then, driving designs with the debugging harness and
  boundary scan. `bench/exp_lender.py` generates a combinational design that runs out of
  macrocells (20 parity outputs with a cascade helper each, 80 kept one-product nodes, 16 OR
  outputs), fits it with our fitter (8 lender cells), proves it (`equiv.py --tt2`: PROVEN),
  programs it through `program.sh` and drives the 8 inputs over EXTEST (`atf15xx-tool seq`),
  reading all 36 outputs: 72/72 vectors right. Negative control: the same image with one
  lender's `Invert` fuse flipped makes exactly its reader `O14` wrong (6 of 72). The Uno was
  running the SPI-slave firmware from `examples/spi/uno`, which drives some CPLD pins; it now
  runs the bench firmware again (`make -C tools/silicon/bench flash`). It is at `/dev/ttyACM0`.
  Found on the way: `atf15xx-sim mc --set` failed on every file ("invalid fuse checksum") since
  the JEDEC reader verifies checksums: `patch_jed` re-read the patched text with the old
  checksum in it. Fixed (the checksum is computed from the text without its `C` field), test
  `info::tests::patched_jed_reads_back`; the bench's fuse-patch experiments work again.

- **2026-11-25**: SPI example on the bench (`examples/spi`, ATF1508AS-PLCC84, 66.6 MHz): the JTAG
  session drives the bus, the Uno is the SPI slave (the example's own firmware,
  `examples/spi/uno/spi_slave.c`: `x`/`y`, bit-banged on INT0; the bench firmware is unchanged). Findings: (1) SPI *through* EXTEST (pins following the design once per scan) fails at
  1 kHz: scans take 0.28-0.39 ms with jitter, more than an SCK level can tolerate; fixed by
  handing the pins back to the design during the transfer (`seq release`), the bus keepers
  holding the bus. (2) About one bus write in fifty latched a wrong data bit, at any TCK
  (400 kHz-4 MHz): the original design latches D on the first CLK after /WR, inside the
  strobe's switching transient (cs_n and wr_n switching in one scan made it worse, 8/120 vs
  2/120). Fixed by a 2-flop strobe synchroniser (`STROBE_SYNC`): 0 of 400 writes wrong. Not a
  keeper problem (the failing pins were driven). (3) TCK 10 MHz corrupts the IDCODE on this
  wiring; 4 MHz is the practical maximum. Result: 64/64 bytes both ways at 1.02 kHz and 254 Hz.
* **2026-11-25** — `bscan_map.py` reads the Atmel BSDL from the prjbureau submodule
  (`external/prjbureau/bsdl/`, Atmel's copyright, read only). The PLCC84 file (`1508AS_J84.BSD`)
  gives exactly the same 352-cell map as the PQFP100 file the silicon-verified map was built from
  (cells, kinds, opcodes identical), and the 60 pin–macrocell pairs it states agree with `arch.json`
  (the other 4 PLCC84 I/O pins are the JTAG pins, listed as internal cells). Reproduce:
  `python3 tools/silicon/bscan_map.py external/prjbureau/bsdl/1508AS_J84.BSD P1508C84 ATF1508AS-PLCC84`.

* **2026-11-24 (bench)** — Flashed the Uno with `bench.c` (all lines start as inputs). First read: P4
  "toggled" at exactly 60 Hz — mains hum on undriven lines (the pull-up test showed all lines
  floating). The vendor JED then drove P4 at 33 Hz and the vendor run's first IDCODE read
  0xffffffff, i.e. the chip had not been responding when our image was measured (bench wiring in
  progress): reprogrammed ours → 33.5 Hz, identical to the vendor. **Not a fitter bug** (first
  suspicion retracted). Then: state/priority experiments (hand `.tt2`, our fitter); Verilog-flow
  designs. `vblink` (66.6 MHz) did not toggle; the same logic on a bench clock toggled 21–1020
  clocks late, non-deterministically. Ruled out the bench clock (vcount: 36 random bursts exact)
  and the counter (vcnt20: exact); the remaining difference turned out to be the floating P2/P84
  (driving them fixed it; floating them again reintroduced misses). With inputs driven,
  `vblink_slow` is exact with or without foldback, and `vblink` at 66.6 MHz still fails: logic depth
  4 array passes (timing data F8: f_max ≈ 25–43 MHz). Forced-foldback truth table 64/64.
  Dead end: suspecting the foldback host (MC46 = pin 24, floating pad) — the no-foldback build
  behaved the same once inputs were driven.

* **2026-11-24** — Read the user's notes (breakout-atf1508as README: JP2 2-3 puts 12 V on OE1 for
  recovery; FT232H wiring and OpenOCD commands in P80C550-SPM-CPLD). Noticed the board's example
  (`Example/build-hdl.bash`) fits with `-strategy jtag off` — programming its JED would lock JTAG.
  Scanned the chain read-only, traced the JTAG fuse (vendor diff, all user JEDs, SVF bit), wrote the
  guard with negative controls, fitted `blink` with our fitter, checked equivalence, programmed,
  verified, and ran a verify negative control.

## Open issues

* **Fuse settings in pairs** (2026-12-02): the audit of `tools/fuzzers/fuse-coverage`
  takes the macrocell's circuits one at a time. Open: settings of two groups together (e.g.
  the combinatorial output or feedback of a macrocell with `XorB` = 1, which the fitter does
  not use), and the vendor set, which is only the vendor's fits of our netlists: the feature
  corpus of `tools/fuzzers/fitter-macrocell` is no longer on disk; regenerating it would also
  say whether the vendor's `-XOR_Synthesis` ever touches a T flip-flop.

* `vcount` on the bench: hand-clocked edges on D4 → P81 are occasionally counted twice and the
  counter occasionally clears (2026-11-30; the vendor's image too): bench wiring (series resistor,
  ground) to look at. Since 2026-12-02 `exp_verilog.py` reads the whole counter over boundary
  scan on a mismatch and tells this effect from a wrong count, so the check no longer fails on it.
* ~~**The periodic check has not run on the fitter of 2026-12-04**~~: run 2026-12-05, 47
  of 47 (journal).
* ~~**Bench firmware 4 is not on the Uno**~~: flashed 2026-12-05; the calibration reports
  0.01 µs per edge (journal).
* Cold power-up state (needs power cycling the board); f_max of whole designs (the bench can
  clock GCLK2 up to 8 MHz only; the 66.6 MHz oscillator is the only fast clock). Slow vs fast
  slew on an unloaded pin and the speed of one logic level: measured with ring oscillators
  (2026-12-03, `exp_ring.py`, journal).
* ~~Depth: … Still to do: XOR synthesis, timing-driven choice of the cascade length, and a
  timing check (F8.5).~~ All three are in the fitter: the mapper's XOR-term mode (spec F11.4),
  its delay bound (F11.6) and the timing analysis of every fit (F8.5); `vblink` fits for
  66.6 MHz and runs at it in every periodic check (struck 2026-12-03).
* ~~Floating dedicated inputs: warn in the flow when `pin_keep off` leaves GCLK/OE/GCLR pins unused.~~ The flow warns (`flow.rs`, pad hazards; checked 2026-12-02).
* **Inferred, need silicon** (from the former HANDOFF): the 1502AS GOE invert bits (prjbureau
  `C+10−n` vs the vendor `C+3+n`, F2.7; needs an ATF1502AS on the bench). ~~OE-PT5 when PT5 is
  in the sum = never enabled~~: confirmed on silicon 2026-12-03 (`bench/exp_oept5.py`).
* ~~**Vendor-defect tests the bench can settle** (log 02)~~: both settled. (3) the vendor's
  `blink.v` polarity: confirmed (results table). (1) the pad feedback of an OE'd output:
  confirmed 2026-12-03 (`exp_voecnt.py`, journal).

## Artifacts

* `tools/silicon/{jtag_guard.py,program.sh,README.md}`, `tools/silicon/bench/` (Uno firmware + host
  library + experiment scripts), `tools/silicon/designs/` (Verilog test designs).
* Scratch: `.scratch/silicon/blink-ours/` (JED, SVF, verify SVF, OpenOCD log), `.scratch/jtag/`
  (JTAG on/off experiment). The user's board repositories are not kept: their designs are
  in `examples/shift-register` (breakout-atf1508as `Example/`) and `examples/spm`
  (P80C550-SPM-CPLD), whose READMEs give the source and commit.
