"""Tri-states that are not one buffer straight on a pin, on silicon (tests/rtl/vtri.v, spec
F7.4.2a): P4 has two drivers (e1 ? a, e2 ? b), P5 a Z in a case statement. Inputs: e1 = P81
(bench D4), e2 = P80 (D5), a = P1 (D8), b = P2 (D9). Every combination, twice: each pin must be
released (high impedance) or drive the value the source gives; with both drivers of P4 on and
different data (a conflict in the source) the fit drives their OR.
High impedance is detected as in exp_oe1.py: the bench drives the line through its 1 kOhm to 0
and to 1 and releases it; an undriven line (held by the bus keeper) reads back what the bench
drove, a driven line reads the CPLD's value.
Programs .scratch/silicon/vtri/vtri.{svf,jed} (tools/silicon/check.sh builds them).
"""
import os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench import Bench

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
d = os.path.join(ROOT, '.scratch', 'silicon', 'vtri')
E1, E2, A, B, P4, P5, OE1 = 4, 5, 8, 9, 2, 3, 19
b = Bench()
b.mode(P4, 'i'); b.mode(P5, 'i')
for p in (E1, E2, A, B, OE1):
    b.mode(p, '0')
r = subprocess.run([os.path.join(ROOT, 'tools/silicon/program.sh'), d + '/vtri.svf', d + '/vtri.jed'], capture_output=True, text=True)
if ' 0 errors' not in r.stdout + r.stderr:
    print(r.stdout, r.stderr)
    sys.exit(2)


def look(p):
    b.mode(p, '0'); b.mode(p, 'i'); r0 = b.read()[p]
    b.mode(p, '1'); b.mode(p, 'i'); r1 = b.read()[p]
    return 'Z' if (r0, r1) == (0, 1) else (r0 if r0 == r1 else '?')


bad = n = 0
for rep in range(2):
    for x in range(16):
        e1, e2, a, bb = x & 1, x >> 1 & 1, x >> 2 & 1, x >> 3 & 1
        for p, v in ((E1, e1), (E2, e2), (A, a), (B, bb)):
            b.mode(p, str(v))
        exp4 = 'Z' if not (e1 or e2) else ((a if e1 else 0) | (bb if e2 else 0))
        exp5 = ['Z', a, bb, a ^ bb][e2 << 1 | e1]
        got = (look(P4), look(P5))
        n += 1
        if got != (exp4, exp5):
            bad += 1
        if rep == 0 or got != (exp4, exp5):
            print('e1=%d e2=%d a=%d b=%d -> P4,P5 = %s expect %s%s' % (e1, e2, a, bb, got, (exp4, exp5), '' if got == (exp4, exp5) else '   WRONG'))
b.close()
print('tri-states on silicon: %d/%d checks -> %s' % (n - bad, n, 'PASS' if not bad else 'FAIL'))
sys.exit(1 if bad else 0)
