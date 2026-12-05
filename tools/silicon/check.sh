#!/bin/bash
# The periodic silicon check (user, 2026-11-29: check now and then that what we build still works
# on real silicon, driving designs with the bench and boundary scan). Builds every bench design with
# the current tools, proves each against its source, programs them one by one on the ATF1508AS
# breakout (tools/silicon/program.sh: refuses JTAG-off images) and runs its experiment; then the
# lender-cell test, its negative control (one fuse flipped: must fail) and the test again, which
# leaves a correct image on the chip. Prints one line per check and a summary; exit 1 if any failed.
#   tools/silicon/check.sh            (from anywhere; the bench at /dev/ttyACM0, BENCH_PORT to change)
# Needs Yosys (0.33 to 0.71) and iverilog or Verilator for the equivalence checks, OpenOCD and the
# bench (tools/silicon/README.md).
set -u
cd "$(dirname "$0")/../.."
S=.scratch/silicon; mkdir -p $S
cargo build --release -q || exit 2          # fit, svf, jtag-guard (program.sh), atf15xx-sim
cargo build -q -p atf15xx-tool || exit 2    # the bench scripts' sample / seq (target/debug)
# Verilog designs through the Yosys flow (vblink timing-driven: it runs from the 66.6 MHz GCLK1)
for n in vblink vcount vcnt40 vxor voe1 voecnt vtri vcopy vacc8 vce3; do
  extra=(); [ $n = vblink ] && extra=(--fmax 66.6)
  target/release/atf15xx-tool build tests/rtl/$n.v --top $n \
    -d ATF1508AS-PLCC84 "${extra[@]}" -o $S/$n --timestamp X > $S/$n.log 2>&1 \
    || echo "build $n: FAIL ($S/$n.log)"
done
# vacc8 once more as a lookahead adder over foldback propagate terms (spec F9.15), which the
# search does not keep for a design this small: the form alone (ATF15XX_FORMS) and the first
# strategy that makes its foldbacks (ATF15XX_ONLY_STRATEGY, both test hooks)
# vaccr the same way: its input registers then host foldbacks
for d in vacc8x:vacc8 vaccr:vaccr; do
  o=${d%%:*}; n=${d##*:}
  for s in $(seq 0 40); do
    ATF15XX_FORMS=fold4 ATF15XX_ONLY_STRATEGY=$s ATF15XX_ORDERS=0 target/release/atf15xx-tool build tests/rtl/$n.v --top $n \
      -d ATF1508AS-PLCC84 --map words -o $S/$o --timestamp X > $S/$o.log 2>&1
    grep -q 'hinted nodes as foldbacks' $S/$o.log && break
  done
done
# .tt2 designs through the fitter (inreg_cascade packs its input register: input_registers=on;
# chain: the density fit, a lender and an input register in its cascade chain; chainx: the
# same design with the XOR split, an XOR cell that receives a cascade)
for n in inreg_cascade fold3 fold4 txor oept5 chain chainx; do
  f=$n; [ $n = chainx ] && f=chain
  mkdir -p $S/$n; set=()
  case $n in inreg_cascade) set=(--set input_registers=on);;
             chain) set=(--set input_registers=on --set density=on);;
             chainx) set=(--set input_registers=on --set density=on --set xor_split=on);; esac
  target/release/atf15xx-tool fit tools/silicon/designs/$f.tt2 -d P1508C84 "${set[@]}" -o $S/$n/$f > $S/$n.log 2>&1 \
    && target/release/atf15xx-tool svf -d ATF1508AS:pv:$S/$n/$f.jed -o $S/$n/$f.svf >> $S/$n.log 2>&1 \
    || echo "build $n: FAIL ($S/$n.log)"
done
pass=0; fail=0
note() { if [ "$1" = 0 ]; then pass=$((pass + 1)); echo "PASS $2"; else fail=$((fail + 1)); echo "FAIL $2"; fi; }
# every image proven against its source before it is programmed
for n in vblink vcount vcnt40 vxor voe1 voecnt vtri vcopy vacc8 vce3 vacc8x vaccr inreg_cascade fold3 fold4 txor oept5 chain chainx; do
  f=$n; [ $n = vacc8x ] && f=vacc8; [ $n = chainx ] && f=chain
  case $n in inreg_cascade|fold3|fold4|txor|oept5|chain|chainx) src=(--tt2 tools/silicon/designs/$f.tt2);;
                                                         *) src=(--verilog tests/rtl/$f.v --top $f);; esac
  g=$(timeout 600 python3 tools/sim/equiv.py $S/$n/$f.jed --device P1508C84 "${src[@]}" \
      --fit $S/$n/$f.fit --budget 120 --work .scratch/sim/silicon_$n 2>&1 | grep -oE 'GUARANTEE: [A-Z]+( [0-9]+)?')
  [ "$g" = "GUARANTEE: PROVEN" ]; note $? "prove $n ($g)"
done
# (each experiment's whole output is kept in $S/exp_<n>.out: a failure can be read afterwards)
nexp=0
run() { local name=$1; shift; nexp=$((nexp + 1)); out=$(timeout 1500 "$@" 2>&1); r=$?
  printf '%s\n%s\n' "# $name" "$out" > $S/exp_$nexp.out
  note $r "$name: $(echo "$out" | tail -1)"; [ $r = 0 ] || echo "     output: $S/exp_$nexp.out"; }
B=tools/silicon/bench
run "Verilog flow (vblink at 66.6 MHz, vcount)" python3 $B/exp_verilog.py
run "40-bit carry chain over boundary scan" python3 $B/exp_vcnt40.py
run "seq session (vcnt40 driven over EXTEST)" python3 $B/exp_dbg_seq_vcnt40.py
run "XOR synthesis" python3 $B/exp_vxor.py
# a register's XOR (spec F2.8 rows 6 and 6a): a D and a T flip-flop under every setting of
# XorB/Pt2Mux/CasMux/Invert (on a T flip-flop Q has the input PT2 would use); then an
# accumulator as the fitter builds it (T flip-flops: none may have PT2 on its XOR) and as a
# lookahead adder over foldbacks (D flip-flops, the XOR term reading foldbacks)
run "D and T flip-flop and the XOR term (16 fuse combinations)" python3 $B/exp_txor.py
count() { target/release/atf15xx-sim equations $1 --device P1508C84 | awk "/^MC/ {t = /TFlipFlop/} $2 {n++} END {print n + 0}"; }
# has FILE TEXT: does a macrocell of the image have the feature combination (atf15xx-sim combos)
has() { target/release/atf15xx-sim combos $1 2>/dev/null | grep -c "$2"; }
txor=$(count $S/vacc8/vacc8.jed 't && /\[Xor\]/')
[ "$txor" = 0 ]; note $? "vacc8: no T flip-flop with PT2 on its XOR ($txor)"
run "accumulator" python3 $B/exp_vacc8.py vacc8
xfold=$(count $S/vacc8x/vacc8.jed '!t && /\[Xor\].*fold_/')
[ "$xfold" -ge 1 ]; note $? "vacc8x: D flip-flops with foldbacks on the XOR term ($xfold)"
run "accumulator as a lookahead adder over foldbacks" python3 $B/exp_vacc8.py vacc8x
k=$(has $S/vaccr/vaccr.jed 'host logic=1 .* fast_in=1')
[ "$k" -ge 1 ]; note $? "vaccr: foldbacks hosted on fast input registers ($k)"
run "foldbacks hosted on input registers" python3 $B/exp_vaccr.py
k=$(has $S/chain/chain.jed 'lends .* fast_in=1 .* cas_in=1'); l=$(has $S/chain/chain.jed 'lends own_pts=1 Pt2Mux=1 .* cas_in=1')
[ "$k" -ge 1 ] && [ "$l" -ge 1 ]; note $? "chain: an input register ($k) and a lender ($l) in the middle of a cascade chain"
run "cascade chain through an input register and a lender" python3 $B/exp_chain.py chain
# the lender in the middle of the chain with three more settings (its macrocell patched): its
# product inverted into the register, on the combinatorial feedback, and inverted there
run "lender in a chain, product inverted into its register" python3 $B/exp_chain.py chain inv
run "lender in a chain, product on the combinatorial feedback" python3 $B/exp_chain.py chain comb
run "lender in a chain, product inverted on the combinatorial feedback" python3 $B/exp_chain.py chain ncomb
k=$(has $S/chainx/chain.jed 'receives XorB=0 Pt2Mux=1')
[ "$k" -ge 1 ]; note $? "chainx: an XOR cell that receives a cascade ($k)"
run "XOR cell receiving a cascade" python3 $B/exp_chain.py chainx
run "clock enable on the third global clock" python3 $B/exp_vce3.py
run "OE1 global output enable" python3 $B/exp_oe1.py
run "registers fed back, not their pads, while OE1 is off" python3 $B/exp_voecnt.py $S/voecnt
run "tri-states: two drivers on a pin, a Z in a case" python3 $B/exp_vtri.py
run "a tri-state pin's level assigned to another pin" python3 $B/exp_vcopy.py
run "output enable from PT5 (4 fuse settings)" python3 $B/exp_oept5.py
run "input register + cascade helper" python3 $B/exp_inreg_cascade.py
run "common-cube De Morgan foldback (fold3)" python3 $B/truth.py $S/fold3/fold3.svf $S/fold3/fold3.jed \
  "(L and a and (b or c or not d)) or ((not L) and (b + c + d) % 2 == 1)" "L and d"
run "two-level foldback OE (fold4)" python3 $B/exp_fold4.py
run "lender cells" python3 $B/exp_lender.py
out=$(timeout 1500 python3 $B/exp_lender.py --patch N73.Invert=0 2>&1)
echo "$out" | tail -1 | grep -q '^72 vectors, 6 with a wrong output (6 of them reading a lender cell)'
note $? "lender negative control (N73.Invert=0 must break exactly O14): $(echo "$out" | tail -1)"
run "lender cells (correct image back on the chip)" python3 $B/exp_lender.py
echo "silicon check: $pass passed, $fail failed"
[ $fail = 0 ]
