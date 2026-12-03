"""Silicon: a T flip-flop (`XorB` = 1) and the XOR's product term (spec F2.8 row 6a). Base design
`tools/silicon/designs/txor.tt2`: MC16 (P4) is a T flip-flop on GCLK2 with PT1 = e & a and
PT2 = d & b (e = P81, a = P84, d = P80, b = P1). Each variant patches (Pt2Mux, CasMux, Invert) of
MC16, is programmed, and is clocked once per step over a random walk of the inputs; the next
state is tabulated over (pt1, pt2, Q) and matched against readings of the XOR.
    cargo build --release && cargo build -p atf15xx-tool
    target/release/atf15xx-tool fit tools/silicon/designs/txor.tt2 -d P1508C84 -o .scratch/silicon/txor/txor
    python3 tools/silicon/bench/exp_txor.py
Exit 0 when every variant matches the reading the simulators implement ('ours')."""
import os, random, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench import Bench

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
W = os.path.join(ROOT, '.scratch', 'silicon', 'txor')
LINES = {'d': 5, 'e': 4, 'a': 19, 'b': 8}
VARIANTS = [(p2, cas, inv) for cas in (0, 1) for p2 in (0, 1) for inv in (0, 1)]


def hyps(pt1, pt2, q, p2, cas, inv):
    """Next state for candidate readings."""
    s = pt1 | (0 if p2 else pt2)            # the sum (PT2 leaves it when Pt2Mux = 1)
    P = pt2 if p2 else 1
    return {
        # row 6 as for XorB = 0, then D = x ^ Q: PT2 and Q both reach the XOR
        'row 6 then ^ Q': ((P if cas else s) ^ (inv & (1 if cas else P))) ^ q,
        # Q takes the XOR's B input: PT2 is not there, Invert complements
        'B = Q: (CasMux ? P : sum) ^ Invert ^ Q (ours)': (P if cas else s) ^ inv ^ q,
        'B = Q, A = sum always': s ^ inv ^ q,
        'B = Q, A = 1 when CasMux': (1 if cas else s) ^ inv ^ q,
    }


b = Bench(); b.mode(2, 'i'); b.mode(3, 'i')
for p in list(LINES.values()) + [9]:
    b.mode(p, '0')
rnd = random.Random(6); bad = 0
for p2, cas, inv in VARIANTS:
    jed = os.path.join(W, 'v%d%d%d.jed' % (p2, cas, inv)); svf = jed[:-4] + '.svf'
    subprocess.run([os.path.join(ROOT, 'target/release/atf15xx-sim'), 'mc', os.path.join(W, 'txor.jed'), '-d', 'P1508C84', '-o', jed,
                    '--set', 'MC16.Pt2Mux=%d' % p2, '--set', 'MC16.CasMux=%d' % cas, '--set', 'MC16.Invert=%d' % inv], check=True, capture_output=True)
    subprocess.run([os.path.join(ROOT, 'target/release/atf15xx-tool'), 'svf', '-d', 'ATF1508AS:pv:' + jed, '-o', svf], check=True, capture_output=True)
    r = subprocess.run([os.path.join(ROOT, 'tools/silicon/program.sh'), svf, jed], capture_output=True, text=True)
    assert ' 0 errors' in r.stdout + r.stderr, r.stdout[-500:] + r.stderr[-500:]
    seen = {}; steps = []
    for step in range(96):
        v = {n: rnd.randint(0, 1) for n in 'deab'}
        for n in 'deab':
            b.mode(LINES[n], str(v[n]))
        q = b.read()[2]; b.burst(1); q2 = b.read()[2]
        k = (v['e'] & v['a'], v['d'] & v['b'], q)
        seen.setdefault(k, set()).add(q2); steps.append(k + (q2,))
    fits = [h for h in hyps(0, 0, 0, p2, cas, inv) if all(hyps(pt1, pt2, q, p2, cas, inv)[h] == q2 for pt1, pt2, q, q2 in steps)]
    tab = ' '.join('%d%d%d>%s' % (k + (''.join(map(str, sorted(seen[k]))),)) for k in sorted(seen))
    ok = any('ours' in h for h in fits); bad += not ok
    print('Pt2Mux=%d CasMux=%d Invert=%d: pt1,pt2,Q>Q\' %s | fits: %s' % (p2, cas, inv, tab, '; '.join(fits) or 'NONE'))
b.close()
print('T flip-flop XOR on silicon: %d/%d variants as modelled -> %s' % (len(VARIANTS) - bad, len(VARIANTS), 'PASS' if not bad else 'FAIL'))
sys.exit(1 if bad else 0)
