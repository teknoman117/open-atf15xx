"""Silicon test of a two-level foldback output enable (designs/fold4.tt2, spec F4.6a):
Y (P4) = a, enabled by OE = L·b + !b·c·d; Z (P5) = L·c·d. Inputs as truth.py: L = P1/D8,
a = P2/D9, b = P84/A5, c = P81/D4, d = P80/D5. Y's high impedance is detected as exp_oe1.py
does: drive the line low and high, release, read back. Programs .scratch/silicon/fold4/fold4.{svf,jed}
(tools/silicon/check.sh builds them)."""
import os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench import Bench
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
d = os.path.join(ROOT, '.scratch/silicon/fold4')
IN = [('L', 8), ('a', 9), ('b', 19), ('c', 4), ('d', 5)]
b = Bench(); b.mode(2, 'i'); b.mode(3, 'i')
for _, p in IN: b.mode(p, '0')
r = subprocess.run([os.path.join(ROOT, 'tools/silicon/program.sh'), d + '/fold4.svf', d + '/fold4.jed'], capture_output=True, text=True)
if ' 0 errors' not in r.stdout + r.stderr: print(r.stdout, r.stderr); sys.exit(2)
def look(p):
    b.mode(p, '0'); b.mode(p, 'i'); r0 = b.read()[p]
    b.mode(p, '1'); b.mode(p, 'i'); r1 = b.read()[p]
    return 'Z' if (r0, r1) == (0, 1) else (r0 if r0 == r1 else '?')
bad = n = zs = 0
for order in (list(range(32)), [i ^ (i >> 1) for i in range(32)]):
    for v in order:
        e = {k: (v >> i) & 1 for i, (k, _) in enumerate(IN)}
        for i, (k, p) in enumerate(IN): b.mode(p, str(e[k]))
        oe = (e['L'] and e['b']) or (not e['b'] and e['c'] and e['d'])
        exp = (e['a'] if oe else 'Z', int(e['L'] and e['c'] and e['d']))
        got = (look(2), b.read()[3])
        n += 1; zs += exp[0] == 'Z'
        if got != exp:
            bad += 1; print('  %s: got P4,P5=%s expected %s' % (e, got, exp))
b.close()
print('fold4 (two-level foldback OE): %d/%d right (%d of them Y high-impedance)' % (n - bad, n, zs))
sys.exit(1 if bad else 0)
