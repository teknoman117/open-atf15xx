"""Silicon test of a cascade chain through special macrocells (tools/silicon/designs/chain.tt2;
spec F2.8 row 5): Y on P4 (MC16) = parity of a, b, d and the registers r and s, 16 products
down a chain of three helpers. In the density fit the middle helpers are the input register of
P5 (r, D from the pad) and a lender (s <= a & d, a one-product register in a helper's
macrocell). Sets the inputs, reads Y, clocks once on GCLK2, reads Y again and the two
registers (boundary-scan SAMPLE through `atf15xx-tool sample --map`), 60 random steps.
    target/release/atf15xx-tool fit tools/silicon/designs/chain.tt2 -d P1508C84 \\
        --set input_registers=on --set density=on -o .scratch/silicon/chain/chain
    target/release/atf15xx-tool svf -d ATF1508AS:pv:.scratch/silicon/chain/chain.jed -o .scratch/silicon/chain/chain.svf
    python3 tools/silicon/bench/exp_chain.py [DIR]
DIR (default chain): the directory under .scratch/silicon with the image. tools/silicon/check.sh
also fits the design with `--set xor_split=on` into chainx: Y then has a product term on its
XOR and takes the rest of its sum from the lender's cascade (an XOR cell that receives a
cascade)."""
import json, os, random, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench import Bench

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
o = os.path.join(ROOT, '.scratch', 'silicon', sys.argv[1] if len(sys.argv) > 1 else 'chain', 'chain')
TOOL = os.path.join(ROOT, 'target', 'debug', 'atf15xx-tool')
Y, P, D, B, A = 2, 3, 5, 8, 19      # Uno D2 <- P4; D3 -> P5; D5 -> P80; D8 -> P1; A5 -> P84


def regs():
    r = subprocess.run([TOOL, 'sample', '--json', '--map', o + '.map.json'], capture_output=True, text=True, timeout=60, check=True)
    s = {x['name']: int(x['value']) for x in json.loads(r.stdout)['signals']}
    return s['r'], s['s']


b = Bench(); b.mode(Y, 'i'); b.mode(4, 'i')
for p in (P, D, B, A, 9): b.mode(p, '0')
r = subprocess.run([os.path.join(ROOT, 'tools/silicon/program.sh'), o + '.svf', o + '.jed'], capture_output=True, text=True)
assert ' 0 errors' in r.stdout + r.stderr, r.stdout + r.stderr
rnd = random.Random(5); bad = 0; n = 0
rr, ss = regs()                     # 0 after programming
n += 1; bad += (rr, ss) != (0, 0)
for step in range(60):
    p_, d_, b_, a_ = (rnd.randint(0, 1) for _ in range(4))
    for line, v in ((P, p_), (D, d_), (B, b_), (A, a_)): b.mode(line, str(v))
    y0 = b.read()[Y]; want0 = (a_ + b_ + d_ + rr + ss) & 1
    b.burst(1); rr, ss = p_, a_ & d_
    y1 = b.read()[Y]; want1 = (a_ + b_ + d_ + rr + ss) & 1
    got = regs()
    ok = y0 == want0 and y1 == want1 and got == (rr, ss)
    n += 1; bad += not ok
    if not ok or step < 3:
        print('p d b a = %d %d %d %d: Y %d -> %d (expect %d -> %d), r s = %d %d (expect %d %d) %s'
              % ((p_, d_, b_, a_, y0, y1, want0, want1) + got + (rr, ss, 'OK' if ok else 'WRONG')))
    if not ok:
        rr, ss = got
b.close()
print('cascade chain on silicon: %d/%d checks -> %s' % (n - bad, n, 'PASS' if not bad else 'FAIL'))
sys.exit(1 if bad else 0)
