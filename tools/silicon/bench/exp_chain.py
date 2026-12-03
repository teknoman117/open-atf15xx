"""Silicon test of a cascade chain through special macrocells (tools/silicon/designs/chain.tt2;
spec F2.8 row 5): Y on P4 (MC16) = parity of a, b, d and the registers r and s, 16 products
down a chain of three helpers. In the density fit the middle helpers are the input register of
P5 (r, D from the pad) and a lender (s <= a & d, a one-product register in a helper's
macrocell). Sets the inputs, reads Y, clocks once on GCLK2, reads Y again and the two
registers (boundary-scan SAMPLE through `atf15xx-tool sample --map`), 60 random steps.
    target/release/atf15xx-tool fit tools/silicon/designs/chain.tt2 -d P1508C84 \\
        --set input_registers=on --set density=on -o .scratch/silicon/chain/chain
    target/release/atf15xx-tool svf -d ATF1508AS:pv:.scratch/silicon/chain/chain.jed -o .scratch/silicon/chain/chain.svf
    python3 tools/silicon/bench/exp_chain.py [DIR [inv|comb|ncomb]]
DIR (default chain): the directory under .scratch/silicon with the image. tools/silicon/check.sh
also fits the design with `--set xor_split=on` into chainx: Y then has a product term on its
XOR and takes the rest of its sum from the lender's cascade (an XOR cell that receives a
cascade).
With `inv`, `comb` or `ncomb` the lender's macrocell is patched first (settings of a lender in
the middle of a chain that the fitter's own fits of this design do not have; spec F2.9a):
`inv` sets its Invert, so that the register takes the complement of its product
(s <= !(a & d)); `comb` sets its feedback and output to the XOR's output, so that Y reads
s = a & d combinationally; `ncomb` both, so that Y reads !(a & d). The patched image must have
the setting (`atf15xx-sim combos`)."""
import json, os, random, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench import Bench

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
o = os.path.join(ROOT, '.scratch', 'silicon', sys.argv[1] if len(sys.argv) > 1 else 'chain', 'chain')
TOOL = os.path.join(ROOT, 'target', 'debug', 'atf15xx-tool')
REL = os.path.join(ROOT, 'target', 'release')
variant = sys.argv[2] if len(sys.argv) > 2 else ''
image = o
if variant:
    mc = next(c['mc'] for c in json.load(open(o + '.map.json'))['cells'] if c['name'] == 's')
    sets, want = {'inv': (['Invert=1'], 'x_to=D Invert=1'), 'comb': (['FbMux=1', 'OMux=1'], 'x_to=comb Invert=0'),
                  'ncomb': (['FbMux=1', 'OMux=1', 'Invert=1'], 'x_to=comb Invert=1')}[variant]
    image = o + '_' + variant
    cmd = [os.path.join(REL, 'atf15xx-sim'), 'mc', o + '.jed', '-d', 'P1508C84', '-o', image + '.jed']
    for x in sets: cmd += ['--set', 'MC%d.%s' % (mc, x)]
    subprocess.run(cmd, check=True, capture_output=True)
    subprocess.run([os.path.join(REL, 'atf15xx-tool'), 'svf', '-d', 'ATF1508AS:pv:' + image + '.jed', '-o', image + '.svf'], check=True, capture_output=True)
    combos = subprocess.run([os.path.join(REL, 'atf15xx-sim'), 'combos', image + '.jed'], capture_output=True, text=True).stdout
    want = 'lends own_pts=1 Pt2Mux=1 XorB=0 fast_in=0 %s fold=0 cas_in=1' % want
    assert want in combos, 'the patched image has no macrocell with: ' + want
    print('lender MC%d patched (%s): %s' % (mc, ' '.join(sets), want))
Y, P, D, B, A = 2, 3, 5, 8, 19      # Uno D2 <- P4; D3 -> P5; D5 -> P80; D8 -> P1; A5 -> P84


def regs():
    r = subprocess.run([TOOL, 'sample', '--json', '--map', o + '.map.json'], capture_output=True, text=True, timeout=60, check=True)
    s = {x['name']: int(x['value']) for x in json.loads(r.stdout)['signals']}
    return s['r'], s['s']


b = Bench(); b.mode(Y, 'i'); b.mode(4, 'i')
for p in (P, D, B, A, 9): b.mode(p, '0')
r = subprocess.run([os.path.join(ROOT, 'tools/silicon/program.sh'), image + '.svf', image + '.jed'], capture_output=True, text=True)
assert ' 0 errors' in r.stdout + r.stderr, r.stdout + r.stderr
rnd = random.Random(5); bad = 0; n = 0
rr, ss = regs()                     # 0 after programming
# (the sample of s is its macrocell's XOR output, the lender's product: equal to the register
# after a clock with the inputs unchanged. With `inv` it is !(a & d) = 1 with the inputs low,
# while the register is still 0: only r is compared before the first clock)
if variant in ('inv', 'ncomb'): ss = 0
n += 1; bad += (rr, ss) != (0, 0)
for step in range(60):
    p_, d_, b_, a_ = (rnd.randint(0, 1) for _ in range(4))
    for line, v in ((P, p_), (D, d_), (B, b_), (A, a_)): b.mode(line, str(v))
    # (comb, ncomb: Y reads s = a & d or its complement as it is, whatever the register holds)
    seen = lambda: a_ & d_ if variant == 'comb' else 1 - (a_ & d_) if variant == 'ncomb' else ss
    y0 = b.read()[Y]; want0 = (a_ + b_ + d_ + rr + seen()) & 1
    b.burst(1); rr, ss = p_, (1 - (a_ & d_)) if variant in ('inv', 'ncomb') else a_ & d_
    y1 = b.read()[Y]; want1 = (a_ + b_ + d_ + rr + seen()) & 1
    got = regs()
    if variant in ('comb', 'ncomb'): got = (got[0], ss)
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
