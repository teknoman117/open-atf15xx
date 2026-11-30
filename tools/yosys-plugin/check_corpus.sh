#!/bin/sh
# After a corpus build (tools/flow/corpus.py --out DIR), with the Yosys that built it: every corpus
# design through the cxx plugin with -check-json, fuses compared with the CLI build.
#   sh tools/yosys-plugin/check_corpus.sh .scratch/flow/corpus20 ["-optimize density"]
# The second argument goes to synth_atf15xx: the same goal the corpus was built with (corpus.py
# -- --optimize density  <->  -optimize density).
cd "$(dirname "$0")/../.."
ROOT=$PWD
CORPUS=${1:-.scratch/flow/corpus20}
EXTRA=${2:-}
for d in $CORPUS/*/; do
  n=$(basename $d); top=${n%%-ATF*}; part=${n#*-}
  src=atf15xx-yosys/tests/designs/$top.v; [ -f $src ] || continue
  [ -f $d/$top.jed ] || continue
  acf=atf15xx-yosys/tests/designs/$top.acf; c=""; [ -f $acf ] && c="-c $acf"
  o=.scratch/flow/plugin/$n; rm -rf $o; mkdir -p .scratch/flow/plugin
  # as the CLI does: Yosys in the source's directory, the source by file name (spec F9.7)
  if (cd "$(dirname $src)" && yosys -q -m "$ROOT/tools/yosys-plugin/atf15xx.so" -p "read_verilog -sv $(basename $src); synth_atf15xx -top $top -part $part ${c:+-c $ROOT/$acf} -o $ROOT/$o $EXTRA -check-json") > $o.log 2>&1; then
    python3 -c "
import sys; sys.path.insert(0,'tools/silicon')
from jtag_guard import jed_fuses
print('$n', 'identical' if jed_fuses('$o/$top.jed')==jed_fuses('$d/$top.jed') else 'FUSES DIFFER')"
  else echo "$n FAILED: $(grep -m1 ERROR $o.log)"; fi
done
