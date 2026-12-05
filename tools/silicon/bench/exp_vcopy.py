"""The level of a tri-state pin assigned to another pin, on silicon (tests/rtl/vcopy.v, spec
F7.4.2a): `assign io = oe ? d : 1'bz; assign y = io;` with io = P4 (bench D2), y = P5 (D3),
oe = P81 (D4), d = P80 (D5). Yosys makes one net of io and y; the source drives y always, with
the level of the pin io. So:
  oe = 1   P4 and P5 both drive d;
  oe = 0   P4 is released (high impedance), and P5 drives whatever level the board puts on P4.
A fit that released P5 with P4 (the flow before 2026-12-05) fails the second.
High impedance is detected as in exp_oe1.py: the bench drives the line through its 1 kOhm to 0
and to 1 and releases it; an undriven line (held by the bus keeper) reads back what the bench
drove, a driven line reads the CPLD's value.
Programs .scratch/silicon/vcopy/vcopy.{svf,jed} (tools/silicon/check.sh builds them).
"""
import os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench import Bench

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
d = os.path.join(ROOT, '.scratch', 'silicon', 'vcopy')
OE, D, P4, P5, GCLR, GCLK2, OE1 = 4, 5, 2, 3, 8, 9, 19
b = Bench()
b.mode(P4, 'i'); b.mode(P5, 'i')
for p in (OE, D, GCLR, GCLK2, OE1):
    b.mode(p, '0')
r = subprocess.run([os.path.join(ROOT, 'tools/silicon/program.sh'), d + '/vcopy.svf', d + '/vcopy.jed'], capture_output=True, text=True)
if ' 0 errors' not in r.stdout + r.stderr:
    print(r.stdout, r.stderr)
    sys.exit(2)


def look(p):
    b.mode(p, '0'); b.mode(p, 'i'); r0 = b.read()[p]
    b.mode(p, '1'); b.mode(p, 'i'); r1 = b.read()[p]
    return 'Z' if (r0, r1) == (0, 1) else (r0 if r0 == r1 else '?')


bad = n = 0


def check(what, got, want):
    global bad, n
    n += 1
    bad += got != want
    print('%-46s %s expect %s%s' % (what, got, want, '' if got == want else '   WRONG'))


for rep in range(2):
    for dv in (0, 1, 0, 1):
        b.mode(P4, 'i')
        b.mode(D, str(dv)); b.mode(OE, '1')
        check('oe=1 d=%d: P4, P5' % dv, (look(P4), look(P5)), (dv, dv))
        b.mode(OE, '0')
        check('oe=0: P4', look(P4), 'Z')
        for lv in (0, 1, 1, 0):
            b.mode(P4, str(lv))                    # the board drives the released pin
            check('oe=0 d=%d, the board puts %d on P4: P5' % (dv, lv), look(P5), lv)
        b.mode(P4, 'i')
b.close()
print('pin copy on silicon: %d/%d checks -> %s' % (n - bad, n, 'PASS' if not bad else 'FAIL'))
sys.exit(1 if bad else 0)
