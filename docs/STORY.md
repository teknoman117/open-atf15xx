# The story so far

*A running narrative of the open-atf150x project, kept as raw material for a blog post. Newest
chapters at the bottom. Each chapter: what we set out to do, what happened, what surprised us,
what went wrong, and the numbers. The technical record lives in `docs/worklog/`; this file is the
human version.*

---

## Prologue: old chips, dead tools

The Microchip (formerly Atmel) ATF1502/1504/1508 are 5 V–tolerant CPLDs that are still in
production and still useful, especially for retro-computing glue logic. Their toolchain is not:
WinCUPL from the early 2000s, a set of command-line "fitters" (`fit1502.exe`, `fit1504.exe`,
`fit1508.exe`) and **ATMISP**, a Windows GUI that turns a fuse file (`.jed`) into an SVF file that a
JTAG programmer can play. Atmel once had a Verilog compiler for these parts; today it is effectively
impossible to obtain.

The goal: **Verilog in, programming file out, with open-source tools only**, using
**Yosys → our own fitter → `.jed` → SVF**. The ancient vendor tools stay around as *oracles*:
ground truth to test against, never part of the flow.

## Chapter 1: ATMISP, the GUI that wouldn't talk (2026-11-19)

**The ask:** "This program is GUI only. Can you define a specification for all the conversions it
does, and then build a command-line version?"

**The approach:** treat ATMISP as a black box. Everything it does would be learned from what it
writes for inputs we make up, so that anyone with the program could repeat the whole process.

**Second surprise:** ATMISP has a headless mode (`ATMISP.exe file.chn -1`), but it only drives the
USB cable. SVF output exists *only* behind the GUI's "Write SVF file" checkbox.

**The trick:** a tiny Win32 program (`drive.c`, cross-compiled with MinGW) that starts ATMISP under
wine, finds its dialog controls by resource ID (1019 = SVF path, 1020 = checkbox, 1022 = revision,
1007 = Run), fills them in, presses Run, dismisses message boxes and scrapes the transcript list box.
Wrapped in a Python runner inside a wine virtual desktop, the GUI became a 10-second-per-case test
oracle. Over the project it ran a few hundred cases.

**The best trick of the chapter: let the program map itself.** ATMISP rearranges JEDEC fuses into
the chip's programming rows, differently for every family. Instead of guessing the shuffle, we
handed it JEDEC files in which every fuse spells out its own index in binary, one bit of the index
per file (seventeen files per family, plus all-zero and all-one files to spot constant cells).
Reading the rows back out of the SVF gave the exact fuse → (row, column) map for every family.
Those maps, compressed into a few formula tables, became the spec. A test *parses the spec's own
Markdown tables* and checks them against the code.

**Archaeology finds** (all reproduced by our implementation, because byte compatibility was the
target):
- Rev C SVF delays are 1000× too short: ATMISP divides microseconds by `TCK × 1000`.
- Every wait gets a stray `+1 µs` (50 ms prints as `50021E-6`).
- One 1508BE scan prints a **stray byte**, a backtick inside a hex
  number: `SDR 9 TDI (\`00)`. That is invalid SVF, and it is the same on every run.
- JEDEC fields of 200 bytes or more crash the program or corrupt its output; fuse digits 2–9 are accepted and
  produce garbage; the JEDEC checksum is never checked.
- Line 2 of a chain file is always thrown away, whatever it contains.
- Device names with "SE" in them crash the program.

**Mistakes worth admitting:** my first JEDEC regex skipped every other fuse field. My first guesses
about the 200-byte limit and over-long fields were both wrong; the oracle corrected them. A
path-handling bug later made one of my own checks compare ATMISP's output with *itself*. It passed,
of course.

**Result:** an 11-chapter spec, and `atmisp`, a Rust CLI byte-identical to ATMISP on 139
recorded cases and all 16 Microchip sample designs.

## Chapter 2: The fitters (2026-11-23)

**The ask:** work out what `fit1502/1504/1508` do, build open fitters, and document how pins,
nodes and buried macrocells map into the `.jed`.

A background agent ran thousands of synthetic `.tt2` designs through the vendor fitters under wine,
varying one feature at a time and diffing the fuse files. The interconnect (UIM) tables agreed
with 27,000 routing observations without a single mismatch. Every fuse of all three families got
a documented meaning, each marked as oracle-verified, labelled by the vendor's own output,
external, or inferred.

**A familiar bug:** the oracle's JEDEC reader skipped every other fuse field, the same mistake as
in Chapter 1. Everything was re-derived after the fix.

**Result:** Rust fitter crates that turn `.tt2` into `.jed`, byte-identical to the vendor 96.8 %
(1502), 98.0 % (1504) and 91.2 % (1508) of the time on synthetic designs. 7 of the user's 8 real
designs fit and are functionally equivalent.

## Chapter 3: prjbureau, and what it isn't (2026-11-23)

whitequark's **prjbureau** had documented ATF15xx fuses years earlier. The assumption was that it
connected to nextpnr, the open place-and-route tool. Reading its source rather than relying on
memory showed otherwise: prjbureau is a **fuse database plus docs and JED↔SVF tools**. It has
**no fitter**, and nextpnr appears only in its acknowledgements. Its Verilog flow hands a
hand-written netlist to the *vendor* fitter via EDIF and needs a library file (`aprim.lib`) that the
user's WinCUPL install doesn't have.

Cross-checking paid off both ways. prjbureau agreed with our maps on every fuse it covers. It also
showed that ATMISP's own fuse annotations number product terms **backwards for half the
macrocells**, and a fitter experiment confirmed prjbureau's numbering is the functional one. In
return we added BE-series programming to prjbureau (kept as local patches), which upstream lists as
"not investigated".

The user's note: prjbureau was said to work with the ATF1502, untested with the 1504 and 1508,
"and ironically, I have samples of the latter two but not the first."

## Chapter 4: Proving it, not just fitting it (2026-11-24)

"Verilog simulation is a solved problem, so we need to ensure the resulting design matches the
Verilog." So a simulator agent built a `.jed` → chip-model decoder, a `.jed` → Verilog emitter,
and an equivalence checker: formal proofs with Yosys/ABC, plus co-simulation.

**The vendor fitter has bugs, and the checker proved them:**
1. On outputs with an output enable, it feeds the register back from the *pin*, so the logic breaks
   whenever the output is disabled.
2. It silently truncates the `-open_collector` list after 43 entries. **The user's real
   `shift-register` board has 20 outputs that are push-pull rather than open collector**, a
   genuine hardware finding from software archaeology.
3. When its first placement fails, its second, cascade-based pass inverts register polarity; seen on
   the user's `blink.v`.

Our fitter produced no wrong result on any design it fitted.

## Chapter 5: Verilog, all the way down (2026-11-24)

The open flow: **Verilog → Yosys (pinned v0.71) → Rust importer → our fitter → `.jed` →
`atmisp` → SVF**, one command: `atf15xx-tool build design.v -d ATF1504AS-PLCC44 -o out/`.

**Surprise:** Yosys removed `abc -sop`, the sum-of-products mapping the prototype relied on, in
v0.69. The importer now builds the sum-of-products equations itself from Yosys's gates, and packs
shared logic better (51 cells instead of 91 on one SPI design).

The equivalence checker found two real bugs in *our* fitter (a wrong clock edge, an output that
never drove). Both were fixed. Then the user's own Xilinx designs, `blink.v` and
`spi_controller_mode0.v`, retargeted to ATF15xx parts, were **formally proven equivalent to their
Verilog**. The vendor fitter gets both of them wrong.

## Chapter 6: The heat death of the universe (2026-11-24)

The proof engine stalled on `blink.v`: a 28-bit counter reached only 40 steps of depth in 300
seconds. The user: "if you made a 64-bit counter we'll be sitting here until the heat death of the
universe."

The fix was to stop counting. The fitter now writes a map from each Verilog register to its
macrocell. With it, the formal engine proves "matching states lead to matching next states", a
one-step induction proof, and the Verilator simulator periodically forces both models into the same
random state, so the top bits of a 64-bit counter get exercised without waiting 2⁶⁴ cycles. Every
check now has a hard time budget and ends with an honest guarantee line: PROVEN, BOUNDED, SIMULATED
or FAIL.

| | before | after |
|---|---|---|
| `blink.v` (28-bit counter) | 40 steps in 300 s, not proven | proven in ~1–2 s |
| 64-bit counter | "heat death" | proven in 2.6 s |
| broken 64-bit counter (wrong only near 2⁶² cycles) | — | caught in ~30 s |

Along the way the 64-bit counter crashed our fitter: any function with more than 64 inputs panicked.
The real fix was to stop collapsing logic past the 40 inputs a logic block can take, so carry chains
stay as intermediate nodes. A plain behavioural `count <= count + 1` now fits in 87 of 128
macrocells and is proven equivalent.

## Chapter 7: Timing charts hiding in plain sight (2026-11-24)

**The ask:** a better fitter needs to know how fast things are. "The documentation directory should
contain some timing data."

The datasheets have the classic Atmel timing model: a pin goes through the input buffer (tIN), the
interconnect (tUIM), the product-term array (tLAD), maybe a cascade (tPEXP) or a foldback (tSEXP),
the register (tRD) and the output buffer (tOD1/2/3). One surprise came early: added up, these
internal numbers reproduce the datasheet's headline pin-to-pin figures *exactly* for the -7, -10
and -15 grades (tPD1 at -7: 0.5 + 1 + 3 + 1 + 2 = 7.5 ns). For the slow -20 and -25 parts the
headline figures quietly include 2–5 ns of extra margin.

**The find:** the fitters' help text lists two options nobody had used:
`-strategy Verilog_sim sdf` and `-strategy tPD = N`. With them, the 20-year-old fitter writes a
gate-level Verilog netlist plus an SDF timing file. Every delay in it turned out to be a sum of
datasheet parameters, truncated to whole nanoseconds (7.5 ns became 7, 0.5 ns became 0).

Matching the delays against the datasheets gave each parameter its value and each cell its
recipe. A checker confirmed the recipes on 260 vendor-written SDF files: 52 designs at all five grades, 6,895 delays, every one explained. The
checker also showed what the vendor's timing model ignores. Slow slew is the vendor's *default*,
yet outputs are always annotated with the fast-slew delay, 3 ns optimistic at -7. The 10–15 ns
reduced-power adder is ignored too. The vendor SDF is a simulation aid, not sign-off timing.

The user's other question had a short answer. The fuses that route the global interconnect onto
each block's 40 inputs were already fully mapped in Chapter 2, with zero mismatches across 27,000
routings.

## Chapter 8: First silicon, and not bricking it (2026-11-24)

**The ask:** "Follow my notes … and you should be able to use openocd to program the attached
atf1508as cpld. Ensure you've traced the jtag enable / disable bits so you're not left unable to
program without me putting 12v on the erase pin."

The ATF15xx can give its four JTAG pins back to the design as ordinary I/O. Once that's programmed,
the only way back in is 12 V on the OE1 pin, which the breakout board has a jumper and a boost
regulator for. The first thing the notes turned up was a trap: the board's own example project is
built with `-strategy jtag off`. Programming it, the most natural first test, would have locked the
chip.

So the bit was traced three ways before anything was written:
1. The vendor fitter fitted the same design with JTAG on and with JTAG off. The fuse files differ
   in one special-purpose fuse (74115 on the 1508) plus the configuration of the four JTAG pins'
   macrocells.
2. All ten of the user's vendor-built JEDs agree with their command lines: fuse 74115 is 1 for
   `-jtag on` and 0 for `-jtag off`.
3. Flipping only that fuse and regenerating the SVF changes exactly one thing: a 4-bit write to the
   chip's special register goes from `f` to `b`.

A small guard script now refuses to program anything that would clear that bit. It was tested on
three images that must be refused, including the board's own example.

Then came first silicon. A read-only scan found the chip (IDCODE `0x0150803F`). The user's own
`blink` design for this board was fitted by *our* fitter and checked against the original over 33
million simulated cycles. `atmisp` turned it into SVF, and OpenOCD on a $15 FT232H board played
it: *"svf file programmed successfully for 3569 commands with 0 errors."* A separate readback
pass matched. To make sure that readback really checks something, a deliberate negative control
verified the chip against a *different* JED, and it failed. JTAG still answered afterwards.

## Chapter 9: An Arduino as a lab assistant (2026-11-24)

"So that you don't need me confirming things," the user wired an Arduino Uno to the CPLD: four
I/O pins through resistors, the global clear, the second global clock (on a timer-capable pin)
and OE1. A 2 KB firmware turned the Uno into a test instrument, and the chip could finally answer
for itself.

Its first answer was a lesson in humility. The LED pin "toggled" at exactly 60 Hz, which is
mains frequency: hum on a pin that nothing was driving. A first conclusion, that our fitter's
image didn't drive the pin, was wrong. The chip simply hadn't been responding while the bench was
being wired. Reprogrammed, our image blinked at exactly 33.5 Hz, just like the vendor's.

Then came a run of questions that had been marked "inferred" for days:

- **Reset or preset, when both are asserted?** Reset wins, both for the global clear and for a
  product-term reset, whichever arrives first.
- **What's in a register at start-up?** 0, whatever the polarity fuse says (after programming at
  least; a cold power-up still needs someone to flip the power switch).
- **Is the foldback line really the complement?** Yes. An exhaustive truth table that would have
  caught the opposite polarity came back 64/64.

Then came a proper mystery. The Verilog version of blink didn't blink at all at 66.6 MHz. On a slow
bench clock it blinked, but *late*: sometimes 21 clocks after 1,000,000, sometimes 267, different
every run. A synchronous circuit on a clean, slow clock has no business being random. Every
suspect was eliminated in turn:
- the bench clock: a 4-bit counter counted 36 random bursts of up to 200,000 pulses exactly;
- the carry chain: a 20-bit counter was exact up to a million;
- the foldback: a build without it behaved the same.

The culprit was two dedicated input pins that nothing was driving. With the bus keeper switched
off, they floated around their switching threshold in the mains hum, and that was enough to upset
logic elsewhere on the chip. Once both pins were driven, the slow blink was exact every time.

The 66.6 MHz failure was real, though, and the timing tables from Chapter 7 explained it to the
nanosecond. The user's CUPL blink computes every counter bit in one pass through the logic array.
The vendor's fit takes two passes, and ours took four. At 15 ns per clock, four passes don't fit at
any speed grade. The user's hint, "most wide counter examples have Xn.T = Xn-1 & Xn-2 & …", is
the fix: a wide counter is one product term per bit, not a carry chain.

The fix turned out to be a single number. Our importer could already turn counters into T
flip-flops, but it first expanded each bit's full next-state function, with a budget of 64
product terms. For a counter that wraps at 999,999, that expansion contains the complement of the
compare and blows past 64, even though the toggle function at the end is one or two terms.
Raising the budget to 1024 made 19 of the 20 bits single-term T flip-flops, and the build got
*faster*. Spilling the last bit over a three-macrocell cascade made the design single-level. The
Verilog blink then ran at 66.6 MHz: 33.40 Hz on the LED, on silicon.

What the episode showed is that the hard decisions in a CPLD flow, such as T or D, XOR or
cascade, which block a cell goes in, all need knowledge Yosys no longer has. Upstream Yosys
dropped its last CPLD flows. A quick probe showed that our own Yosys plugin builds and loads fine,
and that Yosys's coarse netlist still sees the counter as six word-level cells before it gets
ground into gates. A placement experiment found that our "fill block A first" placer leaves a
third of the interconnect headroom unused. Those numbers became the roadmap (spec F9).

Why had Yosys dropped them? The git history gives a precise answer. CPLD support lasted ten
years and was deleted in four days, 17 to 20 August 2026, just three months before this
project started. The PR descriptions explain the change in one word: "Yeet." The deletions were a
side effect of moving all of Yosys onto `abc9`. CoolRunner-II was "the one flow using `abc -sop`,
which has no XAIGER equivalent", and its author had agreed: "the flow as currently implemented
does not actually work all that well. As long as these architectures don't get _completely_
conceptually forgotten, I can accept needing to reimplement them to a higher standard." Nobody
complained. The place-and-route tools that consumed that output had been quiet since 2020. The
building blocks are still in Yosys 0.71, and sixteen lines of script rebuild `abc -sop` from
them, proven correct on a counter. The first attempt was silently wrong (a port-naming quirk),
and only the equivalence proof caught it (research note `docs/research/yosys-cpld-removal.md`).

## Chapter 10: The chip settles the arguments (2026-11-24)

With the bench wired up, questions stopped being matters of opinion. The user suspected that clock
polarity could be chosen per macrocell. It can, but not through any per-macrocell bit. Each of the
three global clock networks has its own source selector and inverter, so one pin can feed two
networks with opposite polarity. Fuse-patched JEDs showed it working on silicon. The vendor fitter
never does this; it spends a product term on a clock instead.

"You should definitely figure out how to make foldback terms work." A foldback is a NAND gate that
stays inside the block, so an OR of any number of literals is a single foldback product term (De
Morgan). Generalising the fitter's foldback factoring to any common factor, and trying both
polarities of every function, made `motioncontroller` fit. It was the last of the user's designs
that hadn't. A foldback whose product term reads other foldbacks (NAND of NANDs) passed its
silicon truth table too, and the vendor fitter turned out to use exactly that trick itself.

Then a real design: the user's P80C550 self-programming board, "iirc it barely fit". It did: 64
of 64 macrocells and 47 foldbacks. Checking it found three problems on our side:
- a harness bug that dropped address pins declared as `[15:10]`;
- a formal engine that let a bus write and its clock change in the same instant;
- a wrong guess in both of our simulators about what a macrocell sees when it lends its OR gate
  to a neighbour.

That last one is the best story of the chapter. Our models said the vendor's JED was wrong. The
user said it worked in hardware. Two one-fuse experiments on the bench settled it in the user's
favour: a lending macrocell's XOR sees a constant 1. The same bench also *confirmed* a vendor bug
claimed earlier. Programmed on the chip, the vendor's fit of the user's Verilog blink starts its
LED at 0 where the Verilog says 1, while our fit starts at 1.

With a partitioning placer (sharing interconnect inputs evenly instead of filling block A first)
and the new foldback factoring, our fitter now fits the self-programming board too, and the result
matches both the vendor's working JED and the CUPL source. The Verilog port of the same design is
the next hill: four interconnect inputs too many in one block.

Meanwhile an agent dug through Yosys's history. Upstream removed all CPLD support in four days in
August 2026, as part of a move to a single ABC9 mapping path, with the original authors' blessing:
"as long as these architectures don't get completely conceptually forgotten". This project is,
in a way, the not-forgetting.

## Chapter 11: Reading the vendor's homework (2026-11-24)

"You should try building the selfprogramboard with the vendor tools and reading its fit report …
maybe it's lowering to a primitive you don't yet use." It was. The vendor's report lists every
equation after mapping, and one name stood out: `XXL_375`. It is the SPI clock enable, an OR of
four products, built as a foldback that reads four other foldbacks, and then **copied into every
one of the four blocks**. Foldbacks never leave their block, so the vendor spends one product term
per block on each copy instead of a macrocell and an interconnect input. Twenty of its 47
foldbacks are that one signal.

Teaching our fitter the same trick took a string of small, honest fixes:
- foldback products that read other nodes;
- a collapse that leaves those nodes alone;
- a rule that a foldback line has only one polarity, so no rewrite may invert it;
- letting a macrocell host the very foldback it reads.

Then the Verilog port of the board needed 64 cells, exactly like the vendor. One wall remains: in
the first block, the interconnect multiplexers can't reach some of the signals, because *where* a
signal lives decides which multiplexers can select it. Placement has to choose positions, not just
blocks.

Along the way:
- **The flip-flop became stealable as an input register**, with D straight from the pin, verified
  on silicon.
- **The fitter now runs inside Yosys** as a plugin, writing byte-identical JEDs.
- **A crate audit replaced two hand-rolled random number generators.** A JEDEC crate written for
  the CoolRunner-II tools reads all 134 of our JEDs correctly. It also caught a checksum bug in
  our own fuse-patching tool on its first run.

## Chapter 12: Looking inside a running chip (2026-11-24)

"Figure out how to use openocd to read and possibly write input, output, and register state over
jtag." Every JTAG chip carries a boundary-scan register: a shift register with a cell next to every
pin, which an IEEE 1149.1 instruction (SAMPLE) photographs without disturbing the logic. A
chip's BSDL file says which bit is which. Microchip's website turned away the automated download,
and the datasheet folder had BSDLs for the 1502 and 1504 but not the 1508. A forum attachment
turned out to hold an Atmel-generated BSDL for a different 1508 package.

That raised a question: would the other package's map fit this chip? A first measurement of the
register said 300 cells, and the BSDL said 352. The 300 was a bug in the measurement: the marker
pattern was shorter than the register. Fixed, the chip measured 352 exactly, because the chain is
per macrocell and the package only changes the labels.

Every cell checked out on the bench: inputs, outputs, and a register's state. Writing worked too,
with EXTEST driving pins that the Arduino read back. The ATF15xx's scan cell sits on each
macrocell's *output multiplexer*, so a buried register is visible only if that multiplexer
selects it. For a macrocell with no output that choice is free, so the flow now always makes it.
Every register in a design built by our flow can now be read over JTAG by its Verilog name, while
the design runs.

## Chapter 13: The design that barely fit, from Verilog (2026-11-24)

The user's SELFPROGRAMBOARD (an 80C550 self-programming board, in CUPL) "barely fit", and the
vendor's fit used all 64 macrocells. Our fitter had matched that from the vendor's own
intermediate file for a while. From a Verilog port, it kept failing on one block, which wanted 37
of its 40 inputs and could not get them.

The reason is a detail of the interconnect. Each of a block's 40 input multiplexers can pick only
a few signals, and *which* ones depends on the macrocell a signal lives in: on the 1504, a
macrocell's feedback is reachable from exactly three of the forty. Assigning cells to the right
*blocks* is not enough; inside a block, the right *seats* matter too. A small local search now
shuffles buried cells between seats, scoring each arrangement by a bipartite matching. It took the
failing block from 4 unroutable inputs to 0, and the design fits in 60 macrocells: four fewer
than the vendor needed, from Verilog. It is formally equivalent, for as many steps as the
time budget allows, to both the Verilog and the vendor's JED, which the user confirmed works on
hardware.

Two smaller lessons came with it. The first version of the search was correct but slow. It
quietly cost an unrelated 64-bit counter its fit, because the flow ran out of time before
reaching the strategy that worked. The fix was to make the search incremental and to keep its
result only when it fully succeeds. The second lesson was a naming bug: `input [15:10] A` had
been numbered from zero, so its bit "A0" collided with the board's real `A0` line. As the user
pointed out, the CUPL original declares `A[15:10, 0]` as one field, which is why the port has
both.

## Chapter 14: Two jobs for one macrocell (2026-11-24)

The user asked a question that CUPL had never let them answer: can a pin's fast input register,
the flip-flop fed straight from the pad, share its macrocell with logic that does something else?

The fuse map gives a precise answer. The register's "D from the pad" setting reuses the fuse that
otherwise picks what drives the pin. With D from the pad, the pin is fixed to the register output.
A macrocell has only two exits, the pin and the feedback into the interconnect. If the register's
value goes out through the feedback, the combinational output has nowhere to go. Everything
*before* that output is still free, though: five product terms and an OR gate whose result can
be handed to the next macrocell through the cascade chain.

So the register costs nothing, and the macrocell is still a full product-term donor. The bench
confirmed it: one macrocell loaded P80 on every GCLK2 edge while also supplying five of the eight
product terms of a 4-input parity next door. All 32 combinations were correct, on the pins and in
the boundary scan. The fitter now packs that way by default.

## Chapter 15: Six truth tables settle an XOR (2026-11-24)

Every macrocell ends in an XOR gate, and three fuses decide what reaches its two inputs. The
vendor's fitter only ever uses three of the eight combinations: we scanned all 17,193 vendor JEDs
from our experiments to be sure. Our model had been fitted to those three. prjbureau's notes
made a different claim for one of the unused ones. XOR synthesis would need the others, so it was
time to ask the chip.

A new helper (`mcbits.py`) patches a macrocell's bits by name. One base design and six variants,
each programmed and swept through all 16 inputs, gave six truth tables. Two of them contradicted
our model. They all fit one rule: the cascade fuse doesn't just divert the OR gate, it *swaps*
the XOR's inputs. The "invert" fuse is really an enable on the second input. The old model's
prediction for "PT2 to the XOR, invert off" was an XNOR. The chip produced plain PT1: product
term 2 simply drops out. The vendor never writes that combination, which is why nothing had
caught it.

Both simulators and the oracle now follow the silicon rule, and each variant is proven equal to
what the chip did. The rule has a practical consequence: a macrocell that lends its OR gate to its
neighbour still has one product term of its own, which it can drive, inverted or not, to its pin.

With the rule settled, XOR synthesis followed. The vendor only ever does one thing with the XOR:
when asked (`-XOR_Synthesis on`), it turns `A·!B + !A·B` into PT1 = A, PT2 = B. Our fitter now
does exactly that, and 94 of the vendor's 95 XOR test fits match ours bit for bit. Before, none
did. Our flow goes further. Any function may become `g ⊕ p`, with one product moved to the XOR,
whenever that saves product terms. A 3-input parity drops from four product terms to three. The
chip agreed on all 16 input combinations.

## Chapter 16: A timing analyser that agrees with the chip (2026-11-24)

The bench taught the timing lesson early. A Verilog blink counter that looked fine in
simulation would not run at all from the 66.6 MHz oscillator. The fix then was found by hand: a
larger product-term budget gave a single-level design. What was missing was a tool that could
see the problem coming.

`atf15xx-sim timing` now reads any fuse map, ours or the vendor's. It follows each path through
the interconnect, product terms, cascades, foldbacks and registers, using the vendor's own
speed-grade tables. For the counter that failed, it reports 32 MHz, three trips through the
interconnect deep. For the one that ran, it reports 100 MHz, one trip. With `--fmax 66.6`, the
flow keeps trying strategies until it finds a fit that meets the target. For the blink counter
it found one at 66.7 MHz, in fewer macrocells than the default. On the chip it blinked at exactly
66.6 MHz / 2,000,000. The analyser agrees with the silicon on both sides of the line.

## Chapter 17: Talking to Yosys directly (2026-11-24)

Until now our Yosys plugin was a courier. The C++ side asked Yosys to write the netlist out as
JSON text, and the Rust side parsed the text back. Rust could read the design but never touch it.
The user suggested the `cxx` crate, which lets Rust and C++ share types safely, so Rust could
work on Yosys's own data structures.

The bridge has three lanes. Rust *drives* Yosys, running each line of the synthesis script as a
Yosys command. Rust *reads* the result straight from Yosys's in-memory netlist. And Rust *writes
back*: after the fit, every wire that landed in a macrocell carries an `atf15xx_mc` attribute,
so ordinary Yosys commands can ask where a signal went.

The bridge has to be exact: our importer was written against the JSON text, so the bridge copies
the JSON writer's quirks, from its bit numbering to its habit of adding a space after strings
that look like binary numbers. A built-in self-check runs both paths in one process and demands
identical netlists. It passed on all 35 test designs, and every resulting fuse map matched the
command-line flow bit for bit. One check briefly disagreed, which uncovered a reproducibility
wart. Yosys's internal wire names contain the source file's path. Read the same file by a
different path, and the fitter can place the design differently.

## Chapter 18: A new name (2026-11-24)

The project began as `open-atmisp7`: a byte-exact replacement for one Windows programmer, ATMISP
7.3. It has long since outgrown that. It now has a fitter, a simulator, a timing analyser, a Yosys
plugin and a silicon bench. So it is now **open-atf150x**, after the chips rather than one vendor
tool. The ATMISP replacement, which once lived at the repository root, moved into its own crate,
`atmisp`. The repository became a plain multi-crate Rust workspace of the kind used upstream: a
virtual root manifest, shared package metadata and dependency versions in one place, and every
crate under `crates/`. The regression suite showed the move changed nothing: the same fuse maps,
the same SVFs, the same proofs.

## Chapter 19: Counting without lookahead (2026-11-25)

The last roadmap item asked for counters without the carry-lookahead trees that Yosys builds for
adders. A 16-bit counter should take 16 macrocells; ours took 20 on two of the three chips.

It turned out to be a question of method rather than structure. To make each counter bit a
toggle flip-flop, the flow first wrote the bit's next state out as a sum of products. For the top
bits of an up/down counter that form is astronomically large, even though the answer, "toggle
when everything below is ones (or zeros)", is three terms. A binary decision diagram, a compact
canonical form for Boolean functions, holds the same function in a few hundred nodes, and
the three terms read straight off it. The crate for that, `biodivine-lib-bdd`, was already on
crates.io.

A 64-bit counter adds one more problem: bit 63 toggles on 63 signals, and a block of the chip
sees only 40. Yosys's answer was a lookahead tree of 6 to 23 helper cells. The new answer is a
single shared "carry" cell that ANDs the first 30 bits, which every higher bit then reads. The
64-bit counter dropped from 87 macrocells to 65 and doubled its speed. On the bench, a 40-bit
counter was loaded just below its wrap and counted across it, and boundary scan read back all
40 bits correctly. That closed the roadmap that had been drafted the day before.

## Chapter 20: Our fitter against theirs (2026-11-25)

The user wanted the scoreboard for the board that started all this: SELFPROGRAMBOARD, the
design that "barely fit". There are four ways to build it: WinCUPL or our Verilog flow for
synthesis, and the vendor's fitter or ours for fitting. All four went through the same
measuring tape: resources decoded from the fuse maps, timing from our analyser, and an
equivalence proof against the vendor's hardware-proven JED or against the Verilog.

On the vendor's own netlist, our fitter now wins outright: 60 macrocells instead of 64, 180
product terms instead of 191, 55.6 MHz instead of 50, and a 10 ns instead of 14 ns worst
pin-to-pin path. Most of the difference is foldbacks. The vendor replicates its foldback
networks in every block that reads them (47 in all), and each costs a foldback delay; we use
one.

Our own synthesis is a different story. From Verilog the flow reaches the same size, but runs
at 33 MHz, because the gate-level netlist arrives with twice CUPL's product terms. The fitter
recovers the area but not the logic depth. And the vendor fitter cannot fit our netlist at all.

The same day brought the tighter Yosys integration the user had asked about. Yosys now stops at
word-level cells, and Rust lowers them: comparisons share their XORs, and XOR trees come in
4-input groups, each one macrocell with XOR synthesis. Inside the plugin, Rust maps the design
both ways from the same RTLIL and keeps the better fit. The flow also started to listen to the
fitter: when a fit fails for lack of macrocells, the next strategies are the ones that save
macrocells. That alone made SELFPROGRAMBOARD fit with default options. And timing became a
goal you can state, `clock clk 66.6` in the constraints file. A fit that meets the target beats
a smaller one that does not.

## Chapter 21: Checking our homework against the textbooks (2026-11-25)

Much of the fitter is our own invention: a two-level minimiser, a complement routine, an
interconnect matcher. The user asked to lean on existing libraries wherever they could replace
unproven code, and a crates.io survey found good candidates. The first use for them was as
examiners.

Berkeley Espresso, the reference two-level minimiser, checked our minimiser on a thousand
random functions with exhaustive truth tables. It was always correct, and within one product
term of Espresso. Our complement routine was always correct, but larger than Espresso's in
almost two cases out of five. A graph library's maximum matching checked our interconnect router
on 1200 random signal sets. It always agreed.

Adoption went less well, and taught more. Espresso inside the fitter never finished the first
design: an ordinary counter bit, 15 inputs, took it nearly a minute, growing eightfold with each
input. Berkeley's own program, compiled from source, behaved the same. On that function our
routine is instant, and its answer is minimal. A second idea, reading complements off a decision
diagram and keeping whichever cover is smaller, was exact and fast, and changed nothing at all
across 70 real fits. So it came back out. The code that stayed is the same as before. What changed
is that its correctness now has a proof attached.

## Chapter 22: An exam for the placer (2026-11-25)

The placer, the part that decides which block of the chip each piece of logic lives in, had
never been graded. Its job looks simple: no block may need more than 40 input signals. It
was written as a greedy pass plus a local search, and nobody knew how far it was from the best
possible answer.

An integer-programming solver, HiGHS, can find that best answer exactly for designs this size.
Fed the same problem as our placer, it ran across 70 builds, the dense SELFPROGRAMBOARD and the
user's own designs. Wherever the chip was tight, our placer was already optimal:
SELFPROGRAMBOARD needed 38 inputs in its fullest block, and so did the solver's best. The user's
densest design, motioncontroller, matched as well. On easy designs our placer leaves blocks
lopsided, up to 20 inputs above the best balance, because it stops at the first assignment that
works. That costs nothing until a block is nearly full, and there the placer already balances.

The same round closed an old reproducibility bug. Yosys puts the source file's path into its
internal names, and the alphabetical order of those names against Yosys's own internal names
depends on the path's first character, so the same design could fit differently depending on
how its path was spelled. The fix is to run Yosys from the source directory, so the names never
contain a path.

## Chapter 23: Faster than the vendor, and faster to get there (2026-11-25)

Two requests closed the loop on the board that started everything. The first was to make
SELFPROGRAMBOARD fast from Verilog: above 50 MHz, as WinCUPL manages. The fit was spending its
spare logic on foldback networks, each costing a delay, where CUPL's netlist kept shared
clock-enables as ordinary macrocells and paid for them by packing register pairs into shared
macrocells. Our registers could have been packed too, except that toggle recovery had turned
them into toggle flip-flops, which don't fit the shared slot. A strategy that keeps plain D
flip-flops and no foldback signals now fits in 60 macrocells at 52.6 MHz, and the flow picks it
by itself, because on dense designs it now tries every space-saving strategy and keeps the
fastest of the smallest. WinCUPL and the vendor fitter reach 50 MHz.

The second request was speed of the tools themselves, with an instruction to profile before
optimising. The profile overturned an assumption: the fitter was not slow at fitting, it was
slow at bookkeeping. Most of its time went into hashing signal names while the block placer
tried its 160,000 moves. Numbering the signals once cut the dense board's fit from 26 seconds
to 9. Running the strategies in parallel looked like an obvious win and was measured to be a
loss: the first version ran 16 strategies at once and then waited for the slowest, mostly
strategies the search would never have needed. Limited to the strategies known to be needed, it
helped. Typed failure reasons let the fitter skip retries that cannot succeed, and a one-line
counting argument now rejects an impossible fit in milliseconds instead of a minute. The dense
board fits in 6.3 seconds, every fuse identical to before.

One more round, of caching, finished the job. Remembering covers already computed helped a
little. The big win was a check the placer runs for every candidate seat, "would this block
still need at most 40 inputs?", which had been rebuilding sets of signal names from scratch each
time. Answered from remembered, numbered inputs instead, the dense board fits in 2.3 seconds, a
little over a tenth of where it started, and the whole test corpus builds in 47 seconds instead
of 396.

Measured end to end, the whole trip from the Verilog source to a programmable SVF file,
including both Yosys syntheses, both fits and the JED, takes 2.3 seconds of wall time for
SELFPROGRAMBOARD, or 3.0 seconds counting the Docker container's start-up. That is 5.4 seconds
of CPU (5.25 s user, 0.14 s system) spread over about two and a half cores, because the two
mappings and the space-saving strategies run side by side. Yosys accounts for 0.12 seconds of
each synthesis; nearly all the rest is the fitter. For comparison, the same build took 62 seconds
earlier in the day.

## Chapter 24: Our own handwriting (2026-11-25)

Byte-for-byte compatibility had been the project's yardstick from the first day, and for JEDEC
files it had quietly turned into copying. The fitter's JED writer reproduced the vendor fitter's
layout down to its annotation notes and their trailing spaces, and the ATMISP replacement wrote its
`Load` files from six templates cut out of ATMISP's own output, header line "By Atmel ISP Version
7.3" included. That made a perfect test, and it put the vendor's text in a repository meant to
become public.

The fix was to change what "identical" means. A JEDEC file is a container for a fuse array, a
security bit and a checksum; the comments and line breaks around them are presentation. Both
writers now use a layout of our own: a one-line header naming the chip and our tool, then one
`L` field per item of the fuse map, each with a short note of what it is (`MC7 PT2`, `block C UIM
mux 13`, `JTAG special bits`), every fuse written out. The one hard constraint came from our own
spec of ATMISP's reader: every field must stay under 200 bytes, or ATMISP reads past its buffer.
Every test that used to compare bytes now compares fuses and checksum. The 95 fitter vectors and
nine ATMISP `Load` vectors were rewritten in the new layout, each checked to hold exactly the
fuses of the vendor's file before it was replaced, and the templates were deleted.

The match counts did not move: 1591, 2146 and 1777 identical designs on the feature corpus, every
pin-role design on the 1502 and 1504, 8 of 8 user designs, 34 of 35 corpus designs proven
against their Verilog. The JTAG lockout guard reads the new files just as well and still refuses
a `jtag off` image. One piece of vendor text remains: the SVF writer still copies ATMISP's
header comment, because the SVF is still compared byte for byte.

## Chapter 25: A debugger made of a test standard (2026-11-25)

Boundary scan exists so that factories can test solder joints: every pin of a chip sits on a long
shift register that JTAG can capture or drive. On these CPLDs it does more than that. Every
macrocell, whether or not it has a pin, has its output and output enable on that register, so one
capture shows the state of every register of a running design. A debugger for free, if something
could read it.

`atf15xx-dbg` is that something. It builds the register's map from Atmel's own description files
(the BSDL files that prjbureau carries), checks every cell against what the project had already
measured, and talks to the chip through OpenOCD. The files are formal enough for a parser, except
for one thing: which macrocell a pinless cell belongs to is written only in a comment, by hand, in
four different styles and with one typo. The tool reads the comments and trusts them only where
nothing better exists. The checks found one real disagreement: a pin on the 160-pin package that
the description calls an I/O and the vendor fitter would only ever use as an input.

On the bench the first version took twelve snapshots a second. The chip was never the bottleneck:
each command waited 40 milliseconds for a network acknowledgement, because the command and its
terminator went out as two packets. Sent as one, the same tool takes over three thousand
snapshots a second. The test that counts: a 40-bit counter on the chip, clocked a random number of
times by the Arduino, read back by name through boundary scan, eight times out of eight correct,
including the moment every bit rolls over.

One question about it came straight from a real use: could it test a design with an 8-bit
8080-style bus, driving the address, data and strobes from JTAG? That needed two things: a session
that stays in EXTEST across many steps, and proof that the CPLD's logic keeps working while the
test standard holds its pins. The counter from the carry-chain test made the proof: its load and
enable inputs, normally driven by the Arduino, were driven over JTAG instead, while the Arduino only
clocked it. The counter loaded, counted across all 40 bits and held, read back by name every step,
18 checks out of 18. The one rule that falls out: a strobe to be driven this way cannot sit on a
dedicated input pin, because those have no driver cell; on the 1508 the GCLK3 pin is an ordinary
I/O pin that still feeds the global clock.

## Chapter 26: The tables, measured (2026-11-25)

The fitter's routing tables had been checked against 27,000 observed routings, but not yet
measured fuse by fuse. This round measured them, by the method of the project that started it all, prjbureau: run its own fuzzers, which ask the vendor
fitter thousands of small questions and record the fuse answers. Its fuzzers needed a fitter build
this bench does not have, so they first learned to speak to the one it has, through the netlist
format CUPL writes. On the two smaller chips the fuzzers then reproduced prjbureau's published
database exactly, value for value. On the larger 1508, the chip on the bench, they had never run
at all; a handful of bugs that only that chip reaches later, and with fourteen fitters running in
parallel, they mapped its 8,640 routing fuses in under an hour, where one fitter at a time would
have needed six. Where they found an answer, it matched the tables we had; where they did not, the
connection turned out to be one that no design in the corpus ever uses. The architecture file is
now generated from those measurements, and every regression came out the same.

The same day brought some tidying that a new reader would otherwise trip over. The crates moved out
of their `crates/` directory to the top of the project; the three little fitter programs became
executables of the fitter crate instead of crates of their own; and the ATMISP replacement and the
debugger, which had been two programs speaking to the same chips from two sides, became one:
`atf15xx-tool svf` writes the programming file, `atf15xx-tool sample` looks inside the running
chip. The prjbureau work moved to the user's own fork, ready to be proposed upstream branch by
branch.

The last tidy was of the question-askers. Every program that learns about the chips by asking a
black box thousands of small questions (the fitter experiments, the timing corpus, the ATMISP case
generators, the harness around prjbureau's fuzzers) now lives under `tools/fuzzers/`, and each
comes with a `CLAUDE.md`: the instructions an AI agent needs to supervise a run. They cover what to
start, which log lines show progress, when the cache must be thrown away, why two fitters must
never share a directory, and what counts as a correct result. Lessons that had lived only in
one long session's memory are now written down next to the code they concern.

Then the user asked for the whole learning process to be repeatable by anyone: one workflow per
fact, each run against the vendor programs from outside. A new fuzzer handed ATMISP JEDEC files in which every fuse spells out its own number in
binary across seventeen files, and read the map back from the SVF: our tool's output matched
ATMISP's in all 127 files, for every family. The timing tables were rebuilt from the public
datasheets and the fitters' own SDF output, explaining every one of 6,895 delays; the parameters
no output of the fitter ever shows are the datasheet's. Every workflow now sits in its own
directory with a README for readers and a CLAUDE.md for the agent that runs it, so anyone with the
vendor programs can watch the whole thing being learned from scratch.

One more rule about borrowed knowledge followed. prjbureau's database and Atmel's BSDL files had
been read in two ways: a Python script turned the database into a committed JSON file that our
crate parsed every time it started, and the debugger opened the BSDL files from disk when it ran.
Now the architecture crate's build script reads both when the code is compiled and writes them
out as Rust: the fuse map, the device tables and the boundary-scan map of every part become
ordinary constants in the binary. No prjbureau file is stored in our repository, and nothing is
parsed at run time. The build-time version matched what it replaced in every field, and its
boundary map for the bench chip matched the one checked on the chip in all 352 cells.

The user's oldest CPLD design came back as an example. The SPI master for an 8-bit bus, first
written in CUPL for an ATF1504AS, became a parameterised Verilog module with two variants: one
proven identical to the original, and one for the ATF1508AS on the bench, whose 66.6 MHz oscillator
needed a 17-bit prescaler to bring SCK down to a kilohertz. On the bench the JTAG debugger played
the microprocessor and the Arduino played the SPI slave, echoing every byte back. It failed at
first in two instructive ways. Running SPI through boundary scan, with the pins following the
design once per scan, is too slow and too jittery for a kilohertz clock, so the session now hands
the pins back to the design for each transfer, letting the hardware clock SCK, with the bus keepers holding the bus
meanwhile. And about one write in fifty loaded a wrong bit, at every JTAG speed: the original design
latched the data bus on the first clock after the write strobe, in the middle of the strobe's own
switching noise. A two-flop synchroniser fixed it; 64 of 64 bytes then crossed correctly in both
directions.

The breakout board's own demo followed: a 64-bit shift register fed by an Arduino over SPI, latched
onto 64 open-collector outputs, 128 flip-flops on a chip with exactly 128 macrocells. In Verilog it
fit in all 128, and the proof against the original CUPL design passed on every pin. The vendor's own
build of it never did: its fitter silently stops reading the open-collector list after 43 names, so
twenty of the board's outputs had always been push-pull. With that, the project's first release,
0.1.0.

## Where it stands

- ✅ `.jed` → SVF, byte-identical to ATMISP
- ✅ JEDEC files in our own layout, conformance checked fuse for fuse; no vendor-written JEDEC text in the repository
- ✅ `.tt2` → `.jed`, 8/8 real designs, plus the dense SELFPROGRAMBOARD (vendor: 64/64 MCs)
- ✅ Verilog → `.jed` → SVF, proven against the Verilog
- ✅ time-bounded proof and simulation
- ✅ **a real chip**: an ATF1508AS-10JU84 on an Arduino bench, programmed from our JEDs over OpenOCD; dozens of fuse-level facts settled on silicon
- ✅ timing data: vendor speed-grade tables for every family and grade, verified against 260 vendor SDFs
- ✅ an interconnect-aware placer (block partitioning + UIM-aware seats); the user's densest design fits from Verilog
- ✅ JTAG boundary scan: read every pin and register of a running design by name
- ✅ XOR synthesis (vendor-identical on its own tests) and a timing analyser that agrees with the chip
- ✅ a Yosys plugin in Rust that talks to Yosys's netlist directly (`cxx`), fuse-identical to the CLI
- ✅ input registers that leave their macrocell's logic free for neighbours (silicon-verified)
- ✅ counters mapped exactly (BDDs) into toggle flip-flops with carry chains; roadmap R1–R6 closed
- ✅ word-level mapping in Rust, both mappings compared in-process, timing targets
- ✅ the placer graded against an exact solver: optimal where the chip is tight; results independent of the source path
- ✅ SELFPROGRAMBOARD from Verilog at 52.6 MHz (WinCUPL + vendor: 50) in 2.3 s; the corpus in 47 s
- ✅ an in-circuit debugger over boundary scan: snapshots by Verilog name, watch, VCD capture, guarded pin driving
- ⬜ a typed netlist IR; the mapping–placement loop in the plugin

## Notes for the blog

- **Anecdote:** a GUI-only program turned into a test oracle by a robot hand (Chapter 1).
- **Possible titles:** "Interrogating a 2003 GUI with a robot hand", "The fitter that lied",
  "Proving a CPLD before burning it".
- **Themes:** vendor tools as oracles, not dependencies; letting a black box map itself (fuses that
  spell their own index); byte-for-byte compatibility, bugs included; formal methods catching real bugs in a
  20-year-old tool and in our own; honesty about guarantee levels.
- **Good figures to make:** the GUI-driver loop diagram; the fuse-map tables; the before/after
  timing table above; the vendor-bug waveform (pin feedback while OE is off).
- **Numbers:** 6,895/6,895 vendor SDF delays explained; 139 SVF vectors; 16/16 Microchip samples; 27,000 routing observations; 96.8 / 98.0 /
  91.2 % byte-identity; 12/12 bounded checks under 60 s; 64-bit counter proven in 2.6 s.
- **Process note:** most of the work was done by several AI agents running in parallel (fitter,
  prjbureau, simulator, Verilog flow), coordinated from one session, with every result
  independently re-checked before being reported.

## Chapter 27: Making failure fast (2026-11-26)

The next question was where fits fail, and how long the fitter takes to say so. A sweep grew four
kinds of design (accumulators, registered comparators, banks of counters, wide multiplexers) until
they no longer fit each chip: 198 builds, which took over four hours in total, 48 of them stopped
by a three-minute timeout. A 16-bit comparator, a design anyone might write, never finished; a
design with 120 registers on a 32-macrocell chip took over three minutes to be told it could not
fit.

None of it was the fitter's search being clever and slow. A 6-bit comparator crashed it outright
(a macrocell lending its product terms to a neighbour had them written without their inputs
routed). Beyond that it was always the same family of problem: the two-level logic routines
asked for a complement they did not need, of a function whose complement explodes. A comparator's
less-than output has 16 products; its complement has tens of thousands, computed only to learn that
it was not the cheaper polarity. The cube-merging routine was cubic in the cover size; one estimate
was recomputed seven times per strategy; a check spent 21 seconds computing covers for nodes no
foldback ever read. Each fix kept the answer identical (the old routine stayed as the reference of
a randomized test, or the new one only ran where the old one had gone pathological), and every
change was held against the same checks: 12,624 vendor-fitted designs fuse for fuse, the corpus
and the examples byte for byte, and the user's SELFPROGRAMBOARD on the ATF1504AS as the reference
design, still 60 macrocells at 52.6 MHz.

Designs that cannot fit now say so in a fiftieth of a second when the reason is plain (more
registers than macrocells, more signals than pins). The sweep dropped from 15,537 to about 3,700
seconds with no timeouts; the 16-bit comparator fits in five seconds; SELFPROGRAMBOARD, which
took 14 seconds to build from Verilog in the morning, takes 3. Along the way the fitter's
1,165-line central function became six passes, and the code base got its first `cargo fmt`. What
remains is the fitter's routing repair loop, which refits a whole attempt each time a block's
inputs cannot be matched; the partitioning literature (pin-constrained FM, replication) points at
checking that matching inside the partitioner instead.

The partitioning literature's two remedies were then tried against data, and neither helped: a
matching-aware partitioner changed nothing in 150 hard fits, and copying nodes between blocks could
have rescued 3 % of the failures. The failures were cells that read too many signals. A wide
comparison written as one formula reads three signals per bit, so a 16-bit `<` asks one block for
48 of its 40 inputs. Built instead from 3- or 4-bit pieces, each piece small and the pieces
combined in one more cell, the same comparisons fit: 20 bits on the ATF1504AS where 18 had been
the limit, 36 on the ATF1508AS where 30 had been, and every size that already fitted got smaller,
178 macrocells over 17 builds. Neither piece shape won everywhere, so the flow builds both and
keeps the better.

## Chapter 28: Three opinions about one macrocell (2026-11-27)

The 12-way register file in the benchmark would not fit, and the reason was a disagreement: the
synthesis side split wide sums assuming a macrocell could borrow one neighbour's terms, placement
reserved room for chains of up to sixteen macrocells, and the code that finally wrote the product
terms used exactly one neighbour. Nobody had asked the vendor fitter what it does with a sum of
twelve terms. Asked (sums of 6 to 40 terms, 60 designs), it builds chains: one helper per further
five terms, always the macrocells directly below, never more than six in a row; beyond 30 terms it
stops chaining altogether. That became the one model all three now share, in a small module of its
own, and the planner learned chains. The register file fits (108 of 128 macrocells), its 11-way
sibling shrank from 109 to 100, and every chained design the fitter built was proven equivalent to
its source. The first version of the shared model was too honest in the wrong place: counting a
15-term cover as three macrocells, without the fitter's foldback factoring that makes it two, it
steered an accumulator from 62.5 MHz to 10. Using the fitter's own estimate everywhere fixed that,
which was the point of having one model in the first place. On the way, the equivalence harness
turned out to have been checking a stale fitter binary since the crates were renamed, and now
refuses to.

Then the vendor was asked how it arranges a chain, because none of the 12,624 designs it had
fitted for us contained one: our layout had never been compared. It fills the chain from the
bottom (products 1, 2, …, n−1 into the deepest helper first, product 0 last, in the cell
itself), configures each helper as a register whose output select depends on whether its pin is
an input, and places the inputs in the order it will read them. With those three facts the
cascade designs went from none to 36 of 44 fuse-identical, and every other result stayed byte for
byte the same. On the way the fitter's 2,800-line file became one module per pass, the hidden
thread-local table that carried foldback products from one pass to the next became an ordinary
argument, and the hand-written JEDEC and SVF readers gave way to the `jedec` and `svf` crates,
each checked against the code it replaced on every file we had. The SVF reader found nothing
wrong with our output except the four places where we copy ATMISP's own mistakes on purpose, and
the JTAG safety check, ported onto it, agreed with the Python original on all 227 files it was
shown.


Then we tried the textbook methods against our heuristics, on a side branch, each measured on the
designs that fail or barely fit. An integer program that assigns cells to blocks optimally found
nothing the partitioner had missed. A PathFinder-style negotiation of block congestion found
nothing either and took twice as long. Both pointed the same way: the hard designs fail because
their logic is cut into the wrong pieces, not because the pieces are badly placed. Two cheap
ideas from that side did pay. ABC's cut-based LUT mapper became an extra candidate whenever the
user asks for density or speed (a 16-way mux from 10 macrocells to 7, a bank of counters from 29
to 71 MHz). And a retry of the strategies that failed: split a sum that is too long for any
cascade, place the widest chains first. That made a 13-way registered mux fit and took 4 to 8
macrocells off five compares. Every changed JED was proven against its Verilog, and every result
of the default mode stayed byte-identical. What remains is a mapper that counts the way the chip
counts, five product terms to a macrocell.

## Chapter 29: Naming every fuse (2026-11-29)

After the fitter work, a step back to the formats underneath it. Two of them had never been
written down as formats, only as code that happened to read them.

The first was `.tt2`, the file CUPL hands to the fitter. Its reader had grown inside the fitter.
It dropped the header order, the comments and the counts, and its writer used whatever spacing
was convenient. It is now its own crate, and the spec chapter says exactly what a file is. The
test for "exactly" was the user's five designs that CUPL itself had written in 2022 and 2025:
read them, write them back, and compare the bytes. CUPL's layout turned out to be fussier than
expected (two spaces after `TITLE` but one after `TOOL`, two after `.ilb` but three after `.ob`,
a space after every label, including the last), and once the writer did all that, all five came
back byte for byte. The stricter reader found nothing wrong in any file we had, and all 106
designs fitted to identical JEDs.

The second was the fuse array itself. Every tool knew some of it: the fitter by address, the
simulator through a decoder, the debugger by hand. Now there is one model in which every fuse
has a name: each product term as its literals (`uim0 & !uim3`), each macrocell's 24 bits as 21
named fields (`oe_mux = "goe1"`, `pt4_func = "ce"`), the selectors by the signal they route
(`MC12.fb`), and the handful of fuses nobody understands kept as raw values. Each field's
default is what the vendor writes for an unused resource, so a design's configuration lists only
what it uses. It is written as TOML with comments that name the pins and translate the literals
back into signals, so a person can read a JED, and Python can too. It goes both ways without
loss: every JED in the repository survives fuses → model → text → model → JEDEC unchanged, the
spec's field tables are checked against the code, and the fitter now writes its fuses through
the model (same 106 identical JEDs). The first practical use came straight away: `config diff`
on two vendor-fitted vectors shows in sixteen named lines how a T flip-flop differs from a
constant 1.

Then the first item on the list: sums of 30 product terms, which the vendor fits and we did not.
Re-running the vendor first showed the gap was wider than recorded, every sum from 26 terms up.
The cause was arithmetic. Each input pad can enter a block through only two of its forty
multiplexers, and our habit of giving each input the lowest free pin happened to put a cluster of
pads onto too few of them: 32 inputs, at most 31 routable, whatever the router did. Skipping a
pad that would make the block unroutable fixed all of them, and it cannot touch a design that
routed before, because a pad has no other way in. The vendor skips pads too, but different ones,
by a rule we have not worked out yet.

## Chapter 30: Fitting what the vendor fits (2026-11-29)

The goal changed: not to produce the vendor's fuses, but to fit every design the vendor fits,
with output that is provably the same function, or better. The cascade designs (our own
generated sums, every one of which the vendor fits) were the obvious test, and after the morning's routing fix only the sums of 35 and 40 terms still
failed. They have more inputs than a block of the chip can see, so no single macrocell can hold
them. Cutting the sum into five-term pieces, each in its own macrocell, fitted all of them, and
in fewer macrocells than the vendor uses. The other item on the gap list, the user's unfinished
`motioncontroller`, turned out not to be a gap at all: it had fitted for days, with the options
the user's own build script passes. The harness had simply been running it without them.

Porting that design to Verilog was a better test of the tools than any fuzzer. The first build
fitted, the equivalence check failed, and every failure turned out to be in the checking rather
than the fitting: Yosys quietly turning a tri-state bus into an always-driven one, a latch with a
reset elaborated as a race, a flip-flop seeing a latch's new value on the edge that opened it,
and a latch tied open that the testbench had forced shut. One of them was real for users too:
the synthesis flow had the same tri-state bug, and any Verilog design whose bus is read by a
latch lost its output enables. And one equation in the CUPL source turned out to have been
compiled by CUPL into something else (a quadrature direction of the opposite sign); the port
follows what the board actually does, and says so.

The real test came from designs we had not written. WinCUPL ships forty-odd sample designs,
mostly for PALs and GALs; retargeted to the three CPLDs they gave 154 cases the vendor fits, and
ours failed a third of them. Almost none of the failures were about fitting. CUPL writes a
synchronous preset as `.P`, a suffix our reader had never seen; the vendor's fitter had not seen
it either, and quietly turned every one into an extra output pin while dropping the preset. A
register-feedback suffix became a floating input pin the same way. The rest were the sort of
thing only real designs exercise: a latch built from a gate that reads itself, a long sum that
wanted cascades rather than foldbacks, outputs that needed spreading over the blocks. And one
lesson about trusting a pass: the fitter had been ignoring two vendor options, `FOLD` and
`SOFT_BUFFER`, as harmless hints. They are not hints. Designers use them to keep a "follow"
node that delays a signal so a latch built through its own pin cannot glitch, and merging the node
away produced a fit that dropped its stored value whenever the latch closed. The checker caught
it, and only because it was asked about every fit, not just the ones that looked new.

A number we had been quoting turned out to be flattering. "Ours never uses more macrocells than
the vendor" came from a count that left out the macrocells a wide sum borrows from its
neighbours, while the vendor's own figure includes them. Counted the same way, two runs were
worse. One was a foldback we parked on an empty macrocell where the vendor tucked it into a
register's spare product term; the other a design that allowed logic doubling where we paired
nothing because nothing had run short. Both are what a density-minded fitter should do anyway,
and with them every run is now equal or better. The same afternoon the new lender cells went onto
the real chip: a design built to run out of macrocells, eight of its nodes living in borrowed
macrocells, 72 input patterns driven over boundary scan, every output right; flip one fuse of one
lender and exactly the output that reads it goes wrong. The chip agreed with the model, and the
experiment found two bugs of ours on the way, neither of them in the silicon.

Some bugs are about where you stand when you ask. The Yosys plugin gave different fits for the
same file depending on whether it had been read as `/work/designs/spi.v` or as `spi.v`: Yosys
puts the path into its internal names and sorts by them. Cutting the directory out of the names
looked like the fix and was not: the new Yosys stores names as shared fragments with numbers in
the order they were made, and renaming hands out new numbers, which some passes follow. What
finally worked was the bluntest thing: write the design out as plain sorted text and read it
back in, so every name is born again in the same order. The command-line flow does the same now,
so the plugin and the command line still agree fuse for fuse.

Then some housekeeping the user asked for: one front door. The Verilog flow had lived in its own
binary next to `atf15xx-tool` for programming and debugging and `atf15xx-fit` for netlists; now
everything is `atf15xx-tool build`, `fit`, `program`, `seq`, and the crate that talks to Yosys is
called `atf15xx-yosys`. The only real design question was a dependency cycle: the command line now
sits on top of the flow, but the flow writes programming files, whose code lived in the
command-line crate. It moved down into the architecture crate, next to the JEDEC writer it
continues. Every output of every regression design came out byte for byte the same.

The 22-bit compare had been the project's standing "almost": on the ATF1504 the 44 registered
inputs and 2 outputs leave 18 macrocells, and every mapping we had needed 20 or more. The cut
mapper, which weighs a piece of logic by the macrocells it will occupy instead of by its gate
count, got to 17 and stalled there, until it turned out to be throwing away exactly the large
cuts it needed. With those kept it found 12 or 13 cells, but wide cells need cascade helpers, and
helpers are macrocells too. The way out was a fact we had measured on silicon months of work
ago: a register fed straight from its pin leaves its macrocell's product terms unused, and a
cascade can borrow them. So the placer now puts each wide cell directly above the pins of such
registers. After four more small fixes (one of them a fan-in check that counted a wire the fast
path bypasses), the compare fits in 62 of 64 macrocells, proven equal to its Verilog, and on a
new set of 61 benchmark builds the default goal improved 31 of them and made none worse.

## Chapter 31: Two wires per pin (2026-11-30)

The fitter had always handed back fuses and a report; now it also hands back the design. Every
build writes the fitted chip as Verilog with the design's own ports (the same model the
equivalence checks and the silicon runs rely on, wrapped so that each port bit finds its pin),
and the Yosys plugin can swap the design for it, so `stat` and `sim` see what was actually
fitted. Checking that wrapper against every JED of the corpus found one honest surprise: the
latch tests disagreed in one simulator and agreed in the other for fifty million cycles, which
was a question about the order of events inside a simulator rather than a difference of logic.

Then the loop between mapping and placement, which needed a failing design to drive it, and
there was none: nothing in the corpus or the new benchmark failed on routing any more. So we
wrote designs to fail: sums of random products over forty-odd inputs, a dozen outputs, nothing
for a mapper to simplify. Four of them failed on the ATF1504, and the vendor fitted two of
those. The tables explained why. Each of a block's 40 input multiplexers can pick from a short
list, and an input pin's pad is on exactly two of the lists, the same two in every block. A
block reading 37 pads needs pins whose pairs of multiplexers do not pile up, which no
one-pin-at-a-time rule can promise; it is the same puzzle as two-choice hashing. A search over
the pins got within three pads and no closer, however long it ran. The vendor's fit showed what
was missing: it had put four inputs on the dedicated input pins, which reach three multiplexers
and cost no I/O pin, and left four ordinary pins unused. With those in the search one design
fitted. Letting the search also carry outputs from block to block, cascade helpers and all,
fitted the other three, in a fraction of a second, with exactly the vendor's macrocell count on
the two it fits. None of the failures had needed a different mapping, only different pins. The
first fix tried, banning the offending pins one attempt at a time, found nothing in ninety-six
attempts. Elsewhere the new rule changed one regression design and saved two macrocells there.

The last open item of the night had a wrong diagnosis attached. The 32-bit accumulator took
three minutes to build, and the notes blamed the step that turns a BDD back into a sum of
products. A profile said otherwise: the extraction never took half a second. Eight bits in a row
each rebuilt the same carry node from scratch for twenty seconds, only to find it too large and
give up. Every bit got its own BDD manager, so nobody remembered. A BDD's size depends only on
its function and the order of its variables, and that order is the same in every one of those
managers. So the first failure can stand for all the others, and an operation can stop the
moment its result outgrows the budget, instead of finishing it and measuring afterwards. The
accumulator now builds in eight seconds, with every fit of every regression byte for byte
unchanged. The same digging found that an earlier "dead end", a smaller budget supposedly
losing T flip-flops, had compared two different netlists. And it found that the better
extraction the notes asked for could never have helped. An accumulator bit's toggle function
needs 2^(k+1) − 2 products at bit k: 30 at bit 4, 62 at bit 5. Counting the carry's prime
implicants settles that faster than any fitter run.

Then the user asked for the silicon check again, and it began with an embarrassment: an hour
earlier we had told them the bench was unplugged, because no `/dev/ttyUSB` device existed. The
FT232H never has one; OpenOCD talks to it through libftdi, and the Arduino shows up as
`/dev/ttyACM0`. Both had been sitting there the whole time. With every bench design rebuilt by
the current tools, proven, programmed and exercised, the check found a real bug in our debugger.
`sample` only listed the macrocells that have a pad, so 36 of the chip's 128, the ones with
nowhere to go, could not be read as raw macrocells, although their scan cells are right there. A
script ported to the new tool a week earlier, and never run on the chip since, was the one that
noticed. The other surprise was a counter that counted 499 of 500 steps right and then one twice.
The quickest way to find out whose fault that was turned out to be the vendor: we fitted the same
netlist with the vendor's fitter, programmed it, and it miscounted too, slightly more often than
ours. The fault was the wire carrying the clock, not the fuses. The whole check is now a single
script, and it takes four minutes.

Then the user asked for build instructions that do not assume Docker, and the first build with
the Yosys installed on the machine, 0.69, failed on every design. A day earlier the flow had
started writing its design out with an option that only the newest Yosys knows, and every check
since had run on that newest version, inside the image that pins it. Pinning a version keeps
results reproducible; it also hides exactly this kind of slip. The flow now asks Yosys whether it
has the option, and the plugin's build reads the installed headers to choose between the old and
the new way Yosys stores names. The container stayed, as a convenience rather than the only way
in: one `docker build` makes an image with the pinned Yosys, the tools and the plugin, and in it
the flow gives the same fuses as before, byte for byte.

## Chapter 32: The order lottery (2026-11-30 – 2026-12-01)

A puzzle from two Yosys versions: with the older one the plugin fitted a 64-bit counter in 65
macrocells at 100 MHz, the command line in 67 at 55.6, from netlists that were identical except
for Yosys's internal serial numbers. The plugin runs two mappings in one session, so its numbers
had four digits; the command line's ran from 88 to 151, and sorted as text, 100 sorts before 88.
The counter's bits reached the fitter as 12…63, then 0…11, and a placer that fills blocks in the
order it is handed cells packed the wrong bits together.

Renaming nothing but the registers of one netlist gave 65 macrocells at 100 MHz, 67 at 38.5, or
no fit at all. Over 140 builds, 136 changed with the order. The fitter had been playing a
lottery, and Yosys's numbering bought the tickets.

The fix makes the order the netlist's own: a chain that puts cells reading the same signals
together (on a counter, bit order), with names only to break ties, and three such orders
searched, the best kept. Every build is now the same whatever Yosys numbers. The surprise came
on the way: one netlist pass, the cut mapper, took 19.5 seconds in one order and 0.8 in
another, because it numbered signals in the order it met them. Some old results were
lucky draws, and four builds lose their luck.

The user asked for both back: the four builds and the time. Two came back once the cut mapper
ranked its tied candidates by cost instead of by serial number. The time came back by running
the three orders side by side and by finding where it went: one inlining attempt substituted a
20-bit compare's carry into its reader, got 37,620 products, and spent 19 seconds minimising
them to the same 37,620 before giving up. It now gives up before minimising, and a check run
over all 140 builds found no case where minimising would have helped. One build at a time, the
new flow takes as long as the old one and uses about twice the processor time. The last two
builds lose a macrocell or two because the old order happened to put a cascade helper and a
foldback in macrocells that other cells already used; winning them back is placement work.

The last two were not about helpers at all. Reading each fit's fuses back showed the extra
macrocells held nothing but a foldback: an adder's per-bit carry terms, ten of them in one block,
more than that block's cells had product terms to spare. The fitter now notices this after a fit,
moves one of the readers to another block, fits again and keeps the result if it is smaller. It
changed six of the 140 builds, all for the better, and the two that had lost their luck got it
back without needing it.

## Chapter 33: The level that was not there (2026-12-01 – 2026-12-02)

The question was where the fitter still loses macrocells and speed. The first answer came from
building all 121 test runs under each of the three goals and counting: of 3146 macrocells, 2613
were unavoidable (one per register or output), counters and decoders had nothing to give, and
the losses were in arithmetic. More search time bought nothing: 120 seconds found the same fits
as 25 on every run. So the proposals were about structure, and the user added two things: judge
on mixed designs, not on single structures, and think about wide structures that span logic
blocks, like a 64-bit counter handing one signal from block to block. Eleven mixed designs went
into the tests first: a UART, a timer, PWM, an ALU slice, a FIFO controller and so on.

The ranking came first. Until then density took one macrocell for any slowdown and speed took
any number of macrocells for any gain; a 16-bit accumulator was built in 40 macrocells at
12.7 MHz when 41 gave 21.3. The user had no exchange rate in mind, so the tools got one: a
fit's cost is its macrocells times its delay to a power, 0.1 for density, 0.5 for the default,
2 for speed, and every goal now looks at the same fits and prints the trade-offs it saw.

Then two findings that were not on the list. The first: the same design fitted worse on the
larger chip. The plan blamed the strategy queue. The trace said "11 helper pins planned" and
then "0 of 32 input registers packed". The larger chip's package has six macrocells per block
without a pin, the placement fills those first, and it filled them with the input registers
before their pins were placed, so none of them could lend its product terms to a cascade. One
condition fixed it and saved 102 macrocells across the runs. Next to it, a mechanism that
already existed as a last resort, a one-product register living in a cascade helper's
macrocell, became the normal case: 26 more.

The second finding was a mistake of ours, and it was in the numbers everything else was judged
by. Reading the 64-bit counter's timing report for the block-partitioning work, its carry path
was listed under *input setup*, as a path from "the pad of macrocell 128", and the counter was
reported at 100 MHz. The fitter routes an output's feedback through its pin, as the vendor
does, and the timing analysis treated every pin as an input from outside. A register read back
through its pin launched no path at all. Forty of 141 fits had been reported too fast; the
counter's real figure was 43.5 MHz. The vendor's own simulation model makes the same
simplification the other way (it takes the feedback before the output buffer while its fuses
select the pin). Two fixes: time the path honestly, output buffer included, and route the
macrocell's internal feedback instead, which the chip offers for the same value. That alone was
10 % in fmax.

With honest timing the wide counter was a two-level design, and no foldback could change that:
a foldback is local to a block, and the block would still need all 63 lower bits on its 40
inputs. But the carry node reads registers only, so its value can be computed one clock early
and stored. That became a general pass: any buried node that depends only on registers of one
clock turns into a register of the same function over their next-state logic. Together with
block-sized groups (sixteen neighbouring bits per group, the groups read side by side) the
64-bit counter is 64 toggle flip-flops and three group registers at 100 MHz, and the checker
still proves it against the Verilog. The first version of the grouping picked bits by a tie
broken on names, q0, q1, q10 to q18, and got next-state functions of nine products; counting
sharing over all cells gave runs of neighbours and two to four. The same retiming pass moved
the first level of the registered compares in front of their input registers, which is real
but costs input setup time, a trade the reports now have to make visible.

The day's totals over 143 runs, everything timed by the corrected analysis: the default goal
from 44.0 to 64.8 MHz (geometric mean) for 8 more macrocells in 4087, density 70 macrocells
fewer and 59.4 MHz instead of 44.5, speed 191 fewer and 66.6 instead of 50.4, no run worse, no
run worse than the vendor, and 19 of 19 on the bench with a retimed 40-bit counter on the chip.
The arithmetic that started the whole exercise is still slow: lookahead adders need the fitter
to take an XOR operand and foldback propagate terms from the netlist, and that is not built.

A postscript on cost. The scan had become twice as slow, and the user asked two things: would
an early stop help, and were we repeating work. A trace of every strategy run of every build
answered the second at once: 441 strategy runs per build for 13 distinct results, a third of
them shuffled cell orders that decided two builds out of 143, an eighth of the work in a rescue
pass that helped one goal on two builds, and whole candidate netlists searched twice because
two mappings had come out identical. Removing those took a quarter off the default goal's
build time and changed no result for the worse. The early stop went the other way. Simulated
on the trace it lost nothing; built, it lost ten builds, the registered compares back at
66.7 MHz, because the simulation had quietly kept the final refinements of the best strategy,
which a scan that stops early never finds. The first analysis had also filed the refinements
of shuffled strategies under "refinements" and so reported the shuffles as useless, until a
real run lost a macrocell on the UART receiver. Both mistakes were in the analysis, not in the
fitter, and both were caught only by building and comparing. The stop stayed out.

The adders came last and turned out not to need the fitter at all. The plan had been lookahead
with the propagate terms as foldbacks, which waits on two changes deep in the product-term
planner. A humbler form was sitting next to it: keep a propagate node per bit, the same
`a ⊕ b` node the compares already share, cut the adder into four-bit groups, and write each
sum bit as that node XORed with a carry of at most four products, which the existing XOR
synthesis puts into one macrocell. The first version made a 16-bit adder a little larger and
a third faster. Then one line: the generate term `a·b` equals `a·!x` once `x = a ⊕ b` exists,
so a carry needs two signals per bit instead of three, and the same adder came out smaller
than the ripple and at 55.6 MHz instead of 29.4. The limit had been the forty inputs of a
block all along. Trying the same rewrite on the compares made them worse, and trying the
partitioner ahead of the greedy placement made eight designs worse and none better; both went
into the log and out of the code.

## Chapter 34: Proven, and wrong (2026-12-02)

The request was one line: do the foldback form for accumulators. The plan had it sketched for
a week. A register that adds into itself is a T flip-flop per bit, toggling when `b ⊕ carry`;
put `b` on the macrocell's XOR, the carry's products in the sum, the propagate terms `a + b`
in foldbacks, and a bit costs one macrocell with nothing in front of it. Three pieces went in:
a pass that pulls an XOR operand into the cell that reads it, hints from the front end saying
which nodes should become foldbacks, and the form itself. An 8-bit accumulator went from 19
macrocells at 55.6 MHz to 16 at 66.7. Every fit was proven equivalent to its Verilog.

A T flip-flop with a product term on its XOR was a fuse combination no bench design had, so
before committing there was one more step: an 8-bit accumulator with its addend made of two
pins, every register read back over boundary scan. On the chip it got 8 of 41 checks right.

Sixty single steps showed the same two bits wrong every time, both of them T flip-flops with
the XOR term in use. For one of them every term was visible, and its next state did not
depend on that term at all: it toggled as if the term were 1. A second design, one T
flip-flop with two product terms, patched through all eight settings of the three fuses
around the XOR, gave the rule in a few minutes: the XOR has two inputs, and in a T flip-flop
the register's own output has the second one. There is nowhere for a product term to go. The
fuse is called `xor_b_mux` in prjbureau, its two values `VCC_pt12` and `ff_qn`, and its
documentation says in so many words that it chooses whether the XOR's second input is driven
by the storage element. The fitter's rule for
lender cells, written three days earlier, says in a parenthesis "not a T flip-flop, whose XOR
input reads Q".

So the new form was wrong. The worse news was a grep away: the general XOR split, in the
fitter since 2026-11-24, had never asked whether its cell was a T flip-flop. In the day's
test runs, 35 macrocells in 15 of 161 builds were such cells: the accumulators, a FIFO
controller, a quadrature counter. All proven, because the simulator that the proofs compare
against had the same reading of the fuse. None on the bench, because none of the bench
designs happened to have one. The lookahead adders of the chapter before had part of their
accumulator numbers from it.

The correction was small: a line in each simulator, three guards in the fitter, two tests
that fail on the old code, the experiment added to the periodic silicon check. With it the
old accumulator image fails its proof, as it fails on the chip. Five runs per goal got a
little larger or slower, which is to say honest.

The form took three attempts. A T flip-flop without the XOR term needs the carry in both
polarities, which works with a second foldback per bit, `!a + !b`, the dual of the propagate;
it was correct and no better than what was there. The third attempt came from looking at the
two foldbacks side by side: `(a + b)·(!a + !b)` is `a ⊕ b`, one product. A D flip-flop can
have that on its XOR term and the plain carry in its sum: one macrocell per bit after all,
and for any adder, not only accumulators. It then failed to fit, in every strategy, and the
trace showed why: the placement fills blocks in order without asking what the cells read, so
block A held bits of all four groups of a 16-bit adder and wanted thirteen foldbacks on nine
hosts. A count per block fixed that. The 16-bit accumulator: 35 macrocells where the
corrected fitter had 41 under density. On the chip: 41 of 41.

Two smaller lessons on the way. A pass that turned out to change nothing on four designs was
removed, and the next full run had a 24-bit accumulator that no longer fitted its part at
all; it went back in. And offering the new form for every adder cost an ALU a macrocell,
not because the form was chosen but because two more candidates shared its fit time; it is
now offered where a sum goes straight into registers or pins.

For the blog: "proven" had been printed on every one of those builds, and it was true. The
proof says the fuses compute the Verilog under the model. The model was a table with a
column saying how each row is known, and this row said "oracle, by simulation". The one
instrument that does not share the model's assumptions is the chip.

The obvious next question was how many more rows like that there were. A small tool now reads
a fuse map and lists, macrocell by macrocell, which setting each of its circuits has: what
reaches the XOR, where D comes from, what a foldback host is otherwise, what lends to a
cascade and what receives it. Run over our 480 fits, over 2435 fits the vendor's fitter made
of the same netlists, and over the images on the bench, it said two things. The vendor's
fitter, given our netlists, never uses the XOR term at all, so every XOR setting of ours
stood on the bench alone. And six kinds of macrocell that our fits use by the hundred had
never been on the bench or in a vendor fit: the register of a lender cell, a foldback hosted
on an input register (which the new adders count on), an input register or a lender in the
middle of a cascade chain, an XOR cell fed by a cascade. Each got a bench design that
afternoon. All of them worked, which is the less dramatic outcome and the one worth having.
The list of settings with evidence is now a file in the repository, and the test suite fails
any fit, however well proven, that has a setting not on it.

The same afternoon closed three old annoyances by reading instead of guessing. The periodic
silicon check had failed about every other run; it now kept its output, and the output said
the hand-toggled clock wire had double-counted once, as it does on three steps in a
thousand, with the vendor's fit as with ours. The experiment now reads the whole counter
over boundary scan when it disagrees and tells a glitch from a wrong count. A latch design's
formal proof had ended in a Yosys error for two days: running the proof script one command at
a time showed a newer Yosys writing "undefined" for set and clear asserted together, on a
branch that can never be taken. And the one design whose simulation started a toggle out of
phase had its inverted clock written as the complement of a pin rising rather than the pin
falling, which is the same thing everywhere except at time zero.

One more thing came out of running the whole test suite twice with nothing changed in
between: one design had 62 macrocells the first time and 65 the second. The fitter had a
time budget, 25 seconds, and the suite runs eight builds at once. A trace of complete scans
said the budget had never been needed: the largest design finishes every strategy in 27
seconds when it has the machine to itself. So the budget became a limit, far enough away
that the load no longer decides which strategies a build gets to try; and for the first time
all 163 tests passed under all three goals. The same trace showed where the time really went:
a fit that fails for lack of a macrocell walked on through six more attempts that asked for
"more logic doubling" on a device that was half empty, which is to say six identical
placements with six identical failures. And the gate on macrocell settings, a few hours old,
fired for the first time on a new adder form: a foldback host with the XOR term receiving a
cascade. It was wrong, in an instructive way: the neighbour it took for a lender was an
idle macrocell hosting a foldback, with nothing in its sum to lend, and the vendor's fits are
full of those. The listing learned the difference. A gate that has never fired has not been
tested either.

The user's answer to "the limit is far enough away" was shorter than the chapter: runs should
be deterministic; rerunning the fitter should never produce a different result unless the
fitter has changed. A limit that is never reached on this machine is still a clock in every
decision. So the clock went out altogether: the strategy queue is finite, it is fitted to its
end, and a time limit exists only for someone who asks for one and accepts the warning. The
whole suite, built twice, gave the same fuse map 489 times out of 489.

## Chapter 35: Seven hundred fits for twenty-seven answers (2026-12-03)

With the clock gone, every build ran its whole strategy queue, so for the first time the queue
could be measured as it is. A trace of all 163 test builds: **759 strategy runs per build for
27 distinct results**, and 60 % of the fitting time spent on fits that fail. One strategy gave
more than half the builds their best fit. Three parts of the queue changed no build under any
goal when left out, and went. That was the easy 15 %.

The user's question about the rest was "are there better algorithms for representing this
problem versus whatever the hell we're doing right now?" There are. What the queue did was
sample a curve, macrocells against delay, by turning sixty knobs, because nothing in the
pipeline had a model of delay and only one late pass had a model of the cell. The textbook
form of the problem is technology mapping: choose which functions become cells, for a bound on
the delay, with the cell's real cost. So: a mapper.

**A cell that is not a look-up table.** Cut-based mappers bound a cut by its inputs. A
macrocell reads forty signals and does not care; what it has little of is product terms, five,
or thirty with five neighbours emptied into it. So a cut carries its function as two covers,
the function's and its complement's, and costs what the cheaper one has in terms. Up to twelve
inputs the cover comes from a truth table; beyond, from composing the covers below. Then the
register: the same next-state function can be a D flip-flop's data, a T flip-flop's toggle
function, the data behind a clock enable, or a sum with one input on the macrocell's XOR, and
each has its own cover. The old pipeline had a pass per trick, each with its own heuristics,
each a knob of the queue. In the mapper they are four numbers per cut, and the smallest wins.

The first version passed its nine tests on the first run, which is suspicious, and one of the
tests was wrong in an instructive way: it expected a counter of D flip-flops to need helper
macrocells, and the mapper built every bit from two product terms, the bit's own output on the
XOR and the carry on the sum. With the XOR switched off in the test it did it again, with a
clock enable: `D = !Q`, enabled by the carry. The cell is better than its user's idea of it.

**Parameters.** The user asked that the design not be an ATF15xx mapper: other families have
no foldbacks, the XC9500XL takes single terms from both neighbours, with 18 macrocells and 54
inputs a block. So the mapper reads a description (terms per cell, cells and inputs per block,
how a cell gets more terms and from where, foldbacks or none, XOR, T, enable, delays), and its
tests map random netlists for three of them, two of which nothing here can program.

**What the fits said.** Sixteen strategies in place of hundreds, the same 161 designs fitted,
and by the goal's own cost a third better and a tenth worse. The worse ones were the lessons:

* The planner factored every sum that did not fit its cell with a foldback, which is 5 ns
  where the mapper had counted a cascade's 0. The mapper now says which cells stay flat, and
  factoring became a third way to build a cell, with its own price and its own delay.
* A register that always toggles came out as a T flip-flop with no product term at all, whose
  empty macrocell then lent its terms to a neighbour: correct by the model, proven by the
  checker, and a macrocell setting that no vendor fit and no bench image had ever shown. The
  audit of the last chapter stopped it. Three more such settings came up in the mapper's
  fits, all lender cells in the middle of a cascade chain or an enable on the third clock
  pin; each went onto the chip the same day, as a patched image or a twelve-line design, and
  passed.
* A compare of two registered words kept one node more than the old flow, which the late
  retiming pass then turned into a register. So retiming moved into the mapper as a fourth
  way to build a node: a register that computes the node's value a clock earlier.

That last one changed the totals more than everything before it. A node retimed over a
design's input registers reads the pins, and then nothing reads those registers. The mapper
had been told that registers are sacred; told instead that a buried register exists only
while something reads it, it took the 163 builds **from 4545 macrocells to 3800**, and the
16-bit compare from 42 macrocells to 18, the 32-input multiplexer from 41 to 9, each proven
against its Verilog from reset. It costs input setup time, which the build reports, and
`--no-retime` keeps every register where the design put it.

**And a wrong netlist.** One design in one goal failed its proof: a six-step counterexample
on a 12-bit oscillator. The mapper has too many moving parts to find that by reading, so it
got two instruments: a switch that turns single modes off (the failure needed two of them
together: foldbacks of an inverted product, and factored sums) and a self-check that
simulates the mapped netlist against the mapper's own input (the first wrong register:
`phase7`). Printed side by side, one foldback read one node in the wrong polarity. A rewrite
pass for inverted nodes ran over foldbacks that had just been written already inverted. One
line. The proofs caught it before any default build could have it, which is what they are
for; the instruments stay.

**The scan, deleted.** With the mapper's strategies the default and the scan behind them for
designs nothing else fitted, one question was left: does anything reach the scan? Nothing in
the test suite did, so it went: the strategies, their netlist passes, the old cut mapper, the
inlining and recovery passes, about two thousand lines. One design noticed. The 64-bit counter
had been fitted at 100 MHz by a strategy that cut its carry chain into block-sized groups; the
mapper's fastest cover had sixty-three cells that each read up to thirty-three signals, which
no placement could route. The groups came back, not as a pass but as **structural choices**:
the netlist may name another structure for a node, and the mapper's cuts may pass through
either. That is the mechanism the textbook mappers use for choices, and the obvious next use
of it was the front end's five adder forms, merged into one netlist so that the mapper could
pick a form per bit. Measured, it lost: six runs better, fourteen worse, and slower. A foldback
adder's structure pays off only as a whole, and a mapper that prices each piece against
everything else does not see the whole. The forms stay separate candidates; the mechanism
stays for what it does well.

Removing the scan also removed its brakes, and two remedies the mapper's search had grown
(other placements for a fit slower than mapped, narrower cuts after a routing failure) ran
away on the routing-stress designs: 1461 strategy runs for one build when every failure
asked for more. Capped, 530; the whole suite builds in under a minute, where the scan took
more than two.

## Chapter 36: Settling what was only believed (2026-12-03)

With the mapper on `main` and 0.0.2 tagged, the work turned to the open issues, and most of
them were not about building anything new. They were claims the project had been carrying at
the wrong evidence level.

**ATMISP reads our files.** Every JEDEC file the fitter writes had been assumed readable by
the vendor's programming tool because the format rules said so. Eight fits, three families,
three packages, through ATMISP under wine: sixteen of sixteen cases came back identical, the
programming SVF byte for byte and ATMISP's own rewrite of the file fuse for fuse. A line in
the spec moved from *inferred* to *oracle-verified*; nothing else changed, which is the point.

**The vendor's bug, on the chip.** Since the second week the vendor fitter had been suspected
of a bug: a register whose output has an enable is fed back through its pin, so while the
output is off the logic reads whatever is on the wire. Our model said so, and our proofs failed
the vendor's files for it, but the model was built partly from the same labels that called
that multiplexer input "the pad". A two-bit counter settled it: count to some value with the
outputs on, turn them off, let the Arduino drive the pins to something else, clock once, look.
The vendor's image counted from the pins in all 32 rounds; ours counted from its registers in
all 32. The counter now runs in every periodic check (45 of 45 the day it joined).

**Two small tools of the trade.** The text form of a configuration got a one-line account of
each macrocell ("D flip-flop (GCLK1), pin Q on, feedback x"), and writing it showed that the
spec's own example was a flip-flop whose clock was tied high: the default of one field means
"PT4 is the clock" and the example never set it. The example was wrong for months and
round-tripped perfectly, because a round trip checks the format, not the meaning. The same
form now accepts product terms by signal name; the reader routes them through the block's
multiplexers by a bipartite matching, since routing them one at a time can leave a later
literal with no multiplexer that a different first choice would have left free.

**What did not help.** Three fitter ideas were measured and dropped. Output pins chosen by
the signals they read (outputs that share inputs in one block) gave one run one macrocell, and
stayed, cheaply. Offering the foldback adder forms through multiplexers changed nothing: the
mapper already gets there from the plain forms. The XOR term on wide cuts made four runs better
and six worse. And an assignment of the multiplexers that routes the most register feedbacks
(a textbook weighted matching) changed eight fuse maps and no result: the run it was aimed at
has its critical paths through pads whatever the assignment, and the vendor cannot fit that run
at all. Each is now a paragraph in a log instead of a question.

**Three more, the same afternoon.** The last run still worse than the old scan was a 64-bit
counter on the 100-pin package: 69 macrocells where the scan had found 67. Its trace showed a
65-cell netlist that the mapper expected at 10 ns and the fitter delivered at 15: a dozen
register feedbacks came in through their pins because the blocks' multiplexers had no room for
them. The same netlist on the 84-pin package fitted at 10 ns, and pinned by hand to the
macrocells it had used there, so did the 100-pin one. Nothing is special about those
macrocells (each feedback reaches a block through five of its forty multiplexers, whichever it
is); what matters is how one block's set of feedbacks collides. So a slow fit now gets a second
placement: its floating outputs moved inside their blocks, by a matching, to wherever the most
feedbacks route. 65 macrocells at 100 MHz, below the scan, and nothing else moved.

A bus design was being reported at 43.5 MHz for a mapping of 10 ns. Its worst path ran from a
register out onto the bus and back into the same register, which would need the register to
drive the bus and load from it in the same cycle. The design never does that, and a decision
diagram can say so. The timing analysis now asks that question for every register that reads
a driven pin, and leaves out only what it can prove never happens: 100 MHz. The vendor's
counter from the morning, which really does read its own pin while driving it, keeps its
15 ns.

Then the delay the analysis adds for reading a pin back: two ring oscillators on the chip, one
looping through a macrocell's feedback and one through its own pin, each divided by 8192 so
the Arduino can count it. The first calibration said the bench's 66.6 MHz oscillator ran at
69.3. It doesn't: the Arduino's one-second window is a busy loop that its own counting
interrupts stretch, about 9 µs per edge, which every earlier count at a few kHz had also
carried, unnoticed, since a blink at 33 Hz barely feels it. Two taps of one divider give the
stretch and the oscillator together. Corrected, the pin costs nothing on an unloaded pin
(−0.03 ns at slow slew, −0.6 ns at fast), where the model adds the datasheet's 5 and 1 ns for
a loaded one. The model keeps its bound; the bench knows its own error now.

## Chapter 37: A day without the bench (2026-12-04)

Four jobs, no supervision, and the bench switched off. Three of them turned out to be about
looking before building.

**The placer that was not needed.** The plan said "a real placer": fan-in aware, checked
against the interconnect, annealing perhaps. The standing rule says to question the placement
first, so the search's trace was given two more numbers per attempt (the macrocells a netlist
asks for, the delay it was mapped for) and a small script listed every failed netlist that
would have beaten the build's result. The list was short and it was not about algorithms. A
registered 22-bit compare failed on a part with 39 macrocells free of logic, because a cascade
helper refused any macrocell that had a pin placed on it, and 44 input pins had been placed
first; the specification itself says a pad and a helper's product terms share a macrocell. A
block without a host for a foldback ended the attempt, where a block without routing moves a
cell out and tries again. And when the first placer found no macrocell and the second placed
everything and failed routing, the loop reported the first failure, which no repair knows how
to work on. Three rules fixed: the compare 30 → 25 macrocells at 100 MHz, its 24-bit brother
35 → 27, the 16-bit accumulator two smaller. No annealer was written, and the log says why.

**Four better, six worse, as a menu.** The XOR term on wide cuts had been shelved the day
before for helping four designs and hurting six. A search that keeps the best of what it
tries does not need a mode to be right every time: offered as a candidate, only for the
strategy families whose covers actually need expansion, it kept the four gains (a 24-bit
accumulator from 32 to 56 MHz) and none of the losses, for a fifth more build time. With that
the last design that had been behind the old scan went ahead of it.

**Tri-states, and three ways to be wrong quietly.** "Implement inout support" sounded like a
feature; `inout` with one `en ? d : 'z` already worked. Ten small designs in the other shapes
found three silent errors. Two drivers on one pin: the importer kept a map from pin to driver,
and the second driver replaced the first; the build remarked that an input was unused. A `'z`
in a `case` statement: built, with the pin driven always, because the synthesis pass that
makes tri-state buffers reads two-way multiplexers only; and the proof's reference model lost
the `'z` the same way, so the proof would have passed. The fix is one idea, a tri-state value
is a pair (data, enable) that every net carries to a pin, written twice on purpose: once in
the flow and once, separately, in the reference model. Then the dev image failed the
`case` design under two of the three goals. The pass ran on the finished netlist, and under
those goals the netlist had been through a LUT mapper that had swallowed the multiplexer
between a driven value and a `'z`; the enable was simply gone. The pass now runs right after
elaboration, before anything can optimise, and only for designs that need it, so that every
other design still gets byte for byte the fit it had. The vendor's fitter, asked about the ten
new netlists, was one macrocell ahead on one of them: comparators kept alive for output
enables that are a single product of two pins. Nobody had flattened special functions since
the scan's inlining passes were deleted; now something does.

**What stayed open.** The two late refinements did not become styles of the mapper; they are
still used by a dozen runs, the two earlier attempts are on record, and the log now says what
a third would need. The bench's firmware has a timer-based counter that compiles and has
never run. And the chip has not seen any of this: the next thing the bench does when it is
back is the periodic check.

**The bench, back the next day.** The new counter firmware went onto the Arduino and the
calibration that had exposed the old one read 0.01 µs of stretch per edge where it had read
9.30; the ring oscillators gave the same answer as before, this time without arithmetic. The
periodic check passed, 47 of 47, on a fitter the chip had never seen. And the tri-states got
their own design on the bench, two drivers on one pin and a Z in a `case`: 32 of 32. It
almost did not get that far: the build was proven and still refused, because its fit used a
macrocell in a way no vendor fit and no earlier bench image had (a cell that receives a
cascade and adds nothing of its own). That audit exists because the chip once contradicted a
proof; it does not take "proven" as evidence, only a chip that ran it, and an hour later it
had one.

## Chapter 38: Asking someone else (2026-12-05)

The question that started it was the user's: doesn't Yosys test its own front end? It does.
What nobody tested was our use of it, and, worse, the thing we check against. Every proof in
this project compares a fuse map with a reference model, and for a Verilog design that model
is written by Yosys from the same source the flow starts from. Two days of tri-state work had
shown the hole: when the flow and the model lose the same thing, the proof compares two copies
of the mistake and is satisfied.

So the source went to a second opinion: Icarus Verilog, which knows nothing of Yosys, running
the untouched files next to the model of the fuse map. The pins needed a trick, drive
strengths: the testbench puts its stimulus on every output pin *weakly*, so a pin the design
drives reads strong, and a pin it has released reads weak, and two drivers that disagree read
strong X. Power-up needed a longer argument with the language. A chip starts with its
registers at 0 and nothing happening; Verilog starts with X everywhere and no way to say
"quiet". Whatever wakes the combinational blocks is also an edge for someone.

The first complete run was a lesson in its own right. 170 of 176 designs passed. Then it
turned out the list of flip-flops had come back empty for every design, a wrong scope name,
so nothing had been initialised and most of those passes were comparisons against X, which
proves nothing and fails nothing. A check that cannot say how much it checked is not one; the
line now prints the defined samples.

With that fixed, one design still differed, and it was real. `assign y = io;`, where `io` is
a tri-state pin: the test design had it to watch the pin. Yosys makes one net of the two
names, so `y` had inherited `io`'s output enable, and when `io` was released `y` went
high-impedance with it instead of showing what the board put on the pin. Proven, three goals,
every run since the design was written. The fix keeps plain assignments as cells through the
first synthesis step, and the chip agrees: 48 of 48 on the bench, the copied pin driving the
level the Arduino puts on the released one.

Eleven small designs for the corners came next, written to see what the importer does where
it must choose, and they found three more: an inout driven by an inverter built as its own
pin fed back to itself (with "input a is unused" as the only hint), an inout assigned an
input left as an input, and the fuse map's own Verilog model simulating a set-dominant
flip-flop wrongly while the proof of it was right. One more is still open and belongs to the
checker: a design that says `x` gets a FAIL when the fit uses the freedom it was given.

The one I had predicted, hidden Yosys warnings, did not exist. They were on the screen the
whole time, twice.

**The checker's turn.** The open item was the checker's own: a design that says `x` got a
FAIL when the fit used the freedom, because the reference model read every `x` as 0. The
user's one line, that the datasheet has every register reset at power-on, removed the hard
part: nothing starts undefined, so "undefined" can only come from an `x` in the logic and
can be followed from there. The reference model now carries a second rail, three-valued
logic at the gates, a shadow register beside each register, and a mask per pin; where the
mask is up the pin is not compared. The test for it has an `x` in a `case`, behind a
register, cancelled by another input, and in a state the machine never reaches. Two things
were pleasing. The simulation of the masked model skips 2852 samples, and the simulation of
the untouched source in the other simulator, which never heard of the second rail, leaves
out 2852. And twenty-three older designs turned out to have had `x` in them all along
without one in their source: the branch of a multiplexer that a register stops loading once
the tool has turned its condition into a clock enable.

## Chapter 39: The register that reads itself (2026-12-05)

Two passes had been waiting since the mapper replaced the scan: a retiming and a flattening
that ran at the very end, on the best fit only, because the mapper could not do what they
did. Twice I had tried to teach it and twice nothing moved. This time I started by asking
the old pass what it actually does, with a trace on the 16-bit accumulator. The answer was
almost embarrassing in its plainness: it turns the propagate signal of every bit into a
register, and the data of that register reads the signal itself, and a carry, and one pin.
Four inputs, three products.

The mapper could not make that cut for two reasons that had each looked like common sense
when I wrote them. It composed a node's next value from the registers' data taken blind,
before any cover existed, and blind it takes the adder flat, which is hopeless from a few
bits on. And it required every leaf of a cut to come before the node in the order, which
rules out a register that reads its own output. But a register that reads its own output is
the most ordinary thing in a counter.

Lifting both was the easy half. The first result was twenty-nine new cuts and not a
nanosecond gained, twice, for two different reasons. The selection asks of each node "which
way arrives first", and counted a retimed node's data arrival as its arrival; the data comes
down the carry chain, so the register always looked late. It is not an arrival, it is a
deadline: it only has to be inside the clock period. So the fastest cover became a search
for the smallest period that works. That found nothing either, because each trial began
with every node as a plain cell, and a propagate register's data is only early if the
carries read registers, that is, if the propagate nodes already are registers. The hen and
the egg. Starting each trial from the hopeful end, everything as early as it could possibly
be, and letting the hopes that fail fall out, finally moved the number: 26 ns to 18.

Then one unrelated design got a macrocell bigger, with none of the new cuts in it: more
choices, a different stumble in the area steps. The mapper now also tries the old ways at
the same bound and keeps the smaller. On the day's count the accumulators are faster or
smaller, five runs, the largest gain 95 macrocells down to 82 at the same speed, and nothing
is worse.

The two old passes are still there. One design wants the other half, flattening after the
cover is chosen; another is slow for a reason the mapper cannot see at all, a pinned cell
with pinned neighbours and nowhere to put its helpers.
