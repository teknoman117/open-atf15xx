#!/bin/bash
# The periodic silicon check (user, 2026-11-29: check now and then that what we build still works
# on real silicon, driving designs with the bench and boundary scan). Builds every bench design with
# the current tools, proves each against its source, programs them one by one on the ATF1508AS
# breakout (tools/silicon/program.sh: refuses JTAG-off images) and runs its experiment; then the
# lender-cell test, its negative control (one fuse flipped: must fail) and the test again, which
# leaves a correct image on the chip. Prints one line per check and a summary; exit 1 if any failed.
#   tools/silicon/check.sh            (from anywhere; the bench at /dev/ttyACM0, BENCH_PORT to change)
# Needs Docker (Yosys, the equivalence checker), OpenOCD and the bench (tools/silicon/README.md).
set -u
cd "$(dirname "$0")/../.."
S=.scratch/silicon; mkdir -p $S
cargo build --release -q || exit 2          # fit, svf, jtag-guard (program.sh), atf15xx-sim
cargo build -q -p atf15xx-tool || exit 2    # the bench scripts' sample / seq (target/debug)
# Verilog designs through the Yosys flow (vblink timing-driven: it runs from the 66.6 MHz GCLK1)
docker/yosys/run.sh bash -c 'cargo build --release -q -p atf15xx-tool || exit 2
  for n in vblink vcount vcnt40 vxor voe1; do
    extra=""; [ $n = vblink ] && extra="--fmax 66.6"
    .scratch/target-yosys/release/atf15xx-tool build tools/silicon/designs/$n.v --top $n \
      -d ATF1508AS-PLCC84 $extra -o .scratch/silicon/$n --timestamp X > .scratch/silicon/$n.log 2>&1 \
      || echo "build $n: FAIL (.scratch/silicon/$n.log)"
  done' || exit 2
# .tt2 designs through the fitter (inreg_cascade packs its input register: input_registers=on)
for n in inreg_cascade fold3 fold4; do
  mkdir -p $S/$n; set=(); [ $n = inreg_cascade ] && set=(--set input_registers=on)
  target/release/atf15xx-tool fit tools/silicon/designs/$n.tt2 -d P1508C84 "${set[@]}" -o $S/$n/$n > $S/$n.log 2>&1 \
    && target/release/atf15xx-tool svf -d ATF1508AS:pv:$S/$n/$n.jed -o $S/$n/$n.svf >> $S/$n.log 2>&1 \
    || echo "build $n: FAIL ($S/$n.log)"
done
pass=0; fail=0
note() { if [ "$1" = 0 ]; then pass=$((pass + 1)); echo "PASS $2"; else fail=$((fail + 1)); echo "FAIL $2"; fi; }
# every image proven against its source before it is programmed
for n in vblink vcount vcnt40 vxor voe1 inreg_cascade fold3 fold4; do
  case $n in inreg_cascade|fold3|fold4) src=(--tt2 tools/silicon/designs/$n.tt2);;
                                       *) src=(--verilog tools/silicon/designs/$n.v --top $n);; esac
  g=$(timeout 600 tools/sim/run.sh python3 tools/sim/equiv.py $S/$n/$n.jed --device P1508C84 "${src[@]}" \
      --fit $S/$n/$n.fit --budget 120 --work .scratch/sim/silicon_$n 2>&1 | grep -oE 'GUARANTEE: [A-Z]+( [0-9]+)?')
  [ "$g" = "GUARANTEE: PROVEN" ]; note $? "prove $n ($g)"
done
run() { local name=$1; shift; out=$(timeout 1500 "$@" 2>&1); r=$?; note $r "$name: $(echo "$out" | tail -1)"; }
B=tools/silicon/bench
run "Verilog flow (vblink at 66.6 MHz, vcount)" python3 $B/exp_verilog.py
run "40-bit carry chain over boundary scan" python3 $B/exp_vcnt40.py
run "seq session (vcnt40 driven over EXTEST)" python3 $B/exp_dbg_seq_vcnt40.py
run "XOR synthesis" python3 $B/exp_vxor.py
run "OE1 global output enable" python3 $B/exp_oe1.py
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
