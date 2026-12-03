"""Silicon test of a clock enable on the third global clock (tests/rtl/vce3.v; spec F2.3, F2.9a):
q on P4 loads d & g when e1 & e2 at a rising edge of ck (P81, GCLK3), else holds; nq = ~q on
P5. The fit must have the enable on the macrocell's clock-enable product term with that clock
(`atf15xx-sim combos`: clk: ... Pt4Mux=1 Pt4Func=0 Gclk1=1 Gclk0=0 pt4=1). 300 random steps
against a model; the register only loads or holds, so an edge of the bench's hand-toggled clock
line counted twice (tools/silicon/README.md) changes nothing.
    target/release/atf15xx-tool build tests/rtl/vce3.v --top vce3 -d ATF1508AS-PLCC84 -o .scratch/silicon/vce3
    python3 tools/silicon/bench/exp_vce3.py
Exit 0 when every step matches."""
import os, random, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench import Bench

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
o = os.path.join(ROOT, '.scratch', 'silicon', 'vce3', 'vce3')
Q, NQ, CK, E1, D, G, E2 = 2, 3, 4, 5, 8, 9, 19      # Uno D2 <- P4, D3 <- P5, D4 -> P81, D5 -> P80, D8 -> P1, D9 -> P2, A5 -> P84
WANT = 'Storage=1 Pt4Mux=1 Pt4Func=0 Gclk1=1 Gclk0=0 pt4=1'

combos = subprocess.run([os.path.join(ROOT, 'target/release/atf15xx-sim'), 'combos', o + '.jed'], capture_output=True, text=True).stdout
assert WANT in combos, 'the fit has no macrocell with clk: ' + WANT
b = Bench(); b.mode(Q, 'i'); b.mode(NQ, 'i')
for p in (CK, E1, D, G, E2): b.mode(p, '0')
r = subprocess.run([os.path.join(ROOT, 'tools/silicon/program.sh'), o + '.svf', o + '.jed'], capture_output=True, text=True)
assert ' 0 errors' in r.stdout + r.stderr, r.stdout + r.stderr
rnd = random.Random(3); bad = 0; q = 0; loads = holds = 0
got = b.read(); bad += (got[Q], got[NQ]) != (0, 1)          # 0 after programming
for step in range(300):
    e1, e2, d, g = (rnd.randint(0, 1) for _ in range(4))
    for line, v in ((E1, e1), (E2, e2), (D, d), (G, g)): b.mode(line, str(v))
    b.pulse(CK, 1, 5)
    if e1 & e2: q = d & g; loads += 1
    else: holds += 1
    got = b.read(); ok = (got[Q], got[NQ]) == (q, 1 - q); bad += not ok
    if not ok and bad <= 5:
        print('step %d: e1 e2 d g = %d %d %d %d: q nq = %d %d, expect %d %d' % (step, e1, e2, d, g, got[Q], got[NQ], q, 1 - q))
        q = got[Q]
b.close()
print('clock enable on GCLK3 on silicon: %d loads, %d holds, %d wrong -> %s' % (loads, holds, bad, 'PASS' if not bad else 'FAIL'))
sys.exit(1 if bad else 0)
